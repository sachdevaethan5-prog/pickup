//! Group texts. Over Bluetooth the iPhone hands over every text as if its sender had written to the
//! owner alone. Which ones came from a group only two things say:
//!
//! - The phone's own log, one line per text as it arrives ([`log`]). It names nobody: a sender and a
//!   conversation are numbers the phone made up, and a line is matched to a text by when it came and
//!   who sent it. Those numbers can change, so they're only ever learned and never a group's id.
//! - The phone's screen, when the owner has a group read there ([`from_screen`]).
//!
//! Either can come after the text, which moves then. A text neither tells about stays with its sender.
//! What it says is never a reason to call it a group's.

pub mod log;
pub mod send;
mod store;

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use serde::Serialize;
use tug_bridge::protocol::Conversation;

use crate::backup::clock::Resolver;
use crate::backup::import::{parse_iso_ms, phone_time};
use crate::map::address::normalize;
use crate::messages::StoredMessage;
use crate::state::{events, now_ms, Shared};
use crate::store::{clean_name, name_key, Result, Store};
use log::{Kind, Sighting};

/// How long a line of the log waits for its text.
const KEPT: i64 = 10 * 60_000;
/// Said by everything that would have sent a group's answer to one person.
pub const NOT_TO_ONE: &str =
    "That text was written in a group, so Pickup didn't send your answer to one person. Answer in the group, or start a new text to write to them alone.";

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Member {
    /// Their number or email, or only a name the phone showed.
    pub who: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TextGroup {
    pub id: i64,
    /// What it's called in Messages, once the owner or the phone's screen has said.
    pub name: Option<String>,
    /// That, or "Group with Dana; Robin" (as `StoredMessage::group_name`).
    pub title: String,
    /// Everyone Pickup has seen in it. There can be more.
    pub members: Vec<Member>,
}

/// The lines of the phone's log that came lately. Never on disk.
#[derive(Default)]
pub struct Seen(Mutex<Vec<Sighting>>);

impl Seen {
    fn add(&self, s: Sighting) {
        let mut seen = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        seen.retain(|o| o.seen > s.seen - KEPT);
        if !seen.iter().any(|o| o.same(&s)) {
            seen.push(s);
        }
    }

    pub fn clear(&self) {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).clear();
    }

    fn all(&self) -> Vec<Sighting> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

/// A line of the phone's log, and when the phone wrote it (Unix ms, UTC). Any line may be handed in:
/// one that isn't about a text is ignored.
///
/// For whoever reads the log. This is the only way in, and it never waits for anything.
pub fn from_log(shared: &Arc<Shared>, at: i64, line: &str) {
    let Some(sighting) = log::parse(at, line, now_ms()) else {
        return;
    };
    // So a text that stayed with its sender can be told from one the phone said nothing about.
    let kind = match sighting.kind {
        Kind::Direct => "one person's",
        Kind::Group(_) => "a group's",
        Kind::Unclear => "unclear",
    };
    ::log::info!("groups: the phone says a text is {kind}");
    shared.group_lines.add(sighting);
    look(shared, None);
    look_again(shared);
}

/// A text was just stored: as it is now that the log had its say. The caller shows it.
pub fn text_stored(shared: &Arc<Shared>, m: StoredMessage) -> StoredMessage {
    if shared.group_lines.all().is_empty() {
        return m;
    }
    look(shared, Some(m.id));
    look_again(shared);
    shared.store.message(m.id).ok().flatten().unwrap_or(m)
}

/// Once more when nothing else can come in between any longer.
fn look_again(shared: &Arc<Shared>) {
    let shared = shared.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(log::SETTLED as u64 + 1_000)).await;
        look(&shared, None);
    });
}

/// Put every text the log tells about where it belongs. `quiet` is one its caller shows itself.
fn look(shared: &Shared, quiet: Option<i64>) {
    let zone = shared.store.local_zone().resolver();
    match settle(&shared.store, &shared.group_lines.all(), zone, now_ms()) {
        Ok(moved) => tell(shared, moved.into_iter().filter(|m| Some(m.id) != quiet).collect()),
        Err(e) => ::log::warn!("groups: couldn't look for a text's group: {e}"),
    }
}

/// Tell the window about texts that moved, and what the groups are now.
pub fn tell(shared: &Shared, moved: Vec<StoredMessage>) {
    if let Ok(groups) = shared.store.text_groups() {
        shared.emit(events::TEXT_GROUPS, groups);
    }
    for m in moved {
        shared.emit(events::MESSAGE, m);
    }
}

/// The texts that moved.
fn settle(store: &Store, seen: &[Sighting], zone: Resolver, now: i64) -> Result<Vec<StoredMessage>> {
    if seen.is_empty() {
        return Ok(Vec::new());
    }
    let texts = store.texts_since(now - KEPT, zone)?;
    let mut moved = Vec::new();
    for found in log::pair(&texts, seen, &store.sender_keys()?, now) {
        if let Some(key) = &found.learned {
            store.learn_sender_key(key, &found.address)?;
        }
        let group = match &found.kind {
            Kind::Direct => None,
            Kind::Group(key) => Some(store.group_of_key(key, now)?),
            Kind::Unclear => continue,
        };
        if store.move_text(found.id, group)? {
            moved.push(found.id);
        }
    }
    if !moved.is_empty() {
        // Counts only: no names, numbers or words.
        ::log::info!("groups: {} texts moved", moved.len());
    }
    // As they are now that everyone in it is known: a group without a name is called by them.
    moved.iter().filter_map(|id| store.message(*id).transpose()).collect()
}

/// How long after the time above it on the phone's screen a text can have come: Messages writes a new
/// one after an hour at most.
const UNDER_ONE_TIME: i64 = 61 * 60_000;
/// The phone shows minutes.
const BEFORE: i64 = 90_000;

/// The owner had a group read on the phone's screen: who writes in it, and which texts filed under one
/// person belong to it. One moves only when that very text, from that very person, is there at that time,
/// and nothing else could be meant. Gives the group's id and the texts that moved.
pub fn from_screen(
    store: &Store,
    group: Option<i64>,
    c: &Conversation,
    zone: Resolver,
) -> Result<(i64, Vec<StoredMessage>)> {
    let group = match group {
        Some(group) => group,
        None => match store.groups_named(&c.with)?[..] {
            [only] => only,
            _ => store.new_group(Some(&c.with), now_ms())?,
        },
    };
    let contacts = store.contacts()?;
    let addresses = |name: &str| -> Vec<String> {
        let named = contacts.iter().filter(|c| name_key(&c.name) == name_key(name));
        let mut all: Vec<String> = named.map(|c| c.address.clone()).collect();
        if all.is_empty() && crate::phone_link::is_plain_number(&normalize(name)) {
            all.push(normalize(name));
        }
        all
    };
    let said = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut moved = Vec::new();
    let theirs = || c.texts.iter().filter(|t| t.from != "You" && t.from != "unclear");
    for t in theirs() {
        let from = addresses(&t.from);
        match &from[..] {
            [only] => store.add_member(group, only)?,
            _ => store.add_member(group, &t.from)?,
        }
        let Some((at, _)) = parse_iso_ms(&t.time) else {
            continue;
        };
        let body = said(&t.text);
        let twice = theirs().filter(|o| o.from == t.from && said(&o.text) == body).count() > 1;
        if body.is_empty() || twice {
            continue;
        }
        let mut same = Vec::new();
        for m in store.texts_of(&from)? {
            let came = phone_time(m.sent_at.as_deref(), zone).unwrap_or(m.received_at);
            if (at - BEFORE..=at + UNDER_ONE_TIME).contains(&came) && said(&m.body) == body {
                same.push(m);
            }
        }
        if let [only] = &same[..] {
            if only.group_id.is_none() && store.move_text(only.id, Some(group))? {
                moved.push(only.id);
            }
        }
    }
    let moved = moved.iter().filter_map(|id| store.message(*id).transpose());
    Ok((group, moved.collect::<Result<_>>()?))
}

/// The owner names a group ([`Store::name_group`]).
pub fn name(shared: &Shared, group: i64, name: &str, together: bool) -> std::result::Result<Option<i64>, String> {
    if clean_name(name).is_empty() {
        return Err("Type the name the group has in Messages".into());
    }
    let oops = |e: rusqlite::Error| e.to_string();
    let texts = shared.store.group_messages(group, 5_000).map_err(oops)?;
    let id = shared.store.name_group(group, name, together).map_err(oops)?;
    // Only one that became another's: the window has the rest, and takes the name from the list.
    let moved = texts.iter().filter(|_| id.is_some_and(|id| id != group));
    let moved = moved
        .filter_map(|m| shared.store.message(m.id).ok().flatten())
        .collect();
    tell(shared, moved);
    Ok(id)
}

/// Whether answering this very text would send a group's answer to one person.
pub fn is_in_a_group(store: &Store, message: i64) -> bool {
    store
        .message(message)
        .ok()
        .flatten()
        .is_some_and(|m| m.group_id.is_some())
}

/// Pop-ups for texts have the text's id plus this (`TEXT_ID_BASE` in lib/textNotices.ts), and the ones
/// for the phone's notifications have the notification's.
const TEXT_POPUPS: i64 = 1_000_000_000;

/// Whether an answer typed in that pop-up would go to one person though a group is what they'd answer.
pub fn popup_is_a_groups(store: &Store, popup: i64, to: &str) -> bool {
    if popup >= TEXT_POPUPS {
        return is_in_a_group(store, popup - TEXT_POPUPS);
    }
    let Ok(Some(n)) = store.get(popup, None) else {
        return false;
    };
    let near = |m: &StoredMessage| (m.received_at - n.received_at).abs() < KEPT && m.body.trim() == n.message.trim();
    let theirs = store.texts_of(&[normalize(to)]).unwrap_or_default();
    theirs.iter().any(|m| m.group_id.is_some() && near(m))
}

#[cfg(test)]
mod tests;
