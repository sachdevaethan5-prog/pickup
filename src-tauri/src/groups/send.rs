//! The owner's answer to a group: on the phone's screen ([`to_group`]), or not at all. Only their click
//! on Send in Pickup's window gets here. The AI tools' side has no way to.

use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Manager};

use crate::commands::AppState;
use crate::messages::{Direction, Status, StoredMessage};
use crate::phone_link::to_group::{self, Went};
use crate::phone_link::waiting::{self, Patient};
use crate::phone_link::{messages, Phone, Trouble};
use crate::state::{events, now_ms, Shared};
use crate::store::Store;
use crate::toast::list::ToSend;

/// The most it may take, without the time to unlock the phone.
const MOST: Duration = Duration::from_secs(90);
/// How many of the group's newest texts it can be known by.
const KNOWN_BY: u32 = 30;

/// And how many are read there to see who writes in it.
const READ: usize = 60;

const NO_SCREEN: &str = "Pickup can only answer a group on your iPhone's screen. Set that up in Settings › AI tools, or answer on your iPhone.";
const NO_NAME: &str = "Give this group the name it has in Messages first, so Pickup can find it on your iPhone.";
const LOCKED: &str = "Unlock your iPhone, then look again.";
const BUSY: &str = "Pickup is still sending to a group. Give it a moment.";

/// How a text to a group went.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToGroup {
    pub message: StoredMessage,
    /// Why it didn't go, or that nobody can tell.
    pub why: Option<String>,
    /// Because nobody unlocked the phone.
    pub locked: bool,
    /// The owner took it back: it isn't in Pickup any more.
    pub taken_back: bool,
}

/// How far one is while it's on its way, for the window ([`events::GROUP_SENDING`]).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Going {
    /// The text's id.
    id: i64,
    now: Now,
    /// What the owner has to do on the phone, while it waits for that.
    says: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
enum Now {
    Going,
    Waiting,
    /// It didn't go: the phone stayed locked.
    Locked,
    TakenBack,
}

/// The text the owner doesn't want sent after all ([`dont`]).
static TAKEN_BACK: AtomicI64 = AtomicI64::new(0);

/// One at a time: they'd be on the phone's screen together.
struct Turn;
static SENDING: AtomicBool = AtomicBool::new(false);

impl Turn {
    fn take() -> Result<Turn, String> {
        match SENDING.swap(true, Ordering::SeqCst) {
            true => Err(BUSY.into()),
            false => Ok(Turn),
        }
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        SENDING.store(false, Ordering::SeqCst);
    }
}

/// What the group is known by on the phone.
fn known_as(store: &Store, group: i64) -> Result<to_group::Group, String> {
    let oops = |e: rusqlite::Error| e.to_string();
    let groups = store.text_groups().map_err(oops)?;
    let this = groups.into_iter().find(|g| g.id == group);
    let name = this
        .ok_or("That group isn't in Pickup any more.")?
        .name
        .ok_or(NO_NAME)?;
    let texts = store.group_messages(group, KNOWN_BY).map_err(oops)?;
    Ok(to_group::Group {
        name,
        said: texts
            .into_iter()
            .filter(|m| m.direction == Direction::In)
            .map(|m| m.body)
            .collect(),
        people: store.contacts().map_err(oops)?.into_iter().map(|c| c.name).collect(),
        now: now_ms(),
        zone: store.local_zone().resolver(),
    })
}

/// Send it. Like `map::service::send_text`: the stored text comes back even when it didn't go, and an
/// error means nothing was saved. `popup` is the one on the desktop it was typed in.
pub async fn to_group(app: &AppHandle, group: i64, text: &str, popup: Option<i64>) -> Result<ToGroup, String> {
    let _turn = Turn::take()?;
    let text = text.trim();
    if text.is_empty() {
        return Err("Type a message first".into());
    }
    let state = app.state::<AppState>();
    if !state.phone.ready() {
        return Err(NO_SCREEN.into());
    }
    let known = known_as(&state.shared.store, group)?;
    let pending = state.shared.store.insert_to_group(group, text, now_ms());
    on_the_phone(app, &known, pending.map_err(|e| e.to_string())?, popup).await
}

/// Once more, for one that didn't go: the same text, to the same group.
pub async fn again(app: &AppHandle, m: StoredMessage, popup: Option<i64>) -> Result<ToGroup, String> {
    let _turn = Turn::take()?;
    let state = app.state::<AppState>();
    if !state.phone.ready() {
        return Err(NO_SCREEN.into());
    }
    let known = known_as(&state.shared.store, m.group_id.ok_or("That text isn't a group's")?)?;
    let pending = state.shared.store.retry_outgoing(m.id, now_ms());
    let pending = pending
        .map_err(|e| e.to_string())?
        .ok_or("That message is already being sent")?;
    on_the_phone(app, &known, pending, popup).await
}

/// The owner's "Don't send", for the text that waits for them to unlock the phone. Once it's on its way
/// there this does nothing.
pub fn dont(message: i64) {
    TAKEN_BACK.store(message, Ordering::SeqCst);
}

/// Read the group on the phone's screen, for who is in it and which texts are its (`from_screen`). The
/// owner's click: nothing there is touched but the way to it. How many people are new.
pub async fn read(app: &AppHandle, group: i64) -> Result<usize, String> {
    let _turn = Turn::take()?;
    let state = app.state::<AppState>();
    if !state.phone.ready() {
        return Err("Pickup looks at your iPhone's screen for that. Set it up in Settings › AI tools.".into());
    }
    let store = &state.shared.store;
    let known = known_as(store, group)?;
    let people = || {
        let groups = store.text_groups().map_err(|e| e.to_string())?;
        Ok::<_, String>(groups.iter().find(|g| g.id == group).map_or(0, |g| g.members.len()))
    };
    let before = people()?;
    let asked = messages::Asked {
        with: known.name,
        number: None,
        shared: false,
        since: None,
        limit: READ,
        people: known.people,
        now: known.now,
        zone: known.zone,
        photos: false,
        known: Vec::new(),
    };
    let _hold = state.phone.hold();
    state.phone.clicked().await;
    let phone = Patient::new(&state.phone, || Ok(()), waiting::owner(app, &["main"]));
    let read = messages::read(&phone, &asked, || Ok(())).await.map_err(|t| match t {
        Trouble::Locked | Trouble::AppLocked(_) => LOCKED.into(),
        t => t.to_string(),
    })?;
    let (_, moved) =
        super::from_screen(store, Some(group), &read, store.local_zone().resolver()).map_err(|e| e.to_string())?;
    super::tell(&state.shared, moved);
    Ok(people()?.saturating_sub(before))
}

async fn on_the_phone(
    app: &AppHandle,
    known: &to_group::Group,
    m: StoredMessage,
    popup: Option<i64>,
) -> Result<ToGroup, String> {
    let state = app.state::<AppState>();
    // One that was deleted may have had this id.
    TAKEN_BACK.store(0, Ordering::SeqCst);
    let going = |now: Now, says: Option<String>| {
        let id = m.id;
        state.shared.emit(events::GROUP_SENDING, Going { id, now, says });
    };
    going(Now::Going, None);
    state.shared.emit(events::MESSAGE, m.clone());
    let began = Instant::now();
    let _hold = state.phone.hold();
    state.phone.clicked().await;
    let may = || match TAKEN_BACK.load(Ordering::SeqCst) == m.id {
        true => Err(Trouble::CalledOff),
        false => Ok(()),
    };
    let tell = |text: Option<String>| {
        going(if text.is_some() { Now::Waiting } else { Now::Going }, text.clone());
        let to_send = m.group_id.map(|group| ToSend {
            to: known.name.clone(),
            group,
            message: m.id,
        });
        // The conversation says it under the text itself, so the pop-up only shows while that isn't open
        // in front. Never the notch in Pickup's window: it would be there twice.
        crate::toast::waiting_for(app, text.as_deref(), to_send);
        if let Some(popup) = popup.filter(|_| text.is_none()) {
            crate::toast::sending(app, popup, &known.name);
        }
    };
    let went = {
        let phone = Patient::new(&state.phone, may, tell);
        let went = tokio::time::timeout(MOST + waiting::MOST, to_group::send(&phone, known, &m.body))
            .await
            .unwrap_or_else(|_| Went::Unsure("That took too long.".into()));
        let took = began.elapsed().saturating_sub(phone.waited()).as_secs_f32();
        // Never the group, nor what it said.
        log::info!("groups: message {} took {took:.1} s on the phone's screen", m.id);
        went
    };
    match went {
        Went::Locked => going(Now::Locked, None),
        Went::TakenBack => going(Now::TakenBack, None),
        _ => {}
    }
    settled(&state.shared, &m, went)
}

/// Keep how it went, and show it.
fn settled(shared: &Shared, m: &StoredMessage, went: Went) -> Result<ToGroup, String> {
    let locked = went == Went::Locked;
    let (status, why) = match went {
        Went::Sent => (Status::Accepted, None),
        Went::Unsure(why) => (
            Status::Unconfirmed,
            Some(format!("{why} Your text may have been sent. Check your iPhone.")),
        ),
        Went::Not(why) => (Status::Failed, Some(why)),
        Went::Locked => (Status::Failed, Some("Your iPhone stayed locked.".into())),
        Went::TakenBack => {
            log::info!("groups: message {} taken back", m.id);
            shared.store.take_back(m.id).map_err(|e| e.to_string())?;
            return Ok(ToGroup {
                message: m.clone(),
                why: None,
                locked,
                taken_back: true,
            });
        }
    };
    log::info!("groups: message {}: {}", m.id, status.as_str());
    let stored = shared.store.set_outgoing_status(m.id, status, None);
    let stored = stored.map_err(|e| e.to_string())?;
    shared.emit(events::MESSAGE, stored.clone());
    Ok(ToGroup {
        message: stored,
        why,
        locked,
        taken_back: false,
    })
}
