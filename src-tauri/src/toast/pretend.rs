//! Debug builds only: `PRETEND_POPUPS` shows made-up pop-ups from 6 seconds after the start, to look at
//! them without a phone. A press on one does nothing real: no text is sent and nobody is called.
//!
//! - `text`: a text with suggested replies. A reply with "fail" in it can't be sent, until Try again.
//! - `three`: three from one person, two seconds apart.
//! - `group`: three texts in a group, from two people, two seconds apart. A reply with "wait" in it waits for
//!   the phone, one with "fail" in it finds it locked.
//! - `several`: from a name with several numbers, so it's answered in Pickup.
//! - `long`: a long text from an app, with what looks like HTML and a link in it.
//! - `app`, `missed`, `code`, `copied` (a code that's on the clipboard), `reminder`, `battery`, `summary`,
//!   `waiting` (what to do on the phone, for 12 seconds)
//! - `busy`: five things from four people and an app at once.
//! - `many`: a text each from twelve people at once.
//! - `typing`: a text, and from 10 seconds later others, to see what they do to a reply being written. With
//!   `PRETEND_CALL=ring,late` a call comes too.
//! - `away`: Pickup thinks nobody is at the PC for 14 seconds, while three things come. Then you're back.
//! - `film`: the same with something in full screen.
//! - `all`: every one of them, 9 seconds apart. Lock the PC meanwhile, or leave it alone for 2 minutes, and
//!   what came comes as one line afterwards.
//! - with `,noopen` behind it the window can't open: a code comes as a plain Windows pop-up, the rest not.
//! - with `,slow` behind it the window takes 9 seconds to open: a text comes late and stays its full time, a
//!   code (and with `PRETEND_CALL=ring` the call) comes as a plain Windows pop-up until then.
//! - with `,shared` behind it the screen counts as shared.
//!
//! `PRETEND_CALL=ring` with `PRETEND_POPUPS=text` is a call over a text, `PRETEND_SIGN_IN=code` with it a
//! sign-in and a text.

use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use tauri::AppHandle;

use super::list::{Came, Note, ToSend, Why};
use super::spec::{InGroup, ToastAction, ToastKind, ToastSpec};
use super::{note, sending, show, waiting, waiting_for};

fn wanted() -> Option<(String, String)> {
    let set = std::env::var("PRETEND_POPUPS").ok()?;
    let (what, rest) = set.split_once(',').unwrap_or((&set, ""));
    Some((what.to_string(), rest.to_string()))
}

pub fn window_cant_open() -> bool {
    wanted().is_some_and(|(_, rest)| rest == "noopen")
}

/// Later than a code can wait.
pub fn window_is_slow() -> Option<Duration> {
    wanted()
        .is_some_and(|(_, rest)| rest == "slow")
        .then_some(Duration::from_secs(9))
}

pub fn is_shared() -> bool {
    wanted().is_some_and(|(_, rest)| rest == "shared")
}

static HELD: Mutex<Option<Why>> = Mutex::new(None);

pub fn held() -> Option<Why> {
    *HELD.lock().unwrap_or_else(PoisonError::into_inner)
}

fn hold(why: Option<Why>) {
    *HELD.lock().unwrap_or_else(PoisonError::into_inner) = why;
}

/// No real one has a number like these.
pub fn is_made_up(id: i64) -> bool {
    (-200..=-100).contains(&id)
}

const ALL: [&str; 12] = [
    "text", "three", "several", "long", "app", "missed", "code", "copied", "reminder", "battery", "summary", "waiting",
];

pub fn start(app: &AppHandle) {
    let Some((what, _)) = wanted() else { return };
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(6));
        if what != "all" {
            return one(&app, &what);
        }
        for what in ALL.iter().chain(&["many"]) {
            one(&app, what);
            std::thread::sleep(Duration::from_secs(9));
        }
    });
}

fn one(app: &AppHandle, what: &str) {
    match what {
        "waiting" => {
            waiting(app, Some("Look at your iPhone to open Books"));
            std::thread::sleep(Duration::from_secs(12));
            waiting(app, None);
        }
        "three" => {
            let texts = [
                "Are you at your desk?",
                "Quick question",
                "Can you do Thursday at 10 instead?",
            ];
            for (n, body) in (0..).zip(texts) {
                let one = made_up("text", -190 + n);
                show(
                    app,
                    ToastSpec {
                        body: body.into(),
                        ..one
                    },
                );
                std::thread::sleep(Duration::from_secs(2));
            }
        }
        "group" => {
            let texts = [
                ("Dana", "Who can drive on Friday?"),
                ("Marcus", "I can take four people."),
                ("Dana", "📷 Photo"),
            ];
            for (n, (by, body)) in (0..).zip(texts) {
                show(
                    app,
                    ToastSpec {
                        name: "Lake house weekend".into(),
                        body: body.into(),
                        reply_to: None,
                        replies: Vec::new(),
                        group: Some(InGroup {
                            id: 1,
                            faces: vec!["Dana Miller".into(), "Marcus Bell".into()],
                            by: by.into(),
                            can: true,
                        }),
                        ..made_up("text", -140 + n)
                    },
                );
                std::thread::sleep(Duration::from_secs(2));
            }
        }
        "busy" => {
            let texts = [
                ("Lena Marsh", "📷 Photo"),
                ("Priya Nair", "Running ten minutes late, start without me."),
            ];
            for (id, (name, body)) in (-170..).zip(texts) {
                show(
                    app,
                    ToastSpec {
                        name: name.into(),
                        body: body.into(),
                        reply_to: Some(format!("+155501001{}", id + 200)),
                        ..made_up("text", id)
                    },
                );
            }
            for (id, what) in [(-168, "text"), (-167, "missed"), (-166, "app")] {
                show(app, made_up(what, id));
            }
        }
        "typing" => {
            one(app, "text");
            std::thread::sleep(Duration::from_secs(10));
            one(app, "busy");
        }
        "away" | "film" => {
            hold(Some(if what == "away" { Why::Away } else { Why::FullScreen }));
            for what in ["text", "missed", "app"] {
                std::thread::sleep(Duration::from_secs(3));
                one(app, what);
            }
            std::thread::sleep(Duration::from_secs(5));
            hold(None);
        }
        "many" => {
            for n in 0..12 {
                let one = made_up("text", -180 + n);
                let name = format!("Person {}", n + 1);
                show(app, ToastSpec { name, ..one });
            }
        }
        what => {
            let id = ALL.iter().position(|w| *w == what).map_or(-150, |at| -110 + at as i64);
            show(app, made_up(what, id));
        }
    }
}

fn made_up(what: &str, id: i64) -> ToastSpec {
    let app = |app: &str, title: &str, body: &str, kind| ToastSpec {
        id,
        title: title.into(),
        body: body.into(),
        app: app.into(),
        kind,
        clear: !app.is_empty(),
        ..ToastSpec::default()
    };
    match what {
        "long" => app(
            "Mail",
            "Mail · Riverside Bar",
            "<b>Hello</b> <img src=x onerror=alert(1)> see https://example.com/menu?a=1&b=2\nThe new menu starts \
             on Monday. We moved the tasting to the back room, so come in through the side door and ask for Sam. \
             Bring the list from last time if you still have it, and tell me by Friday how many of you there are.",
            ToastKind::Notification,
        ),
        "app" => app(
            "Calendar",
            "Calendar · Lunch with Dana",
            "In 15 minutes at Riverside Bar",
            ToastKind::Notification,
        ),
        "missed" => ToastSpec {
            name: "Dana Miller".into(),
            call_back: true,
            ..app("Phone", "Missed call · Dana Miller", "mobile", ToastKind::MissedCall)
        },
        "code" => ToastSpec {
            code: Some("482913".into()),
            ..app(
                "Messages",
                "Messages · 72975",
                "Your Acme code is 482 913.",
                ToastKind::Message,
            )
        },
        "reminder" => ToastSpec {
            reminder: true,
            name: "Dana Miller".into(),
            ..app(
                "Dana Miller",
                "Reminder · Dana Miller",
                "Can you send me the address?",
                ToastKind::Message,
            )
        },
        "battery" => app(
            "",
            "iPhone battery low",
            "20% left. Time to charge it.",
            ToastKind::Battery,
        ),
        "summary" => app(
            "",
            "While you were focused",
            "4 texts from 2 people, 1 missed call",
            ToastKind::Summary,
        ),
        "copied" => ToastSpec {
            copied: true,
            title: "482913 copied, from Acme".into(),
            ..made_up("code", id)
        },
        "several" => ToastSpec {
            reply_to: None,
            open: true,
            ..made_up("text", id)
        },
        _ => ToastSpec {
            name: "Dana Miller".into(),
            reply_to: Some("+15550100199".into()),
            mark_read: true,
            replies: vec!["otw".into(), "ill be there in 5 minutes".into(), "running late".into()],
            ..app(
                "Messages",
                "Messages · Dana Miller",
                "Are you still coming? We have the table by the window.",
                ToastKind::Message,
            )
        },
    }
}

/// What a press looks like from the outside.
pub async fn act(app: &AppHandle, action: ToastAction) {
    let id = action.id();
    let says = |title: &str, body: &str, came, again| {
        note(
            app,
            Note {
                id,
                title: title.into(),
                generic: "Made up",
                body: body.into(),
                came,
                again,
                ..Note::default()
            },
        );
    };
    match action {
        ToastAction::Open { .. } => crate::tray::show(app),
        ToastAction::Reply { text, .. } | ToastAction::Suggested { text, .. } => {
            tokio::time::sleep(Duration::from_millis(1500)).await;
            if text.contains("fail") {
                let why = "Your iPhone didn't send that text. Your words are kept.";
                let again = Some(ToastAction::Retry { id, message: 0 });
                says("Not sent to Dana Miller", why, Came::Wrong, again);
            } else {
                says("Sent to Dana Miller", "", Came::Right, None);
            }
        }
        ToastAction::ReplyAll { text, .. } => {
            let to = "Lake house weekend";
            sending(app, id, to);
            tokio::time::sleep(Duration::from_secs(3)).await;
            if text.contains("wait") || text.contains("fail") {
                let to_send = ToSend {
                    to: to.into(),
                    ..ToSend::default()
                };
                waiting_for(app, Some("Unlock your iPhone"), Some(to_send));
                tokio::time::sleep(Duration::from_secs(8)).await;
                waiting(app, None);
            }
            if text.contains("fail") {
                let why = "Your iPhone stayed locked. Your words are kept.";
                let again = Some(ToastAction::Retry { id, message: 0 });
                says("Not sent to Lake house weekend", why, Came::Wrong, again);
            } else {
                says("Sent to Lake house weekend", "", Came::Right, None);
            }
        }
        ToastAction::Retry { .. } => says("Sent to Dana Miller", "", Came::Right, None),
        ToastAction::CallBack { .. } => {
            says("Calling Dana Miller on your iPhone's screen…", "", Came::Busy, None);
            tokio::time::sleep(Duration::from_secs(3)).await;
            let again = Some(ToastAction::CallBack { id });
            says(
                "Couldn't call Dana Miller",
                "Your iPhone isn't connected.",
                Came::Wrong,
                again,
            );
        }
        ToastAction::Copy { code, .. } => says(&format!("{code} copied, from Acme"), "", Came::Right, None),
        ToastAction::Read { .. }
        | ToastAction::Clear { .. }
        | ToastAction::Keep { .. }
        | ToastAction::DontSend { .. } => {}
    }
}
