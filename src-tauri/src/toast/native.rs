//! The way out when Pickup's own window can't open: a plain Windows pop-up, a title and a text. Pressing it
//! opens Pickup. It leaves by itself after a while, also from Windows' list.

use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tauri::AppHandle;

use super::spec::{ToastKind, ToastSpec};
use windows::core::{IInspectable, HSTRING};
use windows::Foundation::{DateTime, IReference, PropertyValue, TypedEventHandler};
use windows::UI::Notifications::{ToastNotification, ToastNotificationManager, ToastTemplateType};

/// PowerShell's AppUserModelID: always registered, so a dev build can show one. It's labelled "Windows
/// PowerShell".
const POWERSHELL_AUMID: &str = r"{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\WindowsPowerShell\v1.0\powershell.exe";
/// Longer than a phone rings, shorter than a code lasts.
const LASTS: Duration = Duration::from_secs(2 * 60);
/// Kept alive, or nobody hears the press.
const KEEP: usize = 8;
static RECENT: Mutex<VecDeque<(i64, ToastNotification)>> = Mutex::new(VecDeque::new());

/// Installed, it's the bundle identifier, which the installer puts on the Start menu shortcut.
fn aumid(app: &AppHandle) -> HSTRING {
    let dev = tauri::utils::platform::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|d| d.to_path_buf()))
        .is_some_and(|dir| dir.ends_with(r"target\debug") || dir.ends_with(r"target\release"));
    HSTRING::from(if dev {
        POWERSHELL_AUMID
    } else {
        &app.config().identifier
    })
}

pub fn show(app: &AppHandle, spec: &ToastSpec) -> windows::core::Result<()> {
    let toast = plain(&spec.title, &spec.body, spec.kind == ToastKind::Call)?;
    toast.SetExpirationTime(&expiry(LASTS)?)?;
    let handle = app.clone();
    toast.Activated(&TypedEventHandler::<ToastNotification, IInspectable>::new(
        move |_, _| {
            crate::tray::show(&handle);
            Ok(())
        },
    ))?;
    ToastNotificationManager::CreateToastNotifierWithId(&aumid(app))?.Show(&toast)?;
    let mut recent = RECENT.lock().unwrap_or_else(|e| e.into_inner());
    recent.push_back((spec.id, toast));
    while recent.len() > KEEP {
        recent.pop_front();
    }
    Ok(())
}

/// Take back the one about `id`, or every one.
pub fn withdraw(app: &AppHandle, id: Option<i64>) {
    let mut recent = RECENT.lock().unwrap_or_else(|e| e.into_inner());
    recent.retain(|(its, toast)| {
        let goes = id.is_none_or(|id| id == *its);
        if goes {
            let hidden = ToastNotificationManager::CreateToastNotifierWithId(&aumid(app)).and_then(|n| n.Hide(toast));
            if let Err(e) = hidden {
                log::debug!("pop-up not taken back: {}", e.message());
            }
        }
        !goes
    });
}

/// Windows' own template, filled in as text: nothing in it can be read as anything else. One for a call
/// that `rings` stays on the screen until it's taken back, and makes no sound: the iPhone rings.
fn plain(title: &str, body: &str, rings: bool) -> windows::core::Result<ToastNotification> {
    let doc = ToastNotificationManager::GetTemplateContent(ToastTemplateType::ToastText02)?;
    let lines = doc.GetElementsByTagName(&HSTRING::from("text"))?;
    for (at, text) in [title, body].into_iter().enumerate() {
        // Windows refuses all of it for one control character.
        let text: String = text.chars().filter(|c| !c.is_control() || *c == '\n').collect();
        lines.Item(at as u32)?.SetInnerText(&HSTRING::from(text))?;
    }
    if rings {
        let toast = doc.DocumentElement()?;
        toast.SetAttribute(&HSTRING::from("scenario"), &HSTRING::from("incomingCall"))?;
        // Where Windows has no such thing it's at least the longer of its two times.
        toast.SetAttribute(&HSTRING::from("duration"), &HSTRING::from("long"))?;
        let audio = doc.CreateElement(&HSTRING::from("audio"))?;
        audio.SetAttribute(&HSTRING::from("silent"), &HSTRING::from("true"))?;
        toast.AppendChild(&audio)?;
    }
    ToastNotification::CreateToastNotification(&doc)
}

/// `after` from now, as the WinRT DateTime toasts expire at.
fn expiry(after: Duration) -> windows::core::Result<IReference<DateTime>> {
    use windows::core::Interface;
    // DateTime counts 100 ns ticks since 1601-01-01; Unix time starts 11 644 473 600 s later.
    const EPOCH_GAP_S: u64 = 11_644_473_600;
    let unix = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default() + after;
    let ticks = (unix.as_secs() + EPOCH_GAP_S) as i64 * 10_000_000 + i64::from(unix.subsec_nanos() / 100);
    PropertyValue::CreateDateTime(DateTime { UniversalTime: ticks })?.cast()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_others_wrote_stays_text() {
        let xml = |rings| {
            let toast = plain("Dana & <b>co</b>", "\"482913\" \u{1}🚗 </text><action/>", rings).unwrap();
            toast.Content().unwrap().GetXml().unwrap().to_string()
        };
        assert!(xml(true).contains("scenario=\"incomingCall\"") && xml(true).contains("<audio silent=\"true\"/>"));
        let xml = xml(false);
        assert!(!xml.contains("scenario"), "a code goes by itself");
        assert!(
            xml.contains("Dana &amp; &lt;b&gt;co") && !xml.contains("<action"),
            "{xml}"
        );
    }

    #[test]
    fn expiry_is_in_the_future() {
        let now = expiry(Duration::ZERO).unwrap().Value().unwrap().UniversalTime;
        let later = expiry(Duration::from_secs(600)).unwrap().Value().unwrap().UniversalTime;
        assert!((later - now - 6_000_000_000).abs() < 10_000_000, "{now} {later}");
        // 2020-01-01 in DateTime ticks: a sanity floor for the epoch arithmetic.
        assert!(now > 132_223_104_000_000_000);
    }
}
