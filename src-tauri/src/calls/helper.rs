//! "Pickup Calls", the packaged helper program that becomes the iPhone's phone line on this PC
//! (`call-line/`). It comes with Pickup as a file, `pickup-calls.msix`, and installing it takes one OK
//! from Windows, because it isn't signed. Same way as `network_access`: a button in Pickup's own window
//! starts this program again as administrator with one fixed word (`ARG`), and that installs the package
//! that lies beside it and exits. Taking it away again needs no administrator.

use std::path::PathBuf;

use serde::Serialize;
use windows::core::{h, Result, HRESULT, HSTRING};
use windows::ApplicationModel::Package;
use windows::Management::Deployment::PackageManager;

use super::program::hidden;
use crate::network_access::{elevate, Allowed};

/// The one word the elevated step is started with. It takes nothing else.
pub const ARG: &str = "--install-calls";

const MANIFEST: &str = include_str!("../../../call-line/package/AppxManifest.xml");

type Version = [u16; 4];

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Helper {
    /// This Pickup came with it. One built without it can't take calls on the PC.
    pub shipped: bool,
    /// Installed for this Windows user.
    pub installed: bool,
    /// The installed one is older than the one that came with Pickup.
    pub old: bool,
    /// Whether this Windows account is an administrator.
    pub admin: bool,
}

/// What came of the button.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Installed {
    pub is: Allowed,
    /// Windows' own words when it failed, and its number for it: "the message (0x80073CF9)".
    pub said: Option<String>,
}

/// What `name` says in the package's own manifest: `Name="PickupCalls"`.
fn identity(name: &str) -> &'static str {
    let from = MANIFEST.split_once("<Identity ").map_or("", |(_, rest)| rest);
    let value = from.split_once(&format!("{name}=\"")).map_or("", |(_, rest)| rest);
    value.split_once('"').map_or("", |(value, _)| value)
}

fn version(text: &str) -> Option<Version> {
    let parts: Vec<u16> = text.split('.').map(|p| p.parse().ok()).collect::<Option<_>>()?;
    parts.try_into().ok()
}

fn decide(shipped: bool, installed: Option<Version>, ours: Option<Version>, admin: bool) -> Helper {
    Helper {
        shipped,
        installed: installed.is_some(),
        old: shipped && installed.is_some_and(|v| ours.is_some_and(|ours| v < ours)),
        admin,
    }
}

/// How it is now. Asks Windows, which takes a moment: never on the main thread.
pub fn check() -> Helper {
    let there = installed().and_then(|p| {
        let v = p.Id().and_then(|id| id.Version()).ok()?;
        Some([v.Major, v.Minor, v.Build, v.Revision])
    });
    decide(
        package_file().is_some(),
        there,
        version(identity("Version")),
        crate::tugboat::user_is_admin(),
    )
}

/// This user's.
fn installed() -> Option<Package> {
    let (name, publisher) = (identity("Name"), identity("Publisher"));
    let found = PackageManager::new()
        .and_then(|m| {
            m.FindPackagesByUserSecurityIdNamePublisher(h!(""), &HSTRING::from(name), &HSTRING::from(publisher))
        })
        .and_then(|found| found.First());
    found.ok()?.next()
}

fn package_file() -> Option<PathBuf> {
    shipped(std::env::current_exe().ok()?.with_file_name("pickup-calls.msix"))
}

/// A file that came with this Pickup. A debug build has an empty one in its place (build.rs), which is none.
pub fn shipped(file: PathBuf) -> Option<PathBuf> {
    file.metadata()
        .is_ok_and(|m| m.is_file() && m.len() > 0)
        .then_some(file)
}

/// The button: Windows asks you, the step runs, and what counts is what's true afterwards. `window`: the
/// one Windows' box belongs to. Waits, so never on the main thread, and the line has to be closed: a
/// program that runs can't be replaced. `said_yes`: Windows' box is gone, and it's being installed.
pub fn install(window: isize, said_yes: impl FnOnce() + Send + 'static) -> Installed {
    let without = |is| Installed { is, said: None };
    let code = match elevate::run(window, ARG, said_yes) {
        Ok(Some(code)) => code,
        Ok(None) => return without(Allowed::Declined),
        Err(e) => {
            log::warn!("calls: the step that installs the helper didn't start: {e}");
            return without(Allowed::Failed);
        }
    };
    let now = check();
    log::info!(
        "calls: helper's step {code:#x}, installed {}, old {}",
        now.installed,
        now.old
    );
    if now.installed && !now.old {
        return without(Allowed::Ok);
    }
    Installed {
        is: Allowed::Failed,
        said: words(code),
    }
}

/// Windows' words for the number the step ended with. Small ones are the step's own.
fn words(code: u32) -> Option<String> {
    let error = HRESULT(code as i32);
    let message = error.message();
    let message = message.trim().trim_end_matches('.');
    (error.is_err() && !message.is_empty()).then(|| format!("{message} ({code:#010X})").replace("(0X", "(0x"))
}

/// The elevated step, if that's what this launch is for: `Some(exit code)`, and the app doesn't start.
/// `None` for every other launch. No window, no log, nothing taken from the caller.
pub fn run_step(mut args: impl Iterator<Item = String>) -> Option<i32> {
    match (args.next().as_deref(), args.next()) {
        (Some(ARG), None) => {}
        (Some(ARG), Some(_)) => return Some(2),
        _ => return None,
    }
    let added = package_file().and_then(|file| {
        let system = std::env::var_os("SystemRoot")?;
        let powershell = PathBuf::from(system).join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
        let mut command = hidden(&powershell);
        command.args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            &add(&file.to_string_lossy()),
        ]);
        command.status().ok()?.code()
    });
    Some(added.unwrap_or(1))
}

fn add(file: &str) -> String {
    // In single quotes PowerShell takes everything as it stands but a single quote, typographic ones included.
    let mut quoted = String::new();
    for c in file.chars() {
        if matches!(c, '\'' | '\u{2018}'..='\u{201B}') {
            quoted.push(c);
        }
        quoted.push(c);
    }
    format!(
        "$ErrorActionPreference = 'Stop'; try {{ Add-AppxPackage -Path '{quoted}' -AllowUnsigned \
         -ForceUpdateFromAnyVersion; exit 0 }} catch {{ exit $_.Exception.GetBaseException().HResult }}"
    )
}

/// The uninstaller's part.
pub fn remove() {
    let removed = installed().map(|p| -> Result<()> {
        let name = p.Id()?.FullName()?;
        PackageManager::new()?.RemovePackageAsync(&name)?.join()?;
        Ok(())
    });
    if let Some(Err(e)) = removed {
        log::warn!("calls: the helper couldn't be removed: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_the_package_it_comes_with() {
        assert_eq!(identity("Name"), "PickupCalls");
        assert!(identity("Publisher").starts_with("CN=Pickup, OID.2.25."));
        assert!(version(identity("Version")).is_some(), "{}", identity("Version"));
        // The alias `line` starts it by.
        assert!(MANIFEST.contains(r#"Alias="pickup-line.exe""#));
    }

    #[test]
    fn says_what_is_missing() {
        let ours = Some([0, 3, 0, 0]);
        let say = |shipped, installed| {
            let h = decide(shipped, installed, ours, true);
            (h.installed, h.old)
        };
        assert_eq!(say(true, None), (false, false));
        assert_eq!(say(true, Some([0, 2, 9, 0])), (true, true));
        assert_eq!(say(true, Some([0, 3, 0, 0])), (true, false));
        assert_eq!(
            say(true, Some([0, 10, 0, 0])),
            (true, false),
            "by number, not by letter"
        );
        assert_eq!(
            say(false, Some([0, 2, 0, 0])),
            (true, false),
            "nothing here to replace it with"
        );
        for wrong in ["", "1.2.3", "1.2.3.x", "1.2.3.4.5", "1.2.3.70000"] {
            assert_eq!(version(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn an_empty_stand_in_is_no_helper() {
        let dir = crate::calls::crm::tests::temp("stand-in");
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("pickup-calls.msix");
        assert_eq!(shipped(file.clone()), None, "not there");
        std::fs::write(&file, b"").unwrap();
        assert_eq!(shipped(file.clone()), None, "empty");
        std::fs::write(&file, b"PK").unwrap();
        assert_eq!(shipped(file.clone()), Some(file));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_word_works_alone_or_not_at_all() {
        let run = |a: &[&str]| run_step(a.iter().map(|s| s.to_string()));
        for app in [&[][..], &["--minimized"], &["--minimized", ARG], &["--INSTALL-CALLS"]] {
            assert_eq!(run(app), None, "{app:?}");
        }
        for more in ["", ARG, r"C:\evil.msix"] {
            assert_eq!(run(&[ARG, more]), Some(2), "{more}");
        }
    }

    #[test]
    fn a_folder_name_stays_a_name() {
        assert_eq!(
            add(r"C:\Users\O'Hara\$(x)\pickup-calls.msix"),
            r"$ErrorActionPreference = 'Stop'; try { Add-AppxPackage -Path 'C:\Users\O''Hara\$(x)\pickup-calls.msix' -AllowUnsigned -ForceUpdateFromAnyVersion; exit 0 } catch { exit $_.Exception.GetBaseException().HResult }"
        );
    }

    #[test]
    fn passes_on_what_windows_said() {
        let said = words(0x8007_0005).unwrap();
        assert!(said.ends_with(" (0x80070005)") && !said.contains(". ("), "{said}");
        for own in [0, 1, 2] {
            assert_eq!(words(own), None);
        }
    }

    /// The step's PowerShell line on a file that isn't a package: nothing is installed, and its number comes back.
    #[test]
    fn a_failed_install_ends_with_windows_number() {
        let junk = std::env::temp_dir().join(format!("pickup-test-{}.msix", std::process::id()));
        std::fs::write(&junk, "not a package").unwrap();
        let system = std::env::var_os("SystemRoot").unwrap();
        let mut command = hidden(&PathBuf::from(system).join(r"System32\WindowsPowerShell\v1.0\powershell.exe"));
        command.args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            &add(&junk.to_string_lossy()),
        ]);
        let code = command.status().unwrap().code().unwrap();
        let _ = std::fs::remove_file(&junk);
        assert_eq!(code as u32, 0x8007_3CF0);
        assert!(words(code as u32).is_some());
    }

    /// By hand: what Pickup makes of this PC. Only reads.
    #[test]
    #[ignore]
    fn read_this_pc() {
        let start = std::time::Instant::now();
        println!("{:?} in {:?}", check(), start.elapsed());
    }
}
