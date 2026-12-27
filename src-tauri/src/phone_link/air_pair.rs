//! Pairing the screen link with the iPhone without a cable (iOS 27 and later). The phone starts it:
//! this PC announces itself on the home network, the owner taps it in the phone's settings and types
//! the 6-digit code Pickup shows. The exchange itself is the `idevice` crate's ([`PairableHost`]).
//!
//! - Only a click in Pickup's own window starts it (`commands.rs`). It isn't part of [`PhoneLink`],
//!   which AI tools reach through the bridge, so none of them can start it, see the code or learn that
//!   it's on.
//! - It listens on the one home address, and only while the panel is open: 3 minutes at most, until
//!   one phone has paired or 3 wrong codes were typed.
//! - The record it makes has a private key in it. It goes into agent-iphone's folder and nowhere else:
//!   not to the page and not into the log.

use std::future::Future;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::pin::{pin, Pin};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use idevice::remote_pairing::errors::RemotePairingError;
use idevice::remote_pairing::{PairableHost, PairableHostInfo, PeerDevice, RpPairingFile, RpPairingSocket};
use idevice::IdeviceError;
use serde::Serialize;
use tokio::net::TcpListener;

use super::advert::Advert;
use super::PhoneLink;
use crate::tugboat::net::{self, NotHome};

/// Event carrying an [`AirPairing`] to the main window.
pub const EVENT: &str = "air-pair";
/// What iOS 27 looks for when it lists computers to pair with.
const SERVICE: &str = "_remotepairing-pairable-host._tcp.local";
/// A Mac's, though this is a PC. iOS only expects Macs here, and every program known to work sends one
/// (this is the `idevice` crate's own). Nobody has written down what iOS does with a model it doesn't
/// know, so it's not tried on the owner. At worst the phone draws a Mac: the name next to it is the PC's.
const MODEL: &str = "Mac17,7";
const WRONG_CODES: u32 = 3;
const LIMITS: Limits = Limits {
    all: Duration::from_secs(3 * 60),
    quiet: Duration::from_secs(10),
};

struct Limits {
    all: Duration,
    /// For a connection to get as far as asking for a code. An iPhone does it at once.
    quiet: Duration,
}

/// What the panel shows. Mirrored in `src/types/protocol.ts`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum AirPairing {
    /// The phone lists this PC as `name`. `wrong`: how many wrong codes were typed.
    Waiting {
        name: String,
        wrong: u32,
    },
    Code {
        code: String,
    },
    /// Done, and the record is where agent-iphone looks.
    Paired {
        phone: String,
    },
    /// Windows calls the network Public, or a second one this PC is on.
    PublicNetwork,
    Stopped {
        why: String,
    },
}

/// A pairing that worked. No `Debug`: there are keys in it.
struct Paired {
    record: RpPairingFile,
    phone: PeerDevice,
    at: IpAddr,
}

type Tell = Box<dyn Fn(&AirPairing) + Send + Sync>;

pub struct AirPair {
    phone: Arc<PhoneLink>,
    tell: Tell,
    now: Mutex<Now>,
}

#[derive(Default)]
struct Now {
    /// Counts the starts and stops, so an old one can't say anything any more.
    turn: u64,
    task: Option<tauri::async_runtime::JoinHandle<()>>,
}

impl AirPair {
    pub fn new(phone: Arc<PhoneLink>, tell: Tell) -> Arc<AirPair> {
        Arc::new(AirPair {
            phone,
            tell,
            now: Mutex::default(),
        })
    }

    fn lock(&self) -> MutexGuard<'_, Now> {
        self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Begin again, whatever was going on. `known` is the model of the iPhone Pickup has over Bluetooth.
    pub fn start(self: &Arc<Self>, known: Option<String>) {
        let me = self.clone();
        self.begin(|turn| async move { me.pair(turn, known.as_deref()).await });
    }

    fn begin<F>(self: &Arc<Self>, work: impl FnOnce(u64) -> F)
    where
        F: Future<Output = Result<AirPairing, AirPairing>> + Send + 'static,
    {
        self.stop();
        let mut now = self.lock();
        let (me, turn) = (self.clone(), now.turn);
        let work = work(turn);
        now.task = Some(tauri::async_runtime::spawn(async move {
            let last = work.await.unwrap_or_else(|stopped| stopped);
            me.say(turn, last);
        }));
    }

    /// Cancel, the panel closed, or the window went away. The listener and the announcement go with it.
    pub fn stop(&self) {
        let mut now = self.lock();
        now.turn += 1;
        if let Some(task) = now.task.take() {
            task.abort();
        }
    }

    fn say(&self, turn: u64, what: AirPairing) {
        let now = self.lock();
        if now.turn == turn {
            (self.tell)(&what);
        }
    }

    async fn pair(&self, turn: u64, known: Option<&str>) -> Result<AirPairing, AirPairing> {
        if !crate::network_access::may_listen().await {
            return Err(AirPairing::PublicNetwork);
        }
        let home = tauri::async_runtime::spawn_blocking(net::home).await;
        let home = home.unwrap_or(Err(NotHome::NoNetwork)).map_err(|e| match e {
            NotHome::NoNetwork => {
                stopped("This PC isn't on a home network. Connect it to the same Wi-Fi as your iPhone.")
            }
            // The home network is fine by now, so it's another one, which Pickup never changes.
            NotHome::Public => stopped(
                "This PC is also on another network, which is set to Public in Windows. Disconnect that one and start again.",
            ),
        })?;
        let didnt = |what: &str, e: &dyn std::fmt::Display| {
            log::warn!("phone pairing: {what}: {e}");
            stopped("Pickup couldn't show this PC to your iPhone. Try again.")
        };
        let listener = TcpListener::bind((home.0, 0))
            .await
            .map_err(|e| didnt("not listening", &e))?;
        let port = listener.local_addr().map_err(|e| didnt("no port", &e))?.port();
        let name = std::env::var("COMPUTERNAME").unwrap_or_else(|_| "Windows PC".into());
        // Always the same identifier for this PC, the one agent-iphone uses too: the phone then has it
        // in its list once, however often it's paired.
        let record = RpPairingFile::generate(&name);
        let info = PairableHostInfo::generate(&name, MODEL);
        let service = format!("{}.{SERVICE}", record.identifier());
        let txt = info.mdns_txt_records(record.identifier());
        // A name of its own: the PC's own one also stands for addresses nothing listens on here.
        let host = format!("pickup-{}.local", &record.identifier()[..8]);
        let advert =
            tauri::async_runtime::spawn_blocking(move || Advert::publish(&service, &host, home, port, &txt)).await;
        let advert = advert
            .unwrap_or_else(|e| Err(e.to_string()))
            .map_err(|e| didnt("not announced", &e))?;
        log::info!("phone pairing: on");
        let paired = pair_one(listener, info, record, &LIMITS, |s| self.say(turn, s)).await;
        drop(advert);
        log::info!("phone pairing: off");
        self.keep(&paired?, known, &folder().ok_or_else(|| stopped(NOT_SAVED))?)
    }

    /// Save it for agent-iphone and use it from here on, unless it's plainly another phone's.
    fn keep(&self, paired: &Paired, known: Option<&str>, dir: &Path) -> Result<AirPairing, AirPairing> {
        let phone = shown(&paired.phone.name);
        if another(&paired.phone.model, known) {
            return Err(stopped(&format!(
                "That was {phone}, not the iPhone Pickup is connected to. Nothing was saved. Try again on your own iPhone."
            )));
        }
        save(dir, &paired.phone.remotepairing_udid, &paired.record.to_bytes())
            .and_then(|()| {
                self.phone
                    .set_host(&paired.at.to_string())
                    .map_err(std::io::Error::other)
            })
            .map_err(|e| {
                log::warn!("phone pairing: not saved: {}", e.kind());
                stopped(NOT_SAVED)
            })?;
        Ok(AirPairing::Paired { phone })
    }
}

const NOT_SAVED: &str = "Your iPhone paired, but Pickup couldn't save it on this PC. Try again.";

fn stopped(why: &str) -> AirPairing {
    AirPairing::Stopped { why: why.into() }
}

/// Wait for one phone and pair with it. One connection at a time, and `limits.all` for everything.
async fn pair_one(
    listener: TcpListener,
    info: PairableHostInfo,
    mut record: RpPairingFile,
    limits: &Limits,
    say: impl Fn(AirPairing),
) -> Result<Paired, AirPairing> {
    // Without this the code would be 000000.
    let info = PairableHostInfo {
        allows_pinless_pairing: false,
        ..info
    };
    let all = async {
        let mut wrong = 0;
        loop {
            say(AirPairing::Waiting {
                name: info.name.clone(),
                wrong,
            });
            let (stream, from) = listener
                .accept()
                .await
                .map_err(|_| stopped("This PC lost its network. Try again."))?;
            let asked = AtomicBool::new(false);
            let mut host = PairableHost::new(RpPairingSocket::new_device(stream), info.clone());
            let ended = {
                let show = |code| {
                    asked.store(true, Ordering::Relaxed);
                    say(AirPairing::Code { code });
                    std::future::ready(())
                };
                let exchange = pin!(host.accept(&mut record, show));
                alone(exchange, &listener, &asked, limits.quiet).await
            };
            match ended {
                Some(Ok(phone)) => {
                    let at = from.ip();
                    return Ok(Paired { record, phone, at });
                }
                Some(Err(IdeviceError::RemotePairing(RemotePairingError::SrpAuthFailed))) => {
                    wrong += 1;
                    log::info!("phone pairing: wrong code, {wrong} of {WRONG_CODES}");
                    if wrong == WRONG_CODES {
                        return Err(stopped(
                            "That was the wrong code 3 times. Start again to get a new one.",
                        ));
                    }
                }
                // Only what kind of error: its words can have something from the other side in them.
                Some(Err(e)) => log::info!("phone pairing: a connection ended early ({})", e.code()),
                None => log::info!("phone pairing: a connection said nothing"),
            }
        }
    };
    let too_long = || stopped("No iPhone paired within 3 minutes. Start again when you have it in your hand.");
    tokio::time::timeout(limits.all, all)
        .await
        .unwrap_or_else(|_| Err(too_long()))
}

/// See one connection through and hang up on any other that comes meanwhile. `None` if it hasn't asked
/// for a code within `quiet`.
async fn alone<T>(
    mut exchange: Pin<&mut impl Future<Output = T>>,
    listener: &TcpListener,
    asked: &AtomicBool,
    quiet: Duration,
) -> Option<T> {
    let mut quiet = pin!(tokio::time::sleep(quiet));
    let mut early = true;
    loop {
        tokio::select! {
            ended = &mut exchange => return Some(ended),
            Ok(other) = listener.accept() => drop(other),
            // Looked at only now: it may have asked since this began to wait.
            () = &mut quiet, if early => match asked.load(Ordering::Relaxed) {
                true => early = false,
                false => return None,
            },
        }
    }
}

/// Whether it's plainly not the iPhone Pickup has over Bluetooth: not an iPhone, or another model. Two
/// of the same model can't be told apart: the name Windows has for one can be an old one.
fn another(model: &str, known: Option<&str>) -> bool {
    !model.starts_with("iPhone") || known.is_some_and(|k| k != model)
}

/// The phone's own name for itself, fit to show.
fn shown(name: &str) -> String {
    let name: String = name.chars().filter(|c| !c.is_control()).take(60).collect();
    match name.trim() {
        "" => "an iPhone".into(),
        name => name.into(),
    }
}

/// Where agent-iphone keeps its pairings.
fn folder() -> Option<PathBuf> {
    Some(
        PathBuf::from(std::env::var_os("APPDATA")?)
            .join("agent-iphone")
            .join("pairings"),
    )
}

/// The record's file, and where the one before it waits. agent-iphone only reads names ending in .plist.
fn files(dir: &Path, udid: &str) -> Option<(PathBuf, PathBuf)> {
    let plain = (20..=64).contains(&udid.len()) && udid.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    let file = |end| dir.join(format!("remote_{udid}.plist{end}"));
    plain.then(|| (file(""), file(".old")))
}

fn save(dir: &Path, udid: &str, record: &[u8]) -> std::io::Result<()> {
    let (file, old) = files(dir, udid).ok_or(std::io::ErrorKind::InvalidData)?;
    std::fs::create_dir_all(dir)?;
    let new = file.with_extension("new");
    std::fs::write(&new, record)?;
    // One that's waiting already is the last that's known to have worked.
    if file.exists() && !old.exists() {
        std::fs::copy(&file, &old)?;
    }
    std::fs::rename(&new, &file)
}

/// The phone with this UDID let the PC in, so the record before the one in use isn't needed any more.
pub fn worked(udid: &str) {
    forget_old(folder(), udid);
}

fn forget_old(dir: Option<PathBuf>, udid: &str) {
    if let Some((_, old)) = dir.and_then(|d| files(&d, udid)) {
        let _ = std::fs::remove_file(old);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Store;
    use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
    use chacha20poly1305::{aead::Aead, ChaCha20Poly1305, Key, KeyInit, Nonce};
    use idevice::remote_pairing::RpPairingSocketProvider;
    use idevice_srp::{client::SrpClient, groups::G_3072};
    use serde_json::{json, Value};
    use tokio::net::TcpStream;
    use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver};

    const UDID: &str = "00008140-000A1B2C3D4E5F67";
    /// Long enough that only a test about it runs into it.
    const PATIENT: Limits = Limits {
        all: Duration::from_secs(30),
        quiet: Duration::from_secs(20),
    };

    type Entries = Vec<(u8, Vec<u8>)>;

    fn entries(mut raw: &[u8]) -> Entries {
        let mut all = Vec::new();
        while let [kind, len, rest @ ..] = raw {
            let (data, rest) = rest.split_at(usize::from(*len));
            all.push((*kind, data.to_vec()));
            raw = rest;
        }
        all
    }

    /// One kind's data, put back together. It comes in pieces of 255.
    fn part(of: &Entries, kind: u8) -> Vec<u8> {
        of.iter()
            .filter(|(k, _)| *k == kind)
            .flat_map(|(_, d)| d.clone())
            .collect()
    }

    fn packed(parts: &[(u8, &[u8])]) -> Vec<u8> {
        let mut out = Vec::new();
        for (kind, data) in parts {
            for piece in data.chunks(255) {
                out.extend([*kind, piece.len() as u8]);
                out.extend(piece);
            }
        }
        out
    }

    /// Apple's own packing for what a device says about itself: text, and one block of bytes.
    fn about_itself(name: &str, model: &str) -> Vec<u8> {
        let text = |s: &str| [&[0x61, s.len() as u8], s.as_bytes()].concat();
        let mut out = vec![0xE0 + 5];
        for (key, value) in [
            ("name", name),
            ("model", model),
            ("remotepairing_udid", UDID),
            ("accountID", "made-up"),
        ] {
            out.extend([text(key), text(value)].concat());
        }
        out.extend([text("altIRK"), [&[0x70 + 16], [7u8; 16].as_slice()].concat()].concat());
        out
    }

    /// A made-up iPhone, on iOS 27, that was told to pair with the PC at this port.
    struct Iphone {
        line: RpPairingSocket<TcpStream>,
        /// What the PC said in its handshake.
        pc: Value,
    }

    /// What it keeps of the PC once they're paired.
    struct Kept {
        identifier: String,
        public_key: Vec<u8>,
    }

    impl Iphone {
        async fn connect(port: u16) -> Result<Iphone, String> {
            let line = TcpStream::connect(("127.0.0.1", port))
                .await
                .map_err(|e| e.to_string())?;
            let mut line = RpPairingSocket::new(line);
            let hello = json!({"request": {"_0": {"handshake": {"_0": {
                "hostOptions": {"attemptPairVerify": false}, "wireProtocolVersion": 26
            }}}}});
            line.send_plain(hello, 0).await.map_err(|e| e.to_string())?;
            let pc = line.recv_plain().await.map_err(|e| e.to_string())?;
            let pc = serde_json::to_value(pc).unwrap()["response"]["_1"]["handshake"]["_0"].take();
            Ok(Iphone { line, pc })
        }

        async fn send(&mut self, parts: &[(u8, &[u8])]) -> Result<(), String> {
            let event = json!({"event": {"_0": {"pairingData": {"_0": {
                "data": B64.encode(packed(parts)), "kind": "setupManualPairing", "startNewSession": false
            }}}}});
            self.line.send_plain(event, 1).await.map_err(|e| e.to_string())
        }

        async fn hear(&mut self) -> Result<Entries, String> {
            let said = self.line.recv_plain().await.map_err(|e| e.to_string())?;
            let said = serde_json::to_value(said).unwrap();
            let data = said["event"]["_0"]["pairingData"]["_0"]["data"].as_str().unwrap();
            Ok(entries(&B64.decode(data).unwrap()))
        }

        /// Ask for a code. The PC shows one now.
        async fn ask(&mut self) -> Result<Entries, String> {
            self.send(&[(0, &[0]), (6, &[1])]).await?;
            self.hear().await
        }

        /// The owner typed `code`.
        async fn typed(&mut self, asked: &Entries, code: &str, name: &str, model: &str) -> Result<Kept, String> {
            let srp = SrpClient::<sha2_for_srp::Sha512>::new(&G_3072);
            let (salt, theirs) = (part(asked, 2), part(asked, 3));
            let mine = [42u8; 32];
            let check = srp
                .process_reply(&mine, b"Pair-Setup", code.as_bytes(), &salt, &theirs, false)
                .unwrap();
            let public = srp.compute_public_ephemeral(&mine);
            self.send(&[(6, &[3]), (3, &public), (4, check.proof())]).await?;
            let answer = self.hear().await?;
            if !part(&answer, 7).is_empty() {
                return Err("wrong code".into());
            }
            check
                .verify_server(&part(&answer, 4))
                .map_err(|_| "not the PC that showed the code")?;

            let mut key = [0u8; 32];
            hkdf::Hkdf::<sha2::Sha512>::new(Some(b"Pair-Setup-Encrypt-Salt"), check.key())
                .expand(b"Pair-Setup-Encrypt-Info", &mut key)
                .unwrap();
            let cipher = ChaCha20Poly1305::new(&Key::from(key));
            let nonce = |n: &[u8; 8]| {
                let mut all = [0u8; 12];
                all[4..].copy_from_slice(n);
                Nonce::from(all)
            };
            let me = packed(&[(1, b"made-up"), (0x11, &about_itself(name, model))]);
            let sealed = cipher.encrypt(&nonce(b"PS-Msg05"), me.as_slice()).unwrap();
            self.send(&[(5, &sealed), (6, &[5])]).await?;
            let sealed = part(&self.hear().await?, 5);
            let pc = entries(&cipher.decrypt(&nonce(b"PS-Msg06"), sealed.as_slice()).unwrap());
            Ok(Kept {
                identifier: String::from_utf8(part(&pc, 1)).unwrap(),
                public_key: part(&pc, 3),
            })
        }
    }

    /// Pickup's side, waiting on this PC alone, and what it says meanwhile.
    async fn waiting(
        limits: &'static Limits,
    ) -> (
        u16,
        UnboundedReceiver<AirPairing>,
        tokio::task::JoinHandle<Result<Paired, AirPairing>>,
    ) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let (tx, said) = unbounded_channel();
        // Even if someone turned the one without a code on.
        let info = PairableHostInfo {
            allows_pinless_pairing: true,
            ..PairableHostInfo::generate("DESK", MODEL)
        };
        let record = RpPairingFile::generate("DESK");
        let work = tokio::spawn(async move {
            pair_one(listener, info, record, limits, |s| {
                let _ = tx.send(s);
            })
            .await
        });
        (port, said, work)
    }

    async fn code(said: &mut UnboundedReceiver<AirPairing>) -> String {
        loop {
            if let AirPairing::Code { code } = said.recv().await.expect("it stopped") {
                return code;
            }
        }
    }

    fn not(code: &str) -> &'static str {
        match code {
            "111111" => "222222",
            _ => "111111",
        }
    }

    async fn nobody_there(port: u16) -> bool {
        TcpStream::connect(("127.0.0.1", port)).await.is_err()
    }

    fn why(ended: Result<Paired, AirPairing>) -> String {
        match ended {
            Err(AirPairing::Stopped { why }) => why,
            Err(other) => panic!("{other:?}"),
            Ok(_) => panic!("it paired"),
        }
    }

    #[tokio::test]
    async fn a_phone_pairs_with_the_code_that_is_shown() {
        let (port, mut said, work) = waiting(&PATIENT).await;
        let mut phone = Iphone::connect(port).await.unwrap();
        assert_eq!(phone.pc["peerDeviceInfo"]["name"], "DESK");
        let asked = phone.ask().await.unwrap();
        let code = code(&mut said).await;
        assert!(code.len() == 6 && code.bytes().all(|b| b.is_ascii_digit()), "{code}");
        let kept = phone.typed(&asked, &code, "Sam's iPhone", "iPhone16,2").await.unwrap();
        let paired = work.await.unwrap().expect("paired");
        assert_eq!(paired.phone.remotepairing_udid, UDID);
        assert_eq!(paired.at.to_string(), "127.0.0.1");
        // What's saved is what the phone will know this PC by, and agent-iphone can read it.
        let read = RpPairingFile::from_bytes(&paired.record.to_bytes()).unwrap();
        assert_eq!(read.identifier(), kept.identifier);
        assert_eq!(read.public_key_bytes(), kept.public_key);
        assert_eq!(read.alt_irk(), Some([7u8; 16].as_slice()));
        assert!(nobody_there(port).await, "one phone, then it's over");
    }

    #[tokio::test]
    async fn never_without_a_code() {
        let (port, mut said, _work) = waiting(&PATIENT).await;
        let mut phone = Iphone::connect(port).await.unwrap();
        assert_eq!(phone.pc["deviceOptions"]["allowsPinlessPairing"], false);
        let asked = phone.ask().await.unwrap();
        let first = code(&mut said).await;
        if first != "000000" {
            assert!(phone.typed(&asked, "000000", "x", "iPhone16,2").await.is_err());
        }
        let mut phone = Iphone::connect(port).await.unwrap();
        phone.ask().await.unwrap();
        assert_ne!(code(&mut said).await, first, "a new one each time");
    }

    #[tokio::test]
    async fn a_wrong_code_gets_a_new_one_and_the_third_ends_it() {
        let (port, mut said, work) = waiting(&PATIENT).await;
        for wrong in 0..3 {
            let mut phone = Iphone::connect(port).await.expect("still there");
            let asked = phone.ask().await.unwrap();
            let name = "DESK".to_string();
            assert_eq!(said.recv().await, Some(AirPairing::Waiting { name, wrong }));
            let bad = not(&code(&mut said).await);
            let refused = phone.typed(&asked, bad, "x", "iPhone16,2").await;
            assert_eq!(refused.err().as_deref(), Some("wrong code"));
        }
        let ended = tokio::time::timeout(Duration::from_secs(5), work).await;
        assert!(why(ended.expect("it gave up").unwrap()).contains("3 times"));
        assert!(nobody_there(port).await);
    }

    #[tokio::test]
    async fn one_connection_at_a_time() {
        let (port, mut said, work) = waiting(&PATIENT).await;
        let mut phone = Iphone::connect(port).await.unwrap();
        let asked = phone.ask().await.unwrap();
        let code = code(&mut said).await;
        let second = tokio::time::timeout(Duration::from_secs(5), Iphone::connect(port)).await;
        assert!(second.expect("hung up on, not left waiting").is_err());
        assert!(phone.typed(&asked, &code, "Sam's iPhone", "iPhone16,2").await.is_ok());
        assert!(work.await.unwrap().is_ok());
        assert!(said.recv().await.is_none(), "the second one showed no code");
    }

    #[tokio::test]
    async fn a_connection_that_says_nothing_does_not_hold_it_up() {
        const SHORT: Limits = Limits {
            all: Duration::from_secs(20),
            quiet: Duration::from_millis(100),
        };
        let (port, mut said, work) = waiting(&SHORT).await;
        let _silent = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        tokio::time::sleep(Duration::from_millis(400)).await;
        let next = tokio::time::timeout(Duration::from_secs(5), Iphone::connect(port)).await;
        let mut phone = next.expect("its turn").unwrap();
        let asked = phone.ask().await.unwrap();
        let code = code(&mut said).await;
        // Typing takes longer than that, and may.
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(phone.typed(&asked, &code, "Sam's iPhone", "iPhone16,2").await.is_ok());
        assert!(work.await.unwrap().is_ok());
    }

    #[tokio::test]
    async fn it_ends_by_itself() {
        const BRIEF: Limits = Limits {
            all: Duration::from_millis(500),
            quiet: Duration::from_secs(20),
        };
        assert_eq!(LIMITS.all, Duration::from_secs(180));
        let (port, _said, work) = waiting(&BRIEF).await;
        // Also in the middle of one.
        let mut phone = Iphone::connect(port).await.unwrap();
        phone.ask().await.unwrap();
        let ended = tokio::time::timeout(Duration::from_secs(5), work).await;
        assert!(why(ended.expect("it ended").unwrap()).contains("3 minutes"));
        assert!(nobody_there(port).await);
    }

    fn air_pair(name: &str) -> (Arc<AirPair>, UnboundedReceiver<AirPairing>, PathBuf) {
        let dir = std::env::temp_dir().join(format!("pickup-air-pair-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let phone = PhoneLink::new(Arc::new(Store::in_memory().unwrap()), &dir);
        let (tx, said) = unbounded_channel();
        let tell = move |s: &AirPairing| {
            let _ = tx.send(s.clone());
        };
        (AirPair::new(phone, Box::new(tell)), said, dir)
    }

    #[tokio::test]
    async fn cancel_closes_it_at_once_and_nothing_is_said_after() {
        let (it, mut said, _) = air_pair("cancel");
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let me = it.clone();
        it.begin(|turn| async move {
            let (info, record) = (
                PairableHostInfo::generate("DESK", MODEL),
                RpPairingFile::generate("DESK"),
            );
            let paired = pair_one(listener, info, record, &PATIENT, |s| me.say(turn, s)).await;
            paired.map(|p| AirPairing::Paired { phone: p.phone.name })
        });
        let mut phone = Iphone::connect(port).await.unwrap();
        let asked = phone.ask().await.unwrap();
        let code = code(&mut said).await;
        it.stop();
        assert!(phone.typed(&asked, &code, "Sam's iPhone", "iPhone16,2").await.is_err());
        assert!(nobody_there(port).await);
        it.say(1, stopped("too late"));
        assert!(said.try_recv().is_err());
    }

    fn paired(model: &str) -> Paired {
        Paired {
            record: RpPairingFile::generate("DESK"),
            phone: PeerDevice {
                account_id: "made-up".into(),
                alt_irk: vec![7; 16],
                model: model.into(),
                name: "Sam's\u{7} iPhone".into(),
                remotepairing_udid: UDID.into(),
            },
            at: "192.168.1.20".parse().unwrap(),
        }
    }

    #[tokio::test]
    async fn the_record_goes_where_agent_iphone_looks_and_the_old_one_waits() {
        let (it, _, dir) = air_pair("keep");
        let (file, old) = files(&dir, UDID).unwrap();
        assert!(file.ends_with("remote_00008140-000A1B2C3D4E5F67.plist"));
        let read = |p: &Path| std::fs::read(p).ok();

        let first = paired("iPhone16,2");
        let done = it.keep(&first, Some("iPhone16,2"), &dir);
        let phone = "Sam's iPhone".to_string();
        assert_eq!(done, Ok(AirPairing::Paired { phone }));
        assert_eq!(read(&file), Some(first.record.to_bytes()));
        assert_eq!(it.phone.status().host.as_deref(), Some("192.168.1.20"));
        assert!(!old.exists());

        // The last one that's known to work stays until a newer one does.
        for _ in 0..2 {
            let next = paired("iPhone16,2");
            it.keep(&next, None, &dir).unwrap();
            assert_eq!(read(&file), Some(next.record.to_bytes()));
            assert_eq!(read(&old), Some(first.record.to_bytes()));
        }
        assert_eq!(
            std::fs::read_dir(&dir).unwrap().count(),
            2,
            "nothing half-written stays"
        );
        forget_old(Some(dir.clone()), UDID);
        assert!(file.exists() && !old.exists());

        // A name from the network never leaves the folder.
        for bad in [r"..\..\evil", "", "0000/../../../../../../x", "short"] {
            assert!(files(&dir, bad).is_none(), "{bad}");
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn another_phone_is_not_saved() {
        let (it, _, dir) = air_pair("another");
        for (model, known) in [("iPhone16,1", Some("iPhone16,2")), ("iPad16,3", None)] {
            let Err(AirPairing::Stopped { why }) = it.keep(&paired(model), known, &dir) else {
                panic!("{model} was saved");
            };
            assert!(why.contains("Sam's iPhone, not the iPhone"), "{why}");
        }
        assert!(!dir.exists() && it.phone.status().host.is_none());
    }

    /// Everything logged while the tests run.
    struct Log(Mutex<String>);

    impl log::Log for Log {
        fn enabled(&self, _: &log::Metadata) -> bool {
            true
        }
        fn log(&self, r: &log::Record) {
            let line = format!("{}: {}\n", r.target(), r.args());
            self.0.lock().unwrap_or_else(PoisonError::into_inner).push_str(&line);
        }
        fn flush(&self) {}
    }

    #[tokio::test]
    async fn the_keys_and_the_code_stay_out_of_the_log_and_the_keys_off_the_page() {
        static LOG: Log = Log(Mutex::new(String::new()));
        let _ = log::set_logger(&LOG);
        log::set_max_level(log::LevelFilter::Trace);
        let (port, mut said, work) = waiting(&PATIENT).await;
        let mut phone = Iphone::connect(port).await.unwrap();
        let asked = phone.ask().await.unwrap();
        let mut page = Vec::new();
        let code = loop {
            let next = said.recv().await.unwrap();
            page.push(serde_json::to_string(&next).unwrap());
            if let AirPairing::Code { code } = next {
                break code;
            }
        };
        phone.typed(&asked, &code, "Sam's iPhone", "iPhone16,2").await.unwrap();
        let mut done = work.await.unwrap().unwrap();
        done.at = "192.168.1.20".parse().unwrap();
        let (it, _, dir) = air_pair("log");
        page.push(serde_json::to_string(&it.keep(&done, None, &dir).unwrap()).unwrap());
        let _ = std::fs::remove_dir_all(dir);

        let (page, log) = (page.concat(), LOG.0.lock().unwrap().clone());
        let secret = done.record.private_key_bytes();
        for key in [&secret, &done.record.public_key_bytes(), &vec![7u8; 16]] {
            let hex: String = key.iter().map(|b| format!("{b:02x}")).collect();
            for written in [B64.encode(key), hex, format!("{key:?}")] {
                assert!(!page.contains(&written) && !log.contains(&written));
            }
        }
        assert!(!log.contains(&code), "the code is in the log");
        assert!(page.contains(&code));
    }

    #[test]
    fn no_ai_tool_command_or_extension_knows_about_it() {
        fn read(from: &Path, all: &mut Vec<(PathBuf, String)>) {
            for entry in std::fs::read_dir(from).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    read(&path, all);
                } else if let Ok(text) = std::fs::read_to_string(&path) {
                    all.push((path, text));
                }
            }
        }
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut all = Vec::new();
        for part in ["src/devtools", "crates", "../extension"] {
            // The public copy has no extension/.
            let from = root.join(part);
            if from.is_dir() {
                read(&from, &mut all);
            }
        }
        assert!(all.len() > 20);
        for (path, text) in all {
            let text = text.to_lowercase();
            let named = ["air_pair", "airpair", "air-pair"].iter().any(|n| text.contains(n));
            assert!(!named, "{}", path.display());
        }
    }
}
