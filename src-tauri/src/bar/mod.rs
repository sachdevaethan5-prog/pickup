//! The bar at the top of the screen: the iPhone's name, its signal, Wi-Fi, battery and Focus, and how much
//! waits to be read. One small window that's drawn when something in it has changed (`window`), not a page.
//!
//! This decides what it says. It's told when something it shows may have changed, and asks nobody in
//! between. No AI tool gets any of it.

mod card;
mod draw;
mod strip;
mod window;

use std::sync::{Arc, LazyLock, OnceLock};
use std::time::Duration;

use tauri::{AppHandle, Emitter, Listener, Manager};
use tokio::sync::Notify;
use tokio::time::Instant;

use crate::phone_link::status::{PhoneStatusBar, Radio, Signal, StatusBar, When};
use crate::share_privacy::{enabled_from_setting, full_screen_now, pc_locked, previews_hidden_now};
use crate::state::{events, now_ms, ConnectionState, DeviceStatus, Shared};
use card::{Button, More};
pub use strip::look::MOVES;
use strip::{Bars, Battery, Strip};
pub use window::{animated, covered, folds, returns, there, width};

/// Whether Windows is set to light, and the accent for that, as a page writes it: what hangs there has the
/// bar's colors.
pub fn scheme() -> (bool, String) {
    let colors = window::colors();
    let light = colors.ground == strip::look::LIGHT.ground;
    (light, format!("#{:06x}", colors.accent))
}

/// The switch in Settings. On unless it's switched off.
const SETTING: &str = "ui.alwaysOnNotch";
/// What's switched off in it: `["texts"]`.
const HIDES: &str = "ui.notchHides";
/// What the owner calls the lines: `["", "Calder Mobile"]`, empty for what Pickup found.
const LINE_NAMES: &str = "ui.lineNames";
/// The signal has to stay like that this long before it shows, so one that flickers doesn't here.
const STAYS: Duration = Duration::from_secs(2);

static CHANGED: LazyLock<Notify> = LazyLock::new(Notify::new);

/// Something it shows may have changed.
pub fn look_again() {
    CHANGED.notify_one();
}

static APP: OnceLock<AppHandle> = OnceLock::new();

/// A button in the card. Only the window's own thread says so, for a click that came to it.
fn pressed(button: Button) {
    let Some(app) = APP.get() else { return };
    match button {
        Button::Open => crate::phone_link::live::show(app),
        Button::Settings => {
            crate::tray::show(app);
            let _ = app.emit(events::OPEN_SETTINGS, "notifications");
        }
    }
}

pub fn start(app: &AppHandle, shared: Arc<Shared>) {
    let _ = APP.set(app.clone());
    for event in [
        events::DEVICE_STATUS,
        events::NOTIFICATION,
        events::NOTIFICATION_REMOVED,
        crate::share_privacy::EVENT,
    ] {
        app.listen(event, |_| look_again());
    }
    #[cfg(debug_assertions)]
    if let Some(strips) = pretend::strips() {
        pretend::start(strips);
        return;
    }
    let status = app.state::<Arc<PhoneStatusBar>>().inner().clone();
    tauri::async_runtime::spawn(run(shared, status));
}

async fn run(shared: Arc<Shared>, status: Arc<PhoneStatusBar>) {
    let mut news = status.follow();
    let mut steady = Steady::default();
    let mut changed = Changed::default();
    loop {
        let phone = shared.status();
        let on = is_on(shared.store.setting(SETTING).ok().flatten().as_deref()) && phone.device.is_some();
        status.show(on);
        let signal = steady.signal(signal(&news.borrow_and_update()), Instant::now());
        // While nobody can see it, it's left as it is. The window asks again once it's back.
        if !on || !there() || !(pc_locked() || full_screen_now()) {
            let private = enabled_from_setting(
                shared
                    .store
                    .setting(crate::share_privacy::SETTING)
                    .ok()
                    .flatten()
                    .as_deref(),
            );
            let hidden = on && tokio::task::spawn_blocking(previews_hidden_now).await.unwrap_or(true);
            let missed = shared
                .live_session()
                .and_then(|s| shared.store.missed_calls(&s).ok())
                .unwrap_or_default();
            // The page counts the texts: it knows the conversations, and which were opened.
            let waiting = (crate::tray::unread(), missed);
            let hides = shared.store.setting(HIDES).ok().flatten();
            let strip = on
                .then(|| Strip {
                    hides: hides.and_then(|h| serde_json::from_str(&h).ok()).unwrap_or_default(),
                    ..says(&phone, &news.borrow(), signal, hidden, waiting)
                })
                .filter(|s| !s.is_blank());
            let more = strip.as_ref().filter(|_| !hidden).map(|strip| {
                let bar = news.borrow();
                let names = shared.store.setting(LINE_NAMES).ok().flatten();
                more(strip, &bar, names.as_deref(), changed.at(strip, now_ms()))
            });
            window::show(window::Want {
                strip,
                more,
                right: crate::desktop::hangs_right(&shared.app),
                private: private && !pretends(),
            });
        }
        tokio::select! {
            () = CHANGED.notified() => {}
            r = news.changed() => if r.is_err() { return },
            () = steady.over(), if steady.waits() => {}
        }
    }
}

/// A run with something made up in it is for looking at, and for taking pictures.
fn pretends() -> bool {
    cfg!(debug_assertions) && std::env::vars_os().any(|(k, _)| k.to_string_lossy().starts_with("PRETEND_"))
}

fn is_on(setting: Option<&str>) -> bool {
    setting != Some("false")
}

fn letters_of(radio: Radio) -> &'static str {
    match radio {
        Radio::FiveG => "5G",
        Radio::Lte => "LTE",
        Radio::None | Radio::Unknown => "",
    }
}

/// The bars of both lines, while they're known. The second one's only over Wi-Fi.
fn signal(bar: &StatusBar) -> Option<Bars> {
    let Signal { bars, radio } = bar.first()?;
    let second = bar.lines.get(1).filter(|_| bar.here == Some(true));
    Some(Bars {
        first: bars,
        letters: letters_of(radio),
        second: second.and_then(|l| l.signal.as_ref()).map(|s| s.value.bars),
    })
}

/// "Robin's iPhone" with its model: "Robin's iPhone 15 Pro Max". A name that isn't iOS's own stays as it is.
fn called(name: &str, model: Option<&str>) -> String {
    let model = model.and_then(crate::devtools::phone_model::model_name);
    match (name.strip_suffix("iPhone"), model) {
        (Some(whose), Some(model)) => format!("{whose}{model}"),
        _ => name.into(),
    }
}

fn says(
    phone: &DeviceStatus,
    bar: &StatusBar,
    signal: Option<Bars>,
    hidden: bool,
    (texts, missed): (u32, u32),
) -> Strip {
    // Over Wi-Fi only what's true now: nothing is told once it's on another one.
    let here = bar.here == Some(true);
    let connected = here || phone.connection == ConnectionState::Connected;
    let name = phone.device.as_ref().filter(|_| !hidden);
    Strip {
        name: name
            .map(|d| called(d.name.trim(), d.model.as_deref()))
            .unwrap_or_default(),
        connected,
        focus: bar.focus.as_ref().filter(|_| here).map(|f| match &f.value {
            Some(on) if on.name.trim().is_empty() => "Focus".into(),
            Some(on) => on.name.trim().into(),
            None => String::new(),
        }),
        signal,
        wifi: bar.wifi.as_ref().filter(|_| here).map(|w| w.value),
        battery: bar.battery.as_ref().filter(|_| connected).map(|b| Battery {
            percent: b.value,
            charging: bar.charging.as_ref().filter(|_| here).map(|c| c.value),
        }),
        texts,
        missed,
        hides: Vec::new(),
    }
}

/// What the card says besides. `changed`: when something about the iPhone last did.
fn more(strip: &Strip, bar: &StatusBar, names: Option<&str>, changed: i64) -> More {
    let line = |n: usize| bar.lines.get(n);
    let names: Vec<String> = names.and_then(|n| serde_json::from_str(n).ok()).unwrap_or_default();
    let named = |n: usize| names.get(n).filter(|name| !name.is_empty()).cloned();
    let letters = line(1).and_then(|l| l.signal.as_ref()).map(|s| s.value.radio);
    More {
        carriers: [0, 1].map(|n| named(n).or_else(|| line(n)?.carrier.clone())),
        letters: letters.map_or("", letters_of),
        network: bar.first().is_some_and(|s| s.radio != Radio::None),
        note: note(strip, bar, changed),
    }
}

/// How fresh it all is, and why something's missing.
fn note(strip: &Strip, bar: &StatusBar, changed: i64) -> String {
    if !strip.connected {
        let seen = bar.battery.as_ref().map(|b| match b.when {
            When::At(t) => (t, b.value),
            // It has only just gone.
            When::Now => (changed, b.value),
        });
        return match seen {
            Some((at, battery)) => format!("Not connected. Last seen {}, with {battery}% battery.", clock(at)),
            None => "Not connected. Nothing is known about your iPhone yet.".into(),
        };
    }
    let live = strip.signal.is_some();
    match bar.here {
        Some(true) if live => format!("Live from your iPhone. Last change {}.", clock(changed)),
        Some(true) => "Just connected. Signal shows as soon as your iPhone sends it.".into(),
        Some(false) if live => "Near, over Bluetooth only, so the battery and the signal bars are live. The rest shows when your iPhone is on this PC's Wi-Fi.".into(),
        None if live => "Near, over Bluetooth only, so the battery and the signal bars are live. The rest shows once the screen link is paired in Settings.".into(),
        Some(false) => "Near, over Bluetooth only, so the battery is live. Signal and Wi-Fi show when your iPhone is on this PC's Wi-Fi.".into(),
        None => "Near, over Bluetooth only, so the battery is live. Signal, Wi-Fi and Focus show once the screen link is paired in Settings.".into(),
    }
}

/// "at 2:11 PM", as Windows is set to write it, and the day if that isn't today.
fn clock(ms: i64) -> String {
    use windows::core::{w, PCWSTR};
    use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows::Win32::Globalization::{GetDateFormatEx, GetTimeFormatEx, ENUM_DATE_FORMATS_FLAGS, TIME_NOSECONDS};
    use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
    let local = |ms: i64| {
        // From 1601 on, in tenths of a microsecond.
        let ticks = ((ms + 11_644_473_600_000).max(0) * 10_000) as u64;
        let file = FILETIME {
            dwLowDateTime: ticks as u32,
            dwHighDateTime: (ticks >> 32) as u32,
        };
        let (mut utc, mut local) = (SYSTEMTIME::default(), SYSTEMTIME::default());
        // SAFETY: they read one value and write the other, both here.
        unsafe {
            let _ = FileTimeToSystemTime(&file, &mut utc);
            let _ = SystemTimeToTzSpecificLocalTime(None, &utc, &mut local);
        }
        local
    };
    let written = |n: i32, text: &[u16]| String::from_utf16_lossy(&text[..(n.max(1) - 1) as usize]);
    let (then, now) = (local(ms), local(now_ms()));
    let mut text = [0u16; 80];
    // SAFETY: it writes no more than `text` has room for.
    let n = unsafe { GetTimeFormatEx(PCWSTR::null(), TIME_NOSECONDS, Some(&then), None, Some(&mut text)) };
    let at = format!("at {}", written(n, &text));
    if (then.wYear, then.wMonth, then.wDay) == (now.wYear, now.wMonth, now.wDay) {
        return at;
    }
    let how = ENUM_DATE_FORMATS_FLAGS::default();
    // SAFETY: as above, with a 'static picture of the date.
    let n = unsafe { GetDateFormatEx(PCWSTR::null(), how, Some(&then), w!("MMM d"), Some(&mut text), None) };
    format!("on {} {at}", written(n, &text))
}

/// When what the bar says about the iPhone was last something else. What waits in Pickup isn't about it, and
/// neither is what's switched off.
#[derive(Default)]
struct Changed(Option<(Strip, i64)>);

impl Changed {
    fn at(&mut self, strip: &Strip, now: i64) -> i64 {
        let new = Strip {
            texts: 0,
            missed: 0,
            hides: Vec::new(),
            ..strip.clone()
        };
        match &self.0 {
            Some((old, at)) if *old == new => *at,
            _ => {
                self.0 = Some((new, now));
                now
            }
        }
    }
}

/// Holds a new signal back until it has stayed. The first one, and none, show at once.
#[derive(Default)]
struct Steady {
    shown: Option<Bars>,
    next: Option<(Bars, Instant)>,
}

impl Steady {
    fn signal(&mut self, new: Option<Bars>, now: Instant) -> Option<Bars> {
        match new {
            Some(new) if self.shown.is_some_and(|shown| shown != new) => match self.next {
                Some((next, since)) if next == new => {
                    if now - since >= STAYS {
                        (self.shown, self.next) = (Some(new), None);
                    }
                }
                _ => self.next = Some((new, now)),
            },
            _ => (self.shown, self.next) = (new, None),
        }
        self.shown
    }

    fn waits(&self) -> bool {
        self.next.is_some()
    }

    async fn over(&self) {
        if let Some((_, since)) = self.next {
            tokio::time::sleep_until(since + STAYS).await;
        }
    }
}

#[cfg(debug_assertions)]
pub mod pretend;

#[cfg(test)]
mod measure;
#[cfg(test)]
mod tests;
