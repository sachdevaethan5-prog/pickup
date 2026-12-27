//! Settings › AI tools › Phone screen: where the engine is, the phone's address, and what's
//! done of the setup. The one-time part changes the phone, so the owner does it, and pairing needs no
//! cable ([`super::air_pair`]). Apple's screen tools go whenever the phone restarts, so Pickup loads
//! those again by itself.

use std::collections::BTreeSet;
use std::net::{IpAddr, Ipv4Addr};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde::Serialize;
use serde_json::{json, Value};

use super::engine::{self, Engine, Launch};
use super::{Phone, PhoneLink, Trouble, ENGINE, EXE, HOST, TOOLS};

/// Looking for phones on the Wi-Fi takes the engine a while.
const SEARCH: Duration = Duration::from_secs(25);
/// How many of the iPhones on the Wi-Fi are tried for the owner's, and how long each gets.
const MOST_PHONES: usize = 5;
const TRY: Duration = Duration::from_secs(10);
/// Where pymobiledevice3 keeps Apple's screen tools, in the owner's own folder.
const USUAL_TOOLS: &str = r".pymobiledevice3\Xcode_iOS_DDI_Cryptex";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum State {
    Done,
    Todo,
    /// Not looked at yet, or the phone can't be asked.
    Unknown,
}

/// One line of the setup. Mirrored in `src/types/protocol.ts`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Step {
    pub key: &'static str,
    pub label: &'static str,
    pub state: State,
    /// What to do about it. Empty once it's done.
    pub help: &'static str,
}

/// Everything the section shows. Mirrored in `src/types/protocol.ts`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PhoneLinkStatus {
    pub engine: Option<String>,
    pub host: Option<String>,
    /// The folder with Apple's screen tools in it.
    pub tools: Option<String>,
    pub steps: Vec<Step>,
    /// Far enough to answer a group on the screen, without having asked the phone.
    pub ready: bool,
    /// Why the phone couldn't be asked, after a check.
    pub problem: Option<String>,
}

const PAIR: &str = "With iOS 27 it needs no cable. Or, with the cable in, run: agent-iphone connect pair";

/// The setup's real state, from what the engine said (`None`: not asked, or it couldn't say).
fn steps(engine: bool, host: bool, tools: bool, devices: Option<&Value>, status: Option<&Value>) -> Vec<Step> {
    let flag = |key: &str| status.and_then(|s| s.get(key)).and_then(Value::as_bool);
    let connected = flag("connected") == Some(true);
    let listed: Option<Vec<&Value>> = devices.map(|d| {
        d.get("devices")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .collect()
    });
    let paired = |d: &&Value| d.get("paired").and_then(Value::as_bool) == Some(true);
    let yes = |b: bool| if b { State::Done } else { State::Todo };
    let known = |b: Option<bool>| b.map_or(State::Unknown, yes);
    let wireless = status.and_then(|s| s.get("transport")).and_then(Value::as_str) != Some("usb");
    [
        (
            "engine",
            "agent-iphone is on this PC",
            yes(engine),
            "Download it from github.com/sachdevaethan5-prog/agent-iphone/releases, unzip it, then choose agent-iphone-mcp.exe.",
        ),
        (
            "phone",
            "iPhone found",
            known(match listed.as_ref().map(|l| !l.is_empty()) {
                _ if connected => Some(true),
                seen => seen,
            }),
            "Pair it without a cable below, or plug it in, unlock it and tap Trust.",
        ),
        (
            "developerMode",
            "Developer Mode is on",
            known(flag("developer_mode_enabled")),
            "On the iPhone: Settings › Privacy & Security › Developer Mode. It restarts once.",
        ),
        (
            "tools",
            "Apple's screen tools are loaded",
            known(flag("ddi_mounted")),
            match tools {
                true => "Pickup loads them by itself when it can reach the iPhone and it's unlocked. They go each time it restarts.",
                false => {
                    "Choose the folder they're in. To download it, run once with the cable in: pymobiledevice3 mounter auto-mount"
                }
            },
        ),
        (
            "paired",
            "Paired with this PC",
            known(match listed.as_ref().map(|l| l.iter().any(paired)) {
                _ if connected && host && wireless => Some(true),
                known => known,
            }),
            PAIR,
        ),
        (
            "wifi",
            "Works over Wi-Fi",
            match host {
                false => State::Todo,
                true if status.is_none() => State::Unknown,
                true => yes(connected && wireless),
            },
            "Fill in the iPhone's Wi-Fi address below. It has to be on the same Wi-Fi as this PC.",
        ),
    ]
    .map(|(key, label, state, help)| Step {
        key,
        label,
        state,
        help: if state == State::Done { "" } else { help },
    })
    .to_vec()
}

/// The program from what the owner picked: itself, or the one next to it that people pick instead.
fn engine_from(picked: &Path) -> Option<PathBuf> {
    let name = picked.file_name()?.to_str()?.to_ascii_lowercase();
    let exe = match name.as_str() {
        EXE => picked.to_path_buf(),
        "agent-iphone.exe" => picked.with_file_name(EXE),
        _ => return None,
    };
    exe.is_file().then_some(exe)
}

/// The folder with Apple's screen tools, from what the owner picked.
fn tools_from(picked: &Path) -> Option<PathBuf> {
    [picked.to_path_buf(), picked.join("Restore")]
        .into_iter()
        .find(|d| d.join("BuildManifest.plist").is_file())
}

/// An address a phone on this network could have.
fn host_from(typed: &str) -> Option<IpAddr> {
    let ip: IpAddr = typed.trim().parse().ok()?;
    let odd = ip.is_loopback() || ip.is_unspecified() || ip.is_multicast() || ip == Ipv4Addr::BROADCAST;
    (!odd).then_some(ip)
}

/// The Wi-Fi addresses of the iPhones that answered.
fn found(devices: &Value) -> BTreeSet<Ipv4Addr> {
    let list = |v: &Value, key: &str| v.get(key).and_then(Value::as_array).cloned().unwrap_or_default();
    list(devices, "mdns_services")
        .iter()
        .filter(|s| s.get("serviceKind").and_then(Value::as_str) == Some("remote_pairing"))
        .flat_map(|s| list(s, "ipv4Addrs"))
        .filter_map(|a| a.as_str()?.parse::<Ipv4Addr>().ok())
        .filter(|a| !a.is_link_local() && !a.is_loopback())
        .collect()
}

/// Where the phone may be now: where an iPhone answered, but not where it was.
fn new_addresses(found: &BTreeSet<Ipv4Addr>, was: Option<IpAddr>) -> Vec<Ipv4Addr> {
    let new = found.iter().copied().filter(|ip| Some(IpAddr::V4(*ip)) != was);
    new.take(MOST_PHONES).collect()
}

/// Whether the phone at an address let this PC in, which over Wi-Fi only one it's paired with does.
fn let_us_in(status: &Value) -> bool {
    status.get("connected").and_then(Value::as_bool) == Some(true)
        && status.get("transport").and_then(Value::as_str) != Some("usb")
}

/// The phone wouldn't talk to this PC. agent-iphone still has its half of the pairing and says it's
/// paired, but the phone's half counts.
fn not_paired(steps: &mut [Step]) {
    if let Some(s) = steps.iter_mut().find(|s| s.key == "paired") {
        (s.state, s.help) = (State::Todo, PAIR);
    }
}

/// What to say went wrong. Nothing when a step that isn't done says it already.
fn problem(t: Option<Trouble>, steps: &[Step]) -> Option<String> {
    let to_do = steps.iter().any(|s| s.state == State::Todo);
    match t? {
        Trouble::NotSetUp | Trouble::NoTools => None,
        Trouble::Locked | Trouble::NoList if to_do => None,
        t => Some(t.to_string()),
    }
}

impl PhoneLink {
    fn report(&self, devices: Option<&Value>, status: Option<&Value>, problem: Option<Trouble>) -> PhoneLinkStatus {
        let host = self.host();
        PhoneLinkStatus {
            engine: self.exe().map(|p| p.to_string_lossy().into_owned()),
            host: host.map(|h| h.to_string()),
            ready: self.ready(),
            tools: self.tools().map(|p| p.to_string_lossy().into_owned()),
            steps: steps(
                self.exe().is_some(),
                host.is_some() || self.mock,
                self.tools().is_some(),
                devices,
                status,
            ),
            problem: problem.map(|t| t.to_string()),
        }
    }

    /// What's known without asking the phone.
    pub fn status(&self) -> PhoneLinkStatus {
        self.report(None, None, None)
    }

    /// Ask the phone. A look at its screen comes first: it puts right what Pickup can, and it's the
    /// only sure sign that all of it works.
    pub async fn check(self: &Arc<Self>) -> PhoneLinkStatus {
        let seen = self.look(false).await.err();
        let mut slot = self.engine.lock().await;
        let asked = async {
            let e = self.engine(&mut slot, false).await?;
            let devices = e.call("phone_devices", json!({}), super::CALL).await?.json;
            // It just didn't answer, and would take as long not to again.
            if seen == Some(Trouble::Unreachable) {
                return Ok((devices, Err(Trouble::Unreachable)));
            }
            Ok((devices, e.call("phone_status", json!({}), super::CALL).await))
        }
        .await;
        let (devices, status) = match asked {
            Ok((d, s)) => (Some(d), s.map(|a| a.json)),
            Err(t) => (None, Err(t)),
        };
        self.used(&mut slot, status.as_ref().err()).await;
        let mut report = self.report(devices.as_ref(), status.as_ref().ok(), None);
        if let Some(udid) = status
            .as_ref()
            .ok()
            .filter(|s| let_us_in(s))
            .and_then(|s| s["device"]["udid"].as_str())
        {
            super::air_pair::worked(udid);
        }
        let trouble = seen.or(status.err());
        if trouble == Some(Trouble::Refused) {
            not_paired(&mut report.steps);
        }
        report.problem = problem(trouble, &report.steps);
        report
    }

    /// Where Apple's screen tools are: the folder the owner chose, or where pymobiledevice3 leaves
    /// them. `None` if they aren't there.
    fn tools(&self) -> Option<PathBuf> {
        let usual = || Some(PathBuf::from(std::env::var_os("USERPROFILE")?).join(USUAL_TOOLS));
        tools_from(&self.setting(TOOLS).map(PathBuf::from).or_else(usual)?)
    }

    /// Remember the folder the owner picked.
    pub fn choose_tools(self: &Arc<Self>, picked: &Path) -> Result<PhoneLinkStatus, String> {
        let folder = tools_from(picked)
            .ok_or("Apple's screen tools aren't in that folder. It has BuildManifest.plist in it.")?;
        self.save(TOOLS, Some(&folder.to_string_lossy()))
    }

    /// The phone restarted and Apple's screen tools are gone: load them again.
    pub(super) async fn load_tools(&self, slot: &mut Option<Engine>) -> Result<(), Trouble> {
        let from = self.tools().ok_or(Trouble::NoTools)?;
        let launch = self.launch().ok_or(Trouble::NotSetUp)?;
        // The phone may only take one connection at a time.
        if let Some(old) = slot.take() {
            old.stop().await;
        }
        engine::load_tools(&launch, &from).await.map_err(|t| match t {
            Trouble::Engine => Trouble::NoTools,
            t => t,
        })
    }

    /// The phone stopped answering at the saved address. Whether it's at another one now, which is
    /// then the saved one. Other people's iPhones answer too, so each is tried, and only the one where
    /// the owner's pairing works is saved.
    pub(super) async fn moved(&self, slot: &mut Option<Engine>) -> bool {
        if let Some(old) = slot.take() {
            old.stop().await;
        }
        let Ok(found) = self.search().await else { return false };
        for ip in new_addresses(&found, self.host()) {
            if self.is_the_owners(ip).await {
                log::info!("phone screen: the iPhone has a new Wi-Fi address");
                return self.store.set_setting(HOST, &ip.to_string()).is_ok();
            }
            log::info!("phone screen: another iPhone answered, not the paired one");
        }
        false
    }

    /// Whether the phone at `ip` lets this PC in.
    async fn is_the_owners(&self, ip: Ipv4Addr) -> bool {
        let Some(launch) = self.launch() else { return false };
        let there = Launch {
            host: Some(ip.into()),
            ..launch
        };
        let Ok(mut engine) = Engine::start(&there, false).await else {
            return false;
        };
        let status = engine.call("phone_status", json!({}), TRY).await;
        engine.stop().await;
        status.is_ok_and(|a| let_us_in(&a.json))
    }

    /// Remember the program the owner picked.
    pub fn choose(self: &Arc<Self>, picked: &Path) -> Result<PhoneLinkStatus, String> {
        let exe = engine_from(picked).ok_or("Choose agent-iphone-mcp.exe, from the folder you unzipped.")?;
        self.save(ENGINE, Some(&exe.to_string_lossy()))
    }

    /// Remember the phone's Wi-Fi address, or forget it when it's left empty.
    pub fn set_host(self: &Arc<Self>, typed: &str) -> Result<PhoneLinkStatus, String> {
        if typed.trim().is_empty() {
            return self.save(HOST, None);
        }
        let host = host_from(typed).ok_or("That isn't a Wi-Fi address. It looks like 192.168.1.20.")?;
        self.save(HOST, Some(&host.to_string()))
    }

    fn save(self: &Arc<Self>, key: &str, value: Option<&str>) -> Result<PhoneLinkStatus, String> {
        match value {
            Some(v) => self.store.set_setting(key, v),
            None => self.store.delete_setting(key),
        }
        .map_err(|e| e.to_string())?;
        self.stop();
        Ok(self.status())
    }

    /// The addresses of the iPhones that answer on this Wi-Fi.
    async fn search(&self) -> Result<BTreeSet<Ipv4Addr>, Trouble> {
        // One of its own, without the address that's saved: that one may be wrong.
        let launch = Launch {
            host: None,
            ..self.launch().ok_or(Trouble::NotSetUp)?
        };
        let mut engine = Engine::start(&launch, false).await?;
        let devices = engine
            .call("phone_devices", json!({"include_mdns": true}), SEARCH)
            .await;
        engine.stop().await;
        Ok(found(&devices?.json))
    }

    /// "Find it": the one iPhone that answers on this Wi-Fi.
    pub async fn find(self: &Arc<Self>) -> Result<PhoneLinkStatus, String> {
        self.exe().ok_or("Choose agent-iphone first.")?;
        let addresses = self.search().await.map_err(|t| t.to_string())?;
        let mut all = addresses.iter();
        match (all.next(), all.next()) {
            (Some(one), None) => self.set_host(&one.to_string()),
            (None, _) => Err(
                "No iPhone answered. Unlock it and check it's on the same Wi-Fi as this PC. \
                              Its address is in Settings › Wi-Fi, under the (i) next to the network."
                    .into(),
            ),
            _ => {
                let list: Vec<String> = addresses.iter().map(ToString::to_string).collect();
                Err(format!(
                    "More than one iPhone answered. Type yours: {}.",
                    list.join(" or ")
                ))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn states(s: &[Step]) -> Vec<State> {
        s.iter().map(|s| s.state).collect()
    }

    #[test]
    fn each_step_shows_what_the_phone_really_said() {
        use State::{Done, Todo, Unknown};
        assert_eq!(
            states(&steps(false, false, true, None, None)),
            [Todo, Unknown, Unknown, Unknown, Unknown, Todo]
        );
        assert_eq!(
            states(&steps(true, true, true, None, None)),
            [Done, Unknown, Unknown, Unknown, Unknown, Unknown]
        );
        let none = json!({"devices": []});
        assert_eq!(
            states(&steps(true, false, true, Some(&none), None)),
            [Done, Todo, Unknown, Unknown, Todo, Todo]
        );
        // On the cable, not paired yet.
        let plugged = json!({"devices": [{"paired": false}]});
        let status =
            json!({"connected": true, "transport": "usb", "developer_mode_enabled": true, "ddi_mounted": false});
        assert_eq!(
            states(&steps(true, false, true, Some(&plugged), Some(&status))),
            [Done, Done, Done, Todo, Todo, Todo]
        );
        // Over Wi-Fi it only answers a PC it's paired with.
        let status =
            json!({"connected": true, "transport": "wifi", "developer_mode_enabled": true, "ddi_mounted": true});
        let all = steps(true, true, true, Some(&none), Some(&status));
        assert_eq!(states(&all), [Done; 6]);
        assert!(all.iter().all(|s| s.help.is_empty()));
        let away = json!({"connected": false, "transport": "wifi"});
        let gone = steps(true, true, true, None, Some(&away));
        assert_eq!(gone[5].state, Todo);
        // The phone's word counts, not the half agent-iphone still has.
        let mut refused = all.clone();
        not_paired(&mut refused);
        assert_eq!((refused[4].key, refused[4].state), ("paired", Todo));
        assert!(refused[4].help.contains("no cable"));
        // What's in the way is said once.
        let says = |t, s: &[Step]| problem(Some(t), s);
        assert_eq!(says(Trouble::Locked, &all), Some(Trouble::Locked.to_string()));
        assert_eq!(says(Trouble::Locked, &gone), None);
        assert_eq!(says(Trouble::NoTools, &gone), None);
        assert_eq!(says(Trouble::Refused, &refused), Some(Trouble::Refused.to_string()));
        assert_eq!(
            says(Trouble::Unreachable, &gone),
            Some(Trouble::Unreachable.to_string())
        );
    }

    #[test]
    fn only_an_address_a_phone_could_have_is_kept() {
        assert_eq!(host_from(" 192.168.1.20 ").unwrap().to_string(), "192.168.1.20");
        for bad in [
            "",
            "iphone.local",
            "192.168.1",
            "127.0.0.1",
            "0.0.0.0",
            "255.255.255.255",
            "1.2.3.4 --mock",
        ] {
            assert!(host_from(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn find_it_reads_the_phones_that_answered() {
        let answer = json!({"mdns_services": [
            {"serviceKind": "remote_pairing", "ipv4Addrs": ["192.168.1.20", "169.254.3.4"]},
            {"serviceKind": "remote_pairing", "ipv4Addrs": ["192.168.1.20"]},
            {"serviceKind": "other", "ipv4Addrs": ["192.168.1.99"]}
        ]});
        assert_eq!(
            found(&answer).into_iter().collect::<Vec<_>>(),
            [Ipv4Addr::new(192, 168, 1, 20)]
        );
        assert!(found(&json!({})).is_empty());
        // Every other iPhone is worth a try, a few at most. The one that lets this PC in is saved.
        let ip = |n: u8| Ipv4Addr::new(192, 168, 1, n);
        let at = |l: &[u8]| new_addresses(&l.iter().map(|n| ip(*n)).collect(), Some(ip(20).into()));
        assert_eq!(at(&[31]), [ip(31)]);
        assert_eq!(at(&[20, 31, 32]), [ip(31), ip(32)]);
        assert_eq!(at(&[31, 32, 33, 34, 35, 36, 37]).len(), 5);
        assert!(at(&[20]).is_empty() && at(&[]).is_empty());
    }

    #[test]
    fn only_a_phone_that_let_this_pc_in_is_the_owners() {
        assert!(let_us_in(&json!({"connected": true, "transport": "wifi"})));
        for no in [
            json!({"connected": false, "transport": "wifi"}),
            json!({"transport": "wifi"}),
            json!({}),
            // Its cable says nothing about the address.
            json!({"connected": true, "transport": "usb"}),
        ] {
            assert!(!let_us_in(&no), "{no}");
        }
    }

    #[test]
    fn the_engine_is_known_by_its_name() {
        let dir = std::env::temp_dir().join(format!("pickup-engine-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join(EXE);
        assert_eq!(engine_from(&exe), None, "not there");
        std::fs::write(&exe, b"x").unwrap();
        assert_eq!(engine_from(&exe), Some(exe.clone()));
        assert_eq!(engine_from(&dir.join("agent-iphone.exe")), Some(exe));
        std::fs::write(dir.join("setup.exe"), b"x").unwrap();
        assert_eq!(engine_from(&dir.join("setup.exe")), None);
        // The folder of Apple's tools is known by what's in it, or in the one inside it.
        assert_eq!(tools_from(&dir), None);
        let inner = dir.join("Restore");
        std::fs::create_dir(&inner).unwrap();
        std::fs::write(inner.join("BuildManifest.plist"), b"x").unwrap();
        assert_eq!(tools_from(&dir), Some(inner.clone()));
        assert_eq!(tools_from(&inner), Some(inner));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
