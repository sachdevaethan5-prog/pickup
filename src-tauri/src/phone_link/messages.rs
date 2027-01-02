//! Going through one conversation in Messages on the phone, for `read_conversation_on_phone`. The
//! owner asking for it is their OK, so there's no card, and in return this can do almost nothing:
//! open Messages at that person's number, or go through its list: go back to it, type the name into
//! its search field and open the row with that name. And scroll. [`allowed`] is the only place here that makes something to do. It
//! refuses everything else, so the message box, a text, a link, a photo and a call are out of reach.
//!
//! What's read goes back to the caller and nowhere else: not to disk, not to the log. The rules
//! are pure functions of the screen. The words Messages uses are its English ones.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use tug_bridge::protocol::{Conversation, ConversationPhoto, ConversationText};
use tug_bridge::time::iso_utc;

use super::engine::Picture;
use super::photo::{self, Photo};
use super::screen::{Frame, Item, Screen};
use super::{duo, gate, is_plain_number, Act, Phone, Step, Trouble};
use crate::backup::clock::Resolver;
use crate::backup::import::{civil_from_days, days_from_civil};
use crate::devtools::stretch::{stopped_at, stretch, Stop};
use crate::map::address::normalize;

pub(super) const MESSAGES: &str = "com.apple.MobileSMS";
/// It gives back what it has by then.
///
/// Measured over Wi-Fi, by hand: a look takes 1.1 seconds and a drag 0.55. So 200 short texts are some 20
/// steps and 35 seconds, and one text of 30,000 characters some 32 steps and 55 seconds.
const BUDGET: Duration = Duration::from_secs(240);
/// More steps than getting to a conversation ever takes.
const STEPS: usize = 14;
/// Looks at a screen that's still changing before giving up on it, and how long it gets at least: a look
/// can take a fifth of a second.
const PATIENCE: usize = 2;
const CHANGES: Duration = Duration::from_secs(if cfg!(test) { 0 } else { 3 });
/// Looks at a page that still glides, before a picture is taken of it anyway.
const GLIDES: usize = 4;
/// And at pictures of Messages, once it's open, before the phone says again what's in it.
const DARK: usize = 8;
/// How far a finger drags at most, as a share of the screen: down to the message box. The list doesn't
/// glide on. Halved when two screens in a row have nothing in common, because then texts were skipped.
const DRAG: f64 = 0.72;
/// How much of that the list moves, at most. Measured: 0.83.
const MOVES: f64 = 0.9;
const SMALLEST_DRAG: f64 = 0.16;
/// Where it starts. Higher up it would be under the header, where nothing scrolls.
const FROM: f64 = 0.2;
/// The most photos handed over, the newest ones.
const PHOTOS: usize = 10;
/// Claude Code cuts an answer with pictures in it at 25,000 tokens, whatever the tool asks for. The
/// texts come first: photos only get what they leave.
const TOKENS: usize = 23_000;
/// Longer than this and the bridge doesn't take the answer (8 MB, with the texts).
const PHOTO_BYTES: usize = 6_000_000;
const MINUTE: i64 = 60_000;
const DAY: i64 = 24 * 60 * MINUTE;

/// What was asked for.
pub struct Asked {
    /// The conversation's name on the phone, or a number.
    pub with: String,
    /// Their number, for one person Pickup has it of.
    pub number: Option<String>,
    /// That very name has more numbers, which may be somebody else's.
    pub shared: bool,
    pub since: Option<i64>,
    pub limit: usize,
    /// Everyone in the contacts, to tell a sender's name from a text.
    pub people: Vec<String>,
    pub now: i64,
    pub zone: Resolver,
    pub photos: bool,
    /// Texts with them that Pickup has, and when they came, on the phone's clock ([`local`]). They
    /// tell which day it is on the phone's screen when no date does.
    pub known: Vec<(i64, String)>,
}

/// The only things this ever does on the phone.
#[derive(Debug, Clone, PartialEq)]
enum Touch {
    Open,
    /// The conversation with this number.
    Chat(String),
    /// From a conversation to the list, or out of an old search.
    Back,
    /// Put the cursor in the list's search field.
    Search,
    /// Type the name there.
    Name,
    /// Open the conversation in that row.
    Row(Item),
    /// Scroll towards older texts, or to the top of the list.
    Older(f64),
    Newer(f64),
}

/// What Messages is showing.
pub(super) enum Place<'a> {
    Conversation {
        /// What its header says, to know whose it is.
        titles: Vec<&'a str>,
        back: Option<&'a Item>,
        /// Where its texts are.
        top: f64,
        bottom: f64,
    },
    List {
        search: Option<&'a Item>,
        cancel: Option<&'a Item>,
        rows: Vec<&'a Item>,
        top: f64,
        bottom: f64,
    },
    /// A new message with nothing in it yet: there's no conversation with that number.
    New {
        cancel: &'a Item,
    },
    Other,
}

fn stop<T>(why: impl Into<String>) -> Result<T, Trouble> {
    Err(Trouble::Says(why.into()))
}

/// For comparing. An emoji's hidden second half isn't in every copy of a name.
pub(super) fn fold(s: &str) -> String {
    let s = s
        .replace('\u{2019}', "'")
        .replace(['\u{fe0e}', '\u{fe0f}', '\u{200d}'], "");
    s.to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A name without its emoji, for one that was asked for without them.
fn without_emoji(name: &str) -> String {
    let emoji = |c: char| matches!(c as u32, 0x2600..=0x27BF | 0x2B00..=0x2BFF | 0x1F000..=0x1FAFF | 0xE0020..=0xE007F);
    let words: String = fold(name).chars().filter(|c| !emoji(*c)).collect();
    words.trim().into()
}

fn is_number(s: &str) -> bool {
    s.bytes().filter(u8::is_ascii_digit).count() >= 5 && !s.chars().any(char::is_alphabetic)
}

/// The same name, or the same number however it's written.
pub(super) fn same_name(a: &str, b: &str) -> bool {
    fold(a) == fold(b) || (is_number(a) && is_number(b) && normalize(a) == normalize(b))
}

/// A row's label without what Messages says before the name.
fn bare(label: &str) -> &str {
    let mut l = label.trim();
    while let Some((first, rest)) = l.split_once(", ") {
        if !matches!(fold(first).as_str(), "unread" | "pinned" | "muted" | "alerts hidden") {
            break;
        }
        l = rest.trim();
    }
    l
}

/// The name in a row's label, when Messages says something it knows about the conversation after it:
/// "Dana, Unread, Summary, \u{fffc} hi, 2:25 AM", "Dana & Robin, Primary SIM, \u{fffc} hi".
fn row_name(label: &str) -> Option<&str> {
    let l = bare(label);
    let known = |rest: &str| {
        let word = fold(rest.split(", ").next().unwrap_or_default());
        rest.starts_with('\u{fffc}')
            || word.ends_with(" sim")
            || matches!(
                word.as_str(),
                "unread" | "pinned" | "muted" | "alerts hidden" | "summary"
            )
    };
    l.match_indices(", ")
        .find(|(i, _)| known(&l[i + 2..]))
        .map(|(i, _)| &l[..i])
}

/// Whether a row or a header is the one called `want`.
fn called(label: &str, want: &str) -> bool {
    let name = row_name(label);
    let l = name.unwrap_or(bare(label));
    let (first, rest) = l.split_once(", ").unwrap_or((l, ""));
    // "Dana, Robin & Sam" is a group, and not Dana.
    let group = name.is_some() && rest.contains('&');
    let w = fold(want);
    !w.is_empty() && (fold(l) == w || (!group && (fold(l).starts_with(&format!("{w}, ")) || same_name(first, want))))
}

/// Whether a conversation's header says it's the one called `want`. A group that starts with that
/// name isn't.
fn headed(title: &str, want: &str, people: &[String]) -> bool {
    let rest = fold(title)
        .strip_prefix(&format!("{}, ", fold(want)))
        .map(str::to_string);
    let somebody = |rest: &str| {
        let named = |p: &String| {
            fold(p)
                .split(' ')
                .next()
                .is_some_and(|n| rest.split([' ', ',']).any(|w| w == n))
        };
        rest.contains('&') || people.iter().any(named)
    };
    called(title, want) && !rest.is_some_and(|r| somebody(&r))
}

/// The box a new text is typed in.
pub(super) fn message_box(s: &Screen) -> Option<&Item> {
    let named = |i: &&Item| {
        let says = |t: &str| {
            let t = fold(t);
            matches!(t.as_str(), "message" | "imessage" | "text message" | "rcs message")
                || (i.is_field() && t.contains("message") && !t.contains("search"))
        };
        let typing = i.is_field() && i.focused && i.kind != "search_field" && !fold(&i.label).contains("search");
        !i.is_button() && (typing || says(&i.label) || i.value.as_deref().is_some_and(says))
    };
    let low = s.items.iter().filter(|i| i.frame.y > 0.3 * s.height).filter(named);
    low.max_by(|a, b| a.frame.y.total_cmp(&b.frame.y))
}

pub(super) fn place(s: &Screen) -> Place<'_> {
    let keyboard = s.items.iter().filter(|i| matches!(i.kind.as_str(), "key" | "keyboard"));
    let floor = keyboard.map(|i| i.frame.y).fold(s.height, f64::min);
    let bottom_of = |i: &Item| i.frame.y + i.frame.h;
    let fields = || s.items.iter().filter(|i| i.is_field());
    if let Some(typing) = message_box(s) {
        // "New Message" has a field for who it's to, and searching in a conversation has one too.
        if fields().any(|f| f.frame.y < 0.3 * s.height) {
            let written = typing
                .value
                .as_deref()
                .is_some_and(|v| !v.is_empty() && !by_messages(v) && fold(v) != "message");
            let cancel = |i: &&Item| i.is_button() && fold(&i.label) == "cancel" && i.frame.y < 0.2 * s.height;
            return match s.items.iter().find(cancel) {
                Some(cancel) if !written => Place::New { cancel },
                _ => Place::Other,
            };
        }
        let corner: Vec<&Item> = s
            .items
            .iter()
            .filter(|i| i.is_button() && i.frame.y < 0.2 * s.height && bottom_of(i) < 0.25 * s.height)
            .filter(|i| i.frame.center().0 < 0.25 * s.width)
            .collect();
        // "358 unread", or a short text that has slid up there.
        let says_back = |i: &&&Item| {
            let t = fold(&i.label);
            matches!(t.as_str(), "back" | "messages") || t.ends_with("unread")
        };
        // Buttons of the texts slide past there too: "1 Reply". It's above them.
        let topmost = |a: &&&Item, b: &&&Item| a.frame.y.total_cmp(&b.frame.y);
        let back = corner
            .iter()
            .filter(says_back)
            .min_by(topmost)
            .or(corner.iter().min_by(topmost));
        let back = back.copied();
        let details = |i: &&Item| {
            i.value
                .as_deref()
                .is_some_and(|v| fold(v) == "show conversation details")
        };
        let named = s.items.iter().find(|i| details(i) && i.frame.y < 0.2 * s.height);
        let Some(head) = back.or(named).map(bottom_of) else {
            return Place::Other;
        };
        let titles = s.items.iter().filter(|i| match named {
            Some(n) => std::ptr::eq(*i, n),
            None => {
                let (x, y) = i.frame.center();
                let high = (x - s.width / 2.0).abs() < 0.2 * s.width && y <= head + 40.0;
                // A text's row goes from side to side, and slides under it.
                let high = high && i.frame.y > 0.0 && i.frame.w < 0.9 * s.width;
                // The time above the first texts can be right under it.
                high && !i.label.is_empty() && when(&i.label, 0).is_none() && !by_messages(&i.label)
            }
        });
        let mut top = head;
        let mut said = Vec::new();
        for t in titles {
            top = top.max(bottom_of(t).min(head + 60.0));
            said.push(t.label.as_str());
        }
        return Place::Conversation {
            titles: said,
            back,
            top,
            bottom: typing.frame.y,
        };
    }
    let search = fields().find(|f| {
        f.kind == "search_field"
            || fold(&f.label).contains("search")
            || f.value.as_deref().is_some_and(|v| fold(v) == "search")
    });
    let titled = s
        .items
        .iter()
        .any(|i| fold(&i.label) == "messages" && !i.is_field() && !i.is_button());
    if search.is_none() && !titled {
        return Place::Other;
    }
    let beside = |i: &&Item| {
        let near = search.is_some_and(|f| (f.frame.center().1 - i.frame.center().1).abs() < 40.0);
        near && i.is_button() && matches!(fold(&i.label).as_str(), "cancel" | "close")
    };
    let rows = s.items.iter().filter(|i| {
        !i.is_field() && !i.label.is_empty() && bottom_of(i) <= floor && !matches!(i.kind.as_str(), "key" | "keyboard")
    });
    Place::List {
        search,
        cancel: s.items.iter().find(beside),
        rows: rows.collect(),
        top: 0.25 * s.height,
        bottom: floor.min(0.8 * s.height),
    }
}

/// What the search field holds, if anything.
fn held(field: &Item) -> Option<&str> {
    let v = field.value.as_deref()?;
    (!v.is_empty() && fold(v) != "search" && fold(v) != fold(&field.label)).then_some(v)
}

/// Something that isn't Messages, or that's in front of it. Its words are never passed on.
pub(super) fn in_the_way(s: &Screen) -> Option<&'static str> {
    let button = |says: &[&str]| {
        s.items
            .iter()
            .any(|i| i.is_button() && says.contains(&fold(&i.label).as_str()))
    };
    let named = |words: &[&str]| {
        s.apps.iter().any(|a| {
            let said = [a.id.as_deref(), a.name.as_deref()];
            said.into_iter()
                .flatten()
                .any(|n| words.iter().any(|w| n.to_lowercase().contains(w)))
        })
    };
    if s.apps.iter().any(gate::is_authenticator) || duo::has_both_answers(s) {
        Some("a sign-in request")
    } else if named(&["incallservice", "mobilephone", "facetime", "incallui"])
        || (button(&["decline"]) && button(&["accept", "answer"]))
    {
        Some("a call")
    } else if button(&["don't allow"])
        || s.items
            .iter()
            .any(|i| matches!(i.kind.as_str(), "alert" | "sheet" | "dialog"))
    {
        Some("a question")
    } else {
        None
    }
}

pub(super) fn is_messages(s: &Screen) -> bool {
    !s.from_picture && s.front().is_some_and(|a| a.id.as_deref() == Some(MESSAGES))
}

fn at_list(s: &Screen) -> bool {
    is_messages(s) && matches!(place(s), Place::List { .. })
}

/// A tap on exactly this, with nothing else there that it could land on.
pub(super) fn tap(i: &Item, s: &Screen) -> Result<Act, Trouble> {
    let (x, y) = i.frame.center();
    let mut under = s.items.iter().filter(|o| o.frame.has((x, y)));
    let clear = under.all(|o| o.frame.holds(&i.frame) || i.frame.holds(&o.frame));
    if !clear || !i.enabled || !(0.0..s.width).contains(&x) || !(0.0..s.height).contains(&y) {
        return stop("Something is in the way in Messages on the iPhone, so Pickup stopped.");
    }
    Ok(Act::Tap(x, y))
}

/// `touch` on this very screen, if it's one of the few things this may do.
fn allowed(touch: &Touch, s: &Screen, want: &str) -> Result<Act, Trouble> {
    const NO: &str = "Messages on the iPhone isn't showing what Pickup expected, so it stopped.";
    if let Some(what) = in_the_way(s) {
        return stop(format!("There's {what} on the iPhone, so Pickup left it alone."));
    }
    match touch {
        Touch::Open => return Ok(Act::Open(MESSAGES.into())),
        Touch::Chat(number) if is_plain_number(number) => return Ok(Act::Chat(number.clone())),
        Touch::Chat(_) => return stop(NO),
        _ => {}
    }
    if !is_messages(s) {
        return stop("Another app is in front on the iPhone, so Pickup stopped.");
    }
    match (touch, place(s)) {
        (Touch::Back, Place::Conversation { back: Some(back), .. }) => tap(back, s),
        (Touch::Back, Place::List { cancel: Some(c), .. } | Place::New { cancel: c }) => tap(c, s),
        (Touch::Search, Place::List { search: Some(f), .. }) => tap(f, s),
        (Touch::Name, Place::List { search: Some(f), .. }) => {
            let cursors = s.items.iter().filter(|i| i.focused).count();
            match f.focused && cursors == 1 && held(f).is_none() {
                true => Ok(Act::Type(match without_emoji(want) {
                    typed if typed.is_empty() || typed == fold(want) => want.into(),
                    typed => typed,
                })),
                false => stop(NO),
            }
        }
        (Touch::Row(row), Place::List { rows, .. }) if called(&row.label, want) && rows.contains(&row) => tap(row, s),
        (
            Touch::Older(far) | Touch::Newer(far),
            ref here @ (Place::Conversation { top, bottom, .. } | Place::List { top, bottom, .. }),
        ) => {
            let clear = |y: &f64| {
                let on =
                    |i: &&Item| i.is_button() || i.kind == "image" || i.label.split(", ").any(|p| spoken(p).is_some());
                !s.items.iter().filter(on).any(|i| i.frame.has((s.width / 2.0, *y)))
            };
            // A little lower when that's not on a button, a link or a photo, which a finger that
            // moves right away only scrolls anyway.
            let first = (top + 40.0).max(FROM * s.height);
            let from = (0..=10)
                .map(|n| first + 10.0 * f64::from(n))
                .find(clear)
                .unwrap_or(first);
            // Down over the keyboard is what puts it away.
            let end = match (here, touch) {
                (Place::Conversation { .. }, Touch::Older(_)) => (FROM + DRAG) * s.height,
                _ => bottom - 40.0,
            };
            let to = (from + far.clamp(0.0, DRAG) * s.height).min(end);
            match (to > from, touch) {
                (true, Touch::Older(_)) => Ok(Act::Drag(from, to)),
                (true, _) => Ok(Act::Drag(to, from)),
                _ => stop(NO),
            }
        }
        _ => stop(NO),
    }
}

// What the texts say.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum When {
    /// A time and nothing about the day, in minutes.
    Clock(i64),
    /// On the phone's clock, in milliseconds.
    At(i64),
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Sender {
    You,
    Them,
    Someone(String),
    /// Only half of what's needed to tell: it's never guessed.
    Unclear,
}

/// One thing in a conversation, the same whichever screen it's seen on.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Line {
    /// "Today 10:42 AM", above a group of texts.
    Time(When),
    /// Whose the texts below are, in a group.
    Name(String),
    /// The text that the one below answers, shown again above it.
    Quote(String),
    Text {
        from: Sender,
        text: String,
        when: Option<When>,
    },
}

/// "10:42 AM", "Today 10:42 AM", "Tuesday 9:15 PM", "Fri, Dec 18 at 3:04 PM", "Dec 18, 2025 at 15:04".
/// `now` is on the phone's clock too.
fn when(text: &str, now: i64) -> Option<When> {
    // From the first day of 1970 on.
    const DAYS: [&str; 7] = [
        "thursday",
        "friday",
        "saturday",
        "sunday",
        "monday",
        "tuesday",
        "wednesday",
    ];
    const MONTHS: [&str; 12] = [
        "january",
        "february",
        "march",
        "april",
        "may",
        "june",
        "july",
        "august",
        "september",
        "october",
        "november",
        "december",
    ];
    // Whole or cut short: "tue", "tues", "tuesday".
    let which = |list: &[&str], w: &str| {
        let found = list.iter().position(|full| w.len() >= 3 && full.starts_with(w))?;
        Some(found as i64)
    };
    let mut said = fold(text);
    for kind in ["imessage", "text message", "rcs message", "rcs"] {
        if let Some(rest) = said.strip_prefix(kind) {
            said = rest.to_string();
            break;
        }
    }
    let mut words: Vec<&str> = said
        .split([' ', ',', '\u{2022}', '\u{b7}'])
        .filter(|w| !w.is_empty() && *w != "at")
        .collect();
    let half = match *words.last()? {
        "am" => Some(0),
        "pm" => Some(12),
        _ => None,
    };
    if half.is_some() {
        words.pop();
    }
    let last = words.pop()?;
    let (last, half) = match (last.strip_suffix("am"), last.strip_suffix("pm")) {
        (Some(l), _) if half.is_none() => (l, Some(0)),
        (_, Some(l)) if half.is_none() => (l, Some(12)),
        _ => (last, half),
    };
    let (h, m) = last.split_once(':')?;
    let number = |s: &str| {
        s.bytes()
            .all(|b| b.is_ascii_digit())
            .then(|| s.parse::<i64>().ok())
            .flatten()
    };
    let (h, m) = (number(h)?, number(m).filter(|_| m.len() == 2)?);
    let h = match half {
        Some(half) if (1..=12).contains(&h) => h % 12 + half,
        None if h < 24 => h,
        _ => return None,
    };
    let clock = (m < 60).then_some(h * 60 + m)?;
    let today = now.div_euclid(DAY);
    let day = match words[..] {
        [] => return Some(When::Clock(clock)),
        ["today"] => today,
        ["yesterday"] => today - 1,
        [day] => {
            let day = which(&DAYS, day)?;
            // Today would say so, so the same weekday is last week's.
            today - 1 - (today - 1 - day).rem_euclid(7)
        }
        _ => {
            if which(&DAYS, words[0]).is_some() {
                words.remove(0);
            }
            let month = words.iter().position(|w| which(&MONTHS, w).is_some())?;
            let month = which(&MONTHS, words.remove(month))? + 1;
            let numbers: Vec<i64> = words.iter().map(|w| number(w)).collect::<Option<_>>()?;
            let (this_year, ..) = civil_from_days(today);
            match numbers[..] {
                [d] if (1..=31).contains(&d) => match days_from_civil(this_year, month, d) {
                    ahead if ahead > today => days_from_civil(this_year - 1, month, d),
                    day => day,
                },
                [d, year] if (1..=31).contains(&d) && (2000..2200).contains(&year) => days_from_civil(year, month, d),
                _ => return None,
            }
        }
    };
    Some(When::At(day * DAY + clock * MINUTE))
}

/// The time a label ends with, and where it starts. A date can have a comma of its own.
fn ending(label: &str, now: i64) -> Option<(usize, When)> {
    let mut commas = label.rmatch_indices(", ").take(3);
    commas.find_map(|(i, _)| when(&label[i + 2..], now).map(|w| (i, w)))
}

/// What Messages itself says between the texts: "Text Message \u{2022} SMS", the notice about spam.
pub(super) fn by_messages(label: &str) -> bool {
    let t = fold(label);
    let kind = t.split(['\u{2022}', '\u{b7}']).next().unwrap_or_default().trim();
    matches!(
        kind,
        "imessage" | "text message" | "rcs message" | "rcs" | "sms" | "mms"
    ) || t.starts_with("if you did not expect this message from")
        || matches!(
            t.as_str(),
            "report spam" | "report junk" | "delete and report spam" | "delete and report junk"
        )
}

/// "2 Replies", the button under a text that was answered.
fn is_replies(label: &str) -> bool {
    let t = fold(label);
    let count = t.strip_suffix(" replies").or(t.strip_suffix(" reply"));
    count.is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// What Messages puts after a text's time: "1 effect", "Edited", "Loved by Dana". Without `signed`
/// only what nobody would write.
fn after_time(said: &str, signed: impl Fn() -> bool) -> bool {
    const OTHER: [&str; 24] = [
        "effect",
        "effects",
        "edited",
        "delivered",
        "sent",
        "read",
        "reaction",
        "reactions",
        "reacted",
        "tapback",
        "tapbacks",
        "loved",
        "liked",
        "disliked",
        "laughed",
        "emphasized",
        "questioned",
        "heart",
        "haha",
        "thumbs",
        "sticker",
        "stickers",
        "reply",
        "replies",
    ];
    let said = fold(said);
    said.starts_with("read")
        || matches!(said.as_str(), "delivered" | "edited" | "sent" | "not delivered")
        || (said.len() <= 40 && said.split(' ').any(|w| OTHER.contains(&w)) && signed())
}

/// Between the texts and not one of them: the button beside a photo, and that someone has
/// notifications off.
fn is_beside(label: &str) -> bool {
    let t = fold(&label.replace('\u{fffc}', " "));
    let kept = t.strip_prefix("save ").map(|t| t.strip_suffix('s').unwrap_or(t));
    matches!(kept, Some("photo" | "video" | "image" | "picture"))
        || t == "notify anyway"
        || t.ends_with(" has notifications silenced")
}

/// A text's label taken apart: "Robin Miller, On my way, 10:42 AM" or "Your iMessage, Ok, 10:43 AM".
/// `timed` is whether labels here end with the time, or else "dinner, 7:30" is the text. One that
/// begins with whose it is says so itself.
fn parts(label: &str, want: &str, people: &[String], now: i64, timed: bool) -> (Option<Sender>, String, Option<When>) {
    let whole = label.trim();
    let end = |label: &str| {
        // "Audio message, 12:03" is how long it is, not when it came.
        let long = |i: usize| {
            let last = label[..i].rsplit(", ").next().unwrap_or_default();
            spoken(last) == Some("") && !fold(&label[i..]).ends_with('m')
        };
        ending(label, now).filter(|(i, _)| !long(*i))
    };
    let mine = |f: &str| {
        matches!(
            f,
            "your imessage" | "your text message" | "your message" | "your rcs message"
        )
    };
    let named = |first: &str| is_number(first) || people.iter().any(|p| fold(p) == fold(first));
    let first = whole.split(", ").next().unwrap_or_default();
    // Only asked when it matters: it can be all of a long text.
    let signed = || mine(&fold(first)) || same_name(first, want) || named(first);
    let untailed = std::iter::successors(Some(whole), |l| {
        let (rest, last) = l.rsplit_once(", ")?;
        after_time(last, signed).then_some(rest)
    });
    let found = untailed.take(4).find_map(end);
    let (body, time) = found.map_or((whole, None), |(i, w)| (&whole[..i], Some(w)));
    let (first, rest) = body.split_once(", ").unwrap_or((body, ""));
    let f = fold(first);
    let whose = match f.as_str() {
        _ if rest.is_empty() => None,
        f if mine(f) => Some(Sender::You),
        // Anyone can start a text with a name, so it only counts where Messages also gives the time.
        _ if time.is_none() => None,
        _ if same_name(first, want) => Some(Sender::Them),
        _ if named(first) => Some(Sender::Someone(first.into())),
        "you" if timed => Some(Sender::You),
        f if timed && Some(f) == fold(want).split(' ').next() => Some(Sender::Them),
        _ => None,
    };
    match whose {
        Some(whose) => (Some(whose), rest.into(), time),
        None if timed => (None, body.into(), time),
        None => (None, whole.into(), None),
    }
}

const VOICE: &str = "[voice message]";
const PART_OF_VOICE: &str = "[voice message, the iPhone shows only part of its transcript]";
const MAYBE_VOICE: &str = "[voice message, the next text may be its transcript]";

/// What a voice message's label says after "Audio message": nothing, how long it is, what was said.
fn spoken(text: &str) -> Option<&str> {
    let text = text.trim();
    ["audio message", "voice message", "audio recording"]
        .iter()
        .find_map(|v| {
            let rest = text
                .get(v.len()..)
                .filter(|_| text[..v.len()].eq_ignore_ascii_case(v))?;
            let after = rest.trim_start_matches([',', ':', '.', ' ']);
            (rest.is_empty() || !rest.starts_with(|c: char| c == ' ' || c.is_alphanumeric())).then_some(after)
        })
}

/// A voice message as it's handed over, saying so when its transcript goes on past what's shown.
fn voice(text: String) -> String {
    let Some(said) = text.strip_prefix(VOICE).map(str::trim) else {
        return text;
    };
    const NONE: &str = "no transcript available";
    let at = said.len().saturating_sub(NONE.len());
    if said.get(at..).is_some_and(|end| end.eq_ignore_ascii_case(NONE)) {
        let long = said[..at].trim_end_matches([',', ' ']).replace(", ", " ");
        let comma = if long.is_empty() { "" } else { ", " };
        return format!("[voice message{comma}{long}, the iPhone has no transcript of it]");
    }
    let more = ["Show More", "See More", "More"]
        .iter()
        .find_map(|m| said.strip_suffix(m));
    let more = more
        .filter(|rest| rest.is_empty() || rest.ends_with(' '))
        .map(str::trim);
    match more {
        Some(rest) => format!("{PART_OF_VOICE} {rest}").trim().into(),
        None if said.ends_with('\u{2026}') || said.ends_with("...") => format!("{PART_OF_VOICE} {said}"),
        None => text,
    }
}

/// Photos and files by what they are, and a voice message with what was said.
fn plain(text: &str, image: bool) -> String {
    if let Some(said) = spoken(text) {
        return format!("{VOICE} {said}").trim().into();
    }
    let t = fold(text);
    // "Photo", "3 photos", "Includes picture".
    let t = t.strip_prefix("includes ").unwrap_or(&t);
    let digits = t.bytes().take_while(u8::is_ascii_digit).count();
    let (count, t) = (&t[..digits], t[digits..].trim_start());
    let is = |words: &[&str]| words.contains(&t);
    let several = |one: &str, all: &str| match count {
        "" | "1" => one.to_string(),
        n => format!("[{n} {all}]"),
    };
    if image && ["sticker", "memoji", "emoji"].iter().any(|w| t.contains(w)) {
        "[sticker]".into()
    } else if is(&["photos", "images", "pictures"]) {
        several("[photo]", "photos")
    } else if is(&["videos"]) {
        several("[video]", "videos")
    } else if image || is(&["photo", "image", "picture"]) {
        "[photo]".into()
    } else if is(&["video", "movie"]) {
        "[video]".into()
    } else if is(&["attachment", "file"]) {
        "[file]".into()
    } else {
        text.trim().into()
    }
}

/// A line and where it is. One taller than the screen starts above it or ends below it.
#[derive(Debug, Clone, PartialEq)]
struct Spot {
    line: Line,
    y: f64,
    h: f64,
    /// It's what was said in the voice message above it.
    spoken: bool,
    /// Where the photo is, or a video's still picture.
    photo: Option<Frame>,
}

/// What a photo or a video is in the texts, before it has a number.
fn is_photo(text: &str) -> bool {
    matches!(text, "[photo]" | "[video]")
        || (text.starts_with('[') && ["photos]", "videos]"].iter().any(|e| text.ends_with(e)))
}

/// What's in a conversation on this screen, from top to bottom.
fn lines(s: &Screen, (top, bottom): (f64, f64), asked: &Asked, want: &str) -> Vec<Spot> {
    struct Seen<'a> {
        whole: Frame,
        /// As narrow as it's known to be, which tells whose side it's on.
        shape: Frame,
        said: &'a str,
        image: bool,
        button: bool,
    }
    let inside = |a: &Frame, b: &Frame| {
        a.x >= b.x - 2.0 && a.y >= b.y - 2.0 && a.x + a.w <= b.x + b.w + 2.0 && a.y + a.h <= b.y + b.h + 2.0
    };
    // Half of it, or of a tall one enough to see: its label is always all of it.
    let shows = |f: &Frame| (f.y + f.h).min(bottom) - f.y.max(top) >= (f.h / 2.0).min(40.0);
    // What holds the texts is as tall as they are, and as wide as the screen.
    let holds = |i: &Item| {
        i.frame.h >= 0.95 * (bottom - top)
            && !matches!(i.kind.as_str(), "text" | "cell" | "button")
            && !(60.0..0.9 * s.width).contains(&i.frame.w)
            && i.label.len() < 200
    };
    let mut items: Vec<&Item> = s
        .items
        .iter()
        .filter(|i| shows(&i.frame) && !i.is_field() && !holds(i))
        .filter(|i| !matches!(i.kind.as_str(), "key" | "keyboard" | "scroll_bar" | "window") && !is_beside(&i.label))
        .collect();
    items.sort_by(|a, b| (b.frame.w * b.frame.h).total_cmp(&(a.frame.w * a.frame.h)));
    let mut seen: Vec<Seen> = Vec::new();
    let now = local(asked.now, asked.zone);
    for i in items {
        let image = i.kind == "image" && i.frame.w > 60.0;
        let value = i.value.as_deref().unwrap_or_default();
        let said = match i.label.as_str() {
            "" => [value, ""],
            // What was said in a voice message can be in either.
            l if l.split(", ").any(|part| spoken(part).is_some()) => [l, value],
            l => [l, ""],
        };
        for (n, said) in said.into_iter().enumerate() {
            if said.is_empty() && (n > 0 || !image) {
                continue;
            }
            // What it's in. A photo in its bubble, or the picture on a link's card, which isn't one.
            let bare = image && said.is_empty();
            let holds = |o: &&mut Seen| match bare {
                true => !o.said.is_empty(),
                false => o.said.contains(said),
            };
            match seen.iter_mut().filter(|o| inside(&i.frame, &o.whole)).find(holds) {
                Some(o) if bare => {
                    if is_photo(&plain(&parts(o.said, want, &asked.people, now, true).1, false)) {
                        o.shape = i.frame;
                    }
                }
                // The same words again, inside: a bubble in its row.
                Some(o) if i.frame.w < o.shape.w => o.shape = i.frame,
                Some(_) => {}
                None => seen.push(Seen {
                    whole: i.frame,
                    shape: i.frame,
                    said,
                    image,
                    button: i.is_button(),
                }),
            }
        }
    }
    seen.sort_by(|a, b| a.whole.y.total_cmp(&b.whole.y).then(a.whole.x.total_cmp(&b.whole.x)));

    let one_person = asked.people.iter().any(|p| fold(p) == fold(want)) || !want.chars().any(char::is_alphabetic);
    let known = |n: &str| is_number(n) || asked.people.iter().any(|p| fold(p) == fold(n));
    let mut out = Vec::new();
    // Not the small print between them, which can outnumber the texts around a tall one.
    let texts = || {
        let small_print = |said| by_messages(said) || is_replies(said) || when(said, now).is_some() || known(said);
        seen.iter().filter(move |i| i.whole.h >= 28.0 && !small_print(i.said))
    };
    let timed = texts().filter(|i| ending(i.said, now).is_some()).count() * 2 >= texts().count();
    // The voice message just seen: where it is, and whose.
    let mut last: Option<(Frame, Sender)> = None;
    for i in &seen {
        let spot = |line, spoken| Spot {
            line,
            y: i.whole.y,
            h: i.whole.h,
            spoken,
            photo: None,
        };
        let (left, right) = (i.shape.x, s.width - i.shape.x - i.shape.w);
        let wide = i.shape.w > 0.9 * s.width;
        let centered = (left - right).abs() < 12.0;
        let below = last.as_ref().map(|(v, _)| i.whole.y - v.y - v.h);
        let in_voice = below.is_some_and(|b| b < -2.0);
        // How long it is scrolls away sooner than what was said.
        let long = |t: &str| t.contains(':') && t.bytes().all(|b| b.is_ascii_digit() || b == b':');
        if in_voice && (i.image || long(i.said) || (i.button && matches!(fold(i.said).as_str(), "play" | "pause"))) {
            continue;
        }
        if centered && !in_voice {
            if let Some(w) = when(i.said, now) {
                out.push(spot(Line::Time(w), false));
                continue;
            }
            // However wide it is. A text says whose it is, so it isn't one of these.
            if by_messages(i.said) {
                continue;
            }
            // "You named the conversation".
            if !wide && !i.image {
                continue;
            }
        }
        if i.button && is_replies(i.said) {
            continue;
        }
        let small = i.whole.h < 28.0;
        let status = fold(i.said);
        let read = status
            .strip_prefix("read")
            .is_some_and(|r| r.is_empty() || when(r, now).is_some() || matches!(r.trim(), "yesterday" | "today"));
        if small
            && (read
                || matches!(
                    status.as_str(),
                    "delivered" | "edited" | "not delivered" | "sent as text message"
                )
                || is_replies(i.said))
        {
            continue;
        }
        // Above a group's text, and as wide as the screen on some phones. Where texts say when they came,
        // a name alone is never one.
        if !one_person && !in_voice && (timed || (small && left < right)) && known(i.said) {
            out.push(spot(Line::Name(i.said.into()), false));
            continue;
        }
        let (from, text, time) = parts(i.said, want, &asked.people, now, timed);
        // Texts say whose they are and when, and what's right under a voice message without either
        // belongs to it. Where no text says so, there's no telling.
        let unsigned = from.is_none() && time.is_none() && timed;
        let from = from.unwrap_or(match (centered, right < left) {
            (true, _) => Sender::Unclear,
            (_, true) => Sender::You,
            _ => Sender::Them,
        });
        // Its time is the first text's, not one of this place.
        if let Some(quoted) = text.strip_prefix("Reply Preview, ") {
            out.push(spot(Line::Quote(plain(quoted, false)), false));
            last = None;
            continue;
        }
        let reply = text.strip_prefix(REPLY).filter(|_| time.is_some());
        let text = plain(reply.unwrap_or(&text), i.image);
        let under = unsigned && below.is_some_and(|b| b <= 12.0) && last.as_ref().is_some_and(|(_, f)| *f == from);
        let spoken = in_voice || under;
        match &mut last {
            Some((v, _)) if spoken => v.h = v.h.max(i.whole.y + i.whole.h - v.y),
            _ => last = text.starts_with(VOICE).then(|| (i.whole, from.clone())),
        }
        let photo = is_photo(&text).then_some(i.shape);
        let text = if reply.is_some() {
            format!("{REPLY}{text}")
        } else {
            text
        };
        let when = time;
        out.push(Spot {
            photo,
            ..spot(Line::Text { from, text, when }, spoken)
        });
    }
    out
}

pub fn local(utc: i64, zone: Resolver) -> i64 {
    // How far the phone's clock is ahead, found by asking what "now" on it would be in UTC.
    2 * utc - zone.to_utc(utc).unwrap_or(utc)
}

struct Text {
    from: String,
    text: String,
    at: Option<i64>,
    /// `at` is its own time, and not only when its group began.
    own: bool,
    reply_to: Option<String>,
    /// Which line it's from, counted from the newest, which is the same however many come above.
    line: usize,
}

/// How a quoted text begins, enough to know it by.
fn beginning(text: &str) -> String {
    match text.char_indices().nth(80) {
        Some((i, _)) => format!("{}\u{2026}", text[..i].trim_end()),
        None => text.into(),
    }
}

/// How Messages says that a text answers another one, whose words it doesn't always show above it.
const REPLY: &str = "Reply, ";
const EARLIER: &str = "[an earlier text]";

/// Whether what's on the screen is this text that Pickup has. The screen's can be cut short, or have
/// what it answers in front.
fn same_text(shown: &str, known: &str) -> bool {
    let bare = |s: &str| {
        s.to_lowercase()
            .chars()
            .filter(|c| c.is_alphanumeric())
            .collect::<String>()
    };
    let (a, b) = (bare(shown.strip_prefix(REPLY).unwrap_or(shown)), bare(known));
    let (short, long) = if a.len() < b.len() { (&a, &b) } else { (&b, &a) };
    (a == b && !a.is_empty())
        || (short.chars().count() >= 12 && (long.starts_with(short.as_str()) || long.ends_with(short.as_str())))
}

/// Well before the one above it, in minutes of the day, is past midnight. A little is only out of order.
fn past_midnight(above: i64, clock: i64) -> bool {
    above - clock > 60
}

/// When the first of the times above every date was, from texts that Pickup has too: the same words at
/// the same minute of the day. `None` when none is, or when they don't agree.
fn first_time(lines: &[Line], asked: &Asked) -> Option<i64> {
    let mut first = None;
    let (mut above, mut day) = (0, 0);
    let mut found = None;
    for line in lines {
        let (c, text) = match line {
            Line::Time(When::At(_))
            | Line::Text {
                when: Some(When::At(_)),
                ..
            } => break,
            Line::Time(When::Clock(c)) => (*c, None),
            Line::Text {
                when: Some(When::Clock(c)),
                text,
                ..
            } => (*c, Some(text)),
            _ => continue,
        };
        if first.is_some() && past_midnight(above, c) {
            day += 1;
        }
        first = first.or(Some(c));
        above = c;
        let Some(text) = text else { continue };
        let known = asked.known.iter();
        let same = known.filter(|(at, said)| at.rem_euclid(DAY) / MINUTE == c && same_text(text, said));
        let mut days = same.map(|(at, _)| at.div_euclid(DAY) - day);
        // The same words at the same minute of two days say nothing.
        let Some(began) = days.next().filter(|d| days.all(|other| other == *d)) else {
            continue;
        };
        if *found.get_or_insert(began) != began {
            return None;
        }
    }
    let began = found?;
    let last = (began + day) * DAY + above * MINUTE;
    (last <= local(asked.now, asked.zone) + MINUTE).then_some(began * DAY + first? * MINUTE)
}

/// The texts with their times. A text that doesn't give one has that of the nearest above it, and
/// with none above it there's no telling. A time without a day gets it from the date above it, or else
/// from a text that Pickup has too, and never from a guess. A voice message and what was `spoken` in it
/// are one.
fn texts(lines: &[Line], spoken: &[Line], asked: &Asked, want: &str) -> Vec<Text> {
    let today = local(asked.now, asked.zone);
    let mut now: Option<i64> = None;
    let mut began = first_time(lines, asked);
    let (mut first, mut name, mut quoted) = (false, None, None);
    let mut out: Vec<Text> = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        if let (Line::Text { text, .. }, Some(voice)) = (line, out.last_mut()) {
            if i > 0
                && matches!(lines[i - 1], Line::Text { .. })
                && voice.text.starts_with(VOICE)
                && spoken.contains(line)
            {
                voice.text = format!("{} {text}", voice.text);
                continue;
            }
        }
        let time = match line {
            Line::Name(n) => {
                name = Some(n.clone());
                continue;
            }
            Line::Quote(q) => {
                quoted = Some(beginning(q));
                continue;
            }
            Line::Time(w) => Some(*w),
            Line::Text { when, .. } => *when,
        };
        match time {
            Some(When::At(t)) => now = Some(t),
            Some(When::Clock(c)) => {
                now = now.or(began.take()).map(|n| {
                    let t = n.div_euclid(DAY) * DAY + c * MINUTE;
                    match past_midnight(n.rem_euclid(DAY) / MINUTE, c) && t + DAY <= today {
                        true => t + DAY,
                        false => t,
                    }
                })
            }
            None => {}
        }
        let Line::Text { from, text, .. } = line else {
            (first, name, quoted) = (true, None, None);
            continue;
        };
        let reply_to = quoted.take();
        // Without a time Messages didn't say it, and then someone may have written the word.
        let (text, reply_to) = match text.strip_prefix(REPLY) {
            Some(said) if time.is_some() || reply_to.is_some() => {
                (plain(said, false), reply_to.or(Some(EARLIER.into())))
            }
            _ => (text.clone(), reply_to),
        };
        let next = lines.get(i + 1).filter(|n| !spoken.contains(n));
        let maybe = text == VOICE
            && time.is_none()
            && matches!(next, Some(Line::Text { from: f, when: None, text }) if f == from && !text.starts_with('['));
        let from = match from {
            Sender::You => "You".to_string(),
            Sender::Someone(n) => n.clone(),
            Sender::Them => name.clone().unwrap_or_else(|| want.to_string()),
            Sender::Unclear => "unclear".into(),
        };
        out.push(Text {
            from,
            text: if maybe { MAYBE_VOICE.into() } else { text },
            at: now.and_then(|t| asked.zone.to_utc(t)),
            own: time.is_some() || first,
            reply_to,
            line: lines.len() - i,
        });
        first = false;
    }
    for t in &mut out {
        t.text = voice(std::mem::take(&mut t.text));
    }
    out
}

#[derive(Debug, PartialEq)]
pub(super) enum Added {
    Some,
    Nothing,
    /// Nothing in common, so there may be texts in between that weren't seen.
    Gap,
}

/// Put what's on an older screen above what was read, without what both have. `least` is how many
/// lines they need in common to be sure they belong together. Scrolling the other way is the same with
/// both upside down.
pub(super) fn add_above<T: Clone + PartialEq>(read: &mut Vec<T>, screen: Vec<T>, least: usize) -> Added {
    if screen.is_empty() || read.windows(screen.len()).any(|w| w == screen) {
        return Added::Nothing;
    }
    if read.is_empty() {
        *read = screen;
        return Added::Some;
    }
    let most = screen.len().min(read.len());
    let Some(both) = (least.min(most)..=most)
        .rev()
        .find(|&k| screen[screen.len() - k..] == read[..k])
    else {
        return Added::Gap;
    };
    read.splice(0..0, screen[..screen.len() - both].iter().cloned());
    Added::Some
}

/// How far to drag, at most `far`, so that something with `room` left to move still shows after it.
pub(super) fn as_far_as(far: f64, room: f64, height: f64) -> f64 {
    far.min((room / (MOVES * height)).max(SMALLEST_DRAG))
}

/// Whether nothing moved between two screens.
fn still(a: &[Spot], b: &[Spot]) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|(a, b)| a.line == b.line && (a.y - b.y).abs() < 3.0)
}

fn has_keyboard(s: &Screen) -> bool {
    s.items.iter().any(|i| matches!(i.kind.as_str(), "key" | "keyboard"))
}

// The walk.

enum Turn {
    Do(Touch),
    /// It's still changing: look again.
    Wait,
    Done(String),
}

struct Walk<'a> {
    asked: &'a Asked,
    want: String,
    opened: bool,
    /// Opened by its number.
    direct: bool,
    /// While the list was showing, so nobody else's conversation can still be there from before.
    from_list: bool,
    /// That didn't get there, so it goes by the list.
    by_list: bool,
    typed: bool,
    chosen: bool,
    at_top: bool,
    searched: usize,
    steps: usize,
    waits: usize,
    since: Instant,
    dark: usize,
    /// The conversation's own header said it's the right one.
    reading: bool,
    /// It's at the newest texts, where reading begins.
    low: bool,
    lines: Vec<Line>,
    /// What was said in voice messages, which may first be seen without the message above it.
    spoken: Vec<Line>,
    /// The screen before this one.
    last: Vec<Spot>,
    /// The oldest line is one that can't be mistaken for another.
    sure: bool,
    screens: usize,
    /// How many lines the first two screens had.
    two: usize,
    /// How often scrolling moved nothing.
    same: usize,
    far: f64,
    /// It's scrolled by pages. Not any more once one skipped something: a drag goes as far as it should.
    pages: bool,
    /// The last one was.
    paged: bool,
    /// How often to look again before the page counts as standing still.
    gliding: usize,
    returning: bool,
    /// The keyboard was up, and putting it away moves everything too.
    keyboard: bool,
    /// Photos to cut out of a picture of this very screen: which line, and where on it.
    wanted: Vec<(usize, Frame)>,
    photos: Vec<(usize, Photo)>,
}

impl Walk<'_> {
    /// Whether a header is the one of the conversation that was asked for.
    fn right(&self, titles: &[&str], s: &Screen) -> bool {
        let want = fold(&self.want);
        // It may only have the first name, which somebody else can have too.
        let short = |t: &str| {
            let t = fold(t);
            !t.is_empty() && t.split(' ').all(|w| want.split(' ').any(|n| n == w))
        };
        let full = titles.iter().any(|t| headed(t, &self.want, &self.asked.people));
        // Which way it was opened says whose it is.
        let opened = self.reading || self.chosen || self.from_list;
        (full || titles.iter().any(|t| short(t))) && (opened || (full && self.telling()) || self.signed(s))
    }

    /// Whether a header with the whole name can only be theirs. "Robin" can be Robin Miller's, and
    /// "Mary Ann" Mary Ann Smith's.
    fn telling(&self) -> bool {
        let want = without_emoji(&self.want);
        let within = |p: &String| {
            let p = without_emoji(p);
            p != want && want.split(' ').all(|w| p.split(' ').any(|n| n == w))
        };
        let whole = want.contains(' ') && !self.asked.people.iter().any(within);
        !self.asked.shared && (is_number(&self.want) || whole)
    }

    /// Whether a text on it says it's from them, by their whole name, and none is from anybody else.
    fn signed(&self, s: &Screen) -> bool {
        let now = local(self.asked.now, self.asked.zone);
        let mut theirs = false;
        for i in &s.items {
            match parts(&i.label, &self.want, &self.asked.people, now, false).0 {
                Some(Sender::Them) => theirs = true,
                Some(Sender::Someone(_)) => return false,
                _ => {}
            }
        }
        theirs && !self.asked.shared
    }

    /// Opened by its number and not there yet: look again, and then go by the list.
    fn not_yet(&mut self) -> bool {
        if !self.direct || self.by_list {
            return false;
        }
        self.by_list = !self.patient();
        if self.by_list {
            (self.waits, self.steps) = (0, 0);
        }
        !self.by_list
    }

    fn wait(&mut self, or: impl Into<String>) -> Result<Turn, Trouble> {
        match self.patient() {
            true => Ok(Turn::Wait),
            false => stop(or),
        }
    }

    fn patient(&mut self) -> bool {
        if self.waits == 0 {
            self.since = Instant::now();
        }
        self.waits += 1;
        self.waits <= PATIENCE || self.since.elapsed() < CHANGES
    }

    /// What to do about this screen, and nothing more than [`allowed`] lets through.
    fn act(&mut self, s: &Screen) -> Result<(Step, Option<String>), Trouble> {
        let step = |act, slow| Step {
            act,
            slow,
            picture: false,
        };
        match self.next(s)? {
            Turn::Do(touch) => {
                self.waits = 0;
                // Texts don't glide on after a drag, but the end of the list bounces, and older ones
                // may still be loading.
                let slow = !self.low || self.same > 0;
                // By a page where that goes: nothing is touched, and the next screen comes with it. The
                // keyboard only goes away by a drag, and one that moved nothing gets a finger too.
                self.paged = self.pages && self.reading && self.same == 0 && !has_keyboard(s);
                self.pages &= !self.returning;
                self.gliding = 0;
                let act = match allowed(&touch, s, &self.want)? {
                    Act::Drag(from, to) if self.paged => Act::Page(from, to),
                    act => act,
                };
                match touch {
                    Touch::Open => self.opened = true,
                    Touch::Chat(_) => {
                        self.direct = true;
                        self.from_list = at_list(s);
                    }
                    Touch::Name => self.typed = true,
                    Touch::Row(_) => self.chosen = true,
                    Touch::Search => self.searched += 1,
                    _ => {}
                }
                Ok((step(Some(act), slow), None))
            }
            Turn::Wait => Ok((step(None, false), None)),
            Turn::Done(why) => Ok((step(None, false), Some(why))),
        }
    }

    fn next(&mut self, s: &Screen) -> Result<Turn, Trouble> {
        if let Some(what) = in_the_way(s) {
            return stop(format!("There's {what} on the iPhone, so Pickup left it alone."));
        }
        if !is_messages(s) && gate::is_sign_in_request(s) {
            return stop("There's a sign-in request on the iPhone, so Pickup left it alone.");
        }
        // Only words on a picture, so there's no telling which app it is. One that could be about
        // signing in is left alone, and once Messages is open it's the phone being slow.
        let ours = self.opened || self.direct || self.reading;
        if s.from_picture && !ours && s.about_codes() {
            return stop(
                "The iPhone may be showing something about signing in, so Pickup left it alone. Finish that there, then try again.",
            );
        }
        if s.from_picture && ours {
            self.dark += 1;
            return match self.dark > DARK {
                false => Ok(Turn::Wait),
                true => stop("Messages stopped saying what's on the iPhone's screen."),
            };
        }
        self.dark = 0;
        // With a name that proves nothing it goes to the list first.
        if let (false, Some(number)) = (self.direct || (self.asked.shared && !at_list(s)), &self.asked.number) {
            return Ok(Turn::Do(Touch::Chat(number.clone())));
        }
        if !is_messages(s) {
            if self.opened || self.reading {
                return self.wait("Another app is in front on the iPhone, so Pickup stopped.");
            }
            return Ok(match self.not_yet() {
                true => Turn::Wait,
                false => Turn::Do(Touch::Open),
            });
        }
        self.steps += 1;
        if !self.reading && self.steps > STEPS {
            return stop("Pickup couldn't get to that conversation in Messages on the iPhone.");
        }
        match place(s) {
            Place::Conversation { titles, top, bottom, .. } => {
                if self.right(&titles, s) {
                    let there = self.reading || !lines(s, (top, bottom), self.asked, &self.want).is_empty();
                    if !there && self.not_yet() {
                        return Ok(Turn::Wait);
                    }
                    if there || self.chosen || !self.direct {
                        self.reading = true;
                        return match self.at_newest(s, (top, bottom)) {
                            true => self.read(s, (top, bottom)),
                            false => Ok(Turn::Do(Touch::Newer(DRAG))),
                        };
                    }
                }
                if self.reading || self.chosen {
                    return self.wait("A different conversation is open on the iPhone, so Pickup didn't read it.");
                }
                Ok(match self.not_yet() {
                    true => Turn::Wait,
                    false => Turn::Do(Touch::Back),
                })
            }
            _ if !self.reading && self.not_yet() => Ok(Turn::Wait),
            Place::New { .. } if self.by_list || (self.asked.shared && !self.direct) => Ok(Turn::Do(Touch::Back)),
            _ if self.reading => self.wait("The conversation was closed on the iPhone, so Pickup stopped."),
            Place::Other | Place::New { .. } => self.wait(
                "Messages on the iPhone is showing something else, so Pickup left it alone. Go back to the list there, then try again.",
            ),
            Place::List { .. } if self.chosen => self.wait("The conversation didn't open on the iPhone. Try again."),
            Place::List { search, cancel, rows, .. } => self.find(search, cancel, &rows),
        }
    }

    fn find(&mut self, search: Option<&Item>, cancel: Option<&Item>, rows: &[&Item]) -> Result<Turn, Trouble> {
        // Left over from before: what's listed isn't the whole list.
        let old_search = !self.typed && search.is_some_and(|f| held(f).is_some());
        if old_search {
            return match cancel {
                Some(_) => Ok(Turn::Do(Touch::Back)),
                None => stop("There's an old search in Messages on the iPhone. Clear it there, then try again."),
            };
        }
        if self.asked.shared {
            return stop(format!(
                "Pickup has more than one number for \"{}\", and the iPhone didn't open the conversation with this one, so Pickup read nothing. Try again, or ask for the other number.",
                self.want
            ));
        }
        let mut hits: Vec<&&Item> = rows.iter().filter(|i| called(&i.label, &self.want)).collect();
        // A row and the name in it are one, and so are a row's own parts.
        hits.sort_by(|a, b| a.frame.y.total_cmp(&b.frame.y).then(b.frame.w.total_cmp(&a.frame.w)));
        hits.dedup_by(|b, a| {
            b.frame.center().1 <= a.frame.y + a.frame.h
                && a.frame.x < b.frame.x + b.frame.w
                && b.frame.x < a.frame.x + a.frame.w
        });
        if hits.len() > 1 && !self.typed {
            return stop(format!(
                "Messages has more than one conversation called \"{}\", so Pickup opened neither.",
                self.want
            ));
        }
        // After a search the conversation comes first, and texts that mention the name below it.
        if let Some(hit) = hits.first() {
            return Ok(Turn::Do(Touch::Row((**hit).clone())));
        }
        if self.typed {
            // Asked for without the emoji it has on the phone.
            let mut names: Vec<&str> = rows.iter().filter_map(|i| row_name(&i.label)).collect();
            names.retain(|n| without_emoji(n) == without_emoji(&self.want) && fold(n) != fold(&self.want));
            names.sort_by_key(|n| fold(n));
            names.dedup_by_key(|n| fold(n));
            if let [only] = names[..] {
                self.want = only.into();
                return self.find(search, cancel, rows);
            }
            // Only ever that very name: opening somebody else's marks it read and hands it over.
            let want = fold(&self.want);
            let mut close: Vec<&str> = rows.iter().filter_map(|i| row_name(&i.label)).collect();
            close.retain(|n| want.split(' ').any(|w| fold(n).split(' ').any(|n| n.starts_with(w))));
            close.sort_by_key(|n| fold(n));
            close.dedup_by_key(|n| fold(n));
            close.truncate(5);
            let close = match close[..] {
                [] => String::new(),
                _ => format!(" Close to it: {}. Ask which one is meant.", close.join(", ")),
            };
            return self.wait(format!(
                "Messages on the iPhone has no conversation called \"{}\".{close}",
                self.want
            ));
        }
        match search {
            Some(f) if f.focused => Ok(Turn::Do(Touch::Name)),
            Some(_) if self.searched < 2 => Ok(Turn::Do(Touch::Search)),
            None if !self.at_top => {
                self.at_top = true;
                Ok(Turn::Do(Touch::Older(DRAG)))
            }
            _ => stop("Pickup couldn't use the search field in Messages on the iPhone."),
        }
    }

    /// A conversation that just opened shows its newest texts. One that was open already may be
    /// scrolled up, and then it goes down until nothing moves.
    fn at_newest(&mut self, s: &Screen, (top, bottom): (f64, f64)) -> bool {
        if !self.low {
            let spots = lines(s, (top, bottom), self.asked, &self.want);
            let filled = spots
                .first()
                .is_some_and(|f| f.y <= top + 2.0 && f.y + f.h >= bottom - 2.0);
            self.low = self.chosen || has_keyboard(s) || (!filled && still(&spots, &self.last));
            self.last = if self.low { Vec::new() } else { spots };
        }
        self.low
    }

    /// No time anywhere, neither above the texts nor in them.
    fn timeless(&self) -> bool {
        let timed = |l: &Line| matches!(l, Line::Time(_) | Line::Text { when: Some(_), .. });
        !self.lines.iter().any(timed)
    }

    /// Read this screen, and note the photos on it that show as well now as they ever will.
    fn read(&mut self, s: &Screen, (top, bottom): (f64, f64)) -> Result<Turn, Trouble> {
        let turn = self.take_in(s, (top, bottom))?;
        let down = match turn {
            // A page goes as far as there's room for texts, at most.
            Turn::Do(Touch::Older(far)) => (MOVES * far * s.height).max(if self.pages { bottom - top } else { 0.0 }),
            Turn::Done(_) => s.height,
            _ => return Ok(turn),
        };
        let shows = |y: f64, h: f64| (y + h).min(bottom) - y.max(top);
        let seen: Vec<_> = self.last.iter().map(|i| &i.line).collect();
        let at = self
            .lines
            .windows(seen.len().max(1))
            .position(|w| w.iter().eq(seen.iter().copied()));
        let Some(at) = at.filter(|_| self.asked.photos) else {
            return Ok(turn);
        };
        for (i, spot) in self.last.iter().enumerate().rev() {
            let line = self.lines.len() - at - i;
            let Some(f) = spot.photo else { continue };
            let now = shows(f.y, f.h);
            let best = now > 40.0 && now >= shows(f.y + down, f.h);
            if best && self.photos.iter().all(|p| p.0 != line) && self.photos.len() + self.wanted.len() < PHOTOS {
                let (x, y) = (f.x.max(0.0), f.y.max(top));
                let part = Frame {
                    x: x / s.width,
                    y: y / s.height,
                    w: ((f.x + f.w).min(s.width) - x) / s.width,
                    h: now / s.height,
                };
                self.wanted.push((line, part));
            }
        }
        // The picture comes after the list, so by then a page that glides on is somewhere else.
        if self.gliding > 0 && !self.wanted.is_empty() {
            self.wanted.clear();
            return Ok(Turn::Wait);
        }
        Ok(turn)
    }

    /// Cut the photos out of the picture of the screen they were seen on.
    async fn cut_out(&mut self, picture: Option<Picture>) {
        let (which, parts): (Vec<_>, Vec<_>) = std::mem::take(&mut self.wanted).into_iter().unzip();
        if let Some(picture) = picture {
            let cut = photo::cut(&picture, parts).await;
            self.photos
                .extend(which.into_iter().zip(cut).filter_map(|(line, p)| Some((line, p?))));
        }
    }

    fn take_in(&mut self, s: &Screen, (top, bottom): (f64, f64)) -> Result<Turn, Trouble> {
        let spots = lines(s, (top, bottom), self.asked, &self.want);
        for spot in spots.iter().filter(|i| i.spoken) {
            if !self.spoken.contains(&spot.line) {
                self.spoken.push(spot.line.clone());
            }
        }
        let first = spots.first().map_or((bottom, 0.0), |f| (f.y, f.h));
        let sure = match spots.first() {
            Some(Spot {
                line: Line::Text { text, .. },
                h,
                ..
            }) => *h > (bottom - top) / 2.0 || text.len() >= 100,
            _ => false,
        };
        // Only the middle of a tall one shows. If the phone says where just that part is, it's in
        // the same place on every screen, so not moving says nothing.
        let filled = first.0 <= top + 2.0 && first.0 + first.1 >= bottom - 2.0;
        let still = still(&spots, &self.last);
        let again = self.gliding > 0;
        self.gliding = match s.moved {
            Some(m) if m != 0.0 => GLIDES,
            _ if still => 0,
            _ => self.gliding.saturating_sub(1),
        };
        let both = self.both(&spots, s.moved);
        let seen: Vec<Line> = spots.iter().map(|i| i.line.clone()).collect();
        self.last = spots;
        let keyboard = std::mem::replace(&mut self.keyboard, has_keyboard(s));
        let smallest = self.far <= SMALLEST_DRAG;
        let added = match both {
            Some(both) if both < seen.len() => {
                self.lines.splice(0..0, seen[..seen.len() - both].iter().cloned());
                Added::Some
            }
            Some(_) => Added::Nothing,
            None => add_above(&mut self.lines, seen, if smallest || self.sure { 1 } else { 2 }),
        };
        match added {
            Added::Some => {
                self.screens += 1;
                (self.same, self.returning, self.sure) = (0, false, sure);
            }
            Added::Nothing if self.returning => self.returning = false,
            // Only looked at once more, to see whether it stands still.
            Added::Nothing if again => {}
            Added::Nothing if still && !filled => self.same += 1,
            // Further up in a tall text or photo, or in photos that all look the same.
            Added::Nothing => self.same = 0,
            Added::Gap if smallest || self.returning => return Ok(Turn::Done(LOST.into())),
            Added::Gap => {
                self.returning = true;
                let back = Touch::Newer(self.far);
                if self.paged {
                    // Back by a page too, and from there on by hand.
                    return Ok(Turn::Do(back));
                }
                if !keyboard {
                    self.far /= 2.0;
                }
                return Ok(Turn::Do(back));
            }
        }
        if self.screens <= 2 {
            self.two = self.lines.len();
        }
        let texts = texts(&self.lines, &self.spoken, self.asked, &self.want);
        let times: Vec<_> = texts.iter().map(|t| t.at).collect();
        let (from, found) = stretch(&times, self.asked.since, self.asked.limit);
        if found.is_some() {
            // A text from after `since` in a group that began before it can't be told apart.
            let unsure = found == Some(Stop::Since) && texts.get(from.wrapping_sub(1)).is_some_and(|t| !t.own);
            return Ok(Turn::Done(match unsure {
                true => "since (texts that don't give a time of their own were left out)".into(),
                false => stopped_at(found),
            }));
        }
        // The only time in a busy half hour can be above all of it, many screens up.
        if self.timeless() && texts.len() > self.asked.limit {
            return Ok(Turn::Done(UNCLEAR.into()));
        }
        // Older texts can take a moment to load, so it tries twice, but not where a conversation
        // begins the way they all do, with what kind it is or a time.
        let begins = self
            .last
            .first()
            .is_some_and(|f| matches!(f.line, Line::Time(_)) && f.y >= top);
        if self.same >= if begins { 1 } else { 2 } {
            // Where a conversation starts, all of its first text shows.
            let start = !self.last.is_empty() && first.0 > top - 40.0;
            return Ok(Turn::Done(if start { stopped_at(None) } else { LOST.into() }));
        }
        Ok(Turn::Do(Touch::Older(self.reach(s, bottom))))
    }

    /// How many of the lines on this screen were at the top of the one before it, going by how far the
    /// phone says they moved. The words alone can't tell when the same text came several times in a row.
    fn both(&self, now: &[Spot], moved: Option<f64>) -> Option<usize> {
        let moved = moved.filter(|m| *m != 0.0 && !self.returning)?;
        // It has to be what was read last.
        let last = self.last.iter().map(|i| &i.line);
        if self.last.is_empty() || !last.eq(self.lines.iter().take(self.last.len())) {
            return None;
        }
        (1..=now.len().min(self.last.len())).find(|&k| {
            let mut pairs = now[now.len() - k..].iter().zip(&self.last);
            pairs.all(|(a, b)| a.line == b.line && (a.y - b.y - moved).abs() < 3.0)
        })
    }

    /// As far as it can go with the topmost texts still showing after it, which the next screen is
    /// joined to this one by. With the keyboard up it goes all the way, because that puts it away.
    fn reach(&self, s: &Screen, bottom: f64) -> f64 {
        let least = if self.sure { 1 } else { 2 };
        match self.last.get(least - 1) {
            Some(i) if !has_keyboard(s) => as_far_as(self.far, bottom - i.y - (i.h / 2.0).min(40.0), s.height),
            _ => self.far,
        }
    }

    fn finish(mut self, mut why: String) -> Result<Conversation, Trouble> {
        // Without any time there's no telling how old they are, so it's two screens and no more.
        if self.timeless() && self.screens >= 2 && (self.lines.len() > self.two || why != stopped_at(Some(Stop::Limit)))
        {
            why = UNCLEAR.into();
            self.lines.drain(..self.lines.len() - self.two);
        }
        let mut texts = texts(&self.lines, &self.spoken, self.asked, &self.want);
        if texts.is_empty() {
            return stop("Pickup opened the conversation on the iPhone but couldn't make out any texts in it.");
        }
        let times: Vec<_> = texts.iter().map(|t| t.at).collect();
        let (from, _) = stretch(&times, self.asked.since, self.asked.limit);
        texts.drain(..from);
        // The newest first, as many as there's room for.
        let words: usize = texts.iter().map(|t| t.text.len() / 3 + 45).sum();
        let (mut room, mut bytes) = (TOKENS.saturating_sub(words), PHOTO_BYTES);
        let mut kept = Vec::new();
        let mut left_out = 0;
        for (i, t) in texts.iter().enumerate().rev().filter(|(_, t)| is_photo(&t.text)) {
            let taken = self
                .photos
                .iter()
                .position(|p| p.0 == t.line)
                .map(|p| self.photos.swap_remove(p).1);
            let fits = taken.filter(|p| {
                let (tokens, size) = ((p.width * p.height / 750) as usize, p.picture.base64.len());
                let fits = kept.len() < PHOTOS && tokens <= room && size <= bytes;
                if fits {
                    (room, bytes) = (room - tokens, bytes - size);
                }
                fits
            });
            match fits {
                Some(photo) => kept.push((i, photo)),
                None => left_out += 1,
            }
        }
        kept.reverse();
        let mut photos = Vec::new();
        for (n, (i, photo)) in (1..).zip(kept) {
            let text = &mut texts[i].text;
            let kind = if text.contains("video") { "video" } else { "photo" };
            let name = format!("{kind} {n}");
            let still = if kind == "video" { ", still picture" } else { "" };
            *text = match text.trim_matches(['[', ']']) {
                "photo" | "video" => format!("[{name}{still}]"),
                several => format!("[{name}{still}, one of {several}]"),
            };
            photos.push(ConversationPhoto {
                name,
                image_base64: photo.picture.base64,
                mime: photo.picture.mime,
            });
        }
        Ok(Conversation {
            with: self.want,
            texts: texts
                .into_iter()
                .map(|t| ConversationText {
                    from: t.from,
                    time: t.at.map_or_else(|| "unclear".into(), iso_utc),
                    text: t.text,
                    reply_to: t.reply_to,
                })
                .collect(),
            stopped_at: why,
            photos,
            photos_left_out: (self.asked.photos && left_out > 0).then_some(left_out),
        })
    }

    /// Something went wrong. What was read before that still counts: it's the newest part, and only
    /// ever from the right conversation.
    fn cut_short(self, trouble: Trouble) -> Result<Conversation, Trouble> {
        self.finish(format!("stopped early, older texts are missing: {trouble}"))
            .map_err(|_| trouble)
    }
}

/// The label of the photo or video called `name`, without it: "[photo 2, one of 3 photos]" is
/// "[3 photos]" again.
pub fn without_photo(label: &str, name: &str) -> Option<String> {
    let rest = label.strip_prefix('[')?.strip_prefix(name)?.strip_suffix(']')?;
    if !rest.is_empty() && !rest.starts_with(", ") {
        return None;
    }
    let several = rest.split_once(", one of ").map(|(_, several)| several);
    Some(format!("[{}]", several.or(name.split(' ').next())?))
}

const UNCLEAR: &str = "unclear times";
const LOST: &str = "lost its place while scrolling, older texts are missing";
const LATE: &str = "out of time, older texts are missing";

/// The whole way: open Messages, find the conversation, read it upwards as far as asked. `go_on` is
/// asked before every step (the switch, a sign-in that just arrived).
pub async fn read(
    phone: &impl Phone,
    asked: &Asked,
    go_on: impl Fn() -> Result<(), Trouble> + Send + Sync,
) -> Result<Conversation, Trouble> {
    let began = Instant::now();
    let looks = AtomicUsize::new(0);
    let late = || {
        looks.fetch_add(1, Ordering::Relaxed);
        began.elapsed().saturating_sub(phone.waited()) > BUDGET
    };
    let read = read_until(phone, asked, go_on, late).await;
    // How long, and never who or what.
    log::info!(
        "phone screen: {} a conversation in {:.1} s, {} steps",
        if read.is_ok() { "read" } else { "couldn't read" },
        began.elapsed().as_secs_f64(),
        looks.into_inner(),
    );
    read
}

async fn read_until(
    phone: &impl Phone,
    asked: &Asked,
    go_on: impl Fn() -> Result<(), Trouble> + Send + Sync,
    late: impl Fn() -> bool,
) -> Result<Conversation, Trouble> {
    let mut walk = Walk {
        asked,
        want: asked.with.clone(),
        opened: false,
        direct: false,
        from_list: false,
        by_list: false,
        typed: false,
        chosen: false,
        at_top: false,
        searched: 0,
        steps: 0,
        waits: 0,
        since: Instant::now(),
        dark: 0,
        reading: false,
        low: false,
        lines: Vec::new(),
        spoken: Vec::new(),
        last: Vec::new(),
        sure: false,
        screens: 0,
        two: 0,
        same: 0,
        far: DRAG,
        pages: true,
        paged: false,
        gliding: 0,
        returning: false,
        wanted: Vec::new(),
        photos: Vec::new(),
        keyboard: false,
    };
    loop {
        let mut done = None;
        let step = phone.step(|s| {
            go_on()?;
            let (mut step, why) = walk.act(s)?;
            step.picture = !walk.wanted.is_empty();
            let (lines, screens) = (walk.lines.len(), walk.screens);
            log::debug!(
                "phone screen: {lines} lines from {screens} screens, a page moved {:?}",
                s.moved
            );
            done = why;
            Ok(step)
        });
        match step.await {
            Ok(picture) => walk.cut_out(picture).await,
            Err(t) => return walk.cut_short(t),
        }
        if let Some(why) = done {
            return walk.finish(why);
        }
        // Called once for every step.
        if late() {
            return walk.finish(LATE.into());
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use tug_bridge::protocol::PhoneApp;

    use super::*;
    use crate::phone_link::photo::tests::{painted, reds};
    use crate::phone_link::screen::App;

    const W: f64 = 440.0;
    const H: f64 = 956.0;
    /// Thursday, December 24, 2026, 18:00, on a phone whose clock is UTC.
    const NOW: i64 = 1_798_135_200_000;
    const HOUR: i64 = 60 * MINUTE;

    fn item(kind: &str, label: &str, (x, y, w, h): (f64, f64, f64, f64)) -> Item {
        Item {
            kind: kind.into(),
            label: label.into(),
            frame: Frame { x, y, w, h },
            enabled: true,
            ..Item::default()
        }
    }

    fn app(id: &str, items: Vec<Item>) -> Screen {
        Screen {
            width: W,
            height: H,
            apps: vec![App {
                id: Some(id.into()),
                name: None,
            }],
            items,
            from_picture: false,
            moved: None,
        }
    }

    /// One line of a made-up conversation. A time in the middle, or a text on one side.
    #[derive(Clone)]
    enum L {
        T(String),
        Them(String),
        Me(String),
        /// Whose text follows, in a group.
        Who(&'static str),
        /// Anything else, and how much room it takes. Its items' heights are from its top.
        Else(f64, Vec<Item>),
    }

    impl L {
        fn room(&self) -> f64 {
            match self {
                L::Else(room, _) => *room,
                _ => 60.0,
            }
        }

        fn items(&self, y: f64) -> Vec<Item> {
            let mut items = match self {
                L::T(s) => vec![item("text", s, (140.0, 0.0, 160.0, 16.0))],
                L::Who(s) => vec![item("text", s, (30.0, 0.0, 90.0, 16.0))],
                L::Them(s) => vec![item("text", s, (16.0, 0.0, 220.0, 40.0))],
                L::Me(s) => vec![item("text", s, (204.0, 0.0, 220.0, 40.0))],
                L::Else(_, items) => items.clone(),
            };
            items.iter_mut().for_each(|i| i.frame.y += y);
            items
        }
    }

    /// Someone else's text, as tall as its words make it: 38 characters to a line of 22 points.
    fn tall(kind: &str, label: &str) -> L {
        let h = (label.len() as f64 / 38.0).ceil() * 22.0 + 18.0;
        L::Else(h + 20.0, vec![item(kind, label, (16.0, 0.0, 300.0, h))])
    }

    /// Made-up words, no two sentences the same.
    fn speech(characters: usize) -> String {
        let mut said = String::new();
        for i in 0.. {
            if said.len() >= characters {
                break;
            }
            said += &format!("Sentence {i} is about nothing at all. ");
        }
        said.trim().into()
    }

    fn them(s: &str) -> L {
        L::Them(s.into())
    }

    fn me(s: &str) -> L {
        L::Me(s.into())
    }

    fn t(s: &str) -> L {
        L::T(s.into())
    }

    fn chat_screen(header: &str, lines: &[L]) -> Screen {
        let mut items = vec![
            item("button", "358 unread", (8.0, 60.0, 44.0, 44.0)),
            Item {
                value: Some("Show Conversation Details".into()),
                ..item("button", header, (150.0, 70.0, 140.0, 40.0))
            },
            item("button", "FaceTime", (384.0, 60.0, 44.0, 44.0)),
            item("text_field", "iMessage", (60.0, 890.0, 300.0, 40.0)),
            item("button", "Send", (380.0, 890.0, 40.0, 40.0)),
        ];
        let mut y = 130.0;
        for l in lines {
            items.extend(l.items(y));
            y += l.room();
        }
        app(MESSAGES, items)
    }

    #[derive(Debug, Clone, PartialEq)]
    enum At {
        Home,
        List,
        /// The search field has the cursor, and this in it.
        Search(String),
        Chat(usize),
        /// A new message, to a number there's no conversation with.
        New,
    }

    /// Messages as it behaves, made up. A tap on anything the walk has no business with panics.
    struct Fake {
        chats: Vec<(&'static str, Vec<L>)>,
        /// How many are in the list without searching.
        listed: usize,
        /// And how far a conversation is scrolled up, in points.
        at: Mutex<(At, usize)>,
        done: Mutex<Vec<Act>>,
        /// Something in front from this step on.
        surprise: Option<(usize, Screen)>,
        /// And away again at this one.
        gone: usize,
        looks: Mutex<usize>,
        /// How far the list glides, next to the drag itself.
        glide: f64,
        /// The phone only says where the part of a text on the screen is.
        clipped: bool,
        /// Which number leads to which conversation, and how many looks later it's there.
        numbers: Vec<(&'static str, usize)>,
        slow: usize,
        coming: Mutex<Option<(At, usize)>>,
        keyboard: Mutex<bool>,
        /// The conversation Messages was left at.
        left: Option<usize>,
        /// Headers only have the first name.
        short: bool,
        /// The engine or the phone gives up at this step.
        breaks: Option<(usize, Trouble)>,
        pictures: Mutex<usize>,
        /// How far a page goes. The engine doesn't know pages without it, and it's that drag.
        page: Option<f64>,
        /// The page after this many moves nothing.
        stuck: usize,
        /// How much further it still glides after a page's answer.
        glides: usize,
        /// What came with a page, for the next look, and what's left to glide.
        ahead: Mutex<Option<f64>>,
        rest: Mutex<usize>,
        /// Where it was at the last look, which is what a page counts from.
        seen: Mutex<usize>,
    }

    const ROWS: usize = 12;
    const ROOM: f64 = 60.0 * ROWS as f64;

    impl Fake {
        fn new(chats: Vec<(&'static str, Vec<L>)>) -> Fake {
            Fake {
                listed: chats.len(),
                chats,
                at: Mutex::new((At::Home, 0)),
                done: Mutex::default(),
                surprise: None,
                gone: usize::MAX,
                looks: Mutex::default(),
                glide: 0.88,
                clipped: false,
                numbers: Vec::new(),
                slow: 0,
                coming: Mutex::default(),
                keyboard: Mutex::default(),
                left: None,
                short: false,
                breaks: None,
                pictures: Mutex::default(),
                page: None,
                stuck: usize::MAX,
                glides: 0,
                ahead: Mutex::default(),
                rest: Mutex::default(),
                seen: Mutex::default(),
            }
        }

        /// How far up a conversation goes.
        fn most(&self, i: usize) -> usize {
            let all: f64 = self.chats[i].1.iter().map(L::room).sum();
            (all - ROOM).max(0.0).round() as usize
        }

        fn row(&self, i: usize) -> String {
            let preview = "\u{fffc} see you there & then";
            match i % 3 {
                0 => format!("{}, Unread, Primary SIM, {preview}, 10:42 AM", self.chats[i].0),
                1 => format!("{}, Pinned", self.chats[i].0),
                _ => format!("{}, Primary SIM, {preview}, Yesterday", self.chats[i].0),
            }
        }

        fn list(&self, chats: impl Iterator<Item = usize>) -> Vec<Item> {
            let mut items = vec![
                item("heading", "Messages", (16.0, 100.0, 200.0, 40.0)),
                item("button", "Compose", (384.0, 60.0, 44.0, 44.0)),
            ];
            for (n, i) in chats.enumerate() {
                let y = 160.0 + 80.0 * n as f64;
                items.push(item("cell", &self.row(i), (0.0, y, W, 76.0)));
                items.push(item("text", self.chats[i].0, (80.0, y + 8.0, 200.0, 22.0)));
            }
            items
        }

        fn screen(&self) -> Screen {
            let (at, up) = self.at.lock().unwrap().clone();
            match at {
                At::Home => app(
                    "com.example.notes",
                    vec![item("button", "New note", (20.0, 100.0, 200.0, 40.0))],
                ),
                At::List => {
                    let mut items = self.list(0..self.listed);
                    let mut field = item("search_field", "", (20.0, 880.0, 330.0, 44.0));
                    field.value = Some("Search".into());
                    items.push(field);
                    app(MESSAGES, items)
                }
                At::Search(typed) => {
                    let hits = (0..self.chats.len())
                        .filter(|&i| !typed.is_empty() && fold(self.chats[i].0).contains(&fold(&typed)));
                    let mut items = self.list(hits);
                    let mut field = item("search_field", "", (20.0, 500.0, 330.0, 44.0));
                    field.focused = true;
                    field.value = Some(if typed.is_empty() { "Search".into() } else { typed });
                    items.push(field);
                    items.push(item("button", "Cancel", (360.0, 500.0, 70.0, 44.0)));
                    items.push(item("key", "q", (4.0, 640.0, 40.0, 50.0)));
                    app(MESSAGES, items)
                }
                At::New => {
                    let mut to = item("text_field", "To:", (20.0, 120.0, 400.0, 40.0));
                    to.value = Some("+1 (555) 010-0177".into());
                    let items = vec![
                        item("button", "Cancel", (8.0, 60.0, 70.0, 44.0)),
                        to,
                        item("text_field", "iMessage", (60.0, 480.0, 300.0, 40.0)),
                        item("key", "q", (4.0, 640.0, 40.0, 50.0)),
                    ];
                    app(MESSAGES, items)
                }
                At::Chat(i) => {
                    let name = self.chats[i].0;
                    let first = name.split(' ').next().filter(|_| self.short);
                    let mut s = chat_screen(first.unwrap_or(name), &[]);
                    let mut y = 130.0 - (self.most(i) - up) as f64;
                    for l in &self.chats[i].1 {
                        s.items.extend(l.items(y));
                        y += l.room();
                    }
                    if *self.keyboard.lock().unwrap() {
                        // What fitted above the message box is now above the keyboard.
                        let lift = (self.most(i) as f64).min(1.0) * 410.0;
                        let lines = s.items.iter_mut().filter(|i| i.frame.y >= 104.0 || i.frame.y < 60.0);
                        lines.for_each(|i| i.frame.y -= if i.frame.y == 890.0 { 410.0 } else { lift });
                        s.items.push(item("key", "q", (4.0, 640.0, 40.0, 50.0)));
                    }
                    s.items.retain(|i| i.frame.y < H && i.frame.y + i.frame.h > 0.0);
                    if self.clipped {
                        for f in s.items.iter_mut().map(|i| &mut i.frame) {
                            let end = (f.y + f.h).min(H);
                            f.y = f.y.max(0.0);
                            f.h = end - f.y;
                        }
                    }
                    s
                }
            }
        }

        fn does(&self, act: &Act) {
            if let (Act::Page(from, to), Some(far)) = (act, self.page) {
                assert!(!*self.keyboard.lock().unwrap(), "a page can't put the keyboard away");
                let mut now = self.at.lock().unwrap();
                let At::Chat(i) = now.0 else {
                    panic!("a page of {:?}", now.0)
                };
                let mut done = self.done.lock().unwrap();
                let pages = done.iter().filter(|a| matches!(a, Act::Page(..))).count();
                let far = if pages == self.stuck { 0.0 } else { far };
                let before = now.1;
                now.1 = match to > from {
                    true => (before + far as usize).min(self.most(i)),
                    false => before.saturating_sub(far as usize),
                };
                // The answer comes while there's still some way to go.
                let gone = now.1.abs_diff(before);
                let rest = self.glides.min(gone / 2) * usize::from(to > from);
                now.1 -= rest;
                *self.rest.lock().unwrap() = rest;
                *self.ahead.lock().unwrap() = Some(now.1.abs_diff(*self.seen.lock().unwrap()) as f64);
                done.push(act.clone());
                return;
            }
            let drag = match act {
                Act::Page(from, to) => Act::Drag(*from, *to),
                act => act.clone(),
            };
            let act = &drag;
            let shown = self.screen();
            let mut now = self.at.lock().unwrap();
            let (at, up) = now.clone();
            *now = match (act, at) {
                (Act::Open(id), _) if id == MESSAGES => (self.left.map_or(At::List, At::Chat), 0),
                (Act::Chat(number), at) => {
                    let there = self
                        .numbers
                        .iter()
                        .find(|n| n.0 == number)
                        .map_or(At::New, |n| At::Chat(n.1));
                    *self.coming.lock().unwrap() = Some((there, self.slow));
                    match (at, self.left) {
                        (At::Home, Some(i)) => (At::Chat(i), 0),
                        (at, _) => (at, up),
                    }
                }
                (Act::Type(text), At::Search(held)) if held.is_empty() => (At::Search(text.clone()), 0),
                (Act::Drag(from, to), At::Chat(i)) => {
                    let by = ((to - from) * self.glide).round() as isize;
                    *self.keyboard.lock().unwrap() = false;
                    (At::Chat(i), up.saturating_add_signed(by).min(self.most(i)))
                }
                (Act::Drag(..), at) => (at, 0),
                (Act::Tap(x, y), at) => {
                    let on = shown
                        .items
                        .iter()
                        .rev()
                        .find(|i| i.frame.has((*x, *y)))
                        .expect("a tap on nothing");
                    let row = self
                        .chats
                        .iter()
                        .position(|c| on.label == c.0 || on.label.starts_with(&format!("{}, ", c.0)));
                    let says = match on.label.as_str() {
                        "" => on.value.as_deref().unwrap_or_default(),
                        l => l,
                    };
                    match (says, at, row) {
                        ("358 unread", At::Chat(_), _) | ("Cancel", At::Search(_) | At::New, _) => (At::List, 0),
                        ("Search", At::List, _) => (At::Search(String::new()), 0),
                        (_, At::List | At::Search(_), Some(i)) => (At::Chat(i), 0),
                        (l, ..) => panic!("it touched {l}"),
                    }
                }
                (act, _) => panic!("it did {act:?}"),
            };
            drop(now);
            self.done.lock().unwrap().push(act.clone());
        }
    }

    impl Phone for Fake {
        async fn look(&self, _: bool) -> Result<(Screen, Option<Picture>), Trouble> {
            Ok((self.screen(), None))
        }

        async fn step(
            &self,
            decide: impl FnOnce(&Screen) -> Result<Step, Trouble> + Send,
        ) -> Result<Option<Picture>, Trouble> {
            let mut coming = self.coming.lock().unwrap();
            match &mut *coming {
                Some((_, wait)) if *wait > 0 => *wait -= 1,
                there => {
                    if let Some((at, _)) = there.take() {
                        *self.at.lock().unwrap() = (at, 0);
                        *self.keyboard.lock().unwrap() = true;
                    }
                }
            }
            drop(coming);
            let n = {
                let mut looks = self.looks.lock().unwrap();
                *looks += 1;
                *looks
            };
            let ahead = self.ahead.lock().unwrap().take();
            if ahead.is_none() {
                self.at.lock().unwrap().1 += std::mem::take(&mut *self.rest.lock().unwrap());
            }
            let mut s = match &self.surprise {
                Some((from, s)) if (*from..self.gone).contains(&n) => s.clone(),
                _ => self.screen(),
            };
            s.moved = ahead;
            *self.seen.lock().unwrap() = self.at.lock().unwrap().1;
            if let Some((_, t)) = self.breaks.as_ref().filter(|b| b.0 == n) {
                return Err(t.clone());
            }
            let step = decide(&s)?;
            // By the time of a picture or the next touch it stands still.
            self.at.lock().unwrap().1 += std::mem::take(&mut *self.rest.lock().unwrap());
            let s = self.screen();
            // Every photo in a red of its own, by how wide it is.
            let photos = s.items.iter().filter(|i| i.kind == "image");
            let photos: Vec<_> = photos.map(|i| (i.frame, (i.frame.w - 100.0) as u8)).collect();
            *self.pictures.lock().unwrap() += usize::from(step.picture);
            let picture = step.picture.then(|| painted(W as u32, H as u32, &photos));
            if let Some(act) = step.act {
                self.does(&act);
            }
            Ok(picture)
        }

        async fn apps(&self, _: Option<&str>) -> Result<Vec<PhoneApp>, Trouble> {
            Ok(Vec::new())
        }

        async fn picture(&self) -> Result<Picture, Trouble> {
            Err(Trouble::NoList)
        }
    }

    fn asked(with: &str, since: Option<i64>, limit: usize) -> Asked {
        Asked {
            with: with.into(),
            number: None,
            shared: false,
            since,
            limit,
            photos: true,
            known: Vec::new(),
            people: ["Robin Miller", "Robin Park", "Dana Cole"].map(String::from).to_vec(),
            now: NOW,
            zone: Resolver::Fixed(0),
        }
    }

    async fn go(phone: &Fake, with: &str, since: Option<i64>, limit: usize) -> Result<Conversation, String> {
        ask(phone, &asked(with, since, limit)).await
    }

    async fn ask(phone: &Fake, asked: &Asked) -> Result<Conversation, String> {
        *phone.looks.lock().unwrap() = 0;
        // As if every step took 2 seconds. It's 1.65 over Wi-Fi.
        let late = || 2 * *phone.looks.lock().unwrap() as u64 > BUDGET.as_secs();
        let read = read_until(phone, asked, || Ok(()), late).await;
        read.map_err(|t| t.to_string())
    }

    fn said(c: &Conversation) -> Vec<(&str, &str)> {
        c.texts.iter().map(|t| (t.from.as_str(), t.text.as_str())).collect()
    }

    /// Three days of texts: days with a pause of a night between them, both sides.
    fn long() -> Vec<L> {
        let mut out = Vec::new();
        for (day, began, n) in [
            ("Tuesday", "6:00 PM", 14),
            ("Yesterday", "9:00 AM", 20),
            ("Today", "8:00 AM", 16),
        ] {
            out.push(L::T(format!("{day} {began}")));
            for i in 0..n {
                out.push(match i % 3 {
                    0 => L::Me(format!("{day} mine {i}")),
                    _ => L::Them(format!("{day} theirs {i}")),
                });
            }
        }
        out
    }

    #[tokio::test]
    async fn a_chat_over_several_days_comes_back_whole_with_both_sides() {
        let phone = Fake::new(vec![("Dana Cole", vec![them("hi")]), ("Robin Miller", long())]);
        let c = go(&phone, "Robin Miller", None, 100).await.unwrap();
        assert_eq!((c.with.as_str(), c.stopped_at.as_str()), ("Robin Miller", "start"));
        assert_eq!(c.texts.len(), 50, "{:?}", said(&c));
        assert_eq!(
            said(&c)[..2],
            [("You", "Tuesday mine 0"), ("Robin Miller", "Tuesday theirs 1")]
        );
        assert_eq!(said(&c)[49], ("You", "Today mine 15"));
        assert_eq!(c.texts[0].time, "2026-12-22T18:00:00Z");
        // Only what it's for: open Messages, the row, and scrolling.
        let done = phone.done.lock().unwrap();
        assert_eq!(done[0], Act::Open(MESSAGES.into()));
        assert!(matches!(done[1], Act::Tap(..)));
        assert!(done[2..].iter().all(|a| matches!(a, Act::Drag(from, to) if from < to)));
    }

    /// How often it scrolled by a page, and by hand.
    fn scrolls(phone: &Fake) -> (usize, usize) {
        let done = phone.done.lock().unwrap();
        let count = |is: fn(&&Act) -> bool| done.iter().filter(is).count();
        (
            count(|a| matches!(a, Act::Page(..))),
            count(|a| matches!(a, Act::Drag(..))),
        )
    }

    #[tokio::test]
    async fn pages_bring_the_same_texts_with_one_step_each() {
        // An engine that doesn't know pages gets every one of them as a drag.
        let by_hand = Fake::new(vec![("Robin Miller", long())]);
        let want = go(&by_hand, "Robin Miller", None, 100).await.unwrap();
        assert_eq!(scrolls(&by_hand).0, 0);
        for (glides, clipped) in [(0, false), (150, false), (0, true)] {
            let mut phone = Fake::new(vec![("Robin Miller", long())]);
            (phone.page, phone.glides, phone.clipped) = (Some(600.0), glides, clipped);
            let c = go(&phone, "Robin Miller", None, 100).await.unwrap();
            assert_eq!((said(&c), c.stopped_at.as_str()), (said(&want), "start"), "{glides}");
            let (pages, drags) = scrolls(&phone);
            assert!(pages >= 4 && drags <= 1, "{pages} {drags}");
            // Opening it, the row, and nothing in between: what a page brings is the next look.
            assert_eq!(*phone.looks.lock().unwrap(), pages + drags + 3);
        }
        // Not past the quiet days, and not past `since`.
        for (since, day) in [(None, "Today"), (Some(NOW - 2 * HOUR), "Today")] {
            let mut phone = Fake::new(vec![("Robin Miller", long())]);
            phone.page = Some(600.0);
            let c = go(&phone, "Robin Miller", since, 16).await.unwrap();
            assert!(c.texts.iter().all(|t| t.text.starts_with(day)), "{:?}", said(&c));
            assert!(scrolls(&phone).0 <= 2);
        }
    }

    #[tokio::test]
    async fn the_same_text_many_times_in_a_row_is_counted_right() {
        let mut lines = vec![t("Today 8:00 AM"), me("first")];
        lines.extend((0..40).map(|_| them("ok")));
        lines.push(me("last"));
        for glides in [0, 100] {
            let mut phone = Fake::new(vec![("Robin Miller", lines.clone())]);
            (phone.page, phone.glides) = (Some(600.0), glides);
            let c = go(&phone, "Robin Miller", None, 100).await.unwrap();
            assert_eq!((c.texts.len(), c.stopped_at.as_str()), (42, "start"), "{glides}");
        }
    }

    #[tokio::test]
    async fn a_page_that_moves_nothing_gets_a_finger() {
        let mut phone = Fake::new(vec![("Robin Miller", long())]);
        (phone.page, phone.stuck) = (Some(600.0), 1);
        let c = go(&phone, "Robin Miller", None, 100).await.unwrap();
        assert_eq!((c.texts.len(), c.stopped_at.as_str()), (50, "start"));
        let done = phone.done.lock().unwrap();
        let kinds: Vec<bool> = done[2..].iter().map(|a| matches!(a, Act::Page(..))).collect();
        assert_eq!(kinds[..4], [true, true, false, true], "and then pages again: {done:?}");
    }

    #[tokio::test]
    async fn a_page_that_skips_something_is_gone_back_over_by_hand() {
        let mut phone = Fake::new(vec![("Robin Miller", long())]);
        phone.page = Some(800.0);
        let c = go(&phone, "Robin Miller", None, 100).await.unwrap();
        assert_eq!((c.texts.len(), c.stopped_at.as_str()), (50, "start"));
        let (pages, drags) = scrolls(&phone);
        assert!(pages == 2 && drags > 3, "one there and one back: {pages} {drags}");
    }

    #[tokio::test]
    async fn the_keyboard_goes_by_hand_and_then_it_is_pages() {
        let mut phone = Fake::new(vec![("Robin Miller", long())]);
        (phone.page, phone.numbers) = (Some(600.0), vec![("+15550100123", 0)]);
        let mut asked = asked("Robin Miller", None, 100);
        asked.number = Some("+15550100123".into());
        let c = ask(&phone, &asked).await.unwrap();
        assert_eq!((c.texts.len(), c.stopped_at.as_str()), (50, "start"));
        let done = phone.done.lock().unwrap();
        assert!(
            matches!(done[..3], [Act::Chat(_), Act::Drag(..), Act::Page(..)]),
            "{done:?}"
        );
    }

    #[tokio::test]
    async fn it_goes_as_far_as_the_texts_on_the_screen_allow() {
        // Short ones: from under the header to the message box.
        let short = (0..60).map(|i| them(&format!("text {i}")));
        let phone = Fake::new(vec![(
            "Robin Miller",
            std::iter::once(t("Today 9:00 AM")).chain(short).collect(),
        )]);
        let c = go(&phone, "Robin Miller", None, 300).await.unwrap();
        assert_eq!((c.texts.len(), c.stopped_at.as_str()), (60, "start"));
        let done = phone.done.lock().unwrap().clone();
        let Act::Drag(from, to) = done[2] else {
            panic!("{done:?}")
        };
        assert!(
            (from / H - 0.2).abs() < 0.03 && (to / H - 0.92).abs() < 0.01,
            "{from} {to}"
        );

        // Tall ones: not so far that nothing of this screen is left, so it never has to go back.
        let tall = |i: usize| {
            L::Else(
                270.0,
                vec![item("text", &format!("tall {i}"), (16.0, 0.0, 300.0, 250.0))],
            )
        };
        let lines = std::iter::once(t("Today 9:00 AM")).chain((0..20).map(tall)).collect();
        let phone = Fake::new(vec![("Robin Miller", lines)]);
        let c = go(&phone, "Robin Miller", None, 300).await.unwrap();
        assert_eq!((c.texts.len(), c.stopped_at.as_str()), (20, "start"));
        let done = phone.done.lock().unwrap();
        assert!(
            done[2..].iter().all(|a| matches!(a, Act::Drag(from, to) if from < to)),
            "{done:?}"
        );
    }

    #[tokio::test]
    async fn it_stops_at_the_quiet_days_and_scrolls_no_further() {
        let mut lines = vec![t("Sat, Dec 19 at 8:00 PM")];
        lines.extend((0..40).map(|i| L::Them(format!("old {i}"))));
        lines.push(t("Yesterday 9:00 PM"));
        lines.extend([them("hey stranger"), me("oh hi")]);
        let phone = Fake::new(vec![("Robin Miller", lines)]);
        let c = go(&phone, "Robin Miller", None, 100).await.unwrap();
        assert_eq!(said(&c), [("Robin Miller", "hey stranger"), ("You", "oh hi")]);
        assert_eq!(c.stopped_at, "silence (4 days)");
        let all = format!("{c:?}");
        assert!(!all.contains("old"), "{all}");
    }

    #[tokio::test]
    async fn since_and_limit_cut_in_the_middle_of_a_screen() {
        let lines = vec![
            t("Today 9:00 AM"),
            them("early"),
            t("Today 1:00 PM"),
            them("lunch"),
            me("yes"),
            t("Today 5:00 PM"),
            them("late"),
        ];
        let phone = || Fake::new(vec![("Robin Miller", lines.clone())]);
        let c = go(&phone(), "Robin Miller", Some(NOW - 6 * HOUR), 100).await.unwrap();
        assert_eq!(
            said(&c).iter().map(|s| s.1).collect::<Vec<_>>(),
            ["lunch", "yes", "late"]
        );
        assert_eq!(c.stopped_at, "since");
        // The group began before: a text in it may be older too, so it stays behind, and it says so.
        let c = go(&phone(), "Robin Miller", Some(NOW - 5 * HOUR + MINUTE), 100)
            .await
            .unwrap();
        assert_eq!(said(&c), [("Robin Miller", "late")]);
        assert!(
            c.stopped_at.starts_with("since (texts that don't give"),
            "{}",
            c.stopped_at
        );
        let c = go(&phone(), "Robin Miller", None, 2).await.unwrap();
        assert_eq!((said(&c).len(), c.stopped_at.as_str()), (2, "limit"));
        let done = Fake::new(vec![("Robin Miller", long())]);
        go(&done, "Robin Miller", None, 5).await.unwrap();
        assert_eq!(
            done.done.lock().unwrap().len(),
            2,
            "enough on the first screen, so no scrolling"
        );
    }

    #[tokio::test]
    async fn without_any_time_it_reads_two_screens_and_says_so() {
        let lines: Vec<L> = (0..60).map(|i| L::Them(format!("text {i}"))).collect();
        let phone = Fake::new(vec![("Robin Miller", lines)]);
        let c = go(&phone, "Robin Miller", None, 100).await.unwrap();
        assert_eq!(c.stopped_at, "unclear times");
        assert!((ROWS + 1..=2 * ROWS + 1).contains(&c.texts.len()), "{}", c.texts.len());
        assert_eq!(c.texts[0].time, "unclear");
        *phone.at.lock().unwrap() = (At::Home, 0);
        let c = go(&phone, "Robin Miller", Some(NOW - HOUR), 100).await.unwrap();
        assert!(c.texts.is_empty(), "any of them could be older than asked for");
    }

    #[tokio::test]
    async fn a_busy_half_hour_comes_back_whole() {
        let mut lines = vec![t("Mon, Dec 21 at 8:00 PM"), them("days ago"), t("Today 5:20 PM")];
        // The only time is above all 200, and many of them say the same.
        lines.extend((0..200).map(|i| match i % 5 {
            0 => me("ok"),
            1 | 2 => L::Me(format!("mine {i}")),
            _ => L::Them(format!("theirs {i}")),
        }));
        let phone = Fake::new(vec![("Robin Miller", lines)]);
        for since in [None, Some(NOW - HOUR)] {
            *phone.at.lock().unwrap() = (At::Home, 0);
            let c = go(&phone, "Robin Miller", since, 300).await.unwrap();
            assert_eq!(c.texts.len(), 200, "{}", c.stopped_at);
            assert_eq!(said(&c)[..2], [("You", "ok"), ("You", "mine 1")]);
            assert_eq!(said(&c)[199], ("Robin Miller", "theirs 199"));
            assert_eq!(c.texts[199].time, "2026-12-24T17:20:00Z");
            assert_eq!(c.stopped_at, if since.is_some() { "since" } else { "silence (2 days)" });
        }
    }

    #[tokio::test]
    async fn a_text_many_screens_tall_comes_back_whole_and_once() {
        let words = speech(30_000);
        for kind in ["text", "other"] {
            for clipped in [false, true] {
                let mut lines = vec![t("Today 4:00 PM"), them("sending it now")];
                lines.extend([me("ok"), tall(kind, &words), me("wow"), them("I know")]);
                let mut phone = Fake::new(vec![("Robin Miller", lines)]);
                phone.clipped = clipped;
                let c = go(&phone, "Robin Miller", None, 300).await.unwrap();
                assert_eq!(c.stopped_at, "start", "{kind} {clipped}: {}", c.texts.len());
                let whole = [
                    ("Robin Miller", "sending it now"),
                    ("You", "ok"),
                    ("Robin Miller", words.as_str()),
                    ("You", "wow"),
                    ("Robin Miller", "I know"),
                ];
                assert!(said(&c) == whole, "{kind} {clipped}: {} texts", c.texts.len());
            }
        }
        // The first text of all, with its own time in its label.
        let label = format!("Robin Miller, {words}, 4:00 PM");
        let phone = Fake::new(vec![("Robin Miller", vec![t("Today 4:00 PM"), tall("cell", &label)])]);
        let c = go(&phone, "Robin Miller", None, 300).await.unwrap();
        assert!(said(&c) == [("Robin Miller", words.as_str())] && c.stopped_at == "start");
    }

    #[tokio::test]
    async fn what_it_has_no_time_for_is_said() {
        let mut lines = vec![t("Today 9:00 AM"), them("the first")];
        lines.extend([tall("text", &speech(40_000)), t("Today 5:00 PM"), me("thanks")]);
        let phone = Fake::new(vec![("Robin Miller", lines)]);
        let asked = asked("Robin Miller", None, 300);
        let late = || *phone.looks.lock().unwrap() > 20;
        let c = read_until(&phone, &asked, || Ok(()), late).await.unwrap();
        assert_eq!((c.stopped_at.as_str(), c.texts.len()), (LATE, 2));
        assert_eq!(c.texts[0].text.len(), speech(40_000).len(), "a text is never cut");
        assert_eq!(c.texts[0].time, "unclear");

        // Messages stops saying what it shows, and there's only a picture.
        let mut phone = Fake::new(vec![("Robin Miller", long())]);
        let mut picture = chat_screen("Robin Miller", &[]);
        (picture.apps, picture.from_picture) = (Vec::new(), true);
        phone.surprise = Some((5, picture));
        let c = go(&phone, "Robin Miller", None, 300).await.unwrap();
        assert!(c
            .stopped_at
            .starts_with("stopped early, older texts are missing: Messages stopped"));
        assert!(c.texts.len() > ROWS);
    }

    #[tokio::test]
    async fn a_phone_that_gives_up_midway_leaves_what_was_read() {
        for trouble in [Trouble::Engine, Trouble::Unreachable, Trouble::Locked, Trouble::NoList] {
            let mut phone = Fake::new(vec![("Robin Miller", long())]);
            phone.breaks = Some((5, trouble.clone()));
            let c = go(&phone, "Robin Miller", None, 300).await.unwrap();
            assert!(c.texts.len() > ROWS && c.texts.len() < 50, "{}", c.texts.len());
            assert_eq!(said(&c).last(), Some(&("You", "Today mine 15")));
            assert_eq!(
                c.stopped_at,
                format!("stopped early, older texts are missing: {trouble}")
            );
            phone.breaks = Some((2, trouble.clone()));
            *phone.at.lock().unwrap() = (At::Home, 0);
            assert_eq!(go(&phone, "Robin Miller", None, 300).await, Err(trouble.to_string()));
        }
        // Somebody else's conversation is suddenly in front: nothing of theirs comes along.
        let mut phone = Fake::new(vec![("Robin Miller", long())]);
        phone.surprise = Some((4, chat_screen("Dana Cole", &[t("Today 9:00 AM"), them("not for this")])));
        let c = go(&phone, "Robin Miller", None, 300).await.unwrap();
        assert!(
            c.stopped_at.contains("A different conversation is open"),
            "{}",
            c.stopped_at
        );
        assert!(!format!("{c:?}").contains("not for this"));
    }

    #[tokio::test]
    async fn a_person_is_opened_by_their_number() {
        let number = |n: &str, with: &str| Asked {
            number: Some(n.into()),
            ..asked(with, None, 300)
        };
        let phone = || {
            let mut phone = Fake::new(vec![("Dana Cole", vec![them("no")]), ("Robin Miller", long())]);
            phone.numbers = vec![("+15550100199", 1)];
            phone
        };
        let robin = number("+15550100199", "Robin Miller");
        // Straight there, however slow it is, and wherever the phone was.
        for (slow, from) in [(0, At::Home), (2, At::List), (1, At::Chat(0)), (0, At::Chat(1))] {
            let mut phone = phone();
            phone.slow = slow;
            *phone.at.lock().unwrap() = (from.clone(), 0);
            let c = ask(&phone, &robin).await.unwrap();
            assert_eq!((c.texts.len(), c.stopped_at.as_str()), (50, "start"), "{from:?}");
            let done = phone.done.lock().unwrap();
            assert_eq!(done[0], Act::Chat("+15550100199".into()));
            assert!(done[1..].iter().all(|a| matches!(a, Act::Drag(..))), "{done:?}");
        }
        // No conversation with that number, somebody else's, or a phone that doesn't go there.
        for (n, leads, slow) in [
            ("+15550100177", None, 0),
            ("+15550100188", Some(0), 0),
            ("+15550100199", Some(1), 9),
        ] {
            let mut phone = phone();
            phone.numbers = leads.map(|i| (n, i)).into_iter().collect();
            phone.slow = slow;
            let c = ask(&phone, &number(n, "Robin Miller")).await.unwrap();
            assert_eq!((c.texts.len(), c.stopped_at.as_str()), (50, "start"), "{n}");
        }
        // A conversation without any texts yet.
        let mut empty = Fake::new(vec![("Robin Miller", vec![]), ("Dana Cole", vec![them("no")])]);
        empty.numbers = vec![("+15550100199", 0)];
        assert!(ask(&empty, &robin)
            .await
            .unwrap_err()
            .contains("couldn't make out any texts"));
        // Only a number ever goes in.
        for bad in ["+15550100199&body=hi", "dana@example.com", "", "+"] {
            let mut phone = phone();
            phone.numbers.clear();
            assert!(ask(&phone, &number(bad, "Robin Miller")).await.is_err(), "{bad}");
            assert!(phone.done.lock().unwrap().is_empty());
        }
    }

    #[tokio::test]
    async fn one_that_was_open_and_scrolled_up_is_read_from_its_newest_text() {
        let phone = Fake::new(vec![("Robin Miller", long())]);
        for up in [0, 300, 2_000] {
            *phone.at.lock().unwrap() = (At::Chat(0), up);
            let c = go(&phone, "Robin Miller", None, 300).await.unwrap();
            assert_eq!((c.texts.len(), c.stopped_at.as_str()), (50, "start"), "{up}");
        }
    }

    #[tokio::test]
    async fn a_moment_without_a_list_doesnt_end_it() {
        let mut phone = Fake::new(vec![("Robin Miller", long())]);
        let mut dark = app("", vec![item("words", "Today", (140.0, 300.0, 150.0, 16.0))]);
        (dark.apps, dark.from_picture) = (Vec::new(), true);
        (phone.surprise, phone.gone) = (Some((4, dark)), 9);
        let c = go(&phone, "Robin Miller", None, 300).await.unwrap();
        assert_eq!((c.texts.len(), c.stopped_at.as_str()), (50, "start"));
    }

    #[tokio::test]
    async fn a_first_name_in_the_header_is_only_enough_for_the_right_one() {
        // The header only says "robin". Both of them do.
        let chat = |sender: &str| {
            let one = |t: &str| {
                L::Else(
                    60.0,
                    vec![item(
                        "link",
                        &format!("{sender}, {t}, 5:01 PM"),
                        (16.0, 0.0, 300.0, 40.0),
                    )],
                )
            };
            vec![t("Today 5:00 PM"), one("hello"), one("bye")]
        };
        let mut phone = Fake::new(vec![("robin", chat("Robin Park")), ("robin", chat("Robin Miller"))]);
        phone.numbers = vec![("+15550100199", 1)];
        phone.slow = 1;
        *phone.at.lock().unwrap() = (At::Chat(0), 0);
        let asked = Asked {
            number: Some("+15550100199".into()),
            ..asked("Robin Miller", None, 300)
        };
        let c = ask(&phone, &asked).await.unwrap();
        assert_eq!(said(&c), [("Robin Miller", "hello"), ("Robin Miller", "bye")]);
    }

    /// Messages was left at somebody with the same name, and shows that until it switches, or never
    /// does. Whoever's on the screen, only the right one's texts come back.
    #[tokio::test]
    async fn nobody_elses_conversation_is_read_under_the_name_that_was_asked_for() {
        let theirs = |sender: &str, text: &str| {
            let label = format!("{sender}, {text}, 5:01 PM");
            L::Else(60.0, vec![item("link", &label, (16.0, 0.0, 300.0, 40.0))])
        };
        let mine = |text: &str| {
            let label = format!("Your iMessage, {text}, 5:02 PM");
            L::Else(60.0, vec![item("link", &label, (124.0, 0.0, 300.0, 40.0))])
        };
        let day = || t("Today 5:00 PM");
        let only_mine = |text: &str| vec![day(), mine(text)];
        let both = |name: &str, text: &str| vec![day(), theirs(name, text), mine("ok")];
        let people = |names: &[&str]| names.iter().map(|n| n.to_string()).collect::<Vec<_>>();
        struct Case {
            /// Who it was left at, and who's asked for.
            chats: [(&'static str, Vec<L>); 2],
            people: Vec<String>,
            shared: bool,
            short: bool,
        }
        let case = |chats, names: &[&str]| Case {
            chats,
            people: people(names),
            shared: false,
            short: true,
        };
        let two = ["Robin Miller", "Robin Park"];
        let cases = [
            case(
                [
                    ("Robin Park", both("Robin Park", "wrong")),
                    ("Robin Miller", both("Robin Miller", "right")),
                ],
                &two,
            ),
            case(
                [("Robin Park", only_mine("wrong")), ("Robin Miller", only_mine("right"))],
                &two,
            ),
            // One the contacts don't have.
            case(
                [("Robin Park", only_mine("wrong")), ("Robin Miller", only_mine("right"))],
                &two[..1],
            ),
            // Saved with only a first name, so the header is the whole name.
            case(
                [("Robin Park", only_mine("wrong")), ("Robin", only_mine("right"))],
                &["Robin", "Robin Park"],
            ),
            case(
                [("Mary Ann Cole", only_mine("wrong")), ("Mary Ann", only_mine("right"))],
                &["Mary Ann", "Mary Ann Cole"],
            ),
            // The very same name.
            Case {
                shared: true,
                short: false,
                ..case(
                    [
                        ("Robin Miller", both("Robin Miller", "wrong")),
                        ("Robin Miller", both("Robin Miller", "right")),
                    ],
                    &two,
                )
            },
        ];
        for (n, case) in cases.iter().enumerate() {
            for (slow, from) in [0, 1, 2, 99]
                .into_iter()
                .flat_map(|s| [(s, At::Home), (s, At::Chat(0)), (s, At::List)])
            {
                let mut phone = Fake::new(case.chats.to_vec());
                phone.numbers = vec![("+15550100199", 1)];
                (phone.left, phone.short, phone.slow) = (Some(0), case.short, slow);
                *phone.at.lock().unwrap() = (from.clone(), 0);
                let asked = Asked {
                    number: Some("+15550100199".into()),
                    shared: case.shared,
                    people: case.people.clone(),
                    ..asked(case.chats[1].0, None, 300)
                };
                let read = ask(&phone, &asked).await;
                let what = format!("case {n}, {slow} looks late, from {from:?}: {read:?}");
                assert!(!what.contains("wrong"), "{what}");
                match (case.shared, slow) {
                    // Two rows that look the same, and the number doesn't get there.
                    (true, 99) => assert!(read.unwrap_err().contains("more than one number"), "{what}"),
                    _ => assert!(what.contains("right"), "{what}"),
                }
            }
        }
    }

    #[test]
    fn a_dropped_photo_leaves_the_label_it_had() {
        for (label, name, left) in [
            ("[photo 1]", "photo 1", Some("[photo]")),
            ("[photo 1, one of 3 photos]", "photo 1", Some("[3 photos]")),
            ("[video 2, still picture]", "video 2", Some("[video]")),
            (
                "[video 2, still picture, one of 2 videos]",
                "video 2",
                Some("[2 videos]"),
            ),
            ("[photo 10]", "photo 1", None),
            ("look at photo 1", "photo 1", None),
        ] {
            assert_eq!(without_photo(label, name).as_deref(), left, "{label}");
        }
    }

    /// The shapes are from a real phone, with the header, the way back and an answered text.
    #[tokio::test]
    async fn replies_are_one_text_that_says_what_it_answers() {
        let bubble = |x: f64, label: &str| L::Else(60.0, vec![item("link", label, (x, 0.0, 220.0, 40.0))]);
        let (left, right) = (16.0, 204.0);
        let quoted = "are we still going to the lake on saturday, and who drives, because my car is at the shop";
        let button = |label: &str| L::Else(30.0, vec![item("button", label, (20.0, 0.0, 60.0, 30.0))]);
        let mut lines = vec![
            t("Tue, Dec 22 at 11:40 PM"),
            bubble(left, &format!("Robin Miller, {quoted}, 11:50 PM")),
            button("1 Reply"),
            t("Today 9:00 AM"),
            bubble(left, "Robin Miller, morning, 9:00 AM"),
        ];
        lines.extend((0..20).map(|i| bubble(right, &format!("Your iMessage, more {i}, 9:0{} AM", i / 4 + 1))));
        lines.extend([
            bubble(left, &format!("Robin Miller, Reply Preview, {quoted}, 11:50 PM")),
            bubble(right, "Your iMessage, Reply, yes, I drive, 9:53 AM"),
            button("2 Replies"),
            bubble(left, "Robin Miller, Reply, that's all I ask, 9:54 AM"),
            bubble(right, "Your iMessage, Reply, Photo, 9:54 AM"),
            bubble(left, "Robin Miller, reply when you can, 9:55 AM"),
        ]);
        let phone = Fake::new(vec![("Robin Miller", lines)]);
        let c = go(&phone, "Robin Miller", None, 300).await.unwrap();
        // The old time on the quote is no silence, and doesn't stop anything.
        assert_eq!(c.stopped_at, "silence (1 day)");
        assert_eq!(c.texts.len(), 25, "{:?}", said(&c));
        let reply = &c.texts[21];
        assert_eq!((reply.from.as_str(), reply.text.as_str()), ("You", "yes, I drive"));
        assert_eq!(reply.time, "2026-12-24T09:53:00Z");
        let start = reply.reply_to.as_deref().unwrap();
        assert!(
            start.ends_with('\u{2026}') && quoted.starts_with(start.trim_end_matches('\u{2026}')),
            "{start}"
        );
        // What it answers isn't always shown above it.
        assert_eq!(
            c.texts
                .iter()
                .filter(|t| t.reply_to.as_deref() == Some(EARLIER))
                .count(),
            2
        );
        assert_eq!(c.texts.iter().filter(|t| t.reply_to.is_some()).count(), 3);
        // Somebody's own word stays.
        assert_eq!(
            said(&c)[22..],
            [
                ("Robin Miller", "that's all I ask"),
                ("You", "[photo]"),
                ("Robin Miller", "reply when you can")
            ]
        );
        let c = go(&phone, "Robin Miller", Some(NOW - 9 * HOUR), 300).await.unwrap();
        assert_eq!((c.texts.len(), c.stopped_at.as_str()), (25, "since"));
    }

    /// Past midnight, and the only date is far above.
    fn after_midnight() -> Vec<L> {
        let mut lines = vec![t("Yesterday 11:50 PM"), them("Robin Miller, still up?, 11:50 PM")];
        lines.extend((0..60).map(|i| me(&format!("Your iMessage, line {i}, 12:{i:02} AM"))));
        lines.extend([
            them("Robin Miller, the lake was so quiet today, 1:41 AM"),
            me("Your iMessage, That works, 1:41 AM"),
            them("Robin Miller, See you there, 2:25 AM, 1 effect"),
        ]);
        lines
    }

    #[tokio::test]
    async fn a_text_pickup_has_says_which_day_it_is_without_scrolling_to_a_date() {
        let midnight = NOW.div_euclid(DAY) * DAY;
        let drags = |p: &Fake| {
            let done = p.done.lock().unwrap();
            done.iter()
                .filter(|a| matches!(a, Act::Drag(from, to) if to > from))
                .count()
        };
        let mut how = asked("Robin Miller", Some(NOW - 4 * HOUR), 300);
        let phone = Fake::new(vec![("Robin Miller", after_midnight())]);
        let c = ask(&phone, &how).await.unwrap();
        assert_eq!((c.texts.len(), c.stopped_at.as_str()), (0, "since"));
        assert!(drags(&phone) > 4, "only the date says so");

        how.known = vec![(midnight + 101 * MINUTE, "The lake was so quiet today!".into())];
        let phone = Fake::new(vec![("Robin Miller", after_midnight())]);
        let c = ask(&phone, &how).await.unwrap();
        assert_eq!((c.texts.len(), c.stopped_at.as_str()), (0, "since"));
        assert_eq!(drags(&phone), 0);

        // Every text has its own time.
        how.since = Some(midnight + 100 * MINUTE);
        let c = ask(&phone, &how).await.unwrap();
        let times: Vec<_> = c.texts.iter().map(|t| &t.time[11..16]).collect();
        assert_eq!(times, ["01:41", "01:41", "02:25"]);
        assert_eq!(said(&c)[2], ("Robin Miller", "See you there"));
        assert_eq!(drags(&phone), 0);
    }

    #[test]
    fn a_day_is_only_known_from_a_date_or_the_very_same_text() {
        let text = |c, text: &str| Line::Text {
            from: Sender::Them,
            text: text.into(),
            when: Some(When::Clock(c)),
        };
        let midnight = NOW.div_euclid(DAY) * DAY;
        let days = |read: &[Line], known: &[(i64, i64, &str)]| {
            let mut asked = asked("a", None, 1);
            let known = known
                .iter()
                .map(|(d, c, s)| (midnight + d * DAY + c * MINUTE, s.to_string()));
            asked.known = known.collect();
            let at = texts(read, &[], &asked, "a").iter().map(|t| t.at).collect::<Vec<_>>();
            at.iter()
                .map(|t| t.map(|t| (t - midnight).div_euclid(DAY)))
                .collect::<Vec<_>>()
        };
        let read = [
            text(1400, "ok"),
            text(5, "a rather long text about nothing"),
            text(9, "ok"),
        ];
        let none = vec![None; 3];
        assert_eq!(days(&read, &[]), none);
        // The ones around it too, over midnight in both directions.
        let known = [Some(-1), Some(0), Some(0)];
        assert_eq!(days(&read, &[(0, 9, "Ok")]), known);
        assert_eq!(days(&read, &[(-1, 1400, "ok")]), known);
        // Cut short, or with what it answers in front.
        assert_eq!(
            days(
                &read,
                &[(0, 5, "A rather long text about nothing, and then more of it")]
            ),
            known
        );
        assert_eq!(days(&read, &[(0, 5, "long text about nothing")]), known);
        // Another minute, another text, a short one that only begins the same.
        for other in [(0, 10, "ok"), (0, 9, "no"), (0, 9, "okay"), (0, 9, "\u{1f44d}")] {
            assert_eq!(days(&read, &[other]), none, "{other:?}");
        }
        // The same on two days says nothing, and neither do two that don't agree.
        assert_eq!(days(&read, &[(0, 9, "ok"), (-3, 9, "ok")]), none);
        assert_eq!(days(&read, &[(0, 9, "ok"), (-3, 1400, "ok")]), none);
        assert_eq!(days(&read, &[(0, 1400, "ok")]), none, "later than now");
        // Above a date there may have been days of quiet.
        let read = [text(500, "ok"), Line::Time(When::At(midnight)), text(9, "ok")];
        assert_eq!(days(&read, &[(-2, 9, "ok")]), [None, Some(0)]);
        assert_eq!(days(&read, &[(-2, 500, "ok")]), [Some(-2), Some(0)]);
    }

    #[test]
    fn what_messages_adds_around_the_texts_is_not_a_text() {
        let mut lines_on = chat_screen(
            "Robin Miller",
            &[
                them("Robin Miller, morning, 12:30 AM"),
                L::Else(
                    240.0,
                    vec![
                        item(
                            "link",
                            "Robin Miller, Includes picture, 12:38 AM",
                            (16.0, 0.0, 200.0, 220.0),
                        ),
                        item("button", "Save photo", (226.0, 90.0, 40.0, 40.0)),
                    ],
                ),
                L::Else(
                    240.0,
                    vec![
                        item(
                            "link",
                            "Robin Miller, Includes 3 pictures, 12:38 AM",
                            (16.0, 0.0, 200.0, 220.0),
                        ),
                        item("button", "Save Photos", (226.0, 90.0, 40.0, 40.0)),
                    ],
                ),
                them("Robin Miller, he has notifications silenced, 12:40 AM"),
            ],
        );
        lines_on.items.push(item(
            "text",
            "\u{fffc} robin has notifications silenced",
            (16.0, 820.0, 300.0, 30.0),
        ));
        lines_on
            .items
            .push(item("button", "Notify Anyway", (16.0, 852.0, 300.0, 30.0)));
        let got = lines(
            &lines_on,
            (110.0, 890.0),
            &asked("Robin Miller", None, 1),
            "Robin Miller",
        );
        let said: Vec<_> = got
            .iter()
            .map(|s| match &s.line {
                Line::Text {
                    from: Sender::Them,
                    text,
                    when: Some(_),
                } => (text.as_str(), s.photo.map(|f| f.h)),
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(
            said,
            [
                ("morning", None),
                ("[photo]", Some(220.0)),
                ("[3 photos]", Some(220.0)),
                ("he has notifications silenced", None)
            ]
        );
    }

    #[test]
    fn whatever_scrolls_by_it_stays_the_same_open_chat() {
        for (kind, label, (x, w, h)) in [
            ("button", "1 Reply", (20.0, 50.0, 16.0)),
            ("button", "2 Replies", (20.0, 60.0, 30.0)),
            ("button", "Loved", (20.0, 30.0, 30.0)),
            ("link", "example.com, A page about nothing", (16.0, 180.0, 120.0)),
            ("link", "Dana Miller, ok, 11:50 PM", (16.0, 60.0, 40.0)),
            ("image", "", (16.0, 200.0, 300.0)),
            ("button", "Back in 5", (16.0, 80.0, 40.0)),
            ("text", "Dana & Robin", (170.0, 100.0, 16.0)),
            ("cell", "Robin Park", (0.0, W, 60.0)),
        ] {
            for y in [30.0, 58.0, 62.0, 90.0, 110.0, 130.0, 180.0] {
                let mut s = chat_screen("dana", &[]);
                s.items[0].label = "356 unread".into();
                let own = s.items[0].clone();
                s.items.insert(0, item(kind, label, (x, y, w, h)));
                let Place::Conversation { titles, back, top, .. } = place(&s) else {
                    panic!("{label} at {y}")
                };
                assert_eq!((titles, top), (vec!["dana"], 110.0), "{label} at {y}");
                assert_eq!(back, Some(&own), "{label} at {y}");
            }
        }
    }

    #[tokio::test]
    async fn the_photos_in_it_come_along() {
        let photo = |n: usize, h: f64| {
            let w = 200.0 + 8.0 * n as f64;
            let label = format!("Robin Miller, Photo, 5:{n:02} PM");
            L::Else(
                h + 20.0,
                vec![
                    item("link", &label, (16.0, 0.0, w + 8.0, h)),
                    item("image", "", (20.0, 4.0, w, h - 8.0)),
                ],
            )
        };
        let mut lines = vec![
            t("Yesterday 9:00 AM"),
            photo(20, 300.0),
            t("Today 5:00 PM"),
            me("send them"),
        ];
        lines.extend((1..=12).map(|n| photo(n, if n == 7 { 1_100.0 } else { 260.0 })));
        // Neither a link's picture nor a sticker is a photo.
        let link = "Robin Miller, example.com A page, 5:20 PM";
        lines.push(L::Else(
            220.0,
            vec![
                item("link", link, (16.0, 0.0, 300.0, 200.0)),
                item("image", "", (16.0, 0.0, 300.0, 140.0)),
            ],
        ));
        lines.push(L::Else(
            140.0,
            vec![item("image", "Sticker", (16.0, 0.0, 120.0, 120.0))],
        ));
        lines.push(L::Else(
            320.0,
            vec![
                item("link", "Your iMessage, Video, 5:30 PM", (180.0, 0.0, 240.0, 300.0)),
                item("image", "", (180.0, 0.0, 240.0, 300.0)),
            ],
        ));
        // By hand, by pages, and by pages that still glide when their answer comes.
        for (page, glides) in [(None, 0), (Some(600.0), 0), (Some(600.0), 150)] {
            let mut phone = Fake::new(vec![("Robin Miller", lines.clone())]);
            (phone.page, phone.glides) = (page, glides);
            let c = go(&phone, "Robin Miller", Some(NOW - 2 * HOUR), 300).await.unwrap();
            let texts: Vec<&str> = c.texts.iter().map(|t| t.text.as_str()).collect();
            assert_eq!(
                texts[..6],
                ["send them", "[photo]", "[photo]", "[photo]", "[photo 1]", "[photo 2]"]
            );
            assert_eq!(
                texts[12..],
                [
                    "[photo 9]",
                    "example.com A page",
                    "[sticker]",
                    "[video 10, still picture]"
                ]
            );
            assert_eq!((c.photos.len(), c.photos_left_out), (10, Some(3)));
            let pictures = *phone.pictures.lock().unwrap();
            assert!(
                pictures <= 8 && (page.is_some() || pictures == 7),
                "one for all on a screen: {pictures}"
            );
            assert_eq!(
                (c.photos[0].name.as_str(), c.photos[9].name.as_str()),
                ("photo 1", "video 10")
            );
            // Each one is the right one, with nothing around it.
            for (i, p) in c.photos[..9].iter().enumerate() {
                let red = 100 + 8 * (i as u8 + 4);
                let (least, most) = reds(&p.image_base64);
                assert!(
                    least > red - 6 && most < red + 6,
                    "{}: {least} {most}, not {red}",
                    p.name
                );
            }
            // Not asked for, so none is taken.
            let asked = Asked {
                photos: false,
                ..asked("Robin Miller", None, 300)
            };
            *phone.at.lock().unwrap() = (At::Home, 0);
            let c = ask(&phone, &asked).await.unwrap();
            assert_eq!((c.photos.len(), c.photos_left_out), (0, None));
            assert!(c.texts.iter().any(|t| t.text == "[photo]"));
        }
    }

    #[tokio::test]
    async fn a_long_text_leaves_less_room_for_photos() {
        let photo = |w: f64| L::Else(280.0, vec![item("image", "", (16.0, 0.0, w, 260.0))]);
        let mut lines = vec![t("Today 5:00 PM"), tall("text", &speech(90_000))];
        lines.extend([photo(200.0), me("ok")]);
        let phone = Fake::new(vec![("Robin Miller", lines)]);
        let c = go(&phone, "Robin Miller", None, 300).await.unwrap();
        assert_eq!((c.photos.len(), c.photos_left_out, c.texts.len()), (0, Some(1), 3));
        assert_eq!(c.texts[0].text.len(), speech(90_000).len());
    }

    #[tokio::test]
    async fn a_tall_photo_or_a_row_of_them_is_not_the_start() {
        let photo = |h: f64| L::Else(h + 20.0, vec![item("image", "", (16.0, 0.0, 300.0, h))]);
        for photos in [
            vec![photo(2_500.0)],
            vec![photo(900.0), photo(900.0)],
            vec![photo(220.0); 9],
        ] {
            let mut lines = vec![t("Today 4:00 PM"), them("look"), them("at this")];
            lines.extend(photos.clone());
            lines.extend([me("nice"), me("where is that")]);
            let phone = Fake::new(vec![("Robin Miller", lines)]);
            let asked = Asked {
                photos: false,
                ..asked("Robin Miller", None, 300)
            };
            let c = ask(&phone, &asked).await.unwrap();
            assert_eq!(c.stopped_at, "start", "{:?}", said(&c));
            assert_eq!(
                said(&c)[..3].iter().map(|s| s.1).collect::<Vec<_>>(),
                ["look", "at this", "[photo]"]
            );
            assert_eq!(said(&c).last(), Some(&("You", "where is that")));
            // Photos that look exactly the same can count for fewer than there are.
            assert!(photos.len() > 2 || c.texts.len() == 4 + photos.len(), "{:?}", said(&c));
        }
    }

    #[tokio::test]
    async fn a_voice_message_is_one_entry_with_what_was_said() {
        let words = speech(24_000);
        let h = 14_000.0;
        let bubble = |label: &str, y: f64, h: f64| item("other", label, (16.0, y, 300.0, h));
        let play = item("button", "Play", (24.0, 10.0, 36.0, 36.0));
        let long = item("text", "25:03", (200.0, 20.0, 40.0, 16.0));
        let said_in = |y: f64| item("text", &words, (24.0, y, 280.0, h - 80.0));
        let mut value = bubble("Audio message", 0.0, h);
        value.value = Some(words.clone());
        let whole = format!("[voice message] {words}");
        let timed = format!("[voice message] 25:03 {words}");
        for (name, items, is) in [
            (
                "all in its label",
                vec![bubble(&format!("Audio message, {words}"), 0.0, h)],
                &whole,
            ),
            ("in its value", vec![value], &whole),
            (
                "inside it",
                vec![bubble("Audio message", 0.0, h), play, long, said_in(60.0)],
                &whole,
            ),
        ] {
            let mut lines = vec![t("Today 4:00 PM"), me("call me"), L::Else(h + 20.0, items)];
            lines.extend([me("listening"), them("ok")]);
            let phone = Fake::new(vec![("Robin Miller", lines)]);
            let c = go(&phone, "Robin Miller", None, 300).await.unwrap();
            assert_eq!((c.texts.len(), c.stopped_at.as_str()), (4, "start"), "{name}");
            assert!(
                said(&c)[1] == ("Robin Miller", is.as_str()),
                "{name}: {:.80}",
                c.texts[1].text
            );
        }

        // Under it, among texts that say whose they are and when.
        let mine = |label: &str, y: f64, h: f64| item("text", label, (124.0, y, 300.0, h));
        let under = vec![
            mine("Your iMessage, Audio message, 25:03, 4:01 PM", 0.0, 50.0),
            mine(&words, 54.0, h - 80.0),
        ];
        let lines = vec![
            t("Today 4:00 PM"),
            them("Robin Miller, go on, 4:00 PM"),
            L::Else(h, under),
            them("Robin Miller, wow, 4:30 PM"),
            them("Robin Miller, ok, 4:31 PM"),
        ];
        let phone = Fake::new(vec![("Robin Miller", lines)]);
        let c = go(&phone, "Robin Miller", None, 300).await.unwrap();
        assert_eq!((c.texts.len(), c.stopped_at.as_str()), (4, "start"));
        assert!(said(&c)[1] == ("You", timed.as_str()), "{:.80}", c.texts[1].text);
        assert_eq!(c.texts[1].time, "2026-12-24T16:01:00Z");
    }

    #[tokio::test]
    async fn a_transcript_that_goes_on_says_so() {
        let part = "[voice message, the iPhone shows only part of its transcript]";
        let bubble = |label: &str| item("other", label, (16.0, 0.0, 300.0, 120.0));
        let more = item("button", "More", (240.0, 90.0, 60.0, 20.0));
        let short = item("text", "so the first thing", (24.0, 60.0, 280.0, 30.0));
        for (items, is) in [
            (
                vec![bubble("Audio message, so the first thing\u{2026}")],
                format!("{part} so the first thing\u{2026}"),
            ),
            (
                vec![bubble("Audio message"), short, more],
                format!("{part} so the first thing"),
            ),
            (vec![bubble("Audio message")], "[voice message]".to_string()),
        ] {
            let lines = vec![t("Today 4:00 PM"), L::Else(140.0, items), me("ok")];
            let phone = Fake::new(vec![("Robin Miller", lines)]);
            let c = go(&phone, "Robin Miller", None, 300).await.unwrap();
            assert_eq!(said(&c), [("Robin Miller", is.as_str()), ("You", "ok")]);
        }
        // No telling whether the next text was typed or spoken.
        let lines = vec![t("Today 4:00 PM"), them("Audio message"), them("so the first thing")];
        let phone = Fake::new(vec![("Robin Miller", lines)]);
        let c = go(&phone, "Robin Miller", None, 300).await.unwrap();
        assert_eq!(c.texts.len(), 2);
        assert!(c.texts[0].text.contains("the next text may be its transcript"));
        // Typed words that only start like one.
        assert_eq!(plain("voice message me later", false), "voice message me later");
        // How long it is isn't the time of day.
        let people = asked("", None, 1).people;
        let part = parts(
            "Your iMessage, Audio message, 12:03",
            "Robin Miller",
            &people,
            NOW,
            true,
        );
        assert_eq!(part, (Some(Sender::You), "Audio message, 12:03".into(), None));
    }

    #[tokio::test]
    async fn someone_further_down_is_searched_for_and_two_that_match_are_named() {
        let mut phone = Fake::new(vec![
            ("Dana Cole", vec![them("hi")]),
            (
                "Ski trip",
                vec![t("Today 9:00 AM"), L::Who("Dana Cole"), them("who's in"), me("me")],
            ),
            ("Work friends", vec![them("hi")]),
            ("Work lunch", vec![them("hi")]),
        ]);
        phone.listed = 1;
        // It starts in somebody else's conversation and goes back.
        *phone.at.lock().unwrap() = (At::Chat(0), 0);
        let c = go(&phone, "ski trip", None, 100).await.unwrap();
        assert_eq!(said(&c), [("Dana Cole", "who's in"), ("You", "me")]);
        assert!(phone.done.lock().unwrap().contains(&Act::Type("ski trip".into())));

        // Nearly the name isn't the name, even with only one like it.
        *phone.at.lock().unwrap() = (At::List, 0);
        let e = go(&phone, "ski", None, 100).await.unwrap_err();
        assert!(e.contains("Close to it: Ski trip. Ask"), "{e}");
        assert_eq!(phone.at.lock().unwrap().0, At::Search("ski".into()), "it wasn't opened");

        *phone.at.lock().unwrap() = (At::Search("old".into()), 0);
        let e = go(&phone, "work", None, 100).await.unwrap_err();
        assert!(e.contains("Work friends, Work lunch"), "{e}");
        assert_eq!(
            phone.at.lock().unwrap().0,
            At::Search("work".into()),
            "neither was opened"
        );

        *phone.at.lock().unwrap() = (At::List, 0);
        let e = go(&phone, "Nobody", None, 100).await.unwrap_err();
        assert!(e.ends_with("no conversation called \"Nobody\"."), "{e}");
    }

    #[tokio::test]
    async fn two_rows_with_the_same_name_open_neither() {
        let phone = Fake::new(vec![
            ("Robin Miller", vec![them("a")]),
            ("Robin Miller", vec![them("b")]),
        ]);
        let e = go(&phone, "Robin Miller", None, 100).await.unwrap_err();
        assert!(e.contains("more than one"), "{e}");
        assert_eq!(phone.done.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn anything_unexpected_stops_it_and_says_what() {
        let button = |l: &str, y| item("button", l, (40.0, y, 150.0, 50.0));
        let duo = app(
            "com.duosecurity.DuoMobile",
            vec![button("Approve", 700.0), button("Deny", 800.0)],
        );
        let call = app(
            "com.apple.InCallService",
            vec![button("Decline", 700.0), button("Accept", 800.0)],
        );
        let question = app(
            MESSAGES,
            vec![button("Allow", 700.0), button("Don\u{2019}t Allow", 800.0)],
        );
        let other = app("com.example.notes", vec![button("New note", 100.0)]);
        // An app that doesn't say what it shows.
        let mut unknown = app("", vec![item("words", "Enter the code 47", (40.0, 300.0, 150.0, 50.0))]);
        (unknown.apps, unknown.from_picture) = (Vec::new(), true);
        for (screen, says) in [
            (&duo, "a sign-in request"),
            (&call, "a call"),
            (&question, "a question"),
            (&other, "Another app"),
            (&unknown, "sign"),
        ] {
            for from in [1, 2, 4] {
                if says == "Another app" && from == 1 {
                    continue;
                }
                let mut phone = Fake::new(vec![("Robin Miller", long())]);
                phone.surprise = Some((from, screen.clone()));
                let read = go(&phone, "Robin Miller", None, 100).await;
                assert!(phone.done.lock().unwrap().len() < from);
                if from == 4 && screen.from_picture {
                    assert!(read.unwrap().stopped_at.contains("Messages stopped"));
                    continue;
                }
                // What it had by then is still good.
                let said = match (from, read) {
                    (2, Err(e)) if screen.from_picture => {
                        assert!(e.contains("Messages stopped"), "{e}");
                        continue;
                    }
                    (4, Ok(c)) if c.texts.len() >= ROWS => c.stopped_at,
                    (1 | 2, Err(e)) => e,
                    (_, other) => panic!("{from}: {other:?}"),
                };
                assert!(said.contains(says), "{from}: {said}");
            }
        }
        // Any other app is simply left for Messages, also one that doesn't say what it shows.
        let mail = app("com.apple.mobilemail", vec![button("Inbox", 100.0)]);
        let mut game = app("", vec![item("words", "Level 12", (40.0, 300.0, 150.0, 50.0))]);
        (game.apps, game.from_picture) = (Vec::new(), true);
        for front in [mail, other, game] {
            let mut phone = Fake::new(vec![("Robin Miller", long())]);
            (phone.surprise, phone.gone) = (Some((1, front)), 2);
            assert_eq!(go(&phone, "Robin Miller", None, 300).await.unwrap().texts.len(), 50);
        }
        let phone = Fake::new(vec![("Robin Miller", long())]);
        let off = || Err(Trouble::Says("off".into()));
        assert!(read(&phone, &asked("Robin Miller", None, 100), off).await.is_err());
        assert!(phone.done.lock().unwrap().is_empty());
    }

    #[test]
    fn nothing_else_can_be_touched() {
        let want = "Robin Miller";
        let chat = chat_screen(want, &[them("Robin Miller, tap this"), me("ok")]);
        let phone = Fake::new(vec![("Robin Miller", vec![]), ("Dana Cole", vec![])]);
        phone.at.lock().unwrap().0 = At::List;
        let list = phone.screen();
        let find = |s: &Screen, l: &str| s.items.iter().find(|i| i.label.starts_with(l)).unwrap().clone();
        // In a conversation: only the way back and scrolling, and the scroll stays off the edges.
        for touch in [
            Touch::Search,
            Touch::Name,
            Touch::Row(find(&chat, "Robin Miller, tap")),
            Touch::Row(find(&chat, "Send")),
            Touch::Row(find(&chat, "FaceTime")),
        ] {
            assert!(allowed(&touch, &chat, want).is_err(), "{touch:?}");
        }
        assert_eq!(allowed(&Touch::Back, &chat, want), Ok(Act::Tap(30.0, 82.0)));
        for far in [DRAG, 9.0, -1.0] {
            for touch in [Touch::Older(far), Touch::Newer(far)] {
                if let Ok(Act::Drag(a, b)) = allowed(&touch, &chat, want) {
                    assert!([a, b].iter().all(|y| (110.0..890.0).contains(y)), "{a} {b}");
                }
            }
        }
        // In the list: only that name's row, and typing only with the cursor in an empty search.
        assert!(allowed(&Touch::Row(find(&list, "Robin")), &list, want).is_ok());
        for touch in [
            Touch::Row(find(&list, "Dana")),
            Touch::Row(find(&list, "Compose")),
            Touch::Row(find(&chat, "Robin")),
            Touch::Name,
            Touch::Back,
        ] {
            assert!(allowed(&touch, &list, want).is_err(), "{touch:?}");
        }
        phone.at.lock().unwrap().0 = At::Search(String::new());
        let mut search = phone.screen();
        assert_eq!(allowed(&Touch::Name, &search, want), Ok(Act::Type(want.into())));
        search.items[0].focused = true;
        assert!(allowed(&Touch::Name, &search, want).is_err(), "two cursors");
        // Something over the row, a new message being written, and a picture of a screen.
        let mut covered = list.clone();
        covered
            .items
            .push(item("button", "Pay Dana", (0.0, 180.0, 300.0, 100.0)));
        assert!(allowed(&Touch::Row(find(&list, "Robin")), &covered, want).is_err());
        let mut new = chat.clone();
        new.items.push(item("text_field", "To:", (20.0, 120.0, 400.0, 40.0)));
        assert!(allowed(&Touch::Back, &new, want).is_err());
        let mut picture = chat;
        picture.from_picture = true;
        assert!(allowed(&Touch::Back, &picture, want).is_err());
    }

    #[test]
    fn a_header_has_to_be_that_person() {
        let people = asked("", None, 1).people;
        for (title, right) in [
            ("Robin Miller", true),
            ("robin  miller", true),
            ("Robin Miller, contact info", true),
            ("Robin Miller & Dana", false),
            ("Robin Miller, Dana & Sam", false),
            ("Robin Miller, Dana", false),
            ("Robin Park", false),
            ("", false),
        ] {
            assert_eq!(headed(title, "Robin Miller", &people), right, "{title}");
        }
        assert!(headed("+1 (302) 555-0100", "+13025550100", &people));
        assert!(headed("Dana Cole\u{2764}\u{fe0f}", "Dana Cole\u{2764}", &people));
        assert!(headed("Dana & Robin", "Dana & Robin", &people));
        assert!(called("Unread, Robin Miller, hi, 10:42 AM", "Robin Miller"));
        assert!(!called("Dana Cole, Robin Miller says hi", "Robin Miller"));
    }

    #[test]
    fn a_row_is_known_by_the_name_in_it() {
        for (label, want, right) in [
            ("Dana\u{2764}\u{fe0f}, Pinned", "Dana\u{2764}\u{fe0f}", true),
            ("Dana, Unread, lunch & a film?, Pinned", "Dana", true),
            ("Dana, Unread, Summary, \u{fffc} the plan, 2:25 AM", "dana", true),
            (
                "+1 (555) 010-0199, Unread, Primary SIM, \u{fffc} hi, 12:31 AM",
                "+15550100199",
                true,
            ),
            (
                "711711, Unread, Primary SIM, \u{fffc} your parcel, Yesterday",
                "711711",
                true,
            ),
            ("Dana & Robin, Primary SIM, \u{fffc} hi", "Dana & Robin", true),
            ("Dana & Robin, Primary SIM, \u{fffc} hi", "Dana", false),
            ("Dana, Robin & Sam, Unread, \u{fffc} hi, 2:25 AM", "Dana", false),
            (
                "Dana, Robin & Sam, Unread, \u{fffc} hi, 2:25 AM",
                "Dana, Robin & Sam",
                true,
            ),
            ("Dana (Company #), Unread, \u{fffc} hi, 2:25 AM", "Dana", false),
        ] {
            assert_eq!(called(label, want), right, "{label} / {want}");
        }
    }

    #[tokio::test]
    async fn the_right_one_of_two_like_names_opens() {
        let chats = || vec![("Dana (Company #)", vec![them("work")]), ("Dana", vec![them("home")])];
        let c = go(&Fake::new(chats()), "Dana", None, 100).await.unwrap();
        assert_eq!((c.with.as_str(), said(&c)), ("Dana", vec![("Dana", "home")]));
        // With a heart on the phone, and further down the list.
        let mut hearts = chats();
        hearts[1].0 = "Dana\u{2764}\u{fe0f}";
        let mut phone = Fake::new(hearts);
        phone.listed = 1;
        let c = go(&phone, "Dana", None, 100).await.unwrap();
        assert_eq!((c.with.as_str(), said(&c)[0].1), ("Dana\u{2764}\u{fe0f}", "home"));
        *phone.at.lock().unwrap() = (At::Home, 0);
        phone.done.lock().unwrap().clear();
        go(&phone, "Dana\u{2764}", None, 100).await.unwrap();
        let typed = Act::Type("dana".into());
        assert!(
            phone.done.lock().unwrap().contains(&typed),
            "there's no heart on the keyboard"
        );
    }

    /// The shapes are from a real phone: a number that isn't in the contacts, with one text.
    #[tokio::test]
    async fn only_the_text_comes_back_from_a_chat_with_one() {
        let wide = |label: &str, h: f64| L::Else(h + 14.0, vec![item("text", label, (0.0, 0.0, W, h))]);
        let bubble = |label: &str| L::Else(80.0, vec![item("link", label, (16.0, 0.0, 300.0, 60.0))]);
        let notice = "If you did not expect this message from an unknown sender, it may be spam.";
        for kind in [
            "Text Message \u{2022} SMS",
            "iMessage",
            "Text Message",
            "Text Message \u{2022} RCS",
        ] {
            let lines = vec![
                wide(kind, 16.0),
                wide("Today 12:31 AM", 16.0),
                bubble("+1 (555) 010-0199, Your parcel is here, ok?, 12:31 AM"),
                wide(notice, 40.0),
                L::Else(60.0, vec![item("button", "Report Spam", (150.0, 0.0, 140.0, 40.0))]),
            ];
            let phone = Fake::new(vec![("+1 (555) 010-0199", lines)]);
            let c = go(&phone, "+15550100199", None, 100).await.unwrap();
            assert_eq!(said(&c), [("+15550100199", "Your parcel is here, ok?")], "{kind}");
            assert_eq!(
                (c.texts[0].time.as_str(), c.stopped_at.as_str()),
                ("2026-12-24T00:31:00Z", "start")
            );
        }
        // Someone writing just that is still a text.
        let phone = Fake::new(vec![(
            "Dana",
            vec![
                t("Today 12:31 AM"),
                bubble("Dana, iMessage, 12:31 AM"),
                them("iMessage"),
            ],
        )]);
        let c = go(&phone, "Dana", None, 100).await.unwrap();
        assert_eq!(said(&c), [("Dana", "iMessage"), ("Dana", "iMessage")]);
        // In a group, someone who isn't in the contacts.
        let label = "+1 (555) 010-0142, who is this, 12:32 AM";
        let lines = vec![
            t("Today 12:31 AM"),
            bubble(label),
            L::Who("+1 (555) 010-0142"),
            them("hello"),
            me("hi"),
        ];
        let c = go(&Fake::new(vec![("Ski trip", lines)]), "Ski trip", None, 100)
            .await
            .unwrap();
        let sender = "+1 (555) 010-0142";
        assert_eq!(said(&c), [(sender, "who is this"), (sender, "hello"), ("You", "hi")]);
    }

    /// As an iPhone had it: the name above reaches to the right edge, which looked like the owner's own side.
    #[tokio::test]
    async fn a_name_above_a_groups_text_isnt_a_text() {
        let name = |name: &str, h: f64| L::Else(h + 4.0, vec![item("text", name, (60.0, 0.0, W - 60.0, h))]);
        for h in [16.0, 30.0] {
            let lines = vec![
                t("Today 12:31 AM"),
                name("Robin Miller", h),
                them("Robin Miller, happy new year, 12:31 AM"),
                name("Dana Cole", h),
                them("Dana Cole, you too, 12:32 AM"),
                me("Your iMessage, Robin Miller, 12:33 AM"),
            ];
            let c = go(&Fake::new(vec![("Ski trip", lines)]), "Ski trip", None, 100)
                .await
                .unwrap();
            let all = [
                ("Robin Miller", "happy new year"),
                ("Dana Cole", "you too"),
                ("You", "Robin Miller"),
            ];
            assert_eq!(said(&c), all, "{h}");
        }
    }

    #[test]
    fn times_are_read_the_ways_messages_writes_them() {
        let day = |d: i64, h: i64, m: i64| {
            let today = NOW.div_euclid(DAY);
            Some(When::At((today + d) * DAY + (h * 60 + m) * MINUTE))
        };
        for (said, is) in [
            ("10:42 AM", Some(When::Clock(642))),
            ("12:05\u{202f}AM", Some(When::Clock(5))),
            ("22:42", Some(When::Clock(1362))),
            ("Today 12:30 PM", day(0, 12, 30)),
            ("iMessage Today 10:42 AM", day(0, 10, 42)),
            ("Yesterday 9:15 PM", day(-1, 21, 15)),
            ("Tuesday 8:00 AM", day(-2, 8, 0)),
            ("Thursday 8:00 AM", day(-7, 8, 0)),
            ("Fri, Dec 18 at 3:04 PM", day(-6, 15, 4)),
            ("Dec 25 at 3:04 PM", day(-364, 15, 4)),
            ("December 24, 2025 at 15:04", day(-365, 15, 4)),
            ("18 December 15:04", day(-6, 15, 4)),
            ("Today", None),
            ("see you at 5:30", None),
            ("money 5:30 PM", None),
            ("13:00 PM", None),
            ("10:421", None),
            ("Delivered", None),
            ("", None),
        ] {
            assert_eq!(when(said, NOW), is, "{said}");
        }
    }

    #[test]
    fn labels_come_apart_and_a_texts_own_words_stay() {
        let people = asked("", None, 1).people;
        let part = |l: &str, timed| parts(l, "Robin Miller", &people, NOW, timed);
        let at = Some(When::Clock(642));
        assert_eq!(
            part("Robin Miller, On my way, ok, 10:42 AM", true),
            (Some(Sender::Them), "On my way, ok".into(), at)
        );
        assert_eq!(
            part("Your iMessage, Ok, 10:42 AM, Delivered", true),
            (Some(Sender::You), "Ok".into(), at)
        );
        assert_eq!(
            part("Dana Cole, hi, 10:42 AM", true),
            (Some(Sender::Someone("Dana Cole".into())), "hi".into(), at)
        );
        assert_eq!(part("well, hi, 10:42 AM", true), (None, "well, hi".into(), at));
        // What can come after the time.
        for after in [
            "1 effect",
            "Edited",
            "Edited, 2 effects, Delivered",
            "Loved by Dana Cole",
            "2 reactions",
            "Read 10:45 AM",
        ] {
            let label = format!("Robin Miller, See you, there, 10:42 AM, {after}");
            assert_eq!(
                part(&label, false),
                (Some(Sender::Them), "See you, there".into(), at),
                "{after}"
            );
        }
        let own = "Robin Miller, dinner, 7:30 PM, I loved it there, 10:42 AM";
        assert_eq!(part(own, true).1, "dinner, 7:30 PM, I loved it there");
        assert_eq!(part("dinner, 7:30 PM, loved it", true).1, "dinner, 7:30 PM, loved it");
        // Labels without times: this one is what the text says.
        assert_eq!(part("dinner, 7:30 PM", false), (None, "dinner, 7:30 PM".into(), None));
        assert_eq!(
            voice(plain(
                "Audio Message, 17 minutes, 19 seconds, No Transcript Available",
                false
            )),
            "[voice message, 17 minutes 19 seconds, the iPhone has no transcript of it]"
        );
        assert_eq!(
            voice(plain("Audio Message, No transcript available", false)),
            "[voice message, the iPhone has no transcript of it]"
        );
        assert_eq!(plain("3 photos", false), "[3 photos]");
        assert_eq!(plain("Sticker", true), "[sticker]");
        assert_eq!(plain("anything", true), "[photo]");
        assert_eq!(plain("nice profile", false), "nice profile");
    }

    #[test]
    fn a_row_and_the_bubble_in_it_are_one_text() {
        let mut s = chat_screen("Robin Miller", &[]);
        for (y, x) in [(200.0, 16.0), (260.0, 204.0)] {
            s.items.push(item("cell", "same words", (0.0, y, W, 44.0)));
            s.items.push(item("text", "same words", (x, y + 2.0, 220.0, 40.0)));
        }
        s.items.push(item("text", "Read 5:01 PM", (340.0, 310.0, 84.0, 14.0)));
        s.items.push(item("image", "", (16.0, 340.0, 200.0, 200.0)));
        s.items.push(item("other", "Messages", (0.0, 0.0, W, H)));
        let got = lines(&s, (110.0, 890.0), &asked("Robin Miller", None, 1), "Robin Miller");
        let got: Vec<Line> = got.into_iter().map(|i| i.line).collect();
        let text = |from, text: &str| Line::Text {
            from,
            text: text.into(),
            when: None,
        };
        assert_eq!(
            got,
            [
                text(Sender::Them, "same words"),
                text(Sender::You, "same words"),
                text(Sender::Them, "[photo]")
            ]
        );
    }

    #[test]
    fn screens_are_joined_without_doubles_or_silent_gaps() {
        let line = |s: &str| Line::Text {
            from: Sender::Them,
            text: s.into(),
            when: None,
        };
        let some = |s: &str| s.split(' ').map(line).collect::<Vec<_>>();
        let mut read = Vec::new();
        assert_eq!(add_above(&mut read, some("e f g h"), 2), Added::Some);
        assert_eq!(add_above(&mut read, some("c d e f"), 2), Added::Some);
        assert_eq!(read, some("c d e f g h"));
        assert_eq!(add_above(&mut read, some("c d e"), 2), Added::Nothing);
        assert_eq!(
            add_above(&mut read, some("a b c"), 2),
            Added::Gap,
            "one in common could be chance"
        );
        assert_eq!(add_above(&mut read, some("a b"), 1), Added::Gap);
        assert_eq!(add_above(&mut read, some("a b c"), 1), Added::Some);
        assert_eq!(read, some("a b c d e f g h"));
    }

    #[tokio::test]
    async fn a_list_that_glides_too_far_is_gone_back_over() {
        let mut phone = Fake::new(vec![("Robin Miller", long())]);
        phone.glide = 1.6;
        let c = go(&phone, "Robin Miller", None, 100).await.unwrap();
        assert_eq!((c.texts.len(), c.stopped_at.as_str()), (50, "start"));
        let done = phone.done.lock().unwrap();
        assert!(done.iter().any(|a| matches!(a, Act::Drag(from, to) if from > to)));
    }

    #[test]
    fn a_clock_time_past_midnight_is_the_next_day() {
        let text = |c| Line::Text {
            from: Sender::You,
            text: "x".into(),
            when: Some(When::Clock(c)),
        };
        let read = [
            text(600),
            Line::Time(When::At(NOW - 20 * HOUR)),
            text(23 * 60),
            text(20),
            text(19),
        ];
        let at: Vec<_> = texts(&read, &[], &asked("a", None, 1), "a")
            .iter()
            .map(|t| t.at)
            .collect();
        let midnight = NOW.div_euclid(DAY) * DAY;
        let after = |m| Some(midnight + m * MINUTE);
        assert_eq!(at, [None, Some(midnight - HOUR), after(20), after(19)]);
    }
}
