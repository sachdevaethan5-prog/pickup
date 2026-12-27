//! Pickup's own pop-ups on the desktop: reply to a text, mark it read, copy a one-time code, call back a
//! missed call or clear a notification, without opening tug.
//!
//! **Who decides what.** The frontend still decides *whether* a notification pops up (toasts on/off,
//! do-not-disturb, muted apps, the rate limit in `ToastLimiter`) and what applies to it (the
//! conversation's number, a code, whether it's clearable), and hands over a [`ToastSpec`] via the
//! `show_toast` command. `list` says what is up and for how long, `desktop` has the window for it, and
//! this file does what a press asks for.
//!
//! **What may be pressed.** Only that window's own page can say something was pressed, and only which
//! button: who a reply goes to and what a code is stay on this side. No AI tool has a way to either.
//!
//! **While the screen is shared** (`share_privacy`) the ones up say only which app they're from.
//!
//! **Windows' own pop-ups** (`native`) are the way out for a call or a code when no window of Pickup's
//! can open.

pub mod list;
#[cfg(windows)]
mod native;
#[cfg(all(windows, debug_assertions))]
pub mod pretend;
pub mod spec;

use std::collections::VecDeque;
use std::sync::Mutex;

use serde::Serialize;
use tauri::AppHandle;

#[cfg(windows)]
use crate::groups::send::ToGroup;
use crate::messages::StoredMessage;
use crate::state::now_ms;

use list::{Came, List, Note, ToSend};
#[cfg(windows)]
use spec::ToastAction;
pub use spec::ToastSpec;

/// Told to the frontend after a press was carried out, so its state follows: what's been
/// seen and read, where to navigate. Mirrored in `src/types/protocol.ts`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) struct ToastPressed {
    pub kind: PressKind,
    pub id: i64,
    /// A reply: the text as stored, the same row the `message` events carried. The window
    /// adds it if it doesn't have it, so a pop-up reply can't go missing from the
    /// conversation even if the window missed those events. `None` for every other press.
    pub message: Option<StoredMessage>,
    /// With `Draft`: the words.
    pub text: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PressKind {
    /// The body: tug is in front; show this notification.
    Open,
    /// Mark read: read the conversation (seen in tug, read and cleared on the phone).
    Read,
    /// A reply was sent: the conversation is read, as replying on the phone would make it.
    Replied,
    /// The code is on the clipboard: its notification has done its job.
    Copied,
    /// The phone is calling them back.
    CalledBack,
    /// Words for a reply that wasn't sent: they wait in the conversation.
    Draft,
}

/// Recent specs, for naming people in follow-ups ("Sent to Zoe").
const KEEP: usize = 32;
static SPECS: Mutex<VecDeque<ToastSpec>> = Mutex::new(VecDeque::new());

fn remember(spec: &ToastSpec) {
    let mut specs = SPECS.lock().unwrap_or_else(|e| e.into_inner());
    specs.retain(|s| s.id != spec.id);
    specs.push_back(spec.clone());
    while specs.len() > KEEP {
        specs.pop_front();
    }
}

#[cfg_attr(not(windows), allow(dead_code))]
fn name_for(id: i64) -> Option<String> {
    let specs = SPECS.lock().unwrap_or_else(|e| e.into_inner());
    specs
        .iter()
        .find(|s| s.id == id)
        .map(|s| s.name.trim().to_string())
        .filter(|n| !n.is_empty())
}

/// Settings' "Pop-up sound" (on unless turned off): whether tug's pop-ups play the Windows sound.
#[cfg(windows)]
fn sound_on(app: &AppHandle) -> bool {
    use tauri::Manager;
    app.try_state::<crate::commands::AppState>()
        .and_then(|s| s.shared.store.setting("ui.popupSound").ok().flatten())
        .as_deref()
        != Some("false")
}

/// The sound a pop-up comes with, for what shows in a window of its own.
#[cfg(windows)]
pub fn sound(app: &AppHandle) {
    use windows::core::w;
    use windows::Win32::Media::Audio::{PlaySoundW, SND_ALIAS, SND_ASYNC, SND_NODEFAULT, SND_SYSTEM};
    if sound_on(app) {
        // SAFETY: a name that lives as long as the program, and no module. Windows' own sound settings
        // say what it is, silence included.
        let _ = unsafe {
            PlaySoundW(
                w!("Notification.Default"),
                None,
                SND_ALIAS | SND_ASYNC | SND_NODEFAULT | SND_SYSTEM,
            )
        };
    }
}

/// Show one. How much of it is said while the screen is shared is decided when it's drawn, for every
/// pop-up, so no path from the window can skip it.
pub fn show(app: &AppHandle, spec: ToastSpec) {
    remember(&spec);
    if !spec.replies.is_empty() {
        // How many, never which: suggestions are drawn from the text they answer.
        log::debug!("pop-up {} offers {} suggested replies", spec.id, spec.replies.len());
    }
    change(app, |l| {
        l.popup(spec, now_ms());
        true
    });
}

fn change(app: &AppHandle, f: impl FnOnce(&mut List) -> bool) {
    #[cfg(windows)]
    crate::desktop::popups(app, f);
    #[cfg(not(windows))]
    let _ = (app, f(&mut List::default()));
}

/// What Pickup waits for the owner to do on the phone, up only until `None`. Not through the frontend: do
/// not disturb and quiet hours don't hold it.
pub fn waiting(app: &AppHandle, text: Option<&str>) {
    waiting_for(app, text, None);
}

/// The same with the text that goes once that's done.
pub fn waiting_for(app: &AppHandle, text: Option<&str>, to_send: Option<ToSend>) {
    match text {
        // The next one takes the place of the one before.
        Some(text) => change(app, |l| {
            l.waiting(text.into(), to_send, now_ms());
            true
        }),
        None => change(app, List::waiting_done),
    }
}

/// The reply typed in pop-up `id` is on its way to the group called `to`. That takes a while.
pub fn sending(app: &AppHandle, id: i64, to: &str) {
    note(
        app,
        Note {
            id,
            title: format!("Sending to {to} on your iPhone…"),
            generic: "Sending on your iPhone…",
            to: to.into(),
            came: Came::Busy,
            ..Note::default()
        },
    );
}

/// The plain Windows pop-up, for a call or a code when Pickup's own window can't open.
#[cfg(windows)]
pub fn plain(app: &AppHandle, spec: &ToastSpec) {
    let spec = match crate::share_privacy::previews_hidden_now() {
        true => crate::share_privacy::redact(spec),
        false => spec.clone(),
    };
    if let Err(e) = native::show(app, &spec) {
        log::warn!("pop-up not shown: {}", e.message());
    }
}

/// Pickup's own window came after all: take the plain ones back.
#[cfg(windows)]
pub fn plain_back(app: &AppHandle) {
    native::withdraw(app, None);
}

/// The phone cleared this notification: take its pop-up back, so no stale buttons linger.
pub fn withdraw(app: &AppHandle, id: i64) {
    change(app, |l| l.withdraw(id));
    #[cfg(windows)]
    native::withdraw(app, Some(id));
}

/// tug is quitting, or the history was cleared.
pub fn withdraw_all(app: &AppHandle) {
    change(app, |l| {
        l.clear();
        true
    });
    #[cfg(windows)]
    native::withdraw(app, None);
}

/// True the first time this reply (same notification, same text) is pressed within a minute.
fn first_reply(id: i64, text: &str) -> bool {
    use std::sync::Mutex;
    use std::time::{Duration, Instant};
    static RECENT_REPLIES: Mutex<Vec<(i64, String, Instant)>> = Mutex::new(Vec::new());
    let mut recent = RECENT_REPLIES.lock().unwrap_or_else(|e| e.into_inner());
    recent.retain(|(_, _, at)| at.elapsed() < Duration::from_secs(60));
    if recent.iter().any(|(i, t, _)| *i == id && t == text) {
        return false;
    }
    recent.push((id, text.to_string(), Instant::now()));
    true
}

#[cfg(windows)]
pub async fn act(app: AppHandle, action: ToastAction) {
    use tauri::{Emitter, Manager};

    use crate::ble::Command;
    use crate::commands::AppState;

    #[cfg(debug_assertions)]
    if pretend::is_made_up(action.id()) {
        return pretend::act(&app, action).await;
    }
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    let (shared, ble) = (state.shared.clone(), state.ble.clone());
    let id = action.id();
    let tell = |pressed: ToastPressed| {
        if let Err(e) = app.emit_to("main", crate::state::events::TOAST_PRESSED, pressed) {
            log::warn!("emit toast-pressed failed: {e}");
        }
    };
    let pressed_with = |kind: PressKind, message: Option<StoredMessage>| {
        tell(ToastPressed {
            kind,
            id,
            message,
            text: None,
        });
    };
    let draft = |text: String| {
        tell(ToastPressed {
            kind: PressKind::Draft,
            id,
            message: None,
            text: Some(text),
        });
    };
    let pressed = |kind: PressKind| pressed_with(kind, None);
    // What the phone still knows about it (category), to refuse a press that doesn't fit.
    let category = || {
        shared
            .store
            .get(id, shared.live_session().as_deref())
            .ok()
            .flatten()
            .map(|n| n.category)
    };
    match action {
        ToastAction::Open { .. } => {
            crate::tray::show(&app);
            pressed(PressKind::Open);
        }
        ToastAction::Reply { to, text, .. } => {
            if text.trim().is_empty() {
                // Send with nothing typed: open the conversation instead.
                crate::tray::show(&app);
                pressed(PressKind::Open);
                return;
            }
            match reply(&app, &shared, id, &to, text.trim(), ReplyFrom::Typed).await {
                Reply::Stored(stored) => pressed_with(PressKind::Replied, Some(*stored)),
                Reply::Nowhere => draft(text),
                Reply::Repeated => {}
            }
        }
        // A suggested reply's button: its text, through exactly the same send as a typed reply
        // (same repeat guard, same "Sending…" row, same Sent / May have sent / Not sent note).
        ToastAction::Suggested { to, text, .. } => {
            if let Reply::Stored(stored) = reply(&app, &shared, id, &to, &text, ReplyFrom::Suggested).await {
                pressed_with(PressKind::Replied, Some(*stored));
            }
        }
        // To everyone in the group, on the phone's screen.
        ToastAction::ReplyAll { group, text, .. } => {
            let text = text.trim();
            if !first_reply(id, text) {
                return log::info!("ignored a repeated reply press (row {id})");
            }
            sending(&app, id, &name_for(id).unwrap_or_default());
            let sent = crate::groups::send::to_group(&app, group, text, Some(id)).await;
            match said_to_group(&app, id, "reply", Some(text), sent) {
                Some(ToGroup {
                    message, taken_back, ..
                }) if taken_back => draft(message.body),
                Some(sent) => pressed_with(PressKind::Replied, Some(sent.message)),
                None => draft(text.into()),
            }
        }
        ToastAction::DontSend { message } => crate::groups::send::dont(message),
        // The same stored text again, to the number or the group it was for.
        ToastAction::Retry { message, .. } => match shared.store.message(message).ok().flatten() {
            Some(m) if m.group_id.is_some() => {
                sending(&app, id, m.group_name.as_deref().unwrap_or_default());
                let sent = crate::groups::send::again(&app, m, Some(id)).await;
                match said_to_group(&app, id, "retry", None, sent) {
                    Some(ToGroup {
                        message, taken_back, ..
                    }) if taken_back => draft(message.body),
                    Some(sent) => pressed_with(PressKind::Replied, Some(sent.message)),
                    None => {}
                }
            }
            _ => {
                let sent = crate::map::service::retry_text(&shared, message).await;
                if let Some(stored) = said(&app, id, "retry", None, sent) {
                    pressed_with(PressKind::Replied, Some(stored));
                }
            }
        },
        ToastAction::Keep { text, .. } => draft(text),
        ToastAction::Read { .. } => pressed(PressKind::Read),
        ToastAction::Copy { code, .. } => match copy(&app, code.clone()).await {
            Ok(()) => {
                pressed(PressKind::Copied);
                let from = name_for(id).map(|who| format!(", from {who}")).unwrap_or_default();
                note(
                    &app,
                    Note {
                        id,
                        title: format!("{code} copied{from}"),
                        generic: "Code copied",
                        came: Came::Right,
                        ..Note::default()
                    },
                );
            }
            Err(e) => note(
                &app,
                Note {
                    id,
                    title: "Couldn't copy the code".into(),
                    generic: "Couldn't copy the code",
                    body: e,
                    ..Note::default()
                },
            ),
        },
        ToastAction::CallBack { .. } => {
            let who = name_for(id).unwrap_or_else(|| "them".into());
            let couldnt = |title: Option<String>, why: String, again: bool| {
                let title = title.unwrap_or_else(|| format!("Couldn't call {who}"));
                let again = again.then_some(ToastAction::CallBack { id });
                note(
                    &app,
                    Note {
                        id,
                        title,
                        generic: "Couldn't call back",
                        body: why,
                        again,
                        ..Note::default()
                    },
                );
            };
            let on_screen = std::sync::atomic::AtomicBool::new(false);
            let line = |text: &str, came| {
                note(
                    &app,
                    Note {
                        id,
                        title: text.into(),
                        generic: "Calling back",
                        came,
                        ..Note::default()
                    },
                );
            };
            let say = |text: &str| {
                on_screen.store(true, std::sync::atomic::Ordering::Relaxed);
                line(text, Came::Busy);
            };
            match crate::return_call::from_notification(&app, id, say).await {
                Ok(done) if done.calling => {
                    // In place of the one that said it was being done.
                    if on_screen.into_inner() {
                        line(&done.say, Came::Right);
                    }
                    pressed(PressKind::CalledBack);
                }
                Ok(done) => couldnt(done.title, done.say, false),
                // The button went with the row it was on. No use once the missed call is gone.
                Err(e) => {
                    let again = e != crate::return_call::GONE;
                    couldnt(None, e, again);
                }
            }
        }
        ToastAction::Clear { .. } => {
            match category().as_deref() {
                // Gone from tug (Clear history): nothing to act on, and the phone's notification
                // is no longer tied to this pop-up.
                None => return log::info!("clear pressed on row {id}, which Pickup no longer has; ignored"),
                // A ringing call's negative action is Decline: only its own button sends that.
                Some("incomingCall") => return log::warn!("clear pressed on ringing call row {id}; ignored"),
                Some(_) => {}
            }
            if let Err(e) = ble
                .request(|reply| Command::PerformAction {
                    id,
                    positive: false,
                    reply,
                })
                .await
            {
                note(
                    &app,
                    Note {
                        id,
                        title: "Couldn't clear it on your iPhone".into(),
                        generic: "Couldn't clear it on your iPhone",
                        body: e,
                        ..Note::default()
                    },
                );
            }
        }
    }
}

/// What became of a reply.
#[cfg(windows)]
enum Reply {
    /// The stored row, for the window. Sent or not, the conversation has it.
    Stored(Box<StoredMessage>),
    /// It wasn't even stored.
    Nowhere,
    /// The same press again.
    Repeated,
}

/// How a pop-up reply was written, for the log only (never the text itself).
#[cfg(windows)]
#[derive(Clone, Copy)]
enum ReplyFrom {
    Typed,
    Suggested,
}

#[cfg(windows)]
impl ReplyFrom {
    fn label(self) -> &'static str {
        match self {
            Self::Typed => "reply",
            Self::Suggested => "suggested reply",
        }
    }
}

/// Send `text` to `to` as a reply to pop-up `id`: a typed reply and a suggested one take this one
/// path, so both get the same repeat guard, the same honest follow-up and the same stored row.
#[cfg(windows)]
async fn reply(
    app: &AppHandle,
    shared: &crate::state::Shared,
    id: i64,
    to: &str,
    text: &str,
    from: ReplyFrom,
) -> Reply {
    let what = from.label();
    // A double-press must not text them twice: take the pop-up down and drop a repeat.
    if !first_reply(id, text) {
        log::info!("ignored a repeated {what} press (row {id})");
        return Reply::Repeated;
    }
    withdraw(app, id);
    // The group can have become known after the pop-up came.
    if crate::groups::popup_is_a_groups(&shared.store, id, to) {
        said(app, id, what, Some((to, text)), Err(crate::groups::NOT_TO_ONE.into()));
        return Reply::Nowhere;
    }
    // Saved and shown as "Sending…" before it's queued (#99); the stored row comes back so
    // the window can show it even if it missed the live event (#98).
    let sent = crate::map::service::send_text(shared, to, text).await;
    said(app, id, what, Some((to, text)), sent).map_or(Reply::Nowhere, |m| Reply::Stored(Box::new(m)))
}

/// The same for a text to a group, which says why it didn't go. Nothing about one that was taken back.
#[cfg(windows)]
fn said_to_group(
    app: &AppHandle,
    id: i64,
    what: &str,
    new: Option<&str>,
    sent: Result<ToGroup, String>,
) -> Option<ToGroup> {
    use crate::messages::Status;

    match sent {
        Ok(sent) if sent.taken_back => {
            change(app, |l| l.note_done(id));
            Some(sent)
        }
        Ok(sent) if sent.message.status == Status::Failed => {
            let who = name_for(id).or(sent.message.group_name.clone()).unwrap_or_default();
            let why = sent.why.as_deref().unwrap_or("Your iPhone didn't send that text.");
            log::info!("{what} from a pop-up not sent (row {id}, message {})", sent.message.id);
            note(
                app,
                Note {
                    id,
                    title: format!("Not sent to {who}"),
                    generic: "Not sent",
                    body: format!("{why} Your words are kept."),
                    again: Some(ToastAction::Retry {
                        id,
                        message: sent.message.id,
                    }),
                    ..Note::default()
                },
            );
            Some(sent)
        }
        Ok(sent) => {
            said(app, id, what, None, Ok(sent.message.clone()));
            Some(sent)
        }
        Err(e) => {
            said(app, id, what, new.map(|text| ("the group", text)), Err(e));
            None
        }
    }
}

/// What came of sending a text from a pop-up. `new` is who it was for and what it said, while that may be
/// stored nowhere yet.
#[cfg(windows)]
fn said(
    app: &AppHandle,
    id: i64,
    what: &str,
    new: Option<(&str, &str)>,
    sent: Result<StoredMessage, String>,
) -> Option<StoredMessage> {
    use crate::messages::Status;

    let to = || match (&sent, new) {
        (_, Some((to, _))) => to.to_string(),
        (Ok(stored), None) => stored.group_name.clone().unwrap_or(stored.address.clone()),
        (Err(_), None) => "them".into(),
    };
    let who = name_for(id).unwrap_or_else(to);
    let says = match &sent {
        // A send the phone refused is saved as failed (with Retry in the conversation), not
        // returned as an error: say so, and still hand the row to the window.
        Ok(stored) if stored.status == Status::Failed => Note {
            title: format!("Not sent to {who}"),
            generic: "Not sent",
            body: "Your iPhone didn't send that text. Your words are kept.".into(),
            again: Some(ToastAction::Retry { id, message: stored.id }),
            ..Note::default()
        },
        Ok(stored) if stored.status == Status::Unconfirmed => Note {
            title: format!("May have sent to {who}"),
            generic: "May have sent",
            body: match stored.group_id {
                // A second one would reach everyone twice.
                Some(_) => "Check your iPhone before you send it again.".into(),
                None => "Check your iPhone to be sure.".into(),
            },
            ..Note::default()
        },
        Ok(_) => Note {
            title: format!("Sent to {who}"),
            generic: "Sent",
            to: who,
            came: Came::Right,
            ..Note::default()
        },
        // Then the words are nowhere but here.
        Err(e) => Note {
            title: format!("Not sent to {who}"),
            generic: "Not sent",
            body: match new {
                Some((_, text)) => format!("{e}\n\u{201c}{text}\u{201d}"),
                None => e.clone(),
            },
            ..Note::default()
        },
    };
    match &sent {
        Ok(stored) => log::info!(
            "{what} from a pop-up (row {id}, message {}): {:?}",
            stored.id,
            stored.status
        ),
        Err(e) => log::info!("{what} from a pop-up not sent (row {id}): {e}"),
    }
    note(app, Note { id, ..says });
    sent.ok()
}

/// The clipboard wants the main (STA) thread. A code
/// goes the same private way as auto-copy (`commands::copy_code`): kept out of Win+V clipboard
/// history and cloud sync, and taken off again after a while if it's still there.
#[cfg(windows)]
async fn copy(app: &AppHandle, code: String) -> Result<(), String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let copied = code.clone();
    app.run_on_main_thread(move || {
        let _ = tx.send(crate::clipboard::set_text_private(&copied));
    })
    .map_err(|e| e.to_string())?;
    rx.await.map_err(|_| "The clipboard didn't answer".to_string())??;
    crate::code_fill::clear_later(code);
    Ok(())
}

/// A short follow-up about a notification. One per notification (a newer one replaces it), and the phone
/// clearing the notification doesn't take it back.
#[cfg(windows)]
pub fn note(app: &AppHandle, note: Note) {
    change(app, |l| {
        l.note(note, now_ms());
        true
    });
}

#[cfg(test)]
mod reply_tests {
    #[test]
    fn a_repeated_reply_press_is_dropped() {
        assert!(super::first_reply(9_001, "on my way"));
        assert!(
            !super::first_reply(9_001, "on my way"),
            "same reply again within a minute"
        );
        assert!(
            super::first_reply(9_001, "actually 5 min"),
            "a different reply still goes"
        );
        assert!(
            super::first_reply(9_002, "on my way"),
            "another notification is separate"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // One test: the remembered specs are global, and parallel tests would evict each other's.
    #[test]
    fn follow_ups_name_the_person_from_recent_specs() {
        remember(&ToastSpec {
            id: 77,
            name: " Zoe ".into(),
            ..Default::default()
        });
        assert_eq!(name_for(77).as_deref(), Some("Zoe"));
        remember(&ToastSpec {
            id: 78,
            name: "   ".into(),
            ..Default::default()
        });
        assert_eq!(name_for(78), None);
        assert_eq!(name_for(-1), None);

        for id in 1000..1000 + KEEP as i64 + 5 {
            remember(&ToastSpec {
                id,
                name: format!("p{id}"),
                ..Default::default()
            });
        }
        assert_eq!(name_for(1000), None);
        assert_eq!(
            name_for(1000 + KEEP as i64 + 4).as_deref(),
            Some(&*format!("p{}", 1000 + KEEP as i64 + 4))
        );
        assert!(SPECS.lock().unwrap().len() <= KEEP);
    }

    #[test]
    fn presses_reach_the_frontend_in_camel_case() {
        let json = serde_json::to_string(&ToastPressed {
            kind: PressKind::CalledBack,
            id: 5,
            message: None,
            text: None,
        })
        .unwrap();
        assert_eq!(json, r#"{"kind":"calledBack","id":5,"message":null,"text":null}"#);
    }

    /// A reply press carries the stored text in the same shape as the `message` event, so the
    /// window can add it to the conversation itself (`src/types/protocol.ts` `SmsMessage`).
    #[test]
    fn a_reply_press_carries_the_stored_message() {
        use crate::messages::{Direction, Status};
        let stored = StoredMessage {
            id: 12,
            source: "iphone-map".into(),
            direction: Direction::Out,
            address: "+13025550142".into(),
            contact_name: Some("Zoe".into()),
            body: "on my way".into(),
            sent_at: None,
            received_at: 1_791_300_000_000,
            status: Status::Accepted,
            msg_type: None,
            gap_before: false,
            edited: false,
            unsent: false,
            attachments: Vec::new(),
            unread_on_phone: false,
            group_id: None,
            group_name: None,
        };
        let json: serde_json::Value = serde_json::to_value(ToastPressed {
            kind: PressKind::Replied,
            id: 7,
            message: Some(stored),
            text: None,
        })
        .unwrap();
        assert_eq!(json["kind"], "replied");
        assert_eq!(json["id"], 7);
        let m = &json["message"];
        assert_eq!(m["id"], 12);
        assert_eq!(m["direction"], "out");
        assert_eq!(m["address"], "+13025550142");
        assert_eq!(m["contactName"], "Zoe");
        assert_eq!(m["receivedAt"], 1_791_300_000_000_i64);
        assert_eq!(m["status"], "accepted");
        assert!(m["sentAt"].is_null() && m["msgType"].is_null());
    }
}
