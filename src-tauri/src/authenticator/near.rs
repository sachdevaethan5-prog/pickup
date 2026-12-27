//! Is the iPhone here? Only if its Bluetooth link to this PC is up right now. Pickup's own state
//! isn't enough: it rides out a short drop, and it's a moment behind after the PC wakes. So
//! Windows is asked too, whenever a code is wanted.

use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

use super::lock;
use crate::state::{ConnectionState, DeviceStatus, RadioState};

/// `live` is Windows' own answer, `None` if it didn't give one in time.
pub fn is_near(connection: ConnectionState, radio: RadioState, live: Option<bool>) -> bool {
    connection == ConnectionState::Connected
        && !matches!(radio, RadioState::Off | RadioState::Unavailable)
        && live == Some(true)
}

/// Debug builds only: with `PRETEND_NEAR=<file>` set, the iPhone is near while that file exists,
/// to try codes without a phone.
#[cfg(debug_assertions)]
fn pretend() -> Option<bool> {
    std::env::var_os("PRETEND_NEAR").map(|f| std::path::Path::new(&f).exists())
}

pub fn now(s: &DeviceStatus) -> bool {
    static WINDOWS: Asked = Asked::new();
    #[cfg(debug_assertions)]
    if let Some(near) = pretend() {
        return near;
    }
    // Windows isn't worth asking if Pickup already knows the phone is away.
    let near = |live| is_near(s.connection, s.radio, live);
    near(Some(true)) && near(s.device.as_ref().and_then(|d| WINDOWS.ask(&d.id, linked)))
}

/// How long an answer counts as now, for whoever asks next.
const FRESH: Duration = Duration::from_secs(1);
/// How long to wait for one. A stuck Bluetooth stack must not hold up a sign-in.
const LIMIT: Duration = Duration::from_millis(1500);
/// With this many questions stuck in Windows, a new one goes in only this often.
const MOST: usize = 4;
const SPACED: Duration = Duration::from_secs(30);

/// One question to Windows, shared by everybody who wants to know at the same time: the watcher,
/// the Codes page, a press and an AI tool. One that hangs is left behind and the next caller asks
/// again.
struct Asked {
    last: Mutex<Last>,
    answered: Condvar,
}

struct Last {
    id: String,
    /// The newest question's number. An older one that comes back late has nothing more to say.
    number: u64,
    /// When the newest question went out.
    at: Option<Instant>,
    /// The answer since then, and when it came.
    answer: Option<(Instant, Option<bool>)>,
    /// Questions Windows hasn't come back from.
    out: usize,
}

impl Asked {
    const fn new() -> Self {
        Self {
            last: Mutex::new(Last {
                id: String::new(),
                number: 0,
                at: None,
                answer: None,
                out: 0,
            }),
            answered: Condvar::new(),
        }
    }

    /// What `check` says about `id`, asked on a thread of its own. No answer in time is `None`.
    fn ask(&'static self, id: &str, check: impl FnOnce(&str) -> Option<bool> + Send + 'static) -> Option<bool> {
        let mut last = lock(&self.last);
        let since = last.at.map_or(Duration::MAX, |t| t.elapsed());
        let join = last.id == id
            && match last.answer {
                // "Couldn't find out" is only an answer for who asked.
                Some((at, live)) => live.is_some() && at.elapsed() < FRESH,
                None => since < LIMIT,
            };
        if !join {
            if last.out >= MOST && since < SPACED {
                return None;
            }
            last.number += 1;
            let number = last.number;
            last.id = id.to_string();
            last.at = Some(Instant::now());
            last.answer = None;
            let id = id.to_string();
            std::thread::Builder::new()
                .name("tug-near".into())
                .spawn(move || {
                    let live = check(&id);
                    let mut last = lock(&self.last);
                    last.out -= 1;
                    if last.number == number {
                        last.answer = Some((Instant::now(), live));
                        self.answered.notify_all();
                    }
                })
                .ok()?;
            last.out += 1;
        }
        let waiting = |last: &mut Last| last.id == id && last.answer.is_none();
        let (last, _) = self
            .answered
            .wait_timeout_while(last, LIMIT, waiting)
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        last.answer.filter(|_| last.id == id).and_then(|(_, live)| live)
    }
}

/// Whether Windows has the link to this device up. Given up on in time, so the thread is free again.
#[cfg(windows)]
fn linked(id: &str) -> Option<bool> {
    use windows::Devices::Bluetooth::{BluetoothConnectionStatus, BluetoothLEDevice};

    let device = BluetoothLEDevice::FromIdAsync(&id.into()).ok()?;
    let device = tauri::async_runtime::block_on(crate::ble::winrt::bounded_for(LIMIT, device)).ok()?;
    Some(device.ConnectionStatus().ok()? == BluetoothConnectionStatus::Connected)
}

#[cfg(not(windows))]
fn linked(_: &str) -> Option<bool> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn near_means_the_link_is_up_right_now() {
        use ConnectionState::*;
        assert!(is_near(Connected, RadioState::On, Some(true)));
        assert!(is_near(Connected, RadioState::Unknown, Some(true)));
        for away in [NoDevice, Disconnected, Connecting] {
            assert!(!is_near(away, RadioState::On, Some(true)), "{away:?}");
        }
        for radio in [RadioState::Off, RadioState::Unavailable] {
            assert!(!is_near(Connected, radio, Some(true)), "{radio:?}");
        }
        assert!(
            !is_near(Connected, RadioState::On, Some(false)),
            "Pickup hasn't noticed yet"
        );
        assert!(!is_near(Connected, RadioState::On, None), "no answer isn't a yes");
    }

    #[test]
    fn two_who_ask_at_once_share_the_answer() {
        static ASKED: Asked = Asked::new();
        let first = std::thread::spawn(|| {
            ASKED.ask("a", |_| {
                std::thread::sleep(Duration::from_millis(200));
                Some(true)
            })
        });
        while lock(&ASKED.last).at.is_none() {
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(ASKED.ask("a", |_| Some(false)), Some(true), "not asked twice");
        assert_eq!(first.join().unwrap(), Some(true));
        assert_eq!(ASKED.ask("b", |_| Some(false)), Some(false), "another phone");
        // An answer is only good for a second.
        std::thread::sleep(FRESH);
        assert_eq!(ASKED.ask("b", |_| Some(true)), Some(true));
    }

    #[test]
    fn a_late_answer_to_an_old_question_doesnt_count() {
        static ASKED: Asked = Asked::new();
        // Gives up a moment after its asker did, while the next question is out.
        let slow = |_: &str| {
            std::thread::sleep(LIMIT + Duration::from_millis(200));
            None
        };
        assert_eq!(ASKED.ask("a", slow), None);
        let near = |_: &str| {
            std::thread::sleep(Duration::from_millis(600));
            Some(true)
        };
        assert_eq!(ASKED.ask("a", near), Some(true));
        assert_eq!(ASKED.ask("a", |_| Some(false)), Some(true), "still fresh");
        // Not finding out isn't kept.
        assert_eq!(ASKED.ask("b", |_| None), None);
        assert_eq!(ASKED.ask("b", |_| Some(true)), Some(true));
    }

    #[test]
    fn a_question_that_hangs_locks_nothing() {
        static ASKED: Asked = Asked::new();
        let hang = |_: &str| {
            std::thread::sleep(Duration::from_secs(60));
            Some(true)
        };
        assert_eq!(ASKED.ask("a", hang), None, "no answer is a no");
        assert_eq!(ASKED.ask("a", |_| Some(true)), Some(true), "the next one asks again");
        // Many stuck ones don't pile up, and still don't lock it for good.
        let mut last = lock(&ASKED.last);
        last.out = MOST;
        last.answer = None;
        last.at = Some(Instant::now() - LIMIT);
        drop(last);
        assert_eq!(ASKED.ask("a", |_| Some(true)), None);
        lock(&ASKED.last).at = Some(Instant::now() - SPACED);
        assert_eq!(ASKED.ask("a", |_| Some(true)), Some(true));
    }
}
