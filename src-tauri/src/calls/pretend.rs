//! Debug builds only: `PRETEND_CALL` shows the call window and the notch with a made-up call 6 seconds
//! after the start, to look at them without a phone.
//!
//! - `ring`: someone who isn't in the CRM rings, with Answer, Decline and Record.
//! - `dial`: you called someone the CRM knows, who answers after 3 seconds. Then it asks whether to record.
//! - `known`: someone the CRM knows rings. Once you answered it asks whether to record.
//! - with `,nosound` behind it the call's sound can't come to this PC, so Record can't work until Try again.
//! - with `,late` behind it the call comes 20 seconds after the start, for `PRETEND_POPUPS=typing`.
//! - with `,noopen` behind it the call window can't open, so the pop-up has to come.
//!
//! While it's set, nothing real is behind calls: no phone line, no recorder, no CRM and no real calls.

use std::time::Duration;

use tauri::{AppHandle, Manager};

use super::engine::{After, Click, Status, View};
use super::{lock, tell, Calls, Said};
use crate::ancs::EventFlags;
use crate::phone_calls::PhoneCalls;
use crate::state::{events, now_ms};
use crate::store::StoredNotification;

/// How long it asks whether to record.
const ASKS_FOR: Duration = Duration::from_secs(20);
/// The ringing call's notification. No real one has it.
pub const ID: i64 = -1;
const RINGS_FOR: Duration = Duration::from_secs(30);

fn wanted() -> Option<(String, String)> {
    let set = std::env::var("PRETEND_CALL").ok()?;
    let (what, rest) = set.split_once(',').unwrap_or((&set, ""));
    Some((what.to_string(), rest.to_string()))
}

pub fn on() -> bool {
    wanted().is_some()
}

pub fn window_cant_open() -> bool {
    wanted().is_some_and(|(_, rest)| rest == "noopen")
}

/// The call's sound can't come here. Try again works.
fn no_sound() -> bool {
    wanted().is_some_and(|(_, rest)| rest == "nosound")
}

pub fn start(app: &AppHandle) {
    let Some((what, rest)) = wanted() else { return };
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(if rest == "late" { 20 } else { 6 }));
        let mut call = View {
            // Both windows remember what was done with a call, also after a restart.
            uuid: format!("pretend-{}", now_ms()),
            state: "ringing",
            number: Some("+12015550177".into()),
            in_crm: Some(false),
            here: Some(false),
            ..View::default()
        };
        if what != "ring" {
            call = View {
                number: Some("+15550100199".into()),
                name: Some("Dana Miller".into()),
                in_crm: Some(true),
                place: Some("Riverside Bar".into()),
                person: true,
                ..call
            };
        }
        if what == "dial" {
            call = View {
                state: "dialing",
                outgoing: true,
                here: Some(true),
                ..call
            };
            show(&app, call);
            std::thread::sleep(Duration::from_secs(3));
            change(&app, |c| {
                if c.state == "dialing" {
                    c.state = "talking";
                    c.connected_at = Some(now_ms());
                    c.here = Some(!no_sound());
                }
            });
            if lock(&app.state::<Calls>().status)
                .calls
                .first()
                .is_some_and(|c| c.armed)
            {
                record(&app);
            } else {
                asks(&app);
            }
            return;
        }
        let title = call.number.clone().unwrap_or_default();
        show(&app, call);
        shared(&app).emit(events::NOTIFICATION, ringing(title));
        std::thread::sleep(RINGS_FOR);
        rang(&app, false, false);
    });
}

pub fn ringing(title: String) -> StoredNotification {
    StoredNotification {
        id: ID,
        app_id: "com.apple.mobilephone".into(),
        app_name: Some("Phone".into()),
        category: "incomingCall".into(),
        title,
        subtitle: "mobile".into(),
        message: "Incoming Call".into(),
        posted_at: None,
        received_at: now_ms(),
        flags: EventFlags {
            important: true,
            positive_action: true,
            negative_action: true,
            ..EventFlags::default()
        },
        positive_label: "Answer".into(),
        negative_label: "Decline".into(),
        removed_at: None,
        live: true,
        fresh: true,
        hidden: false,
        session: String::new(),
        uid: u32::MAX,
    }
}

/// The notification a pop-up is about, when it's the made-up one.
pub fn notification(app: &AppHandle, id: i64) -> Option<StoredNotification> {
    (on() && id == ID).then(|| {
        let number = lock(&app.state::<Calls>().status)
            .calls
            .first()
            .and_then(|c| c.number.clone());
        ringing(number.unwrap_or_default())
    })
}

fn shared(app: &AppHandle) -> std::sync::Arc<crate::state::Shared> {
    app.state::<crate::AppState>().shared.clone()
}

fn show(app: &AppHandle, call: View) {
    let status = Status {
        on: true,
        crm: true,
        can_play_here: true,
        calls: vec![call],
        ..Status::default()
    };
    tell(&shared(app), &mut lock(&app.state::<Calls>().status), status);
}

fn change(app: &AppHandle, f: impl FnOnce(&mut View)) {
    let call = lock(&app.state::<Calls>().status).calls.first().cloned();
    if let Some(mut call) = call {
        f(&mut call);
        show(app, call);
    }
}

/// Answer, Decline or Record, in either window.
pub fn rang(app: &AppHandle, answered: bool, with_record: bool) {
    change(app, |c| match (c.state, answered) {
        ("ringing", true) => {
            c.state = "talking";
            c.here = Some(!no_sound());
            c.connected_at = Some(now_ms());
        }
        ("ringing", false) => over(c),
        _ => {}
    });
    shared(app).notification_removed(ID);
    crate::desktop::rings_as(app, &PhoneCalls::default());
    if with_record {
        record(app);
    } else if answered {
        asks(app);
    }
}

/// "Record this call?", for someone the CRM knows. Left alone it goes away.
fn asks(app: &AppHandle) {
    change(app, |c| c.asks = c.state == "talking" && c.in_crm == Some(true));
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(ASKS_FOR);
        change(&app, |c| c.asks = false);
    });
}

/// The sound comes and it records. With `nosound` it doesn't come the first time.
fn record(app: &AppHandle) {
    change(app, |c| {
        c.asks = false;
        c.armed = true;
        c.recording = false;
    });
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(1500));
        change(&app, |c| {
            if c.state != "talking" || !c.armed {
                return;
            }
            let comes = !no_sound() || c.problem.is_some() || c.here == Some(true);
            c.armed = false;
            c.here = Some(comes);
            c.recording = comes;
            c.problem = (!comes).then_some("phone");
        });
    });
}

fn over(c: &mut View) {
    c.after = Some(After {
        ended_at: now_ms(),
        talked: c.state == "talking",
        recorded: c.recording,
        stopped: false,
        failed: c.problem.is_some(),
        saved: None,
        handed_over: false,
    });
    c.state = "over";
    c.recording = false;
    c.armed = false;
    c.asks = false;
}

/// A press, as far as the page can see what it does.
pub fn click(app: &AppHandle, click: Click) -> Said {
    let mut hand_over = false;
    if click == Click::Record {
        record(app);
        return Ok(());
    }
    change(app, |c| match click {
        Click::Record => {}
        Click::Stop => (c.recording, c.armed, c.asks) = (false, false, false),
        Click::Mute(on) => c.muted = on,
        Click::Here(here) => {
            c.here = Some(here);
            c.recording &= here;
        }
        Click::Note(text) => {
            c.note = text;
            hand_over = c.after.is_some();
        }
        Click::End => {
            over(c);
            hand_over = c.after.as_ref().is_some_and(|a| a.recorded);
        }
    });
    if hand_over {
        let app = app.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(1500));
            change(&app, |c| {
                if let Some(after) = &mut c.after {
                    after.saved = Some(true);
                }
            });
        });
    }
    Ok(())
}
