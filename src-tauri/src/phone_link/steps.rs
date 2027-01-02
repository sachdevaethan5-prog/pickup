//! Carrying out what an AI tool wants done on the phone: one step, or a few one after another.
//!
//! - What needs a click is [`gate`]'s to say. A list with any of that in it shows one card with every
//!   step before anything is touched. That yes covers these steps and nothing else, and what sends,
//!   pays, deletes or changes something still asks again when it's reached.
//! - Each step is decided on a look at the phone and done with nothing in between, so the look after one
//!   step is the look before the next.
//! - It ends at the first thing that isn't as expected, and says what was done and what wasn't.
//!
//! What's on the screen is only compared with what was asked for. It never decides what to do next.

use std::future::Future;
use std::pin::Pin;
use std::time::{Duration, Instant};

use tug_bridge::protocol::{
    BridgeError, Direction, ErrorCode, PhoneAction, PhoneLine, PhoneOutcome, PhoneRead, PhoneStepResult, PhoneStepState,
};

use super::gate::{self, aim, asks_again, called, guarded, last_check, mark, needs_click, sentence, stop, usable, Aim};
use super::messages::{add_above, as_far_as, Added};
use super::screen::{App, Item, Screen};
use super::{Act, Phone, Step, Trouble};
use crate::devtools::confirm::{Ask, ConfirmStep, Resolution};

/// How long it works at most, not counting the time a card waits.
const BUDGET: Duration = Duration::from_secs(120);
/// Looks at a screen that's still coming in before what's missing on it counts.
const PATIENCE: usize = 2;
/// Drags to find something at most.
const DRAGS: usize = 30;
/// How far a finger drags up at most, as a share of the screen, and where it starts. The list moves
/// nearly as far, so what was in the lower third still shows after it.
const DRAG: f64 = 0.52;
const FROM: f64 = 0.72;
/// How much one "read" gives, so that the AI tool gets it whole: characters, and what each line costs
/// on top.
const LENGTH: usize = 30_000;
const LINE: usize = 60;
const MESSAGES: &str = "com.apple.MobileSMS";
const NOT_HERE: &str = "Texts in Messages are only read with read_conversation_on_phone, which goes as far back \
                        as the user asked and no further.";
const LATE: &str = "That took too long, so Pickup stopped there.";

/// The picture for a card, as a `data:` address. It's taken once somebody waits for it, so the card can
/// come up first.
pub type Shot<'p> = Pin<Box<dyn Future<Output = Result<String, Trouble>> + Send + 'p>>;

/// What came of it. `detail` is empty when all of it was done.
#[derive(Debug)]
pub struct Ran {
    pub outcome: PhoneOutcome,
    pub detail: String,
    pub steps: Vec<PhoneStepResult>,
    pub read: Vec<PhoneRead>,
    /// The phone may show something new, and looking at it is worth a try.
    pub look: bool,
}

/// Do `asked`, in order. `seen` is the screen the first one names when it taps by number. `go_on` is
/// asked again after every look, right before anything is sent (the switches, a sign-in that just
/// arrived), and `ask` shows a card, which has to have its picture before it counts as a yes. `hide`
/// takes one-time codes out of what's read. `free`: only what still needs a yes of its own shows a card.
pub async fn run<'p, P, F>(
    phone: &'p P,
    asked: &[PhoneAction],
    seen: Option<&Screen>,
    hide: bool,
    free: bool,
    go_on: impl Fn() -> Result<(), Trouble> + Send + Sync,
    ask: impl FnMut(Ask, Shot<'p>) -> F,
) -> Result<Ran, BridgeError>
where
    P: Phone,
    F: Future<Output = Result<Resolution, BridgeError>>,
{
    run_for(BUDGET, phone, asked, seen, hide, free, go_on, ask).await
}

#[allow(clippy::too_many_arguments)]
async fn run_for<'p, P, F>(
    budget: Duration,
    phone: &'p P,
    asked: &[PhoneAction],
    seen: Option<&Screen>,
    hide: bool,
    free: bool,
    go_on: impl Fn() -> Result<(), Trouble> + Send + Sync,
    mut ask: impl FnMut(Ask, Shot<'p>) -> F,
) -> Result<Ran, BridgeError>
where
    P: Phone,
    F: Future<Output = Result<Resolution, BridgeError>>,
{
    go_on()?;
    let mut walk = Walk::new(find_apps(phone, asked).await?, seen, hide, free);
    // Something in it needs a click whatever the phone shows, so it's asked before anything is touched,
    // and before the phone may be touched at all.
    let mut first = walk.sure;
    let mut began = Instant::now();
    let end = loop {
        if began.elapsed().saturating_sub(phone.waited()) > budget {
            break End::Trouble(Trouble::Says(LATE.into()));
        }
        let (mut turn, mut off) = (Turn::Wait, false);
        let mut decide = |now: &Screen| {
            go_on().inspect_err(|_| off = true)?;
            turn = walk.turn(now)?;
            Ok(match &turn {
                Turn::Do(act, slow) => Step {
                    act: Some(act.clone()),
                    slow: *slow,
                    picture: false,
                },
                _ => Step::default(),
            })
        };
        let looked = match std::mem::take(&mut first) {
            true => phone.look(false).await.and_then(|(now, _)| decide(&now)).map(|_| ()),
            false => phone.step(decide).await.map(|_| ()),
        };
        match looked {
            Ok(()) => {}
            Err(t) if off && !walk.touched => return Err(t.into()),
            Err(t) => break End::Trouble(t),
        }
        match turn {
            Turn::Do(..) => walk.did(),
            Turn::Wait => {}
            Turn::Done => break End::Done,
            Turn::Ask(card) => {
                let shot = async {
                    let p = phone.picture().await?;
                    Ok(format!("data:{};base64,{}", p.mime, p.base64))
                };
                let up = Instant::now();
                let answer = ask(*card, Box::pin(shot)).await;
                began += up.elapsed();
                match answer {
                    Ok(Resolution::Approved) => walk.approved(),
                    Ok(other) => break End::No(other),
                    Err(e) => break End::Busy(e),
                }
            }
        }
        if walk.at == walk.steps.len() {
            break End::Done;
        }
    };
    walk.finish(asked, end)
}

/// The steps with each app by its id, and what each app is. An app has to be there, only one of that
/// name, and not one that approves sign-ins.
async fn find_apps(phone: &impl Phone, asked: &[PhoneAction]) -> Result<Vec<(PhoneAction, Option<App>)>, BridgeError> {
    let opens = asked.iter().any(|a| matches!(a, PhoneAction::OpenApp { .. }));
    let apps = if opens { phone.apps(None).await? } else { Vec::new() };
    let mut found = Vec::new();
    let mut in_messages = false;
    for (n, action) in (1..).zip(asked) {
        let which = if asked.len() > 1 {
            format!("Step {n}: ")
        } else {
            String::new()
        };
        let no = |code, why: &str| Err(BridgeError::new(code, format!("{which}{why}")));
        match action {
            PhoneAction::OpenApp { app } => {
                let by_id: Vec<_> = apps.iter().filter(|a| a.id == *app).collect();
                let named = || apps.iter().filter(|a| a.name.to_lowercase() == app.to_lowercase());
                let one = match if by_id.is_empty() { named().collect() } else { by_id }[..] {
                    [one] => one,
                    [] => return no(ErrorCode::NotFound, "That app isn't on the iPhone."),
                    _ => {
                        return no(
                            ErrorCode::Invalid,
                            "More than one app is called that. Give its id from phone_apps.",
                        )
                    }
                };
                let app = App {
                    id: Some(one.id.clone()),
                    name: Some(one.name.clone()),
                };
                if gate::is_authenticator(&app) {
                    let why = "That app approves sign-ins, so only the iPhone's owner can open it.";
                    return no(ErrorCode::Invalid, why);
                }
                in_messages = is_messages(&app);
                found.push((PhoneAction::OpenApp { app: one.id.clone() }, Some(app)));
                continue;
            }
            PhoneAction::Home => in_messages = false,
            // Before somebody clicks for the steps that lead there.
            PhoneAction::ScrollTo { .. } | PhoneAction::Read { .. } if in_messages => {
                return no(ErrorCode::Invalid, NOT_HERE)
            }
            _ => {}
        }
        found.push((action.clone(), None));
    }
    Ok(found)
}

fn is_messages(app: &App) -> bool {
    app.id.as_deref() == Some(MESSAGES) || app.name.as_deref() == Some("Messages")
}

/// The same app in front. Its name isn't always written the same.
fn same_app(a: &App, b: &App) -> bool {
    (a.id.is_some() && a.id == b.id) || a == b
}

enum Turn {
    Do(Act, bool),
    /// It's still changing: look again.
    Wait,
    Ask(Box<Ask>),
    Done,
}

enum End {
    Done,
    Trouble(Trouble),
    No(Resolution),
    /// There's no room for its card.
    Busy(BridgeError),
}

struct Walk<'a> {
    steps: Vec<(PhoneAction, Option<App>)>,
    seen: Option<&'a Screen>,
    hide: bool,
    /// One of them needs a click, whatever the phone shows.
    sure: bool,
    /// The step it's at.
    at: usize,
    touched: bool,
    /// The app the next step is about.
    app: Option<App>,
    /// The owner said yes to the list, or switched that question off.
    all: bool,
    free: bool,
    /// The owner said yes to this very step.
    yes: bool,
    /// What the card for this step showed.
    shown: Option<(Aim, Screen)>,
    waits: usize,
    page: Page,
    read: Vec<PhoneRead>,
}

impl Walk<'_> {
    fn new(steps: Vec<(PhoneAction, Option<App>)>, seen: Option<&Screen>, hide: bool, free: bool) -> Walk<'_> {
        let sure = |(action, app): &(PhoneAction, Option<App>)| match action {
            PhoneAction::Tap { .. } | PhoneAction::TapCalled { .. } | PhoneAction::Type { .. } => true,
            PhoneAction::Swipe(d) => matches!(d, Direction::Left | Direction::Right),
            PhoneAction::OpenApp { .. } => app.as_ref().is_none_or(guarded),
            _ => false,
        };
        Walk {
            sure: !free && steps.iter().any(sure),
            steps,
            seen,
            hide,
            at: 0,
            touched: false,
            app: None,
            all: free,
            free,
            yes: false,
            shown: None,
            waits: 0,
            page: Page::default(),
            read: Vec::new(),
        }
    }

    /// What to do about the phone as it is now.
    fn turn(&mut self, now: &Screen) -> Result<Turn, Trouble> {
        usable(now)?;
        loop {
            let Some((action, opening)) = self.steps.get(self.at).cloned() else {
                return Ok(Turn::Done);
            };
            // Leaving an app doesn't depend on which one it is.
            if !matches!(action, PhoneAction::Home | PhoneAction::OpenApp { .. }) {
                match (&self.app, now.front()) {
                    (Some(a), Some(b)) if same_app(a, b) => {}
                    (None, _) => self.app = now.front().cloned(),
                    _ => {
                        return self.wait("The iPhone's screen changed: another app is in front, so this wasn't done.")
                    }
                }
            }
            let down = matches!(action, PhoneAction::ScrollTo { .. } | PhoneAction::Read { .. });
            if down && now.apps.iter().any(is_messages) {
                return stop(NOT_HERE);
            }
            if let PhoneAction::ScrollTo { label } = &action {
                if self.page.shows(label, now) {
                    self.next();
                    continue;
                }
            }
            let mut planned = match &self.shown {
                Some((planned, _)) => planned.clone(),
                None => match aim(&action, self.seen, now) {
                    Ok(planned) => planned,
                    Err(t) => return self.wait(t.to_string()),
                },
            };
            let target = planned.target.as_ref();
            let listed = self.steps.len() > 1 && !self.all;
            let clicks = needs_click(&action, opening.as_ref(), now);
            if listed && !self.touched && (self.sure || clicks) {
                return Ok(Turn::Ask(self.card_for_all()));
            }
            let asks = if self.all {
                asks_again(&action, target, now, self.free)
            } else {
                clicks
            };
            if asks && !self.yes {
                let card = self.card(&action, opening.as_ref(), target, now);
                self.shown = Some((planned, now.clone()));
                return Ok(Turn::Ask(card));
            }
            let mut slow = !matches!(action, PhoneAction::Type { .. });
            if down {
                let ended = match &action {
                    PhoneAction::Read { screens } => self.page.take_in(now, *screens as usize, self.hide),
                    _ => self.page.look_on(now, DRAGS),
                };
                match (ended, &action) {
                    (None, _) => {}
                    (Some(why), PhoneAction::Read { .. }) => {
                        self.keep(why.into());
                        self.next();
                        continue;
                    }
                    (Some(_), _) => return stop("Pickup scrolled down and nothing on the iPhone is called that."),
                }
                planned.act = self.page.drag(now);
                slow = self.page.same > 0;
            }
            let act = match &self.shown {
                Some((planned, before)) => {
                    let mut act = last_check(&action, opening.as_ref(), planned, before, now, true)?;
                    if down {
                        act = self.page.drag(now);
                    }
                    act
                }
                None => last_check(&action, opening.as_ref(), &planned, now, now, self.all || self.yes)?,
            };
            return Ok(Turn::Do(act, slow));
        }
    }

    /// What isn't there may still be coming in, if something was just done. Not after a card: that
    /// showed it.
    fn wait(&mut self, or: impl Into<String>) -> Result<Turn, Trouble> {
        if !self.touched || self.shown.is_some() || self.waits == PATIENCE {
            return stop(or);
        }
        self.waits += 1;
        Ok(Turn::Wait)
    }

    fn card_for_all(&self) -> Box<Ask> {
        let step = |(action, opening): &(PhoneAction, Option<App>)| {
            // Only the first can name something by its number, on the screen the AI tool was shown.
            let target = match action {
                PhoneAction::Tap { item, .. } => {
                    let n = (*item as usize).checked_sub(1);
                    n.and_then(|n| self.seen?.items.get(n))
                }
                _ => None,
            };
            ConfirmStep {
                sentence: sentence(action, target, opening.as_ref(), &Screen::default()),
                text: typed(action),
            }
        };
        Box::new(Ask::Phone {
            sentence: format!("Do these {} steps, in this order.", self.steps.len()),
            text: None,
            steps: self.steps.iter().map(step).collect(),
            image: String::new(),
            mark: None,
        })
    }

    fn card(&self, action: &PhoneAction, opening: Option<&App>, target: Option<&Item>, now: &Screen) -> Box<Ask> {
        let what = sentence(action, target, opening, now);
        Box::new(Ask::Phone {
            sentence: match self.steps.len() {
                1 => what,
                all => format!("Step {} of {all}: {what}", self.at + 1),
            },
            text: typed(action),
            steps: Vec::new(),
            image: String::new(),
            mark: mark(action, target, now),
        })
    }

    fn approved(&mut self) {
        match self.shown {
            Some(_) => self.yes = true,
            None => self.all = true,
        }
    }

    /// It was sent, and the phone took it.
    fn did(&mut self) {
        self.touched = true;
        self.shown = None;
        self.waits = 0;
        match self.steps[self.at].clone() {
            // They go on until they're through.
            (PhoneAction::ScrollTo { .. } | PhoneAction::Read { .. }, _) => return,
            (PhoneAction::OpenApp { .. }, app) => self.app = app,
            (PhoneAction::Home, _) => self.app = None,
            _ => {}
        }
        self.next();
    }

    fn next(&mut self) {
        self.at += 1;
        (self.yes, self.shown, self.waits) = (false, None, 0);
        self.page = Page::default();
    }

    fn keep(&mut self, stopped_at: String) {
        let lines = std::mem::take(&mut self.page).lines();
        self.read.push(PhoneRead {
            step: self.at + 1,
            lines,
            stopped_at,
        });
    }

    fn finish(mut self, asked: &[PhoneAction], end: End) -> Result<Ran, BridgeError> {
        let several = asked.len() > 1;
        // A yes to all of it wasn't given, so it never came to a step.
        let begun = !several || self.all || self.touched || matches!(end, End::Trouble(_));
        let nothing = !self.touched && self.at == 0;
        let mut look = true;
        let mut state = PhoneStepState::Stopped;
        let (outcome, why) = match end {
            End::Done => (PhoneOutcome::Done, String::new()),
            End::No(answer) => {
                look = self.touched;
                match answer {
                    Resolution::TimedOut if begun && several => (
                        PhoneOutcome::TimedOut,
                        "Nobody answered within 2 minutes, so this step and the ones after it weren't done.".into(),
                    ),
                    Resolution::TimedOut => (
                        PhoneOutcome::TimedOut,
                        "Nobody answered within 2 minutes, so nothing was done.".into(),
                    ),
                    Resolution::Cancelled => (PhoneOutcome::Cancelled, "It was cancelled in Pickup.".into()),
                    _ => (PhoneOutcome::Declined, "They chose Don't do it.".into()),
                }
            }
            End::Busy(e) if nothing => return Err(e),
            End::Busy(e) => (PhoneOutcome::Stopped, e.message),
            End::Trouble(t) => {
                look = matches!(t, Trouble::Says(_) | Trouble::Unsure);
                if !look && nothing {
                    return Err(t.into());
                }
                if t == Trouble::Unsure {
                    state = PhoneStepState::MayHaveHappened;
                }
                (PhoneOutcome::Stopped, t.to_string())
            }
        };
        if matches!(self.steps.get(self.at), Some((PhoneAction::Read { .. }, _))) && self.page.screens > 0 {
            self.keep(format!("stopped early, there may be more: {why}"));
        }
        let results = (0..).zip(asked).map(|(n, action)| PhoneStepResult {
            step: match typed(action) {
                Some(text) => format!("Type \"{text}\"."),
                None => sentence(action, None, None, &Screen::default()),
            },
            state: match n {
                n if n < self.at => PhoneStepState::Done,
                n if n == self.at && begun => state,
                _ => PhoneStepState::NotDone,
            },
        });
        Ok(Ran {
            outcome,
            detail: match several && begun && !why.is_empty() {
                true => format!("Step {}: {why}", self.at + 1),
                false => why,
            },
            steps: if several { results.collect() } else { Vec::new() },
            read: self.read,
            look,
        })
    }
}

/// Exactly what would be typed.
fn typed(action: &PhoneAction) -> Option<String> {
    match action {
        PhoneAction::Type { text } => Some(text.clone()),
        _ => None,
    }
}

/// Going down a page, one drag after another.
#[derive(Default)]
struct Page {
    /// The screen before this one.
    last: Vec<Item>,
    screens: usize,
    /// How often scrolling moved nothing.
    same: usize,
    /// What was read, the lowest first: joined like a chat, upside down.
    read: Vec<PhoneLine>,
    /// What stays where it is while the page moves, like a title and a row of tabs: above it, and below.
    fixed: [Vec<PhoneLine>; 2],
    /// It has moved, so that's known.
    moved: bool,
    /// Lines with a one-time code in them, and what's said instead.
    codes: Vec<(PhoneLine, PhoneLine)>,
}

impl Page {
    /// Whether it's there, and not half under what's at the bottom, which one more drag gets it out of.
    fn shows(&self, label: &str, now: &Screen) -> bool {
        let low = |i: &&Item| i.frame.center().1 > 0.85 * now.height;
        let there = called(label, now);
        !there.is_empty() && (!there.iter().all(low) || self.same > 0)
    }

    /// Take note of one more screen, at most `most`. Why that was the last one, if it was.
    fn look_on(&mut self, now: &Screen, most: usize) -> Option<&'static str> {
        let stays = |i: &&Item| self.last.iter().any(|l| l.same(i));
        let (fixed, rest): (Vec<&Item>, Vec<&Item>) = now.items.iter().partition(stays);
        let moved = rest.iter().any(|i| self.last.iter().any(|l| line(l) == line(i)));
        // A clock or a video can go on changing on a page that's at its end.
        let still = rest.is_empty() || (!moved && fixed.len() >= rest.len());
        self.same = if self.screens > 0 && still { self.same + 1 } else { 0 };
        self.screens += 1;
        self.last = now.items.clone();
        // More can take a moment to load, so it tries twice.
        match self.same >= 2 {
            true => Some("end"),
            false => (self.screens >= most).then_some("screens"),
        }
    }

    /// The same, and keep what it says.
    fn take_in(&mut self, now: &Screen, most: usize, hide: bool) -> Option<&'static str> {
        let before = std::mem::take(&mut self.last);
        self.last.clone_from(&before);
        let ended = self.look_on(now, most);
        if hide {
            let mut hidden = now.clone();
            hidden.hide_codes();
            let both = now.items.iter().map(line).zip(hidden.items.iter().map(line));
            self.codes.extend(both.filter(|(said, hidden)| said != hidden));
        }
        if self.screens == 1 {
            self.read = upwards(&now.items.iter().collect::<Vec<_>>());
            return ended;
        }
        if self.same > 0 {
            return ended;
        }
        let stays = |i: &&Item, on: &[Item]| on.iter().any(|l| l.same(i));
        if !std::mem::replace(&mut self.moved, true) {
            // Only now is it clear what of the first one stays.
            let (fixed, moving): (Vec<&Item>, Vec<&Item>) = before.iter().partition(|i| stays(i, &now.items));
            let (above, below): (Vec<&Item>, Vec<&Item>) =
                fixed.into_iter().partition(|i| i.frame.center().1 < now.height / 2.0);
            self.fixed = [above, below].map(|part| {
                let mut lines = upwards(&part);
                lines.reverse();
                lines
            });
            self.read = upwards(&moving);
        }
        let moving: Vec<&Item> = now.items.iter().filter(|i| !stays(i, &before)).collect();
        let lines = upwards(&moving);
        let least = match self.read.first() {
            // One that can't be mistaken for another.
            Some(l) if l.label.len() >= 100 => 1,
            _ => 2,
        };
        // What's above the first line both have was read already. It's a title that came in, or half of
        // something.
        let joined = (0..=3.min(lines.len().saturating_sub(least)))
            .map(|over| add_above(&mut self.read, lines[..lines.len() - over].to_vec(), least))
            .find(|added| *added != Added::Gap);
        // ponytail: ends here. The chat reader goes back and tries a shorter drag, if pages need that too.
        if joined.is_none() {
            return Some("lost its place while scrolling, there may be more");
        }
        let length: usize = self.read.iter().map(length).sum();
        (length > LENGTH).then_some("length").or(ended)
    }

    /// The next drag: as far as it can go with the last things on the screen still showing after it.
    fn drag(&self, now: &Screen) -> Act {
        let h = now.height;
        let keys = now
            .items
            .iter()
            .filter(|i| matches!(i.kind.as_str(), "key" | "keyboard"));
        let from = keys.map(|i| i.frame.y - 20.0).fold(FROM * h, f64::min);
        let stays = |i: &&Item| self.fixed.iter().flatten().any(|f| *f == line(i));
        let mut low: Vec<f64> = now.items.iter().filter(|i| !stays(i)).map(|i| i.frame.y).collect();
        low.sort_by(f64::total_cmp);
        // Its own first lines may be under a title by then.
        let room = low.iter().rev().nth(1).map_or(h, |y| y - 0.15 * h);
        Act::Drag(from, (from - as_far_as(DRAG, room, h) * h).max(0.1 * h))
    }

    /// Everything it read, from the top down, without the codes and no longer than fits.
    fn lines(self) -> Vec<PhoneLine> {
        let [above, below] = self.fixed;
        let all = above.into_iter().chain(self.read.into_iter().rev()).chain(below);
        let mut room = LENGTH;
        let mut lines = Vec::new();
        for l in all {
            let mut l = self
                .codes
                .iter()
                .find(|(said, _)| *said == l)
                .map_or(l, |(_, hidden)| hidden.clone());
            if length(&l) > room {
                l.label = l.label.chars().take(room.saturating_sub(LINE)).collect();
                l.value = None;
                lines.extend((!l.label.is_empty()).then_some(l));
                break;
            }
            room -= length(&l);
            lines.push(l);
        }
        lines
    }
}

fn length(l: &PhoneLine) -> usize {
    LINE + l.label.chars().count() + l.value.as_ref().map_or(0, |v| v.chars().count())
}

fn line(i: &Item) -> PhoneLine {
    PhoneLine {
        kind: i.kind.clone(),
        label: i.label.clone(),
        value: i.value.clone(),
    }
}

/// What they say, the lowest first. A row and the same words in it are one, and what has no words is
/// left out.
fn upwards(items: &[&Item]) -> Vec<PhoneLine> {
    let mut kept: Vec<&Item> = Vec::new();
    for i in items {
        let twice = |k: &&Item| {
            (&k.label, &k.value) == (&i.label, &i.value) && (k.frame.holds(&i.frame) || i.frame.holds(&k.frame))
        };
        if (!i.label.is_empty() || i.value.is_some()) && !kept.iter().any(twice) {
            kept.push(i);
        }
    }
    kept.into_iter().rev().map(line).collect()
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::Ordering;

    use super::*;
    use crate::codes;
    use crate::phone_link::screen::tests::{screen, words};
    use crate::phone_link::tests::MadeUpPhone;

    const NOTES: &str = "com.example.notes";

    fn open(app: &str) -> PhoneAction {
        PhoneAction::OpenApp { app: app.into() }
    }

    fn tap(label: &str) -> PhoneAction {
        PhoneAction::TapCalled { label: label.into() }
    }

    fn typing(text: &str) -> PhoneAction {
        PhoneAction::Type { text: text.into() }
    }

    fn to(label: &str) -> PhoneAction {
        PhoneAction::ScrollTo { label: label.into() }
    }

    fn read(screens: u32) -> PhoneAction {
        PhoneAction::Read { screens }
    }

    fn list() -> Screen {
        screen(
            NOTES,
            &[("search_field", "Search", 100.0), ("button", "Groceries", 200.0)],
        )
    }

    /// The same with the cursor in the field.
    fn searching() -> Screen {
        let mut s = list();
        s.items[0].focused = true;
        s
    }

    /// Runs it with these answers to its cards, in order. What the cards said comes back too.
    async fn go(
        phone: &MadeUpPhone,
        steps: &[PhoneAction],
        answers: &[Resolution],
    ) -> (Vec<String>, Result<Ran, BridgeError>) {
        go_as(false, phone, steps, answers).await
    }

    async fn go_as(
        free: bool,
        phone: &MadeUpPhone,
        steps: &[PhoneAction],
        answers: &[Resolution],
    ) -> (Vec<String>, Result<Ran, BridgeError>) {
        let mut cards = Vec::new();
        let mut answers = answers.iter();
        let ran = run(
            phone,
            steps,
            None,
            true,
            free,
            || Ok(()),
            |ask, shot| {
                let Ask::Phone {
                    sentence, steps, image, ..
                } = ask
                else {
                    panic!("another card")
                };
                assert!(image.is_empty(), "the card doesn't wait for its picture");
                let all = steps.iter().map(|s| {
                    let text = s.text.as_ref().map(|t| format!(" {t}"));
                    s.sentence.clone() + &text.unwrap_or_default()
                });
                cards.push([sentence].into_iter().chain(all).collect::<Vec<_>>().join(" | "));
                let answer = *answers.next().expect("one card too many");
                async move {
                    assert!(shot.await.unwrap().starts_with("data:image/jpeg;base64,"));
                    Ok(answer)
                }
            },
        )
        .await;
        (cards, ran)
    }

    fn states(ran: &Ran) -> Vec<PhoneStepState> {
        ran.steps.iter().map(|s| s.state).collect()
    }

    use PhoneStepState::{Done, MayHaveHappened, NotDone, Stopped};
    const YES: Resolution = Resolution::Approved;

    #[tokio::test]
    async fn one_yes_covers_the_list_and_every_look_is_used_once() {
        // One look for the card, one before each step, and none between them.
        let phone = MadeUpPhone::showing([list(), list(), list(), searching()]);
        let steps = [open("Notes"), tap("Search"), typing("milk")];
        let (cards, ran) = go(&phone, &steps, &[YES]).await;
        assert_eq!(
            cards,
            ["Do these 3 steps, in this order. | Open Notes. | Tap \"Search\". | Type this: milk"]
        );
        let ran = ran.unwrap();
        assert_eq!((ran.outcome, ran.detail.as_str()), (PhoneOutcome::Done, ""));
        assert_eq!(states(&ran), [Done; 3]);
        assert_eq!(ran.steps[2].step, "Type \"milk\".");
        let sent = [
            Act::Open(NOTES.into()),
            Act::Tap(195.0, 120.0),
            Act::Type("milk".into()),
        ];
        assert_eq!(phone.done(), sent);
        assert_eq!(phone.looks.load(Ordering::SeqCst), 1);
        // Without a yes nothing at all happens.
        for no in [Resolution::Declined, Resolution::TimedOut, Resolution::Cancelled] {
            let phone = MadeUpPhone::showing([list()]);
            let ran = go(&phone, &steps, &[no]).await.1.unwrap();
            assert!(states(&ran) == [NotDone; 3] && !ran.look && phone.done().is_empty());
        }
        // The next list is another question.
        let phone = MadeUpPhone::showing([list()]);
        for _ in 0..2 {
            assert_eq!(
                go(&phone, &[tap("Groceries"), tap("Groceries")], &[YES]).await.0.len(),
                1
            );
        }
    }

    #[tokio::test]
    async fn without_asking_only_what_does_something_shows_a_card() {
        let phone = MadeUpPhone::showing([list(), list(), searching()]);
        let steps = [open("Notes"), tap("Search"), typing("milk")];
        let (cards, ran) = go_as(true, &phone, &steps, &[]).await;
        assert_eq!((cards.len(), ran.unwrap().outcome), (0, PhoneOutcome::Done));
        assert_eq!(phone.done().len(), 3);
        // In Settings too, where everything has a card otherwise.
        let settings = || {
            let rows = [
                ("button", "General", 200.0),
                ("switch", "Airplane Mode", 300.0),
                ("button", "Erase All", 400.0),
            ];
            screen("com.apple.Preferences", &rows)
        };
        for (label, cards) in [("General", 0), ("Airplane Mode", 1), ("Erase All", 1)] {
            let phone = MadeUpPhone::showing([settings(), settings()]);
            let (shown, ran) = go_as(true, &phone, &[tap(label)], &[Resolution::Declined]).await;
            assert_eq!(shown.len(), cards, "{label}");
            assert_eq!(phone.done().len(), 1 - cards, "{label}");
            assert!(ran.is_ok());
        }
        // An app nobody knows the name of, a password, and sideways, which can delete.
        let mut password = searching();
        password.items[0].kind = "secure_text_field".into();
        let mut nameless = list();
        nameless.apps.clear();
        for (now, step) in [
            (password, typing("milk")),
            (nameless, tap("Groceries")),
            (list(), PhoneAction::Swipe(Direction::Left)),
        ] {
            let phone = MadeUpPhone::showing([now.clone(), now]);
            let (shown, _) = go_as(true, &phone, &[step], &[Resolution::Declined]).await;
            assert!(shown.len() == 1 && phone.done().is_empty(), "{shown:?}");
        }
    }

    #[tokio::test]
    async fn it_stops_when_nothing_or_more_than_one_thing_is_called_that() {
        let twice = screen(NOTES, &[("button", "Milk", 100.0), ("button", "Milk", 300.0)]);
        let steps = [tap("Groceries"), tap("Milk"), tap("Eggs")];
        for (after, why) in [(list(), "Nothing on"), (twice, "More than one thing")] {
            let phone = MadeUpPhone::showing([list(), list(), after]);
            let ran = go(&phone, &steps, &[YES]).await.1.unwrap();
            assert_eq!(ran.outcome, PhoneOutcome::Stopped);
            assert!(ran.detail.starts_with(&format!("Step 2: {why}")), "{}", ran.detail);
            assert!(ran.look, "the screen as it is comes along");
            assert_eq!(states(&ran), [Done, Stopped, NotDone]);
            assert_eq!(phone.done().len(), 1);
        }
        // Right after a step it may still be coming in.
        let milk = screen(NOTES, &[("text", "Milk", 100.0)]);
        let phone = MadeUpPhone::showing([list(), list(), list(), milk]);
        let ran = go(&phone, &steps[..2], &[YES]).await.1.unwrap();
        assert_eq!(ran.outcome, PhoneOutcome::Done);
        // One word of a longer label isn't its name. A row and the words in it are one thing.
        let phone = MadeUpPhone::showing([list()]);
        assert_eq!(
            go(&phone, &[tap("Groc")], &[]).await.1.unwrap().outcome,
            PhoneOutcome::Stopped
        );
        let mut nested = screen(NOTES, &[("cell", "Groceries", 200.0), ("text", "Groceries", 200.0)]);
        nested.items[1].frame.w = 80.0;
        let phone = MadeUpPhone::showing([nested]);
        assert_eq!(
            go(&phone, &[tap("Groceries")], &[YES]).await.1.unwrap().outcome,
            PhoneOutcome::Done
        );
        // An app by a name two have, one that isn't there, and one that approves sign-ins.
        for app in ["Timer", "Chess", "Duo Mobile"] {
            let phone = MadeUpPhone::showing([list()]);
            let e = go(&phone, &[tap("Groceries"), open(app)], &[]).await.1.unwrap_err();
            assert!(e.message.starts_with("Step 2: ") && phone.done().is_empty(), "{e:?}");
        }
    }

    #[tokio::test]
    async fn whatever_does_something_asks_again_when_its_reached() {
        let page = |kind: &str, label: &str| screen(NOTES, &[("button", "Groceries", 200.0), (kind, label, 400.0)]);
        let asks = async |now: Screen, step: PhoneAction| {
            let phone = MadeUpPhone::showing([list(), list(), now]);
            let (cards, ran) = go(&phone, &[tap("Groceries"), step], &[YES, Resolution::Declined]).await;
            let ran = ran.unwrap();
            if cards.len() == 2 {
                assert!(cards[1].starts_with("Step 2 of 2: "), "{cards:?}");
                assert_eq!((ran.outcome, phone.done().len()), (PhoneOutcome::Declined, 1));
                assert!(ran.look && states(&ran) == [Done, Stopped]);
            }
            cards.len() == 2
        };
        for (kind, label) in [
            ("button", "Send"),
            ("button", "Place order"),
            ("button", "Delete note"),
            ("button", "Pay $4.50"),
            ("button", "Call Zoe"),
            ("button", "OK"),
            ("button", "Done"),
            ("button", "arrow.up.circle.fill"),
            ("button", "Отправить"),
            ("switch", "Backup"),
            ("adjustable", "Volume"),
            ("key", "return"),
            ("image", "Zoe"),
        ] {
            assert!(asks(page(kind, label), tap(label)).await, "{kind} {label}");
        }
        for (kind, label) in [
            ("button", "Milk"),
            ("tab", "Search"),
            ("key", "search"),
            ("text", "Things to get on Friday"),
            ("text_field", "Send a message"),
        ] {
            assert!(!asks(page(kind, label), tap(label)).await, "{kind} {label}");
        }
        // Something else is where the finger would land.
        let mut covered = page("button", "Milk");
        covered.items[0] = page("button", "Buy").items.remove(1);
        covered.items[0].frame.y += 15.0;
        assert!(asks(covered, tap("Milk")).await);
        assert!(asks(list(), PhoneAction::Swipe(Direction::Left)).await);
        let mut password = page("secure_text_field", "Code");
        password.items[1].focused = true;
        assert!(asks(password, typing("milk")).await);
        // Nor does that yes cover more than its own step.
        let send = page("button", "Send");
        let phone = MadeUpPhone::showing([list(), send]);
        let (cards, ran) = go(&phone, &[tap("Groceries"), tap("Send"), tap("Send")], &[YES; 3]).await;
        assert_eq!((cards.len(), ran.unwrap().outcome), (3, PhoneOutcome::Done));
    }

    #[tokio::test]
    async fn a_guarded_app_asks_for_every_step_in_it() {
        let mail = screen("com.apple.mobilemail", &[("button", "Inbox", 200.0)]);
        let phone = MadeUpPhone::showing([mail]);
        let (cards, ran) = go(&phone, &[tap("Inbox"), read(1)], &[YES; 3]).await;
        assert_eq!(cards.len(), 3, "{cards:?}");
        assert_eq!(ran.unwrap().read.len(), 1);
        // A list that needed nobody at first, and got into one.
        let bank = screen("com.example.bank", &[("text", "Balance", 200.0)]);
        let phone = MadeUpPhone::showing([list(), bank]);
        let (cards, ran) = go(&phone, &[PhoneAction::Home, read(3)], &[Resolution::Declined]).await;
        assert_eq!(cards.len(), 1);
        assert!(ran.unwrap().read.is_empty());
    }

    #[tokio::test]
    async fn a_sign_in_request_another_app_or_a_lock_in_the_middle_stops_it() {
        let duo = screen(NOTES, &[("button", "Approve", 600.0), ("button", "Deny", 700.0)]);
        let elsewhere = screen("com.example.shop", &[("button", "Approve", 200.0)]);
        let picture = words(&[("Approve", 200.0)]);
        for (after, why) in [
            (duo, "Only its owner"),
            (elsewhere, "another app is in front"),
            (picture, "doesn't say what's on its screen"),
            (screen(NOTES, &[]), "seems to be locked"),
        ] {
            let phone = MadeUpPhone::showing([list(), list(), after]);
            let steps = [tap("Groceries"), tap("Approve"), PhoneAction::Home];
            let (cards, ran) = go(&phone, &steps, &[YES]).await;
            let ran = ran.unwrap();
            assert!(cards.len() == 1 && ran.detail.contains(why), "{}", ran.detail);
            assert_eq!(states(&ran), [Done, Stopped, NotDone]);
            assert_eq!(phone.done().len(), 1);
        }
    }

    #[tokio::test]
    async fn switching_it_off_or_running_out_of_time_stops_it_and_says_where() {
        let asks = std::sync::atomic::AtomicUsize::new(0);
        // On for the start, the card and the first step.
        let on = || match asks.fetch_add(1, Ordering::SeqCst) {
            0..=2 => Ok(()),
            _ => Err(Trouble::Says("switched off".into())),
        };
        let phone = MadeUpPhone::showing([list()]);
        let steps = [tap("Groceries"), tap("Groceries")];
        let yes = |_, _| async { Ok(YES) };
        let ran = run(&phone, &steps, None, false, false, on, yes).await.unwrap();
        assert_eq!(ran.detail, "Step 2: switched off");
        assert_eq!((states(&ran), phone.done().len()), (vec![Done, Stopped], 1));

        let ran = run_for(Duration::ZERO, &phone, &steps, None, false, false, || Ok(()), yes).await;
        assert_eq!(states(&ran.unwrap()), [Stopped, NotDone]);
        // Another card is up when it needs its own.
        let phone = MadeUpPhone::showing([list(), list(), screen(NOTES, &[("button", "Send", 200.0)])]);
        let mut cards = 0;
        let busy = |_, _| {
            cards += 1;
            let answer = if cards == 1 {
                Ok(YES)
            } else {
                Err(BridgeError::new(ErrorCode::Busy, "busy"))
            };
            async { answer }
        };
        let ran = run(
            &phone,
            &[tap("Groceries"), tap("Send")],
            None,
            false,
            false,
            || Ok(()),
            busy,
        )
        .await;
        assert_eq!(states(&ran.unwrap()), [Done, Stopped]);
    }

    #[tokio::test]
    async fn one_the_phone_didnt_confirm_may_have_happened() {
        let phone = MadeUpPhone::showing([searching()]);
        let steps = [tap("Search"), typing("unsure"), tap("Groceries")];
        let ran = go(&phone, &steps, &[YES]).await.1.unwrap();
        assert_eq!(states(&ran), [Done, MayHaveHappened, NotDone]);
        assert!(ran.detail.contains("may or may not") && ran.look);
    }

    /// A page of rows 50 apart, scrolled down by `by`, with a title above it and tabs below.
    fn page(rows: &[&str], by: f64) -> Screen {
        let shown = (0..)
            .zip(rows)
            .map(|(n, l)| ("text", *l, 120.0 + 50.0 * f64::from(n) - by));
        let shown = shown.filter(|r| (100.0..740.0).contains(&r.2));
        let mut all = vec![("header", "Groceries", 50.0)];
        all.extend(shown);
        all.extend([("tab", "Lists", 790.0)]);
        let mut s = screen(NOTES, &all);
        s.items.last_mut().unwrap().frame.w = 60.0;
        s
    }

    fn rows(n: usize) -> Vec<String> {
        (1..=n).map(|n| format!("Row {n}")).collect()
    }

    fn labels(r: &PhoneRead) -> Vec<&str> {
        r.lines.iter().map(|l| l.label.as_str()).collect()
    }

    #[tokio::test]
    async fn a_page_is_read_to_its_end_in_one_list_without_repeats() {
        let all = rows(30);
        let mut all: Vec<&str> = all.iter().map(String::as_str).collect();
        // The same words twice in a row are two rows.
        (all[7], all[8]) = ("Eggs", "Eggs");
        let at = |by: f64| page(&all, by);
        let phone = MadeUpPhone::showing([at(0.0), at(0.0), at(390.0), at(780.0), at(870.0), at(870.0), at(870.0)]);
        // None of it needs a click.
        let (cards, ran) = go(&phone, &[open("Notes"), read(20)], &[]).await;
        let ran = ran.unwrap();
        assert!(cards.is_empty() && ran.outcome == PhoneOutcome::Done);
        let want: Vec<&str> = ["Groceries"].into_iter().chain(all.clone()).chain(["Lists"]).collect();
        assert_eq!((labels(&ran.read[0]), ran.read[0].stopped_at.as_str()), (want, "end"));
        assert_eq!(ran.read[0].step, 2);
        assert!(phone.done()[1..]
            .iter()
            .all(|a| matches!(a, Act::Drag(from, to) if from > to)));

        // As far as was asked, and what's there without scrolling.
        let phone = MadeUpPhone::showing([at(0.0), at(390.0), at(780.0)]);
        let ran = go(&phone, &[read(2)], &[]).await.1.unwrap();
        assert_eq!(
            (labels(&ran.read[0]).len(), ran.read[0].stopped_at.as_str()),
            (2 + 21, "screens")
        );
        assert_eq!(phone.done().len(), 1);
        let phone = MadeUpPhone::showing([at(0.0)]);
        assert_eq!(
            labels(&go(&phone, &[read(1)], &[]).await.1.unwrap().read[0]).len(),
            2 + 13
        );
        assert!(phone.done().is_empty());
        // Nothing in common: what was skipped isn't hidden.
        let phone = MadeUpPhone::showing([at(0.0), at(870.0)]);
        let ran = go(&phone, &[read(9)], &[]).await.1.unwrap();
        assert!(ran.read[0].stopped_at.contains("lost its place"));
        // It ends in the middle: what it had is still there, and says so.
        let phone = MadeUpPhone::showing([at(0.0), screen("com.example.shop", &[("text", "Sale", 100.0)])]);
        let ran = go(&phone, &[read(9)], &[]).await.1.unwrap();
        assert_eq!(ran.outcome, PhoneOutcome::Stopped);
        assert!(ran.read[0].stopped_at.starts_with("stopped early") && !labels(&ran.read[0]).contains(&"Sale"));
        // A title that shrinks as the page moves.
        let mut small = at(390.0);
        small.items[0].frame.y = 20.0;
        let phone = MadeUpPhone::showing([at(0.0), small.clone(), small]);
        let ran = go(&phone, &[read(2)], &[]).await.1.unwrap();
        assert_eq!(labels(&ran.read[0]).iter().filter(|l| **l == "Row 10").count(), 1);
        assert_eq!(ran.read[0].stopped_at, "screens");
    }

    #[tokio::test]
    async fn it_scrolls_until_something_shows_and_uses_that_look() {
        let all = rows(30);
        let mut all: Vec<&str> = all.iter().map(String::as_str).collect();
        all[20] = "Milk";
        let at = |by: f64| page(&all, by);
        let phone = MadeUpPhone::showing([at(0.0), at(0.0), at(390.0), at(780.0)]);
        let ran = go(&phone, &[to("Milk"), tap("Milk")], &[YES]).await.1.unwrap();
        assert_eq!(ran.outcome, PhoneOutcome::Done);
        assert_eq!(phone.done().len(), 3);
        assert_eq!(phone.done()[2], Act::Tap(195.0, 120.0 + 1000.0 - 780.0 + 20.0));
        let phone = MadeUpPhone::showing([at(0.0), at(390.0), at(870.0)]);
        let ran = go(&phone, &[to("Coffee"), PhoneAction::Home], &[]).await.1.unwrap();
        assert!(
            ran.detail.contains("nothing on the iPhone is called that"),
            "{}",
            ran.detail
        );
        assert_eq!(states(&ran), [Stopped, NotDone]);
    }

    #[tokio::test]
    async fn codes_are_hidden_in_what_it_reads() {
        let mut all = rows(30);
        (all[14], all[15]) = ("Your code".into(), "4821".into());
        all[27] = "4821 Main Street".into();
        let all: Vec<&str> = all.iter().map(String::as_str).collect();
        let phone = MadeUpPhone::showing([page(&all, 0.0), page(&all, 390.0), page(&all, 780.0), page(&all, 870.0)]);
        let ran = go(&phone, &[read(20)], &[]).await.1.unwrap();
        let said = labels(&ran.read[0]);
        assert_eq!(said.iter().filter(|l| **l == codes::HIDDEN).count(), 1);
        assert!(!said.contains(&"4821") && said.contains(&"4821 Main Street"));
        assert_eq!(said.len(), 32);
    }

    #[tokio::test]
    async fn messages_is_left_to_its_own_reader() {
        let chat = screen(
            "com.apple.MobileSMS",
            &[("button", "Zoe", 100.0), ("text", "hi", 200.0)],
        );
        for step in [read(3), to("last year")] {
            // Without a click for what leads there.
            let phone = MadeUpPhone::showing([list()]);
            let (cards, e) = go(&phone, &[open("Messages"), step.clone()], &[]).await;
            assert!(cards.is_empty() && e.unwrap_err().message.contains("read_conversation_on_phone"));
            // It's in front already.
            for steps in [vec![step.clone()], vec![tap("Zoe"), step]] {
                let phone = MadeUpPhone::showing([chat.clone()]);
                let ran = go(&phone, &steps, &[YES; 3]).await.1.unwrap();
                assert!(ran.detail.contains("read_conversation_on_phone") && ran.read.is_empty());
                assert_eq!(phone.done().len(), steps.len() - 1, "it never scrolls there");
            }
        }
        // One swipe there is a click each, in a list too.
        let phone = MadeUpPhone::showing([chat]);
        let down = PhoneAction::Swipe(Direction::Down);
        let (cards, _) = go(&phone, &[down.clone(), down], &[YES, YES, Resolution::Declined]).await;
        assert_eq!((cards.len(), phone.done().len()), (3, 1));
    }
}
