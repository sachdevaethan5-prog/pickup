//! One OK from Windows, once, so the iPhone can reach this PC (Wi-Fi Drop, pairing without a cable).
//!
//! Left to itself, Windows shows its own firewall box the first time Pickup listens, and one wrong
//! click there blocks Pickup without a word. And on a Wi-Fi that Windows calls Public, pairing stays
//! off. So nothing listens until `check` says both are fine, and when they aren't, the owner presses a
//! button that says what it's for. That starts this same program again with administrator rights and
//! one fixed word (`ARG`), which does two things and exits: one firewall rule for this exe, for
//! devices on the same network only, and the home network set to Private.
//!
//! Reading the rules and the network needs no rights at all.

use serde::Serialize;

use crate::tugboat::net::{self, Network};

/// The one word the elevated step is started with. It takes nothing else.
pub const ARG: &str = "--allow-network";

/// Said when something wants to listen before Windows allows it.
pub const NOT_YET: &str =
    "Windows has to let your phone reach this PC first. Allow it on the Drop page in Pickup, then try again.";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NetworkAccess {
    /// Something is missing: ask before anything listens.
    pub needed: bool,
    /// The firewall lets devices on this network reach Pickup.
    pub rule: bool,
    /// Windows calls the home network Private (or a workplace's).
    pub private: bool,
    /// That network's name, as Windows shows it. `None` without a network.
    pub network: Option<String>,
    /// Whether this Windows account is an administrator (else Windows asks for one's password).
    pub admin: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Allowed {
    Ok,
    /// The owner said No in Windows' box.
    Declined,
    Failed,
}

/// An inbound firewall rule, as far as it matters here.
#[derive(Debug, Clone)]
struct Rule {
    app: String,
    enabled: bool,
    allow: bool,
    /// Windows' bits: 1 workplace, 2 Private, 4 Public.
    profiles: i32,
    protocol: i32,
    ports: String,
    from: String,
}

const TCP: i32 = 6;
const ANY_PROTOCOL: i32 = 256;
const EVERY_PROFILE: i32 = i32::MAX;

/// Windows ignores case in paths, and may put `\\?\` in front of one.
fn same_file(a: &str, b: &str) -> bool {
    let plain = |p: &str| p.trim_start_matches(r"\\?\").replace('/', "\\").to_lowercase();
    plain(a) == plain(b)
}

/// Whether these rules let a phone on a network with `profile` reach `exe`. A Block wins over any
/// Allow, as it does in Windows.
fn lets_in(rules: &[Rule], exe: &str, profile: i32) -> bool {
    let ours = |r: &&Rule| {
        r.enabled && r.profiles & profile != 0 && [TCP, ANY_PROTOCOL].contains(&r.protocol) && same_file(&r.app, exe)
    };
    let any = |s: &str| s.is_empty() || s == "*";
    let open = |r: &Rule| r.allow && any(&r.ports) && (any(&r.from) || r.from.eq_ignore_ascii_case("LocalSubnet"));
    let mut ours = rules.iter().filter(ours).peekable();
    ours.peek().is_some() && ours.clone().all(|r| r.allow) && ours.any(open)
}

/// `rules`: `None` when there's no firewall of Windows' own to ask (switched off, or another
/// program does its job). Then its box can't come up either.
fn decide(rules: Option<&[Rule]>, exe: &str, home: Option<&Network>, admin: bool) -> NetworkAccess {
    // Without a network nothing listens, so there's nothing to ask yet.
    let Some(home) = home else {
        return NetworkAccess {
            needed: false,
            rule: true,
            private: true,
            network: None,
            admin,
        };
    };
    let rule = rules.is_none_or(|r| lets_in(r, exe, home.profile));
    let private = home.private();
    NetworkAccess {
        needed: !(rule && private),
        rule,
        private,
        network: Some(home.name.clone()),
        admin,
    }
}

/// What's missing now. Asks Windows, which takes a moment: never on the main thread.
pub fn check() -> NetworkAccess {
    let home = net::home_network();
    let exe = own_path().unwrap_or_default();
    let rules = home.as_ref().and_then(|h| firewall::inbound(h.profile));
    decide(rules.as_deref(), &exe, home.as_ref(), crate::tugboat::user_is_admin())
}

/// Whether Pickup may listen without Windows' own box coming up.
pub async fn may_listen() -> bool {
    tauri::async_runtime::spawn_blocking(|| !check().needed)
        .await
        .unwrap_or(false)
}

fn own_path() -> Option<String> {
    Some(std::env::current_exe().ok()?.to_string_lossy().into_owned())
}

/// The button: Windows asks the owner, the step runs, and what counts is what's true afterwards.
/// `window`: the one Windows' box belongs to. Waits, so never on the main thread.
pub fn allow(window: isize) -> Allowed {
    let done = match elevate::run(window, ARG, || {}) {
        Ok(Some(code)) => code == 0,
        Ok(None) => return Allowed::Declined,
        Err(e) => {
            log::warn!("network access: the step didn't start: {e}");
            return Allowed::Failed;
        }
    };
    let now = check();
    log::info!(
        "network access: step ok {done}, rule {}, private {}",
        now.rule,
        now.private
    );
    if now.needed {
        Allowed::Failed
    } else {
        Allowed::Ok
    }
}

/// What a launch is for.
#[derive(Debug, PartialEq, Eq)]
enum Launch {
    App,
    Step,
    /// The word with something after it: does nothing at all.
    Refused,
}

fn launch(mut args: impl Iterator<Item = String>) -> Launch {
    match (args.next().as_deref(), args.next()) {
        (Some(ARG), None) => Launch::Step,
        (Some(ARG), Some(_)) => Launch::Refused,
        _ => Launch::App,
    }
}

/// The elevated step, if that's what this launch is for: `Some(exit code)`, and the app doesn't
/// start. `None` for every other launch. No window, no log, nothing taken from the caller.
pub fn run_step(args: impl Iterator<Item = String>) -> Option<i32> {
    match launch(args) {
        Launch::App => None,
        Launch::Refused => Some(2),
        Launch::Step => {
            // Both are tried, whichever fails.
            let rule = own_path().is_some_and(|exe| firewall::allow_only(&exe).is_ok());
            let private = net::make_home_private();
            Some(if rule && private { 0 } else { 1 })
        }
    }
}

#[cfg(windows)]
mod firewall {
    use super::{same_file, Rule, EVERY_PROFILE, TCP};
    use windows::core::{Interface, Result, BSTR};
    use windows::Win32::Foundation::{E_FAIL, VARIANT_TRUE};
    use windows::Win32::NetworkManagement::WindowsFirewall::{
        INetFwPolicy2, INetFwRule, NetFwPolicy2, NetFwRule, NET_FW_ACTION_ALLOW, NET_FW_PROFILE_TYPE2,
        NET_FW_RULE_DIR_IN,
    };
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
    use windows::Win32::System::Ole::IEnumVARIANT;
    use windows::Win32::System::Variant::{VARIANT, VT_DISPATCH};

    /// The inbound rules, or `None` when Windows' firewall is off for `profile` or isn't there.
    pub fn inbound(profile: i32) -> Option<Vec<Rule>> {
        // SAFETY: COM is set up on the thread `with_com` runs this on.
        let read = crate::tugboat::net::with_com(move || unsafe {
            let policy: INetFwPolicy2 = CoCreateInstance(&NetFwPolicy2, None, CLSCTX_ALL)?;
            if !policy.get_FirewallEnabled(NET_FW_PROFILE_TYPE2(profile))?.as_bool() {
                return Ok(None);
            }
            Ok(Some(rules(&policy)?.iter().filter_map(|r| describe(r).ok()).collect()))
        });
        read.unwrap_or_else(|e| {
            log::warn!("network access: Windows' firewall can't be read: {e}");
            None
        })
    }

    /// Every inbound rule that names a program.
    unsafe fn rules(policy: &INetFwPolicy2) -> Result<Vec<INetFwRule>> {
        let list: IEnumVARIANT = policy.Rules()?._NewEnum()?.cast()?;
        let mut out = Vec::new();
        loop {
            let mut next = [VARIANT::default()];
            let mut got = 0;
            list.Next(&mut next, &mut got).ok()?;
            if got == 0 {
                return Ok(out);
            }
            let v = &next[0].Anonymous.Anonymous;
            if v.vt != VT_DISPATCH {
                continue;
            }
            let Some(rule) = v.Anonymous.pdispVal.as_ref() else {
                continue;
            };
            let rule: INetFwRule = rule.cast()?;
            if rule.Direction()? == NET_FW_RULE_DIR_IN && !rule.ApplicationName()?.is_empty() {
                out.push(rule);
            }
        }
    }

    unsafe fn describe(r: &INetFwRule) -> Result<Rule> {
        Ok(Rule {
            app: r.ApplicationName()?.to_string(),
            enabled: r.Enabled()?.as_bool(),
            allow: r.Action()? == NET_FW_ACTION_ALLOW,
            profiles: r.Profiles()?,
            protocol: r.Protocol()?,
            // A protocol without ports has none to read.
            ports: r.LocalPorts().map(|p| p.to_string()).unwrap_or_default(),
            from: r.RemoteAddresses()?.to_string(),
        })
    }

    /// The step: one Allow rule for `exe`, and none of its older ones. Needs administrator rights.
    pub fn allow_only(exe: &str) -> Result<()> {
        let exe = exe.to_string();
        // SAFETY: as in `inbound`.
        crate::tugboat::net::with_com(move || unsafe {
            let policy: INetFwPolicy2 = CoCreateInstance(&NetFwPolicy2, None, CLSCTX_ALL)?;
            let list = policy.Rules()?;
            let old = rules(&policy)?;
            let rule: INetFwRule = CoCreateInstance(&NetFwRule, None, CLSCTX_ALL)?;
            rule.SetName(&BSTR::from("Pickup"))?;
            rule.SetDescription(&BSTR::from(
                "Lets your iPhone reach Pickup on this PC, only from the network the PC is on.",
            ))?;
            rule.SetApplicationName(&BSTR::from(exe.as_str()))?;
            rule.SetProtocol(TCP)?;
            rule.SetDirection(NET_FW_RULE_DIR_IN)?;
            rule.SetRemoteAddresses(&BSTR::from("LocalSubnet"))?;
            rule.SetProfiles(EVERY_PROFILE)?;
            rule.SetAction(NET_FW_ACTION_ALLOW)?;
            rule.SetEnabled(VARIANT_TRUE)?;
            list.Add(&rule)?;
            for (i, r) in old.iter().enumerate() {
                if !same_file(&r.ApplicationName()?.to_string(), &exe) {
                    continue;
                }
                // Windows removes a rule by its name, which other programs' rules may share ("pickup.exe"
                // of another folder does). So this one gets a name nothing else has first.
                let name = BSTR::from(format!("Pickup old rule {} {i}", std::process::id()));
                r.SetName(&name)?;
                if !same_file(&list.Item(&name)?.ApplicationName()?.to_string(), &exe) {
                    return Err(E_FAIL.into());
                }
                list.Remove(&name)?;
            }
            Ok(())
        })
    }
}

#[cfg(not(windows))]
mod firewall {
    pub fn inbound(_: i32) -> Option<Vec<super::Rule>> {
        None
    }
    pub fn allow_only(_: &str) -> Result<(), ()> {
        Err(())
    }
}

#[cfg(windows)]
pub(crate) mod elevate {
    use windows::core::{w, Result, HSTRING, PCWSTR};
    use windows::Win32::Foundation::{CloseHandle, ERROR_CANCELLED, HWND, WAIT_OBJECT_0};
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
    use windows::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject};
    use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};

    /// The firewall's step takes well under a second, installing the calls helper a few. Windows' box isn't
    /// counted in this.
    const LONGEST_MS: u32 = 60_000;

    /// Start this program as administrator with `word`, one of its fixed ones, and wait. `None`: the owner
    /// said No. `said_yes`: Windows' box is gone, and it runs.
    pub fn run(window: isize, word: &'static str, said_yes: impl FnOnce() + Send + 'static) -> Result<Option<u32>> {
        let exe = std::env::current_exe().map_err(windows::core::Error::from)?;
        let asked = std::thread::spawn(move || {
            let (file, word) = (HSTRING::from(exe.as_os_str()), HSTRING::from(word));
            let mut info = SHELLEXECUTEINFOW {
                cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
                fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
                hwnd: HWND(window as *mut _),
                lpVerb: w!("runas"),
                lpFile: PCWSTR(file.as_ptr()),
                lpParameters: PCWSTR(word.as_ptr()),
                ..Default::default()
            };
            // SAFETY: the strings outlive the call, and the process handle is closed here.
            unsafe {
                let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                let started = ShellExecuteExW(&mut info);
                if com.is_ok() {
                    CoUninitialize();
                }
                if let Err(e) = started {
                    return if e.code() == ERROR_CANCELLED.to_hresult() {
                        Ok(None)
                    } else {
                        Err(e)
                    };
                }
                said_yes();
                let mut code = 1;
                if WaitForSingleObject(info.hProcess, LONGEST_MS) == WAIT_OBJECT_0 {
                    let _ = GetExitCodeProcess(info.hProcess, &mut code);
                }
                let _ = CloseHandle(info.hProcess);
                Ok(Some(code))
            }
        });
        asked
            .join()
            .unwrap_or_else(|_| Err(windows::Win32::Foundation::E_FAIL.into()))
    }
}

#[cfg(not(windows))]
mod elevate {
    pub fn run(_: isize, _: &str, _: impl FnOnce()) -> Result<Option<u32>, &'static str> {
        Err("needs Windows")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXE: &str = r"C:\Users\Jordan\AppData\Local\Pickup\pickup.exe";
    const PRIVATE: i32 = 2;
    const PUBLIC: i32 = 4;

    fn rule(app: &str, allow: bool, profiles: i32) -> Rule {
        Rule {
            app: app.into(),
            enabled: true,
            allow,
            profiles,
            protocol: TCP,
            ports: "*".into(),
            from: "LocalSubnet".into(),
        }
    }

    fn wifi(profile: i32) -> Network {
        Network {
            adapter: "{wifi}".into(),
            name: "Home".into(),
            profile,
        }
    }

    #[test]
    fn only_an_open_rule_for_this_exe_on_this_network_counts() {
        let ok = |r: Rule| lets_in(&[r], EXE, PRIVATE);
        assert!(ok(rule(EXE, true, EVERY_PROFILE)), "what the step adds");
        // As Windows' own box adds it: lower case, from anywhere.
        let windows = Rule {
            from: "*".into(),
            ..rule(&EXE.to_lowercase(), true, PRIVATE | PUBLIC)
        };
        assert!(ok(windows));
        assert!(!ok(rule(EXE, true, PUBLIC)), "for another kind of network");
        assert!(!ok(rule(r"C:\Users\Jordan\Downloads\pickup.exe", true, EVERY_PROFILE)));
        let with = |f: fn(&mut Rule)| {
            let mut r = rule(EXE, true, EVERY_PROFILE);
            f(&mut r);
            r
        };
        assert!(!ok(with(|r| r.enabled = false)));
        assert!(!ok(with(|r| r.protocol = 17)), "UDP");
        assert!(!ok(with(|r| r.ports = "8080".into())));
        assert!(!ok(with(|r| r.from = "192.168.1.20/255.255.255.255".into())));
        assert!(ok(with(|r| r.protocol = ANY_PROTOCOL)));
        assert!(!lets_in(&[], EXE, PRIVATE));
    }

    #[test]
    fn a_block_wins_but_only_where_it_applies() {
        let allow = rule(EXE, true, EVERY_PROFILE);
        let blocked = |b: Rule| {
            !lets_in(&[allow.clone(), b.clone()], EXE, PRIVATE) && !lets_in(&[b, allow.clone()], EXE, PRIVATE)
        };
        assert!(blocked(rule(EXE, false, PRIVATE)));
        assert!(!blocked(rule(EXE, false, PUBLIC)), "on another kind of network");
        assert!(
            !blocked(rule(r"C:\Other\other.exe", false, PRIVATE)),
            "another program's"
        );
        assert!(!blocked(Rule {
            enabled: false,
            ..rule(EXE, false, PRIVATE)
        }));
    }

    #[test]
    fn says_what_is_missing() {
        let rules = [rule(EXE, true, EVERY_PROFILE)];
        let say = |rules: Option<&[Rule]>, home: Option<Network>| {
            let a = decide(rules, EXE, home.as_ref(), true);
            (a.needed, a.rule, a.private)
        };
        assert_eq!(say(Some(&rules), Some(wifi(PRIVATE))), (false, true, true));
        assert_eq!(say(Some(&rules), Some(wifi(1))), (false, true, true), "a workplace");
        assert_eq!(say(Some(&[]), Some(wifi(PRIVATE))), (true, false, true));
        assert_eq!(say(Some(&rules), Some(wifi(PUBLIC))), (true, true, false));
        assert_eq!(say(Some(&[]), Some(wifi(PUBLIC))), (true, false, false));
        assert_eq!(
            say(None, Some(wifi(PRIVATE))),
            (false, true, true),
            "no firewall to ask"
        );
        assert_eq!(say(Some(&[]), None), (false, true, true), "no network yet");
        let a = decide(Some(&rules), EXE, Some(&wifi(PUBLIC)), false);
        assert_eq!((a.network.as_deref(), a.admin), (Some("Home"), false));
    }

    #[test]
    fn the_word_works_alone_or_not_at_all() {
        let launch = |a: &[&str]| launch(a.iter().map(|s| s.to_string()));
        assert_eq!(launch(&["--allow-network"]), Launch::Step);
        for more in ["", "--allow-network", r"C:\evil.exe", "--minimized"] {
            assert_eq!(launch(&["--allow-network", more]), Launch::Refused, "{more}");
        }
        for app in [
            &[][..],
            &["--minimized"],
            &["--minimized", "--allow-network"],
            &["--ALLOW-NETWORK"],
        ] {
            assert_eq!(launch(app), Launch::App, "{app:?}");
        }
        // Refused means refused before anything is done.
        assert_eq!(
            run_step(["--allow-network", "x"].iter().map(|s| s.to_string())),
            Some(2)
        );
    }

    #[test]
    fn the_window_gets_the_words_agreed_with_it() {
        let words = [Allowed::Ok, Allowed::Declined, Allowed::Failed].map(|a| serde_json::json!(a));
        assert_eq!(words, ["ok", "declined", "failed"]);
    }

    /// By hand: what Pickup makes of this PC's own rules and network. Only reads.
    #[test]
    #[ignore]
    fn read_this_pc() {
        let start = std::time::Instant::now();
        let a = check();
        println!(
            "rule {} private {} needed {} in {:?}",
            a.rule,
            a.private,
            a.needed,
            start.elapsed()
        );
        let rules = firewall::inbound(PRIVATE).unwrap_or_default();
        println!(
            "{} rules, {} allow",
            rules.len(),
            rules.iter().filter(|r| r.allow).count()
        );
        if let Ok(exe) = std::env::var("PICKUP_EXE") {
            println!(
                "that exe: private {} public {}",
                lets_in(&rules, &exe, PRIVATE),
                lets_in(&rules, &exe, PUBLIC)
            );
        }
    }
}
