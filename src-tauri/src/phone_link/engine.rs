//! The other program: `agent-iphone-mcp`, started by Pickup for itself and spoken to over its
//! standard input and output (one JSON message per line). Nobody else is told it's running.
//!
//! It's a separate program with its own licence that the owner downloads: Pickup never bundles it,
//! links it or copies from it.

use std::io::{BufRead, BufReader, Write};
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver};

use super::live::Door;
use super::screen::Screen;
use super::Trouble;

/// Where it writes how long the parts of a call took, when whoever started Pickup asked for that.
const TIMING: &str = "AGENT_IPHONE_TIMING_FILE";
/// The only things it's allowed to do for us, whatever it's asked.
const TOOLS: &str = "phone_status,phone_devices,phone_observe,phone_read,phone_apps,phone_act,phone_control_lock";
/// Its other program, in the same folder.
const CLI: &str = "agent-iphone.exe";
/// Loading the tools asks Apple to sign them for this phone, then sends them over.
const LOAD: Duration = Duration::from_secs(120);
const START: Duration = Duration::from_secs(15);
/// How long it gets to close its connection to the phone before it's stopped. Stopped too early, the
/// phone can go on saying that its screen is shared.
const CLOSE: Duration = Duration::from_secs(5);
/// Letting go of the screen tells the phone and waits for it.
const RELEASE: Duration = Duration::from_secs(12);

/// Asks for the phone's status bar, and what the engine calls each change of it.
const STATUS: &str = "live/status";
/// The answer to a question it doesn't know, in JSON-RPC.
const NOT_KNOWN: i64 = -32601;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Launch {
    pub exe: PathBuf,
    /// The phone's Wi-Fi address. Without one it looks for a phone on the cable.
    pub host: Option<IpAddr>,
    /// Its made-up phone, for tests and debug builds.
    pub mock: bool,
    /// Where its working files go. Each run gets a folder of its own in here, deleted after.
    pub dir: PathBuf,
}

/// One answer: its JSON and the picture that came with it.
pub struct Answer {
    pub json: Value,
    pub image: Option<Picture>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    pub base64: String,
    pub mime: String,
}

/// Whether the app in front says what's on the screen.
#[derive(Default)]
pub struct Listing {
    /// It has.
    pub said: bool,
    /// It took too long, once.
    pub slow: bool,
    /// Until when it isn't asked, and the words on its picture meanwhile.
    pub silent: Option<Instant>,
    pub words: Vec<String>,
    /// How often in a row it couldn't be scrolled by a page.
    pub no_page: u8,
}

/// Where the time went, for the log. How often and how long, and nothing about what was seen.
#[derive(Debug, Default, PartialEq)]
pub struct Spent {
    /// Starting it, and the first question, which connects.
    pub start: Duration,
    pub looks: (u32, Duration),
    pub touches: (u32, Duration),
    pub pictures: (u32, Duration),
    /// Pickup's own pauses.
    pub waits: Duration,
}

impl Spent {
    /// All of it, and what's left of `whole`.
    /// `owner` is how long it waited for the owner to say yes or unlock something. Looks and pictures
    /// meanwhile are in both.
    pub fn of(&self, whole: Duration, owner: Duration) -> String {
        let s = Duration::as_secs_f64;
        let (looks, touches, pictures) = (self.looks, self.touches, self.pictures);
        let known = self.start + looks.1 + touches.1 + pictures.1 + self.waits + owner;
        format!(
            "{:.1} s: start {:.1} s, {} looks {:.1} s, {} touches {:.1} s, {} pictures {:.1} s, waits {:.1} s, the owner {:.1} s, the rest {:.1} s",
            s(&whole),
            s(&self.start),
            looks.0,
            s(&looks.1),
            touches.0,
            s(&touches.1),
            pictures.0,
            s(&pictures.1),
            s(&self.waits),
            s(&owner),
            s(&whole.saturating_sub(known)),
        )
    }
}

pub struct Engine {
    child: Option<Child>,
    /// Taken to say goodbye: it stops when its input closes.
    stdin: Option<Box<dyn Write + Send>>,
    lines: UnboundedReceiver<Value>,
    /// What changed in the phone's status bar and which texts came, once that was asked for (`status.rs`).
    pub news: Option<UnboundedReceiver<Value>>,
    next: u64,
    dir: PathBuf,
    pub launch: Launch,
    pub control: bool,
    /// It's connected to the phone, as far as anyone knows.
    pub met: bool,
    pub list: Listing,
    /// The screen that came with a page of scrolling, and when. Gone as soon as anything else is asked.
    pub ahead: Option<(Screen, Instant)>,
    /// It did something on the phone, which then says its screen is shared. One that may act also keeps
    /// the phone awake once it has only looked.
    pub touched: bool,
    /// Nothing was done on the phone since the last list, so that one still says what's there.
    pub untouched: bool,
    /// When the phone last answered.
    pub answered: Instant,
    pub spent: Spent,
}

/// How it's started. `control` lets it touch the phone: only for an action that's been approved.
fn command(launch: &Launch, dir: &Path, control: bool) -> Command {
    let mut c = program(&launch.exe, launch, dir, control);
    // The live phone's door, which isn't a tool. One that doesn't know this has none.
    c.args(["--tools", TOOLS]).env("AGENT_IPHONE_LIVE", "1");
    c
}

/// What both of its programs are started with.
fn program(exe: &Path, launch: &Launch, dir: &Path, control: bool) -> Command {
    let mut c = Command::new(exe);
    c.arg("--no-daemon");
    if launch.mock {
        c.arg("--mock");
    } else if let Some(host) = launch.host {
        c.args(["--transport", "wifi", "--wifi-host", &host.to_string()]);
    }
    if control {
        c.arg("--allow-control");
    }
    // Its settings also come from the environment, where someone may have turned on control,
    // recording to disk or a network server for their own use of it.
    for (name, _) in std::env::vars_os() {
        if kept_from_it(&name.to_string_lossy()) {
            c.env_remove(&name);
        }
    }
    c.env("AGENT_IPHONE_RUNTIME_DIR", dir)
        // Not there: keeps it from reading the owner's own settings file for it.
        .env("AGENT_IPHONE_CONFIG", dir.join("none.toml"))
        .env("AGENT_IPHONE_TRAJECTORY_CAPTURE", "0")
        .env("AGENT_IPHONE_NO_MODEL_AUTO_FETCH", "1")
        // One that knows this asks only for what changed after a drag, which is several times
        // quicker. Others ignore it.
        .env("AGENT_IPHONE_QUICK_AX", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        // Its log can say what's on the screen.
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        c.creation_flags(CREATE_NO_WINDOW);
    }
    c
}

/// Its own settings, except where it writes its times. Only numbers go in there.
fn kept_from_it(name: &str) -> bool {
    let n = name.to_ascii_uppercase();
    n != TIMING && (n.starts_with("AGENT_IPHONE_") || n.starts_with("IPHONE_AGENT_"))
}

impl Engine {
    pub async fn start(launch: &Launch, control: bool) -> Result<Engine, Trouble> {
        let began = Instant::now();
        static RUN: AtomicU32 = AtomicU32::new(0);
        let run = RUN.fetch_add(1, Ordering::Relaxed);
        let dir = launch.dir.join(format!("{}-{run}", std::process::id()));
        std::fs::create_dir_all(&dir).map_err(|e| {
            log::warn!("phone screen: no folder for the engine: {e}");
            Trouble::Engine
        })?;
        let mut child = command(launch, &dir, control).spawn().map_err(|e| {
            log::warn!("phone screen: the engine didn't start: {}", e.kind());
            let _ = std::fs::remove_dir_all(&dir);
            Trouble::NoEngine
        })?;
        let (tx, lines) = unbounded_channel();
        let (tell, news) = unbounded_channel();
        let out = child.stdout.take().expect("piped");
        std::thread::spawn(move || {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                let Ok(mut v) = serde_json::from_str::<Value>(&line) else {
                    continue;
                };
                if v["method"] == STATUS {
                    let _ = tell.send(v["params"].take());
                } else if tx.send(v).is_err() {
                    break;
                }
            }
        });
        let mut engine = Engine {
            stdin: child.stdin.take().map(|s| Box::new(s) as _),
            child: Some(child),
            lines,
            news: Some(news),
            next: 0,
            dir,
            launch: launch.clone(),
            control,
            met: false,
            list: Listing::default(),
            ahead: None,
            touched: false,
            untouched: false,
            answered: Instant::now(),
            spent: Spent::default(),
        };
        let hello = json!({
            "protocolVersion": "2025-06-18",
            "capabilities": {},
            "clientInfo": {"name": "pickup", "version": env!("CARGO_PKG_VERSION")}
        });
        engine.request("initialize", hello, START).await?;
        engine.send(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}))?;
        engine.spent.start = began.elapsed();
        Ok(engine)
    }

    fn send(&mut self, message: &Value) -> Result<(), Trouble> {
        let stdin = self.stdin.as_mut().ok_or(Trouble::Engine)?;
        writeln!(stdin, "{message}")
            .and_then(|()| stdin.flush())
            .map_err(|_| Trouble::Engine)
    }

    async fn request(&mut self, method: &str, params: Value, limit: Duration) -> Result<Value, Trouble> {
        self.next += 1;
        let id = self.next;
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))?;
        let answer = async {
            // Skips its notices and the answer to a question that was given up on.
            while let Some(mut v) = self.lines.recv().await {
                if v.get("id").and_then(Value::as_u64) == Some(id) {
                    let unknown = v["error"]["code"] == NOT_KNOWN;
                    let why = if unknown { Trouble::NoEngine } else { Trouble::Engine };
                    return v.get_mut("result").map(Value::take).ok_or(why);
                }
            }
            Err(Trouble::Engine)
        };
        if let Ok(answer) = tokio::time::timeout(limit, answer).await {
            return answer;
        }
        // Or it would keep the phone's connection to itself until it gives up too.
        let cancel = json!({"requestId": id, "reason": "took too long"});
        self.send(&json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": cancel}))?;
        Err(Trouble::Unreachable)
    }

    /// Let the live phone's page in, from this address. `NoEngine`: this one is too old for that.
    pub async fn open_door(&mut self, origin: &str) -> Result<Door, Trouble> {
        let door = self.request("live/start", json!({"origin": origin}), START).await?;
        serde_json::from_value(door).map_err(|_| Trouble::Engine)
    }

    /// The page is out, its finger is up and the phone's screen is free when this returns.
    pub async fn close_door(&mut self) -> Result<(), Trouble> {
        self.request("live/stop", json!({}), RELEASE).await.map(|_| ())
    }

    /// Read what the phone's status bar shows, and say from then on what changes ([`Engine::news`]).
    /// `NoEngine`: this one is too old for it.
    pub async fn status_bar(&mut self) -> Result<Value, Trouble> {
        self.request(STATUS, json!({ "on": true }), super::CONNECT).await
    }

    /// End the touching, and with it the phone's sign that its screen is shared. The connection stays.
    /// `false` if that isn't sure: then only stopping the whole engine ends it.
    pub async fn let_go(&mut self) -> bool {
        if !std::mem::take(&mut self.touched) {
            return true;
        }
        let mut ask = async |how: Value| self.call("phone_control_lock", how, RELEASE).await.map(|a| a.json);
        // It only lets go for the one that has the lock, and doesn't say so otherwise.
        let ours = ask(json!({"operation": "status"})).await;
        if !ours.is_ok_and(|v| v["control_lock"]["mine"] == true) {
            return false;
        }
        let gone = ask(json!({"operation": "release", "end_keep_awake": true})).await;
        gone.is_ok_and(|v| v["ok"] == true && v["control_lock"].is_null() && v["keep_awake_active"] == false)
    }

    pub async fn call(&mut self, tool: &str, args: Value, limit: Duration) -> Result<Answer, Trouble> {
        self.untouched &= tool != "phone_act";
        self.ahead = None;
        self.touched |= tool == "phone_act" || (self.control && matches!(tool, "phone_read" | "phone_observe"));
        let began = Instant::now();
        let ask = json!({"name": tool, "arguments": args});
        let mut result = self.request("tools/call", ask.clone(), limit).await;
        // Less than that after the last action began, it refuses the next one and does nothing.
        if result.as_ref().is_ok_and(too_soon) {
            tokio::time::sleep(super::GAP).await;
            result = self.request("tools/call", ask, limit).await;
        }
        let took = began.elapsed();
        let kind = match tool {
            "phone_read" => Some(&mut self.spent.looks),
            "phone_act" => Some(&mut self.spent.touches),
            "phone_observe" => Some(&mut self.spent.pictures),
            _ => None,
        };
        match kind {
            Some((count, total)) => (*count, *total) = (*count + 1, *total + took),
            None => self.spent.start += took,
        }
        // It keeps every picture it takes as a file. Pickup only uses the copy in the answer.
        if tool == "phone_observe" {
            self.delete_pictures();
        }
        let answer = result.and_then(answer);
        match &answer {
            Ok(_) => self.answered = Instant::now(),
            Err(t) => {
                // Giving up on a question makes it drop the connection, so the next one makes a new one.
                self.met &= *t != Trouble::Unreachable;
                log::info!("phone screen: {tool} failed after {:.1} s: {t:?}", took.as_secs_f64());
            }
        }
        answer
    }

    fn delete_pictures(&self) {
        let pictures = self.dir.join("screenshots");
        if pictures.exists() {
            if let Err(e) = std::fs::remove_dir_all(&pictures) {
                log::warn!("phone screen: a picture is still on disk: {}", e.kind());
            }
        }
    }

    /// One that did something on the phone and then died: letting go of it only works by ending it.
    #[cfg(test)]
    pub fn touched_and_gone() -> Engine {
        Engine::made_up(None, unbounded_channel().1)
    }

    /// One a test answers for.
    #[cfg(test)]
    pub fn made_up(stdin: Option<Box<dyn Write + Send>>, lines: UnboundedReceiver<Value>) -> Engine {
        Engine {
            child: None,
            stdin,
            lines,
            news: None,
            next: 0,
            dir: PathBuf::new(),
            launch: Launch {
                exe: PathBuf::new(),
                host: None,
                mock: true,
                dir: PathBuf::new(),
            },
            control: true,
            met: true,
            list: Listing::default(),
            ahead: None,
            touched: true,
            untouched: false,
            answered: Instant::now(),
            spent: Spent::default(),
        }
    }

    #[cfg(test)]
    pub fn pictures(&self) -> usize {
        std::fs::read_dir(self.dir.join("screenshots")).map_or(0, |d| d.count())
    }

    /// Has it stopped by itself?
    pub fn ended(&mut self) -> bool {
        self.child.as_mut().is_some_and(|c| !matches!(c.try_wait(), Ok(None)))
    }

    /// Let it go and wait until it has, so the next one finds the phone free.
    pub async fn stop(mut self) {
        if let Some(goodbye) = self.goodbye(CLOSE) {
            let _ = tokio::task::spawn_blocking(goodbye).await;
        }
    }

    /// The same, for when Pickup is closing and can't wait long.
    pub fn stop_now(mut self) {
        if let Some(goodbye) = self.goodbye(Duration::from_secs(3)) {
            goodbye();
        }
    }

    /// Closing its input lets it hang up on the phone properly. One that hasn't in `limit` is
    /// stopped, and its folder goes either way.
    fn goodbye(&mut self, limit: Duration) -> Option<impl FnOnce() + Send + 'static> {
        let mut child = self.child.take()?;
        drop(self.stdin.take());
        let dir = std::mem::take(&mut self.dir);
        Some(move || {
            let until = Instant::now() + limit;
            while matches!(child.try_wait(), Ok(None)) && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(50));
            }
            let _ = child.kill();
            let _ = child.wait();
            let _ = std::fs::remove_dir_all(dir);
        })
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        if let Some(goodbye) = self.goodbye(CLOSE) {
            std::thread::spawn(goodbye);
        }
    }
}

/// Load Apple's screen tools onto the phone from `from`, with the program next to the engine: the
/// engine itself has no call for it. It's setup, so it needs no click: it can't see or press
/// anything, and it's gone again when the phone restarts.
pub async fn load_tools(launch: &Launch, from: &Path) -> Result<(), Trouble> {
    let dir = launch.dir.join(format!("{}-tools", std::process::id()));
    std::fs::create_dir_all(&dir).map_err(|_| Trouble::Engine)?;
    let mut c = program(&launch.exe.with_file_name(CLI), launch, &dir, true);
    c.args(["ddi", "mount", "--dir"]).arg(from).stdin(Stdio::null());
    let run = tokio::process::Command::from(c).kill_on_drop(true).output();
    let ran = tokio::time::timeout(LOAD, run).await;
    let _ = std::fs::remove_dir_all(&dir);
    let out = match ran {
        Ok(Ok(out)) => out.stdout,
        Ok(Err(_)) => return Err(Trouble::NoEngine),
        Err(_) => return Err(Trouble::Unreachable),
    };
    let said: Value = serde_json::from_slice(&out).unwrap_or(Value::Null);
    if said.get("ok").and_then(Value::as_bool) == Some(true) {
        log::info!("phone screen: Apple's screen tools loaded");
        return Ok(());
    }
    Err(trouble(said.get("error").and_then(Value::as_str).unwrap_or_default()))
}

fn too_soon(result: &Value) -> bool {
    let said = result["content"][0]["text"].as_str().unwrap_or_default();
    result["isError"] == true && serde_json::from_str::<Value>(said).is_ok_and(|said| said["error"] == "RATE_LIMITED")
}

/// What came back, as its JSON and picture, or what went wrong.
fn answer(result: Value) -> Result<Answer, Trouble> {
    let content = result.get("content").and_then(Value::as_array);
    let of_type = |t: &str| {
        content
            .into_iter()
            .flatten()
            .find(|c| c.get("type").and_then(Value::as_str) == Some(t))
    };
    let text = |v: &Value, key: &str| v.get(key).and_then(Value::as_str).map(str::to_string);
    let json: Value = of_type("text")
        .and_then(|c| c.get("text")?.as_str())
        .and_then(|t| serde_json::from_str(t).ok())
        .unwrap_or(Value::Null);
    if result.get("isError").and_then(Value::as_bool) == Some(true) || json.is_null() {
        let said = |key: &str| json.get(key).and_then(Value::as_str).unwrap_or_default();
        // It reached the phone, and the phone hung up on it.
        if said("error") == "PROTOCOL_ERROR" && said("message").contains("RemotePairing v") {
            return Err(Trouble::Refused);
        }
        return Err(trouble(said("error")));
    }
    let image = of_type("image").and_then(|c| {
        Some(Picture {
            base64: text(c, "data")?,
            mime: text(c, "mimeType")?,
        })
    });
    Ok(Answer { json, image })
}

/// Its error codes. Its messages are for programmers, so they aren't shown.
fn trouble(code: &str) -> Trouble {
    match code {
        "DEVICE_LOCKED" => Trouble::Locked,
        "DEVICE_NOT_FOUND" | "TIMEOUT" | "TUNNEL_FAILED" | "CONNECTION_FAILED" | "NOT_CONNECTED" => {
            Trouble::Unreachable
        }
        "AX_TIMEOUT" | "AX_UNAVAILABLE" => Trouble::NoList,
        "OWNER_ACTIVE" => Trouble::OwnerActive,
        "PAGE_SCROLL_UNAVAILABLE" | "UNKNOWN_ACTION" => Trouble::NoPage,
        _ => {
            // A code of its own making, never words from the phone.
            let plain = code.chars().all(|c| c.is_ascii_uppercase() || c == '_');
            log::info!("phone screen: engine error {}", if plain { code } else { "?" });
            Trouble::Engine
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn launch(mock: bool) -> Launch {
        Launch {
            exe: "agent-iphone-mcp.exe".into(),
            host: Some("192.0.2.7".parse().unwrap()),
            mock,
            dir: "x".into(),
        }
    }

    fn args(c: &Command) -> Vec<String> {
        c.get_args().map(|a| a.to_string_lossy().into_owned()).collect()
    }

    #[test]
    fn it_only_gets_control_when_asked_for() {
        let look = args(&command(&launch(false), Path::new("x"), false));
        assert!(!look.iter().any(|a| a.contains("allow")), "{look:?}");
        assert!(look
            .windows(4)
            .any(|w| w == ["--transport", "wifi", "--wifi-host", "192.0.2.7"]));
        assert!(look.contains(&"--no-daemon".to_string()));
        let quick = command(&launch(false), Path::new("x"), true);
        assert!(quick
            .get_envs()
            .any(|(k, v)| k == "AGENT_IPHONE_QUICK_AX" && v == Some("1".as_ref())));
        assert!(args(&command(&launch(false), Path::new("x"), true)).contains(&"--allow-control".to_string()));
        for (name, kept) in [
            ("agent_iphone_allow_control", true),
            ("IPHONE_AGENT_HOST", true),
            ("AGENT_IPHONE_TIMING_FILE", false),
            ("PATH", false),
        ] {
            assert_eq!(kept_from_it(name), kept, "{name}");
        }
        // Off unless whoever started Pickup turned it on.
        assert!(!quick.get_envs().any(|(k, _)| k == TIMING));
        // The made-up phone is never also given a real one's address.
        let mock = args(&command(&launch(true), Path::new("x"), true));
        assert!(mock.contains(&"--mock".to_string()) && !mock.contains(&"--wifi-host".to_string()));
    }

    #[test]
    fn an_answer_is_its_json_and_picture_and_errors_are_known_by_code() {
        let ok = answer(json!({"content": [
            {"type": "text", "text": "{\"ok\":true}"},
            {"type": "image", "data": "AAAA", "mimeType": "image/jpeg"}
        ]}))
        .unwrap();
        assert_eq!(ok.json["ok"], true);
        assert_eq!(ok.image.unwrap().mime, "image/jpeg");
        let failed_with = |code: &str, message: &str| {
            let text = json!({"error": code, "message": message}).to_string();
            answer(json!({"isError": true, "content": [{"type": "text", "text": text}]})).err()
        };
        let failed = |code: &str| failed_with(code, "words");
        let hung_up = "RemotePairing verify init failed: connection closed";
        assert_eq!(failed_with("PROTOCOL_ERROR", hung_up), Some(Trouble::Refused));
        assert_eq!(failed("PROTOCOL_ERROR"), Some(Trouble::Engine));
        assert_eq!(failed("DEVICE_LOCKED"), Some(Trouble::Locked));
        assert_eq!(failed("DEVICE_NOT_FOUND"), Some(Trouble::Unreachable));
        assert_eq!(failed("CONTROL_DISABLED"), Some(Trouble::Engine));
        assert_eq!(answer(json!({"content": []})).err(), Some(Trouble::Engine));
    }
}
