//! What is up on the desktop besides calls, for how long, and in which order. No window here: `desktop`
//! tells it how much time went by and what the person is doing, and shows what's left.
//!
//! A row is up for a few seconds, and texts from one person share one. Three fit, one under a call, and the
//! rest are a number. While the mouse is on them nothing moves and no time counts. What came while nobody
//! was at the PC, or under a full-screen program, waits and comes as one line. A row with a half-written
//! reply stays until that is sent, emptied or closed, whatever else happens.

use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::spec::{clip, ToastAction, ToastKind, ToastSpec, BODY_MAX, NAME_MAX, TITLE_MAX};
use crate::phone_link::waiting::MOST as WAITING_STAYS;

const ROW_STAYS: Duration = Duration::from_secs(7);
const CODE_STAYS: Duration = Duration::from_secs(30);
/// From the first move back at the PC, or the end of the full screen.
const CAUGHT_STAYS: Duration = Duration::from_secs(20);
const FAILED_STAYS: Duration = Duration::from_secs(12);
const LINE_STAYS: Duration = Duration::from_secs(4);
/// Something on the way. What became of it takes its place sooner.
const BUSY_STAYS: Duration = Duration::from_secs(30);
/// After the mouse was on them they're up this long at least.
const AFTER_THE_MOUSE: Duration = Duration::from_secs(3);
/// The mouse or the keyboard was used just now. More than the time between two looks.
const JUST_NOW: Duration = Duration::from_secs(1);
const ROWS: usize = 3;
const TEXTS_SHOWN: usize = 3;
/// What a press on the footer is about: `Open` is "2 more", `Dismiss` is "Close all".
pub const FOOTER: u64 = 0;
/// A press with this shows the Feed. `FOCUS_TOAST_ID` in `src/stores/tug.ts`.
const FEED: i64 = 2_000_000_004;

/// What came of a press ("Sent to Dana"), about notification `id`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Note {
    pub id: i64,
    pub title: String,
    /// What it says instead while the screen is shared: no name, no text.
    pub generic: &'static str,
    pub body: String,
    /// Whose name is in the title: a long one is cut there, and not the end.
    pub to: String,
    pub came: Came,
    /// The button for another try.
    pub again: Option<ToastAction>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Came {
    /// Not what was asked for: a row, with why.
    #[default]
    Wrong,
    /// It worked: a plain line.
    Right,
    /// It's on its way.
    Busy,
}

/// The text to a group that goes once the phone is unlocked.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ToSend {
    pub to: String,
    pub group: i64,
    pub message: i64,
}

/// Why nothing but calls and sign-ins shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// Nobody is at the PC, or it's locked.
    Away,
    FullScreen,
}

#[derive(Debug)]
enum Says {
    /// One, or the texts from one person, oldest first.
    Popups(Vec<ToastSpec>),
    /// What waited until there was someone to see it.
    Caught(Why, Vec<ToastSpec>),
    Note(Note),
    /// What the owner has to do on the phone right now, and what for. It's taken away when that's done.
    Waiting(String, Option<ToSend>),
}

#[derive(Debug)]
struct Item {
    key: u64,
    says: Says,
    came: i64,
    left: Duration,
    /// There's a half-written reply in it.
    typing: bool,
    /// The phone cleared it meanwhile.
    gone: bool,
    /// It hasn't been on the screen yet.
    fresh: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum What {
    /// Texts from someone.
    Message,
    #[default]
    App,
    MissedCall,
    Code,
    Info,
    Battery,
    /// Several things in one line of words.
    Summary,
    Waiting,
    Failed,
    /// Only a line, with nothing to press.
    Line,
    /// The same, with something on its way.
    Busy,
}

/// One as its page draws it: only what may be seen, and which buttons there are. What they act on (an
/// address, say) stays here. Mirrored in `src/types/protocol.ts`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Card {
    pub key: u64,
    pub what: What,
    /// The person, the app, or what it says.
    pub title: String,
    /// An app's own title, who a code is from, or the name in a line's `title`.
    pub name: String,
    /// What it says. For texts from one person their last ones, oldest first.
    pub lines: Vec<String>,
    /// How many texts it stands for.
    pub count: usize,
    /// "Reminder", on one the person set.
    pub tag: String,
    /// For its icon.
    pub app_id: String,
    pub came: i64,
    pub code: Option<String>,
    pub reply: bool,
    pub replies: Vec<String>,
    /// The number is picked in Pickup.
    pub open: bool,
    pub mark_read: bool,
    pub call_back: bool,
    pub clear: bool,
    /// With a button for another try, of the call if it's `call_back` too.
    pub again: bool,
    /// The two people on a group's picture. Empty for anything else.
    pub faces: Vec<String>,
    /// Who wrote each of `lines`, in a group.
    pub by: Vec<String>,
    /// With "Don't send", for a text that waits.
    pub dont: bool,
}

/// What was pressed. The page says no more than this, and for a reply what was typed.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "press", rename_all = "camelCase")]
pub enum Press {
    Open,
    Reply {
        text: String,
    },
    Suggested {
        index: usize,
    },
    Read,
    Copy,
    CallBack,
    Clear,
    Again,
    DontSend,
    /// Only close it here. `text`: what was typed in its reply box and not sent.
    Dismiss {
        #[serde(default)]
        text: Option<String>,
    },
}

/// It isn't there, or it has no such button.
#[derive(Debug, PartialEq, Eq)]
pub struct NotThere;

/// What the ones that just came want.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Fresh {
    pub sound: bool,
    /// A call or a code, for the plain Windows pop-up if the window can't open.
    pub urgent: Vec<ToastSpec>,
}

/// What the person is doing.
#[derive(Debug, Clone, Copy)]
pub struct Around {
    pub held: Option<Why>,
    /// Since the last use of the mouse or keyboard.
    pub idle: Duration,
    /// The mouse or the keyboard is in the window.
    pub in_it: bool,
    /// The window is on the screen. It may still be loading.
    pub up: bool,
}

#[derive(Debug, Default)]
pub struct List {
    items: Vec<Item>,
    /// They went after their time without anyone touching the PC meanwhile. If it turns out that nobody was
    /// there, they waited like the ones that came later.
    unseen: Vec<Item>,
    held: Option<Why>,
    /// The mouse is on them, so these are the rows there are.
    pin: Option<Vec<u64>>,
    /// There's a call above them.
    under_a_call: bool,
    /// The group whose conversation is open in Pickup's window, in front: that says itself what its text
    /// waits for.
    reading: Option<i64>,
    last_key: u64,
}

impl List {
    /// Nothing is up, or waits to be.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// And nothing has to be thought of any more.
    pub fn is_done(&self) -> bool {
        self.items.is_empty() && self.unseen.is_empty()
    }

    /// Whether they wait for someone to see them.
    pub fn held(&self) -> bool {
        self.held.is_some()
    }

    pub fn under_a_call(&mut self, yes: bool) {
        self.under_a_call = yes;
    }

    pub fn reading(&mut self, group: Option<i64>) {
        self.reading = group;
    }

    /// Whether there's anything to be seen.
    pub fn shows(&self) -> bool {
        self.items.iter().any(|i| i.says.is_line() || self.is_row(i))
    }

    fn is_row(&self, i: &Item) -> bool {
        let said_there = match &i.says {
            Says::Waiting(_, Some(to)) => self.reading == Some(to.group),
            _ => false,
        };
        !i.says.is_line() && !said_there
    }

    pub fn popup(&mut self, spec: ToastSpec, now: i64) {
        let has = |i: &Item| i.specs().iter().any(|s| s.id == spec.id);
        let at = self.items.iter().position(has);
        let at = at.or_else(|| self.items.iter().position(|i| i.joins(&spec)));
        let Some(i) = at.map(|at| &mut self.items[at]) else {
            return self.add(Says::Popups(vec![spec]), now);
        };
        if let Says::Popups(specs) | Says::Caught(_, specs) = &mut i.says {
            specs.retain(|s| s.id != spec.id);
            specs.push(spec);
        }
        (i.came, i.gone, i.fresh, i.left) = (now, false, true, i.says.stays());
    }

    pub fn note(&mut self, note: Note, now: i64) {
        self.items
            .retain(|i| !matches!(&i.says, Says::Note(n) if n.id == note.id));
        self.add(Says::Note(note), now);
    }

    /// There's nothing to say about it after all.
    pub fn note_done(&mut self, id: i64) -> bool {
        let before = self.items.len();
        self.items.retain(|i| !matches!(&i.says, Says::Note(n) if n.id == id));
        before != self.items.len()
    }

    /// The next one takes the place of the one before.
    pub fn waiting(&mut self, text: String, to_send: Option<ToSend>, now: i64) {
        self.waiting_done();
        if to_send.is_some() {
            // It isn't being sent while it waits.
            self.items.retain(|i| i.says.what() != What::Busy);
        }
        self.add(Says::Waiting(text, to_send), now);
    }

    pub fn waiting_done(&mut self) -> bool {
        let before = self.items.len();
        self.items.retain(|i| !matches!(i.says, Says::Waiting(..)));
        before != self.items.len()
    }

    fn add(&mut self, says: Says, now: i64) {
        // One line at a time.
        if says.is_line() {
            self.items.retain(|i| !i.says.is_line());
        }
        self.last_key += 1;
        self.items.push(Item {
            key: self.last_key,
            left: says.stays(),
            says,
            came: now,
            typing: false,
            gone: false,
            fresh: true,
        });
    }

    /// Whether the mouse or the keyboard is in the window, and if that changed what's to be seen.
    pub fn point(&mut self, in_it: bool) -> bool {
        match (in_it, self.pin.is_some()) {
            (true, false) => self.pin = Some(self.rows()),
            (false, true) => {
                self.pin = None;
                for i in &mut self.items {
                    i.left = i.left.max(AFTER_THE_MOUSE);
                }
                return true;
            }
            _ => {}
        }
        false
    }

    /// Time went by. Whether anything changed with that.
    pub fn tick(&mut self, passed: Duration, now: i64, around: Around) -> bool {
        let mut changed = self.point(around.in_it);
        if around.idle < JUST_NOW {
            self.unseen.clear();
        }
        match (self.held, around.held) {
            (None, Some(Why::Away)) => {
                for i in &mut self.unseen {
                    i.left = i.says.stays();
                }
                self.items.splice(0..0, self.unseen.drain(..));
            }
            (Some(why), None) => {
                self.catch_up(why, now);
                changed = true;
            }
            _ => {}
        }
        self.held = around.held;
        let held = around.held.is_some();
        let before = self.items.len();
        for mut i in std::mem::take(&mut self.items) {
            let waits_for_nobody = matches!(i.says, Says::Waiting(..)) || (held && i.says.is_line());
            if waits_for_nobody || (around.up && !(held || around.in_it || i.typing)) {
                i.left = i.left.saturating_sub(passed);
            }
            let since = Duration::from_millis(u64::try_from(now - i.came).unwrap_or(0));
            if i.typing || !i.left.is_zero() {
                self.items.push(i);
            } else if matches!(i.says, Says::Popups(_)) && !i.says.is_line() && since < around.idle {
                self.unseen.push(i);
            }
        }
        changed |= before != self.items.len();
        if self.is_done() {
            self.held = None;
        }
        changed
    }

    /// There's someone again. One thing shows as itself, more than one as a line.
    fn catch_up(&mut self, why: Why, now: i64) {
        let waited = |i: &Item| {
            let news = matches!(i.says, Says::Popups(_) | Says::Caught(..)) && i.says.what() != What::Line;
            let ours = matches!(i.specs(), [s] if s.is_ours());
            // Before the full screen it was there to be seen.
            news && !ours && !i.typing && (why == Why::Away || i.fresh)
        };
        for i in &mut self.items {
            if !i.says.is_line() {
                i.left = i.left.max(CAUGHT_STAYS);
            }
        }
        if self.items.iter().filter(|i| waited(i)).count() < 2 {
            return;
        }
        let (waited, rest) = std::mem::take(&mut self.items).into_iter().partition(waited);
        self.items = rest;
        let waited: Vec<Item> = waited;
        let fresh = waited.iter().any(|i| i.fresh);
        let specs = waited.into_iter().flat_map(|i| i.says.into_specs()).collect();
        self.add(Says::Caught(why, specs), now);
        if let Some(i) = self.items.last_mut() {
            i.fresh = fresh;
        }
    }

    /// The phone cleared notification `id`. What was said about it afterwards stays.
    pub fn withdraw(&mut self, id: i64) -> bool {
        let mut changed = false;
        for list in [&mut self.items, &mut self.unseen] {
            list.retain_mut(|i| {
                let (Says::Popups(specs) | Says::Caught(_, specs)) = &mut i.says else {
                    return true;
                };
                let Some(at) = specs.iter().position(|s| s.id == id) else {
                    return true;
                };
                changed = true;
                if specs.len() > 1 {
                    specs.remove(at);
                    return true;
                }
                i.gone = true;
                i.typing
            });
        }
        changed
    }

    pub fn clear(&mut self) {
        self.items.clear();
        self.unseen.clear();
    }

    /// Its reply box has something in it, or it's empty again. Whether one went with that.
    pub fn typing(&mut self, key: u64, on: bool) -> bool {
        let Some(at) = self.items.iter().position(|i| i.key == key) else {
            return false;
        };
        let i = &mut self.items[at];
        i.typing = on;
        i.left = i.says.stays();
        let goes = i.gone && !on;
        if goes {
            self.items.remove(at);
        }
        goes
    }

    /// The rows there's room for: the newest, or the ones under the mouse. One with a half-written reply is
    /// never the one to go.
    fn rows(&self) -> Vec<u64> {
        let rows: Vec<&Item> = self.items.iter().filter(|i| self.is_row(i)).collect();
        let most = if self.under_a_call { 1 } else { ROWS };
        let there = |k: &u64| rows.iter().any(|i| i.key == *k);
        let pinned: Vec<u64> = self.pin.iter().flatten().copied().filter(there).collect();
        let mut keys = match pinned.is_empty() {
            true => rows[rows.len().saturating_sub(most)..].iter().map(|i| i.key).collect(),
            false => pinned,
        };
        let typing: Vec<u64> = rows.iter().filter(|i| i.typing).map(|i| i.key).collect();
        for k in &typing {
            if keys.contains(k) {
                continue;
            }
            let goes = keys.iter().position(|k| !typing.contains(k));
            if let Some(at) = goes.filter(|_| keys.len() >= most) {
                keys.remove(at);
            }
            keys.push(*k);
        }
        keys
    }

    /// The line, then the rows in the order they came.
    pub fn cards(&self, hidden: bool) -> Vec<Card> {
        let rows = self.rows();
        let line = self.items.iter().filter(|i| i.says.is_line());
        let rows = self.items.iter().filter(|i| rows.contains(&i.key));
        line.chain(rows).map(|i| i.card(hidden)).collect()
    }

    /// How many rows there's no room for.
    pub fn more(&self) -> usize {
        let rows = self.items.iter().filter(|i| self.is_row(i)).count();
        rows - self.rows().len()
    }

    /// They're coming on the screen (or can't): each is asked for once.
    pub fn take_fresh(&mut self) -> Fresh {
        let mut out = Fresh::default();
        for i in self.items.iter_mut().filter(|i| i.fresh) {
            i.fresh = false;
            out.sound |= !i.says.is_line() && !matches!(i.says, Says::Waiting(..));
            if let Says::Popups(specs) = &i.says {
                let newest = specs.last();
                out.urgent.extend(
                    newest
                        .filter(|s| s.kind == ToastKind::Call || s.copies().is_some())
                        .cloned(),
                );
            }
        }
        out
    }

    /// `None` if there's nothing to do beyond closing it. `hidden` is how it was showing: a button that
    /// wasn't there can't be pressed.
    pub fn press(&mut self, key: u64, press: Press, hidden: bool) -> Result<Option<ToastAction>, NotThere> {
        let action = if key == FOOTER {
            self.press_footer(&press)?
        } else {
            let at = self.items.iter().position(|i| i.key == key).ok_or(NotThere)?;
            let i = &self.items[at];
            // The other buttons leave a half-written reply alone.
            let closes = !i.typing || matches!(press, Press::Reply { .. } | Press::Dismiss { .. });
            let action = match press {
                Press::Dismiss { text } => i.keeps(text),
                press => Some(i.does(press, hidden).ok_or(NotThere)?),
            };
            if closes {
                self.items.remove(at);
            }
            action
        };
        // The next one may come into the free place, also under the mouse that made it.
        if self.pin.take().is_some() {
            self.pin = Some(self.rows());
        }
        Ok(action)
    }

    fn press_footer(&mut self, press: &Press) -> Result<Option<ToastAction>, NotThere> {
        let shown = self.rows();
        let is_row = |i: &Item| !i.says.is_line();
        match press {
            Press::Open if self.more() > 0 => {
                self.items.retain(|i| !is_row(i) || shown.contains(&i.key));
                Ok(Some(ToastAction::Open { id: FEED }))
            }
            Press::Dismiss { .. } => {
                self.items.retain(|i| !is_row(i) || i.typing);
                Ok(None)
            }
            _ => Err(NotThere),
        }
    }
}

impl Says {
    fn what(&self) -> What {
        let newest = match self {
            Says::Popups(specs) => specs.last(),
            Says::Caught(..) => return What::Summary,
            Says::Waiting(..) => return What::Waiting,
            Says::Note(n) => {
                return match n.came {
                    Came::Wrong => What::Failed,
                    Came::Right => What::Line,
                    Came::Busy => What::Busy,
                }
            }
        };
        match newest {
            None => What::App,
            Some(s) if s.copied => What::Line,
            Some(s) if s.copies().is_some() => What::Code,
            Some(s) => match s.kind {
                ToastKind::Message if s.mark_read || s.reminder => What::Message,
                ToastKind::MissedCall => What::MissedCall,
                ToastKind::Info => What::Info,
                ToastKind::Battery => What::Battery,
                ToastKind::Summary => What::Summary,
                ToastKind::Message | ToastKind::Notification | ToastKind::Call => What::App,
            },
        }
    }

    fn is_line(&self) -> bool {
        matches!(self.what(), What::Line | What::Busy)
    }

    fn stays(&self) -> Duration {
        match self.what() {
            What::Line => LINE_STAYS,
            What::Busy => BUSY_STAYS,
            What::Waiting => WAITING_STAYS,
            What::Failed => FAILED_STAYS,
            What::Code => CODE_STAYS,
            What::Summary => CAUGHT_STAYS,
            _ => ROW_STAYS,
        }
    }

    fn into_specs(self) -> Vec<ToastSpec> {
        match self {
            Says::Popups(specs) | Says::Caught(_, specs) => specs,
            _ => Vec::new(),
        }
    }
}

/// "3 texts, 1 missed call"
fn counts(specs: &[ToastSpec]) -> String {
    let (mut texts, mut calls, mut codes, mut reminders, mut others) = (0, 0, 0, 0, 0);
    for s in specs {
        *match s.kind {
            _ if s.reminder => &mut reminders,
            _ if s.copies().is_some() => &mut codes,
            ToastKind::Message if s.mark_read => &mut texts,
            ToastKind::MissedCall => &mut calls,
            _ => &mut others,
        } += 1;
    }
    let some = [
        (texts, "text"),
        (calls, "missed call"),
        (codes, "verification code"),
        (reminders, "reminder"),
        (others, "notification"),
    ];
    let said = some.iter().filter(|(n, _)| *n > 0);
    let said = said.map(|(n, what)| format!("{n} {what}{}", if *n == 1 { "" } else { "s" }));
    said.collect::<Vec<_>>().join(", ")
}

fn or<'a>(text: &'a str, other: &'a str) -> &'a str {
    if text.trim().is_empty() {
        other
    } else {
        text
    }
}

impl Item {
    fn specs(&self) -> &[ToastSpec] {
        match &self.says {
            Says::Popups(specs) | Says::Caught(_, specs) => specs,
            _ => &[],
        }
    }

    /// Another text from the same person, to the same number, or in the same group.
    fn joins(&self, spec: &ToastSpec) -> bool {
        let text = |s: &ToastSpec| {
            let plain = s.copies().is_none() && !s.copied && !s.reminder;
            s.kind == ToastKind::Message && s.mark_read && plain && !s.name.trim().is_empty()
        };
        let Says::Popups(specs) = &self.says else { return false };
        let group = |s: &ToastSpec| s.group.as_ref().map(|g| g.id);
        let same = |s: &ToastSpec| match (group(s), group(spec)) {
            (None, None) => s.name == spec.name && s.address() == spec.address(),
            (a, b) => a == b,
        };
        text(spec) && specs.last().is_some_and(|s| text(s) && same(s))
    }

    fn does(&self, press: Press, hidden: bool) -> Option<ToastAction> {
        if self.says.is_line() || (hidden && press != Press::Open) {
            return None;
        }
        let s = match &self.says {
            Says::Popups(specs) => specs.last()?,
            says => {
                return match (says, press) {
                    (Says::Caught(..), Press::Open) => Some(ToastAction::Open { id: FEED }),
                    (Says::Note(n), Press::Open) => Some(ToastAction::Open { id: n.id }),
                    (Says::Note(n), Press::Again) => n.again.clone(),
                    (Says::Waiting(..), Press::Open) => Some(ToastAction::Open { id: 0 }),
                    (Says::Waiting(_, Some(s)), Press::DontSend) => Some(ToastAction::DontSend { message: s.message }),
                    _ => None,
                }
            }
        };
        let id = s.id;
        let to = s.address().map(str::to_string);
        match press {
            Press::Open => Some(ToastAction::Open { id }),
            Press::Reply { text } => match s.answers() {
                Some(group) => Some(ToastAction::ReplyAll { id, group, text }),
                None => to.map(|to| ToastAction::Reply { id, to, text }),
            },
            Press::Suggested { index } => {
                let text = s.suggestions().get(index)?.to_string();
                to.map(|to| ToastAction::Suggested { id, to, text })
            }
            Press::Copy => s.copies().map(|c| ToastAction::Copy { id, code: c.into() }),
            Press::Read => (s.mark_read && s.group.is_none() && !self.gone).then_some(ToastAction::Read { id }),
            Press::CallBack => (s.call_back && !self.gone).then_some(ToastAction::CallBack { id }),
            Press::Clear => (s.clear && !self.gone).then_some(ToastAction::Clear { id }),
            Press::Again | Press::DontSend | Press::Dismiss { .. } => None,
        }
    }

    /// Words that weren't sent wait in the conversation.
    fn keeps(&self, text: Option<String>) -> Option<ToastAction> {
        let s = self.specs().last().filter(|s| s.can_reply())?;
        let text = text.filter(|t| !t.trim().is_empty())?;
        Some(ToastAction::Keep { id: s.id, text })
    }

    fn card(&self, hidden: bool) -> Card {
        let what = self.says.what();
        let blank = Card {
            key: self.key,
            came: self.came,
            what,
            ..Card::default()
        };
        let specs = match &self.says {
            Says::Waiting(text, to_send) => {
                let to_send = to_send.iter().filter(|_| !hidden);
                let goes = |s: &ToSend| format!("Then your text goes to {}.", clip(&s.to, NAME_MAX));
                return Card {
                    title: clip(text, TITLE_MAX),
                    dont: to_send.clone().count() > 0,
                    lines: to_send.map(goes).collect(),
                    ..blank
                };
            }
            Says::Note(n) if hidden => {
                return Card {
                    title: n.generic.into(),
                    ..blank
                }
            }
            Says::Note(n) => {
                return Card {
                    title: clip(&n.title, TITLE_MAX),
                    name: n.to.clone(),
                    // Not cut: a reply that couldn't be sent may be nowhere else.
                    lines: Some(n.body.clone()).filter(|b| !b.is_empty()).into_iter().collect(),
                    again: n.again.is_some(),
                    call_back: matches!(n.again, Some(ToastAction::CallBack { .. })),
                    ..blank
                };
            }
            Says::Caught(why, specs) => {
                let title = match why {
                    Why::Away => "While you were away",
                    Why::FullScreen => "While you were in full screen",
                };
                return Card {
                    title: title.into(),
                    lines: vec![counts(specs)],
                    ..blank
                };
            }
            Says::Popups(specs) => specs,
        };
        let Some(s) = specs.last() else { return blank };
        // Pickup's own words have nothing of the phone's in them.
        if hidden && !s.is_ours() {
            let (what, title) = match (what, s.kind) {
                (What::Line, _) => (what, "Code copied"),
                (_, ToastKind::Message) => (What::Message, "New message"),
                (_, ToastKind::MissedCall) => (what, "Missed call"),
                (_, ToastKind::Call) => (What::App, "Incoming call"),
                _ => (What::App, or(&s.app, "Pickup")),
            };
            return Card {
                what,
                title: clip(title, NAME_MAX),
                ..blank
            };
        }
        let from = || clip(or(&s.name, &s.app), NAME_MAX);
        let (title, name) = match what {
            What::Message => (or(&s.name, &s.title), String::new()),
            What::MissedCall => (or(&s.name, "Missed call"), String::new()),
            What::Code => ("", from()),
            // "Mail · New menu"
            What::App if !s.app.trim().is_empty() => {
                let own = s.title.strip_prefix(s.app.as_str()).unwrap_or(&s.title);
                (s.app.as_str(), clip(own.trim_start_matches(" · "), TITLE_MAX))
            }
            _ => (or(&s.title, "Pickup"), String::new()),
        };
        let last = specs.len().saturating_sub(TEXTS_SHOWN);
        let by = |s: &ToastSpec| s.group.as_ref().map_or_else(String::new, |g| clip(&g.by, NAME_MAX));
        let shown = specs[last..].iter().filter(|_| what != What::Line);
        let (by, lines): (Vec<_>, Vec<_>) = shown
            .map(|s| (by(s), clip(&s.body, BODY_MAX)))
            .filter(|(_, body)| !body.is_empty())
            .unzip();
        let tag = s.title.split(" · ").next().filter(|_| s.reminder);
        Card {
            title: clip(title, TITLE_MAX),
            name,
            lines,
            by: if s.group.is_some() { by } else { Vec::new() },
            faces: s.group.iter().flat_map(|g| g.faces.iter().take(2).cloned()).collect(),
            count: specs.len(),
            tag: clip(tag.unwrap_or_default(), NAME_MAX),
            app_id: s.app_id.clone(),
            code: s.copies().map(Into::into),
            reply: s.can_reply(),
            replies: s.suggestions().into_iter().map(Into::into).collect(),
            open: s.open,
            // Mark read already clears a conversation's notification on the phone.
            clear: s.clear && !s.mark_read && !self.gone,
            mark_read: s.mark_read && s.group.is_none() && !self.gone,
            call_back: s.call_back && !self.gone,
            ..blank
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::spec::InGroup;
    use super::*;

    const CLOSE: Press = Press::Dismiss { text: None };

    const SEEN: Around = Around {
        held: None,
        idle: Duration::ZERO,
        in_it: false,
        up: true,
    };
    const AWAY: Around = Around {
        held: Some(Why::Away),
        idle: Duration::from_secs(120),
        in_it: false,
        up: false,
    };
    const FILM: Around = Around {
        held: Some(Why::FullScreen),
        up: false,
        ..SEEN
    };
    const ON_IT: Around = Around { in_it: true, ..SEEN };
    const ALL_NIGHT: Duration = Duration::from_secs(8 * 3600);

    fn text(id: i64, who: &str, body: &str) -> ToastSpec {
        ToastSpec {
            id,
            title: format!("Messages · {who}"),
            body: body.into(),
            name: who.into(),
            reply_to: Some("+15550100199".into()),
            mark_read: true,
            clear: true,
            replies: vec!["On my way".into(), "Ok".into()],
            app: "Messages".into(),
            kind: ToastKind::Message,
            ..ToastSpec::default()
        }
    }

    fn code(id: i64) -> ToastSpec {
        ToastSpec {
            code: Some("482913".into()),
            body: "Your code is 482913".into(),
            ..text(id, "72975", "")
        }
    }

    /// Texts from as many people.
    fn with(ids: impl IntoIterator<Item = i64>) -> List {
        let mut l = List::default();
        for id in ids {
            l.popup(text(id, &format!("Person {id}"), "hi"), 0);
        }
        l
    }

    fn titles(l: &List) -> Vec<String> {
        l.cards(false).into_iter().map(|c| c.title).collect()
    }

    fn sent(id: i64) -> Note {
        Note {
            id,
            title: "Sent to Dana Miller".into(),
            generic: "Sent",
            came: Came::Right,
            ..Note::default()
        }
    }

    #[test]
    fn while_the_window_is_loading_no_time_counts() {
        let mut l = List::default();
        l.popup(text(1, "Dana Miller", "hi"), 0);
        l.tick(Duration::from_secs(20), 20_000, Around { up: false, ..SEEN });
        assert!(!l.tick(Duration::from_secs(6), 26_000, SEEN));
        assert!(l.tick(Duration::from_secs(1), 27_000, SEEN) && l.is_done());
    }

    #[test]
    fn each_kind_stays_as_long_as_it_should() {
        let failed = Note {
            came: Came::Wrong,
            ..sent(1)
        };
        let shows = |f: &dyn Fn(&mut List), secs| {
            let mut l = List::default();
            f(&mut l);
            assert!(!l.tick(Duration::from_secs(secs - 1), 0, SEEN), "{:?}", l.items);
            assert!(l.tick(Duration::from_secs(1), 0, SEEN) && l.is_done());
        };
        shows(&|l| l.popup(text(1, "Dana Miller", "hi"), 0), 7);
        shows(&|l| l.popup(code(1), 0), 30);
        shows(&|l| l.note(failed.clone(), 0), 12);
        shows(&|l| l.note(sent(1), 0), 4);
        shows(
            &|l| {
                l.popup(
                    ToastSpec {
                        copied: true,
                        ..text(1, "72975", "")
                    },
                    0,
                )
            },
            4,
        );
        shows(
            &|l| l.waiting("Unlock your iPhone".into(), None, 0),
            WAITING_STAYS.as_secs(),
        );
    }

    #[test]
    fn under_the_mouse_nothing_moves_and_no_time_counts() {
        let mut l = with([1, 2]);
        l.tick(Duration::from_secs(6), 0, SEEN);
        assert!(!l.tick(ALL_NIGHT, 0, ON_IT));
        l.popup(text(3, "Person 3", "hi"), 0);
        assert_eq!((titles(&l).len(), l.more()), (2, 1), "counted until the mouse is gone");
        // Closing one makes room.
        let first = l.cards(false)[0].key;
        assert_eq!(l.press(first, CLOSE, false), Ok(None));
        assert_eq!(titles(&l), ["Person 2", "Person 3"]);
        assert!(l.tick(Duration::from_secs(2), 0, SEEN), "it left, so look again");
        assert_eq!(titles(&l).len(), 2, "and there's a moment more");
        assert!(l.tick(Duration::from_secs(1), 0, SEEN));
        assert_eq!(titles(&l), ["Person 3"]);
    }

    #[test]
    fn texts_from_one_person_are_one_row_with_their_last_three() {
        let mut l = with([1]);
        for n in 2..=5 {
            l.popup(text(n, "Dana Miller", &format!("text {n}")), 0);
        }
        l.popup(
            ToastSpec {
                reply_to: Some("+15550100142".into()),
                ..text(6, "Dana Miller", "from my other phone")
            },
            0,
        );
        let cards = l.cards(false);
        assert_eq!((cards.len(), cards[1].count), (3, 4));
        assert_eq!(cards[1].lines, ["text 3", "text 4", "text 5"]);
        // Read or cleared on the phone, one by one.
        assert!(l.withdraw(5) && l.withdraw(2) && !l.withdraw(2));
        assert_eq!(l.cards(false)[1].lines, ["text 3", "text 4"]);
        let key = l.cards(false)[1].key;
        assert_eq!(l.press(key, Press::Read, false), Ok(Some(ToastAction::Read { id: 4 })));
        // A reminder is its own, and a code is never one of several.
        l.popup(
            ToastSpec {
                reminder: true,
                ..text(7, "Person 1", "Call me")
            },
            0,
        );
        l.popup(code(8), 0);
        l.popup(code(9), 0);
        assert_eq!(l.items.len(), 5);
    }

    #[test]
    fn three_fit_and_one_under_a_call() {
        let mut l = with(1..=5);
        l.note(sent(9), 0);
        assert_eq!(titles(&l), ["Sent to Dana Miller", "Person 3", "Person 4", "Person 5"]);
        assert_eq!(l.more(), 2);
        l.under_a_call(true);
        assert_eq!((titles(&l).len(), l.more()), (2, 4));
        // One being written in keeps its place.
        assert!(!l.typing(1, true));
        assert_eq!((l.cards(false)[1].key, l.more()), (1, 4));
        l.under_a_call(false);
        assert_eq!(titles(&l)[1..], ["Person 1", "Person 4", "Person 5"]);
        assert_eq!(
            l.press(FOOTER, Press::Open, false),
            Ok(Some(ToastAction::Open { id: FEED }))
        );
        assert_eq!((l.more(), titles(&l).len()), (0, 4));
        assert_eq!(l.press(FOOTER, Press::Open, false), Err(NotThere));
        assert_eq!(l.press(FOOTER, CLOSE, false), Ok(None));
        assert_eq!(
            titles(&l),
            ["Sent to Dana Miller", "Person 1"],
            "a half-written reply stays"
        );
    }

    #[test]
    fn what_came_while_nobody_was_there_is_one_line() {
        let mut l = List::default();
        // Up for its seven seconds, but the last to touch the PC had left before it came.
        l.popup(text(1, "Dana Miller", "hi"), 60_000);
        let gone_a_minute = Around {
            idle: Duration::from_secs(67),
            ..SEEN
        };
        assert!(l.tick(ROW_STAYS, 67_000, gone_a_minute));
        assert!(l.is_empty() && !l.is_done());
        l.tick(Duration::ZERO, 120_000, AWAY);
        assert!(l.held());
        for id in 2..=4 {
            l.popup(text(id, "Dana Miller", "hi"), 130_000);
        }
        let missed = ToastSpec {
            id: 5,
            kind: ToastKind::MissedCall,
            ..ToastSpec::default()
        };
        l.popup(missed, 130_000);
        l.popup(code(6), 130_000);
        for _ in 0..3 {
            assert!(!l.tick(ALL_NIGHT, 130_000, AWAY));
        }
        assert!(l.withdraw(6), "used on the phone");
        assert!(l.tick(Duration::ZERO, 200_000, SEEN));
        let cards = l.cards(false);
        assert_eq!((cards.len(), cards[0].what), (1, What::Summary));
        assert_eq!(cards[0].title, "While you were away");
        assert_eq!(cards[0].lines, ["4 texts, 1 missed call"]);
        assert!(l.take_fresh().sound, "once for all of them");
        l.withdraw(5);
        assert_eq!(l.cards(true)[0].lines, ["4 texts"]);
        let key = cards[0].key;
        assert_eq!(
            l.press(key, Press::Open, false),
            Ok(Some(ToastAction::Open { id: FEED }))
        );
        assert!(l.is_done());
    }

    #[test]
    fn one_thing_that_waited_shows_as_itself_and_what_was_seen_is_forgotten() {
        let mut l = List::default();
        l.popup(text(1, "Dana Miller", "hi"), 0);
        let reading = Around {
            idle: Duration::from_secs(8),
            ..SEEN
        };
        l.tick(ROW_STAYS, 7_000, reading);
        assert!(!l.is_done());
        l.tick(Duration::ZERO, 8_000, SEEN);
        assert!(l.is_done(), "somebody was there");
        l.tick(Duration::ZERO, 0, FILM);
        l.popup(text(2, "Dana Miller", "hi"), 0);
        l.popup(text(3, "Dana Miller", "are you there"), 0);
        l.tick(ALL_NIGHT, 0, FILM);
        l.tick(Duration::from_secs(19), 0, SEEN);
        assert_eq!(
            (titles(&l), l.cards(false)[0].count),
            (vec!["Dana Miller".to_string()], 2)
        );
        assert!(l.tick(Duration::from_secs(1), 0, SEEN) && l.is_empty());
    }

    #[test]
    fn a_film_doesnt_sum_up_what_was_on_the_screen_before_it() {
        let mut l = with([1, 2]);
        l.take_fresh();
        l.tick(Duration::ZERO, 0, FILM);
        l.tick(Duration::ZERO, 0, SEEN);
        assert_eq!(titles(&l), ["Person 1", "Person 2"]);
        l.tick(Duration::ZERO, 0, FILM);
        for id in 3..=4 {
            l.popup(text(id, &format!("Person {id}"), "hi"), 0);
        }
        // Lines and what the phone waits for don't wait for anyone.
        l.note(sent(1), 0);
        l.waiting("Unlock your iPhone".into(), None, 0);
        l.tick(WAITING_STAYS, 0, FILM);
        l.tick(Duration::ZERO, 0, SEEN);
        assert_eq!(titles(&l), ["Person 1", "Person 2", "While you were in full screen"]);
    }

    #[test]
    fn a_half_written_reply_outlasts_time_newer_ones_and_the_phone() {
        let mut l = with([1]);
        let key = l.cards(false)[0].key;
        assert!(!l.typing(key, true));
        l.tick(ALL_NIGHT, 0, SEEN);
        for id in 2..=20 {
            l.popup(text(id, &format!("Person {id}"), "hi"), 0);
        }
        l.tick(Duration::ZERO, 0, AWAY);
        l.tick(Duration::ZERO, 0, SEEN);
        assert_eq!(titles(&l), ["Person 1", "While you were away"]);
        l.withdraw(1);
        l.tick(ALL_NIGHT, 0, SEEN);
        let card = &l.cards(false)[0];
        assert!(card.key == key && card.reply);
        assert!(!card.mark_read && !card.clear, "there's nothing left on the phone");
        // The screen is shared: the box goes, and is back afterwards.
        assert!(!l.cards(true)[0].reply && l.cards(false)[0].reply);
        // Open and the like don't throw it away.
        for press in [Press::Open, Press::Suggested { index: 0 }] {
            assert!(l.press(key, press, false).is_ok() && l.cards(false)[0].key == key);
        }
        assert!(l.typing(key, false), "emptied: now it goes");
        assert!(l.is_empty());
    }

    #[test]
    fn a_press_does_only_what_is_on_the_row() {
        let to = || "+15550100199".to_string();
        let press = |p: Press, hidden| with([5]).press(1, p, hidden);
        let reply = || Press::Reply { text: "yes".into() };
        let replied = ToastAction::Reply {
            id: 5,
            to: to(),
            text: "yes".into(),
        };
        assert_eq!(press(reply(), false), Ok(Some(replied)));
        let suggested = ToastAction::Suggested {
            id: 5,
            to: to(),
            text: "Ok".into(),
        };
        assert_eq!(press(Press::Suggested { index: 1 }, false), Ok(Some(suggested)));
        assert_eq!(press(CLOSE, true), Ok(None));
        let text = |t: &str| Press::Dismiss { text: Some(t.into()) };
        assert_eq!(press(text("  "), false), Ok(None));
        let kept = ToastAction::Keep {
            id: 5,
            text: "I'll be".into(),
        };
        assert_eq!(press(text("I'll be"), true), Ok(Some(kept)), "words aren't lost");
        for (p, hidden) in [
            (Press::Suggested { index: 2 }, false),
            (Press::Copy, false),
            (Press::CallBack, false),
            (Press::Again, false),
            (reply(), true),
            (Press::Read, true),
        ] {
            assert_eq!(press(p, hidden), Err(NotThere));
        }
        let mut l = with([5]);
        assert!(l.press(1, reply(), false).is_ok());
        assert_eq!(l.press(1, reply(), false), Err(NotThere), "pressed twice");
        // Another try is what was kept for it.
        let again = ToastAction::Retry { id: 5, message: 12 };
        let failed = Note {
            came: Came::Wrong,
            again: Some(again.clone()),
            ..sent(5)
        };
        l.note(failed, 0);
        let card = &l.cards(false)[0];
        assert!(card.again && card.what == What::Failed);
        assert_eq!(l.press(card.key, Press::Again, false), Ok(Some(again)));
    }

    #[test]
    fn while_the_screen_is_shared_nothing_private_leaves_here() {
        let mut l = List::default();
        let mail = ToastSpec {
            id: 3,
            title: "Mail · Dana Miller".into(),
            body: "on my way".into(),
            app: "Mail".into(),
            clear: true,
            ..ToastSpec::default()
        };
        l.popup(code(1), 0);
        l.popup(text(2, "Dana Miller", "on my way"), 0);
        l.popup(mail, 0);
        l.note(
            Note {
                body: "on my way".into(),
                ..sent(1)
            },
            0,
        );
        let json = serde_json::to_string(&l.cards(true)).unwrap();
        for private in ["Dana", "482913", "72975", "555", "way", "Ok", "true"] {
            assert!(!json.contains(private), "{private} in {json}");
        }
        let hidden: Vec<String> = l.cards(true).into_iter().map(|c| c.title).collect();
        assert_eq!(hidden, ["Sent", "New message", "New message", "Mail"]);
        // Never at all: what a reply is sent to.
        assert!(!serde_json::to_string(&l.cards(false)).unwrap().contains("555"));
    }

    #[test]
    fn says_what_the_design_says() {
        let mut l = List::default();
        let app = |title: &str| ToastSpec {
            id: 1,
            title: title.into(),
            body: "Your parcel arrives today.".into(),
            app: "Parcel Path".into(),
            ..ToastSpec::default()
        };
        let mut card = |s: ToastSpec| {
            l.clear();
            l.popup(s, 0);
            l.cards(false).remove(0)
        };
        let c = card(app("Parcel Path · Out for delivery"));
        assert_eq!((c.title.as_str(), c.name.as_str()), ("Parcel Path", "Out for delivery"));
        assert_eq!(card(app("Parcel Path")).name, "");
        let c = card(code(1));
        assert_eq!(
            (c.what, c.code.as_deref(), c.name.as_str()),
            (What::Code, Some("482913"), "72975")
        );
        let c = card(ToastSpec {
            reminder: true,
            title: "Reminder · Dana Miller".into(),
            ..text(1, "Dana Miller", "hi")
        });
        assert_eq!((c.title.as_str(), c.tag.as_str()), ("Dana Miller", "Reminder"));
    }

    #[test]
    fn a_sound_once_and_only_for_news() {
        let mut l = with([1]);
        assert!(l.take_fresh().sound && !l.take_fresh().sound);
        l.note(sent(1), 0);
        l.waiting("Unlock your iPhone".into(), None, 0);
        assert_eq!(l.take_fresh(), Fresh::default());
        l.popup(code(2), 0);
        assert_eq!(l.take_fresh().urgent.len(), 1, "a code may come as a Windows pop-up");
        l.popup(text(1, "Person 1", "and another"), 0);
        assert!(l.take_fresh().sound);
    }

    #[test]
    fn what_became_of_it_takes_the_place_of_what_was_on_its_way() {
        let mut l = List::default();
        l.note(
            Note {
                came: Came::Busy,
                ..sent(1)
            },
            0,
        );
        assert!(!l.tick(LINE_STAYS * 2, 0, SEEN));
        l.note(
            Note {
                came: Came::Wrong,
                body: "x".repeat(3000),
                ..sent(1)
            },
            0,
        );
        let cards = l.cards(false);
        assert_eq!((cards.len(), cards[0].lines[0].len()), (1, 3000), "said in full");
        l.note(sent(2), 0);
        l.note(sent(3), 0);
        assert_eq!(l.items.len(), 2, "one line at a time");
        l.waiting("Unlock your iPhone".into(), None, 0);
        l.waiting("Look at your iPhone".into(), None, 0);
        assert_eq!(l.items.len(), 3);
        assert!(l.waiting_done() && !l.waiting_done());
    }

    fn in_group(id: i64, group: i64, by: &str, body: &str) -> ToastSpec {
        ToastSpec {
            reply_to: None,
            replies: Vec::new(),
            group: Some(InGroup {
                id: group,
                faces: vec!["Dana Miller".into(), "Marcus Bell".into(), "Priya Nair".into()],
                by: by.into(),
                can: true,
            }),
            ..text(id, "Bakery crew", body)
        }
    }

    #[test]
    fn a_group_is_one_row_whoever_writes_and_a_reply_goes_to_all_of_it() {
        let mut l = List::default();
        l.popup(in_group(1, 7, "Dana", "8 works"), 0);
        l.popup(in_group(2, 7, "Marcus", "for me too"), 0);
        // Another group with that name, and a person.
        l.popup(in_group(3, 8, "Dana", "hello"), 0);
        l.popup(text(4, "Bakery crew", "hello"), 0);
        let cards = l.cards(false);
        assert_eq!(cards.len(), 3);
        let c = &cards[0];
        assert_eq!(
            (c.title.as_str(), c.count, c.reply, c.mark_read),
            ("Bakery crew", 2, true, false)
        );
        assert_eq!(
            (&c.by[..], &c.lines[..]),
            (
                &["Dana".to_string(), "Marcus".into()][..],
                &["8 works".to_string(), "for me too".into()][..]
            )
        );
        assert_eq!(c.faces, ["Dana Miller", "Marcus Bell"]);
        assert!(cards[2].by.is_empty() && cards[2].faces.is_empty());
        let shared = &l.cards(true)[0];
        assert!(shared.by.is_empty() && shared.faces.is_empty() && !shared.reply);
        assert_eq!(l.press(c.key, Press::Read, false), Err(NotThere));
        l.typing(c.key, true);
        let reply = Press::Reply { text: "ok".into() };
        let goes = ToastAction::ReplyAll {
            id: 2,
            group: 7,
            text: "ok".into(),
        };
        assert_eq!(l.press(c.key, reply, false), Ok(Some(goes)));
        let begun = Press::Dismiss {
            text: Some("so".into()),
        };
        let kept = ToastAction::Keep {
            id: 3,
            text: "so".into(),
        };
        assert_eq!(l.press(cards[1].key, begun, false), Ok(Some(kept)));
    }

    #[test]
    fn one_pickup_cant_find_on_the_phone_has_no_reply_box() {
        let mut l = List::default();
        let mut s = in_group(1, 7, "Dana", "hi");
        s.open = true;
        s.group.as_mut().unwrap().can = false;
        l.popup(s, 0);
        let c = l.cards(false).remove(0);
        assert!(!c.reply && c.open);
        assert_eq!(l.press(c.key, Press::Reply { text: "ok".into() }, false), Err(NotThere));
    }

    #[test]
    fn a_text_that_waits_for_the_phone_can_be_taken_back() {
        let to_send = || {
            Some(ToSend {
                to: "Bakery crew".into(),
                group: 7,
                message: 9,
            })
        };
        let mut l = List::default();
        l.note(
            Note {
                came: Came::Busy,
                ..sent(1)
            },
            0,
        );
        l.waiting("Unlock your iPhone".into(), to_send(), 0);
        let cards = l.cards(false);
        assert_eq!(cards.len(), 1, "it isn't on its way");
        assert!(cards[0].dont);
        assert_eq!(cards[0].lines, ["Then your text goes to Bakery crew."]);
        let shared = &l.cards(true)[0];
        assert!(!shared.dont && shared.lines.is_empty());
        assert_eq!(l.press(cards[0].key, Press::DontSend, true), Err(NotThere));
        let taken = ToastAction::DontSend { message: 9 };
        assert_eq!(l.press(cards[0].key, Press::DontSend, false), Ok(Some(taken)));
        l.waiting("Unlock your iPhone".into(), to_send(), 0);
        // Said in one place: not here while its conversation is open in front, and here again after.
        l.reading(Some(8));
        assert!(l.shows());
        l.reading(Some(7));
        assert!(!l.shows() && !l.is_empty() && l.cards(false).is_empty() && l.more() == 0);
        l.popup(text(5, "Dana Miller", "hello"), 0);
        assert_eq!((l.cards(false).len(), l.more()), (1, 0));
        l.withdraw(5);
        l.reading(None);
        assert_eq!(l.cards(false).len(), 1);
        // Closed, it still waits. And nothing else has that button.
        let key = l.cards(false)[0].key;
        assert_eq!(l.press(key, CLOSE, false), Ok(None));
        l.waiting("Unlock your iPhone".into(), None, 0);
        let key = l.cards(false)[0].key;
        assert_eq!(l.press(key, Press::DontSend, false), Err(NotThere));
    }
}
