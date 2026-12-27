//! The owner's own text to a group, sent in Messages on the phone's screen: Bluetooth only knows how to
//! send to one person. Only their click on Send in Pickup gets here (`groups::send`). No AI tool can.
//!
//! It goes to that group or nowhere. The conversation must have the group's name in its header at every
//! step, and show a text Pickup has from that group, so another one with the same name isn't enough.

use std::time::Duration;

use super::messages::{self, by_messages, fold, in_the_way, is_messages, message_box, place, tap, Asked, Place};
use super::screen::{Item, Screen};
use super::{Act, Phone, Step, Trouble};
use crate::backup::clock::Resolver;

/// How often to look for what the last step should have brought.
const LOOKS: usize = 8;
const PAUSE: Duration = Duration::from_millis(if cfg!(test) { 0 } else { 400 });
/// How many of the texts on the screen are looked at for one that Pickup has too.
const NEWEST: usize = 8;

pub struct Group {
    /// As it's called in Messages.
    pub name: String,
    /// What others wrote in it lately, as Pickup has it.
    pub said: Vec<String>,
    /// Everyone in the contacts.
    pub people: Vec<String>,
    pub now: i64,
    pub zone: Resolver,
}

/// How it went, with a sentence for the owner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Went {
    Sent,
    /// Send was pressed, and the phone didn't show what came of it.
    Unsure(String),
    Not(String),
    /// Nobody unlocked the phone, and nothing was written on it.
    Locked,
    /// The owner took it back, before anything was written on the phone.
    TakenBack,
}

/// It ended before the text was on the phone.
fn before(t: Trouble) -> Went {
    match t {
        Trouble::CalledOff => Went::TakenBack,
        Trouble::Locked | Trouble::AppLocked(_) => Went::Locked,
        t => Went::Not(t.to_string()),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    /// Put the text in the message box.
    Write,
    /// It's written: press Send once it's all there.
    Written,
    /// Send was pressed.
    Pressed,
    Gone,
}

/// Words the phone may have written a little differently: other quotes, a capital letter.
fn same_words(a: &str, b: &str) -> bool {
    let plain = |s: &str| {
        fold(s)
            .replace(['\u{2018}', '\u{2019}'], "'")
            .replace(['\u{201c}', '\u{201d}'], "\"")
            .replace('\u{2026}', "...")
    };
    plain(a) == plain(b)
}

/// What's written in the message box, if anything.
fn written(field: &Item) -> Option<&str> {
    let v = field.value.as_deref()?.trim();
    (!v.is_empty() && !by_messages(v) && fold(v) != "message" && fold(v) != fold(&field.label)).then_some(v)
}

/// The header is this group's, to the letter. "Bakery crew, 5 people" is too, "Bakery crew, old" isn't.
fn is_its_header(title: &str, name: &str) -> bool {
    let (title, name) = (fold(title), fold(name));
    let rest = title.strip_prefix(&name);
    !name.is_empty()
        && rest.is_some_and(|r| {
            let more = r.strip_prefix(", ").and_then(|r| r.chars().next());
            r.is_empty() || more.is_some_and(|c| c.is_ascii_digit())
        })
}

fn stop<T>(why: &str) -> Result<T, Trouble> {
    Err(Trouble::Says(why.into()))
}

/// What to do about this screen, and how far that gets. Nothing means look again.
fn next(s: &Screen, stage: Stage, name: &str, text: &str) -> Result<Option<(Option<Act>, Stage)>, Trouble> {
    if let Some(what) = in_the_way(s) {
        return stop(&format!("There's {what} on your iPhone."));
    }
    if !is_messages(s) {
        return Ok(None);
    }
    let Place::Conversation { titles, .. } = place(s) else {
        return Ok(None);
    };
    let Some(field) = message_box(s).filter(|_| titles.iter().any(|t| is_its_header(t, name))) else {
        return Ok(None);
    };
    let there = written(field);
    let ours = there.is_some_and(|t| same_words(t, text));
    Ok(match stage {
        Stage::Write if ours => Some((None, Stage::Written)),
        Stage::Write if there.is_some() => {
            return stop("There's something else in the message box on your iPhone. Send or delete that first.")
        }
        Stage::Write if field.focused => Some((Some(Act::Type(text.into())), Stage::Written)),
        Stage::Write => Some((Some(tap(field, s)?), Stage::Write)),
        Stage::Written if ours => {
            let beside = |i: &&Item| {
                let (_, y) = i.frame.center();
                let near = (field.frame.y - 20.0..=field.frame.y + field.frame.h + 20.0).contains(&y);
                i.is_button() && i.enabled && near && fold(&i.label) == "send"
            };
            match s.items.iter().filter(beside).collect::<Vec<_>>()[..] {
                [send] => Some((Some(tap(send, s)?), Stage::Pressed)),
                _ => None,
            }
        }
        Stage::Pressed if there.is_none() => Some((None, Stage::Gone)),
        _ => None,
    })
}

pub async fn send(phone: &impl Phone, group: &Group, text: &str) -> Went {
    let name = &group.name;
    if group.people.iter().any(|p| messages::same_name(p, name)) {
        return Went::Not(format!(
            "There's also a person called {name} in your contacts, so Pickup can't be sure to answer the group."
        ));
    }
    let asked = Asked {
        with: name.clone(),
        number: None,
        shared: false,
        since: None,
        limit: NEWEST,
        people: group.people.clone(),
        now: group.now,
        zone: group.zone,
        photos: false,
        known: Vec::new(),
    };
    let open = match messages::read(phone, &asked, || Ok(())).await {
        Ok(open) => open,
        Err(t) => return before(t),
    };
    let theirs = |t: &&tug_bridge::protocol::ConversationText| t.from != "You";
    let known = |t: &str| group.said.iter().any(|s| !fold(s).is_empty() && same_words(s, t));
    if !open.texts.iter().filter(theirs).any(|t| known(&t.text)) {
        return Went::Not(format!(
            "{name} on your iPhone doesn't show the texts Pickup has from that group, so it may be another one."
        ));
    }
    // Asked for without the emoji it has on the phone.
    let name = &open.with;
    let (mut stage, mut looks) = (Stage::Write, 0);
    loop {
        let mut far = stage;
        let step = phone.step(|s| {
            let Some((act, to)) = next(s, stage, name, text)? else {
                return Ok(Step::default());
            };
            far = to;
            Ok(Step {
                slow: act.is_some(),
                act,
                picture: false,
            })
        });
        let step = step.await;
        looks = if far == stage { looks + 1 } else { 0 };
        let pressed = far == Stage::Pressed;
        let began = stage != Stage::Write || far != Stage::Write;
        stage = far;
        let why = match step {
            Ok(_) if stage == Stage::Gone => return Went::Sent,
            Ok(_) if looks <= LOOKS => {
                tokio::time::sleep(PAUSE).await;
                continue;
            }
            // The phone was slow to say so, and it may be there: the next look tells.
            Err(Trouble::Unsure) if stage == Stage::Written && looks <= LOOKS => continue,
            Ok(_) => "Messages on your iPhone isn't showing what Pickup expected.".to_string(),
            Err(t) if !began => return before(t),
            Err(t) => t.to_string(),
        };
        return match (pressed, began) {
            (true, _) => Went::Unsure(why),
            (_, true) => Went::Not(format!(
                "{why} Your text may still be in the message box there, not sent."
            )),
            _ => Went::Not(why),
        };
    }
}

#[cfg(test)]
mod tests;
