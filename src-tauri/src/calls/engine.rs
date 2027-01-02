//! What's known about each call, and what follows from it: who it is, whether Record was pressed,
//! what the recorder is told and what the CRM gets. Pure: everything that happens comes in
//! through the functions here with the time, and what to do goes out as `Act`s, in order.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::line::{LineCall, LineCallState, LineEvent, LineOrder, LineState, Way};
use super::link::Asked;
use super::program::{Event, Order};
use super::settings::Settings;
use crate::map::address::normalize;
use crate::phone_calls::{PhoneCall, PhoneCalls};
use crate::store::match_key;

/// Only calls of the iPhone's own Phone app are recorded and handed to the CRM. The others show.
pub const PHONE_APP: &str = "com.apple.mobilephone";

/// A call that stopped ringing: how long the "it's going on" may take. iOS sends both in the same
/// second, in either order.
const ANSWERED_WITHIN: i64 = 3_000;
/// The iPhone and the phone line tell of the same call within this time of each other.
const LINE_WITHIN: i64 = 3_000;
/// A call going on when Bluetooth dropped: how long to wait for the phone to come back and say.
const LOST_FOR: i64 = 120_000;
/// After a call: how long the recorder may take to close the file, and how long to wait for the
/// phone's own list of calls, which has the number, the direction and the time for certain.
const CLOSE_WITHIN: i64 = 10_000;
const RECENTS_WITHIN: i64 = 25_000;
/// It should be recording and the recorder says no levels for this long: nothing is being recorded.
const NO_SOUND_AFTER: i64 = 8_000;
/// The iPhone's line on this PC usually takes a few seconds to connect. Longer than this, something's wrong.
const LINE_STUCK_AFTER: i64 = 60_000;
/// Once it's there, how soon Windows says whether a call's sound can come here. It took 1 second.
const PLAYS_WITHIN: i64 = 3_000;
/// Record was pressed and the call's sound is on the iPhone: how long it may take to come here.
const COMES_WITHIN: i64 = 10_000;
/// How long it asks by itself whether to record. After that there's only the Record button.
const ASKS_FOR: i64 = 20_000;
/// The iPhone takes this PC for a headset and may put a call's sound here by itself. It took 0.7 seconds. Later
/// than this it was you, on the iPhone.
const BY_ITSELF: i64 = 3_000;
/// The line took the order to dial: how long until the call has to be there.
const DIALS_WITHIN: i64 = 10_000;
/// How long a call the CRM has stays in the list, for the window to say so.
const SAID_FOR: i64 = 60_000;
/// How often a running call is saved, so that after a crash its end is nearly right.
const SAVE_EVERY: i64 = 10_000;

pub const NO_LINE: &str = "That only works while your iPhone's calls are on this PC.";
pub const NO_CRM: &str = "A recording goes to your CRM. Connect one in Settings first.";
pub const NO_CALL: &str = "There's no call to record right now.";

/// One call as it's kept on disk until the CRM has it (`crm::Outbox`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Record {
    pub uuid: String,
    /// Its number for the recorder.
    pub id: i64,
    pub outgoing: bool,
    pub number: Option<String>,
    pub name: Option<String>,
    pub started_at: i64,
    /// Somebody was on it, not just a ringing phone.
    #[serde(default)]
    pub talked: bool,
    /// When the two were connected, if this PC could tell: for a call out the phone only says that you
    /// dialed, and never when it was answered.
    pub connected_at: Option<i64>,
    pub ended_at: Option<i64>,
    /// The last time it was known to be going on, for a run of Pickup that ended in the middle.
    pub seen: i64,
    /// The recorder was told to record. Saved before the first sound.
    pub sound: bool,
    /// Pickup lost sight of the call, so its end is a guess.
    #[serde(default)]
    pub cut: bool,
    pub note: String,
}

/// A call in the phone's own list.
#[derive(Debug, Clone, PartialEq)]
pub struct Recent {
    pub outgoing: bool,
    pub missed: bool,
    pub number: Option<String>,
    pub name: Option<String>,
    pub at: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Act {
    /// Which numbers this name has. Answered with `who`.
    WhoIs {
        uuid: String,
        title: String,
    },
    /// Ask the CRM. Answered with `looked_up`.
    LookUp {
        uuid: String,
        number: String,
    },
    /// Save it. If that fails nothing may be recorded: `not_saved`.
    Save(Record),
    Tell(Order),
    /// Tell the phone line. If that fails and there's a notification, its button does it instead.
    Line(LineOrder),
    /// End this call on the phone (its notification's id).
    End {
        uid: u32,
    },
    /// Answer or decline it with its notification's own button, which only works while it rings.
    Ring {
        uid: u32,
        answer: bool,
    },
    /// The call the CRM asked for didn't come about. With the name it said.
    DidntCall(Option<String>),
    /// The call is over: hand it to the CRM.
    Deliver(Record),
    RestartProgram,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Stage {
    Ringing,
    /// It stopped ringing at this time.
    Stopped(i64),
    /// You're calling, and they haven't answered. Only the phone line tells this from talking.
    Dialing,
    Talking,
    Held,
    /// Bluetooth dropped at this time. It may be over or not.
    Lost(i64),
    Over,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Levels {
    pub me: f64,
    pub them: Option<f64>,
    pub me_seconds: Option<f64>,
    pub them_seconds: Option<f64>,
}

/// Who the CRM has for a number.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Found {
    pub name: String,
    /// The bar or company, for a person who belongs to one.
    pub place: Option<String>,
    /// A person, and not a company's own entry.
    pub person: bool,
}

/// One number this call may have come from, and what the CRM said about it.
#[derive(Debug, Clone)]
struct Candidate {
    number: String,
    /// Who it has, `Err` when it couldn't be asked. `None` until it answers.
    said: Option<Result<Option<Found>, ()>>,
}

#[derive(Debug)]
struct Line {
    record: Record,
    app: String,
    title: String,
    /// Its notifications on the iPhone.
    uids: Vec<u32>,
    /// The iPhone has told of it.
    on_phone: bool,
    /// The phone line's id for it.
    line_id: Option<String>,
    /// Its sound is on this PC.
    here: bool,
    muted: bool,
    /// What the recorder was told about that.
    told_muted: bool,
    /// Where its sound is was your choice, or was seen to: it stays there.
    moved: bool,
    /// Answer was pressed on this PC.
    answered: bool,
    /// For a call the CRM asked for: whether its sound belongs on this PC.
    laptop: Option<bool>,
    /// It began to ring at theirs, and somebody is on it.
    began: [bool; 2],
    /// The last of those was at this time.
    since: i64,
    /// The line was told to dial at this time, and hasn't said that there's a call.
    dialed: Option<i64>,
    /// End was pressed before that. It's hung up as soon as there's a call.
    ends: bool,
    /// There was no such call: it couldn't be dialed.
    never: bool,
    /// `View::reason`.
    reason: Option<&'static str>,
    /// The line said which way it goes, and the number: nothing left to find out afterwards.
    way_sure: bool,
    number_sure: bool,
    stage: Stage,
    was_ringing: bool,
    /// The contacts were asked, and have answered.
    asking: bool,
    asked: bool,
    numbers: Vec<Candidate>,
    /// It's to be recorded: Record was pressed, and nothing has stopped it since.
    wants: bool,
    /// Record was pressed, so something should come of it.
    pressed: bool,
    /// Record was pressed at this time (or it began to go on since), and its sound isn't here yet.
    coming: Option<i64>,
    /// "Record this call?" is up since then. No answer is never a yes.
    asks: Option<i64>,
    /// It was asked, or needn't be.
    asked_to_record: bool,
    /// Its sound couldn't come here, until you try again.
    stays: bool,
    /// No sound came, until you try again.
    silent: bool,
    /// Something was recorded, for certain.
    got_sound: bool,
    /// It wasn't being recorded any more when the call ended.
    cut_short: bool,
    /// The program was told to record, at this time, and hasn't been told to stop.
    on: Option<i64>,
    levels: Levels,
    heard_at: i64,
    /// It should be recording since then.
    should_since: Option<i64>,
    /// The file is closed, or can't be any more.
    closed: bool,
    finish_told: bool,
    /// When it was found to be over, for the waits after it.
    over_at: i64,
    in_recents: bool,
    /// It's on disk as finished.
    filed: bool,
    delivered: bool,
    /// What became of it, once it was tried: whether the CRM has it, and since when.
    sent: Option<(bool, i64)>,
    /// Whether the CRM got a recording with it.
    recorded: bool,
    disk_failed: bool,
    /// What the CRM's page wanted, and got.
    wished: Vec<String>,
    saved_at: i64,
}

impl Line {
    fn phone(&self) -> bool {
        self.app == PHONE_APP
    }

    fn name(&self) -> Option<String> {
        let known = self.found().map(|f| f.name.clone()).filter(|n| !n.trim().is_empty());
        known.or_else(|| self.title.chars().any(char::is_alphabetic).then(|| self.title.clone()))
    }

    /// The line knows the number. That's sure, whatever the name's numbers are.
    fn number_from_line(&mut self, number: &str, acts: &mut Vec<Act>) {
        if self.number_sure && self.record.number.as_deref() == Some(number) {
            return;
        }
        self.number_sure = true;
        self.asked = true;
        self.record.number = Some(number.into());
        self.numbers = vec![Candidate {
            number: number.into(),
            said: None,
        }];
        acts.push(Act::LookUp {
            uuid: self.record.uuid.clone(),
            number: number.into(),
        });
    }

    fn has_number(&self, key: Option<&str>) -> bool {
        self.numbers.iter().any(|c| match_key(&c.number).as_deref() == key)
    }

    fn found(&self) -> Option<&Found> {
        self.numbers
            .iter()
            .find_map(|c| c.said.as_ref()?.as_ref().ok()?.as_ref())
    }

    /// Record was pressed. If its sound is on the iPhone it has to come here first.
    fn record(&mut self, now: i64) {
        self.start();
        self.coming = (!self.here).then_some(now);
    }

    fn start(&mut self) {
        self.asks = None;
        self.wants = true;
        self.pressed = true;
        self.stays = false;
        self.silent = false;
        self.disk_failed = false;
        self.should_since = None;
    }

    /// Not again before you press something.
    fn stop(&mut self) {
        self.asks = None;
        self.wants = false;
        self.coming = None;
    }

    /// Its sound couldn't come here, so there's nothing to record.
    fn stays_there(&mut self) {
        self.stop();
        self.stays = true;
    }

    fn is_over(&mut self, ended: i64, now: i64, cut: bool) {
        self.stage = Stage::Over;
        self.over_at = now;
        self.record.ended_at = Some(ended);
        self.record.cut = cut && self.record.talked;
        self.cut_short = self.on.is_none();
    }
}

/// What the page shows about a call.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    pub uuid: String,
    /// "ringing", "dialing", "talking", "held", "unknown" (Bluetooth dropped) or "over". Without the
    /// phone line a call you're dialing counts as "talking".
    pub state: &'static str,
    /// A call of another app: shown, never recorded.
    pub other_app: Option<String>,
    pub outgoing: bool,
    pub number: Option<String>,
    pub name: Option<String>,
    /// What the CRM said, once it answered. `null` when it couldn't be asked.
    pub in_crm: Option<bool>,
    /// Someone in the CRM: their company, and whether it's a person.
    pub place: Option<String>,
    pub person: bool,
    pub connected_at: Option<i64>,
    /// Where its sound is: this PC or the iPhone. `null` without the phone line. While one the CRM asked for is
    /// being dialed, where it goes.
    pub here: Option<bool>,
    pub muted: bool,
    /// Once it's over.
    pub after: Option<After>,
    pub recording: bool,
    /// "Record this call?" is up.
    pub asks: bool,
    /// End was pressed, and there's nothing to hang up yet.
    pub ending: bool,
    /// Record was pressed, and it starts as soon as it can: once they answer, or once the sound is here.
    pub armed: bool,
    /// "disk", "sound" or "phone" (its sound couldn't come here): it should be recording and isn't.
    pub problem: Option<&'static str>,
    pub levels: Levels,
    pub note: String,
    /// The recording while it grows, for the CRM only.
    #[serde(skip)]
    pub sound_so_far: Option<PathBuf>,
    /// Why a call the CRM asked for wasn't made, where it can do something about it. For the CRM only.
    #[serde(skip)]
    pub reason: Option<&'static str>,
}

/// What became of a call.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct After {
    pub ended_at: i64,
    /// Somebody was on it.
    pub talked: bool,
    /// Something was recorded.
    pub recorded: bool,
    /// Not up to the end of the call.
    pub stopped: bool,
    /// Record was pressed, and there's no recording.
    pub failed: bool,
    /// The CRM has it (`true`), or it waits here because the CRM isn't there (`false`).
    pub saved: Option<bool>,
    #[serde(skip)]
    pub handed_over: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    /// This PC takes the iPhone's calls (Settings).
    pub on: bool,
    /// There's a CRM. Without one there's nowhere for a recording to go, so nothing about it shows.
    pub crm: bool,
    /// The recorder is there.
    pub sound: bool,
    /// The iPhone's phone line on this PC.
    pub line: LineState,
    /// It's been connecting for a minute with the iPhone there.
    pub line_stuck: bool,
    pub can_play_here: bool,
    /// A link from the CRM asks for a call.
    pub card: Option<super::Card>,
    pub calls: Vec<View>,
}

/// A press in Pickup's own window.
#[derive(Debug, Clone, PartialEq)]
pub enum Click {
    Record,
    Stop,
    Note(String),
    /// End the call.
    End,
    /// Its sound to this PC (`true`) or back to the iPhone.
    Here(bool),
    /// Whether they hear you.
    Mute(bool),
}

pub struct Engine {
    /// Each call has a folder of its own in here (`crm::Outbox`).
    dir: PathBuf,
    uuid: Box<dyn FnMut() -> String + Send>,
    set: Settings,
    lines: Vec<Line>,
    /// What the iPhone itself says about its calls.
    phone: PhoneCalls,
    line: LineState,
    /// A call's sound can be on this PC.
    line_plays: bool,
    line_since: i64,
    /// It's connecting since then, with the iPhone there.
    connecting: Option<i64>,
    /// What the phone line says, and since when it knows each.
    line_calls: Vec<(LineCall, i64)>,
    program: bool,
    last_id: i64,
}

impl Engine {
    /// `uuid` makes a new name for a call.
    pub fn new(dir: PathBuf, uuid: impl FnMut() -> String + Send + 'static) -> Self {
        Self {
            dir,
            uuid: Box::new(uuid),
            set: Settings::default(),
            lines: Vec::new(),
            phone: PhoneCalls::default(),
            line: LineState::Off,
            line_plays: false,
            line_since: 0,
            connecting: None,
            line_calls: Vec::new(),
            program: false,
            last_id: 0,
        }
    }

    /// The settings, at the start and when they change. A recording that goes on follows them at once.
    pub fn set(&mut self, now: i64, set: Settings) -> Vec<Act> {
        self.set = set;
        let mut acts = Vec::new();
        self.settle(now, &mut acts);
        acts
    }

    /// The calls on the phone changed, as the iPhone itself says.
    pub fn phone(&mut self, now: i64, phone: &PhoneCalls) -> Vec<Act> {
        self.phone = phone.clone();
        self.follow(now)
    }

    /// The phone line said something.
    pub fn line_says(&mut self, now: i64, event: LineEvent) -> Vec<Act> {
        match event {
            LineEvent::Line { state, can_play_here } => {
                if state == LineState::Ready && self.line != state {
                    self.line_since = now;
                }
                // A line that's turned down is tried again and again, too.
                match state {
                    LineState::Connecting | LineState::Refused => self.connecting = self.connecting.or(Some(now)),
                    _ => self.connecting = None,
                }
                self.line = state;
                self.line_plays = can_play_here;
            }
            LineEvent::Gone => {
                self.line = LineState::Off;
                self.line_plays = false;
                self.connecting = None;
            }
            // A line that dropped says "ended" for every call it had. That's the line's end, not theirs.
            LineEvent::Call(_) if self.line != LineState::Ready => {}
            LineEvent::Call(c) if c.state == LineCallState::Ended => {
                self.line_calls.retain(|(known, _)| known.id != c.id);
                if let Some(l) = self.by_line(&c.id) {
                    l.is_over(now, now, false);
                }
            }
            LineEvent::Call(c) => match self.line_calls.iter_mut().find(|(known, _)| known.id == c.id) {
                Some((known, _)) => *known = c,
                None => self.line_calls.push((c, now)),
            },
            LineEvent::Done { .. } => {}
        }
        if self.line != LineState::Ready {
            self.line_calls.clear();
        }
        self.follow(now)
    }

    fn by_line(&mut self, id: &str) -> Option<&mut Line> {
        self.lines
            .iter_mut()
            .find(|l| l.stage != Stage::Over && l.line_id.as_deref() == Some(id))
    }

    /// Make one list of calls out of what the phone line and the iPhone say. A call that's on the line
    /// goes by the line, which is exact. The iPhone's word adds the name to it, and stands in while
    /// there's no line and for other apps.
    fn follow(&mut self, now: i64) -> Vec<Act> {
        let mut acts = Vec::new();
        let phone = std::mem::take(&mut self.phone);
        let line_calls = std::mem::take(&mut self.line_calls);
        let ready = self.line == LineState::Ready;
        let on_line = |id: &Option<String>| {
            let id = id.as_deref()?;
            line_calls.iter().map(|(c, _)| c).find(|c| c.id == id)
        };

        // The ones already followed.
        for l in self.lines.iter_mut().filter(|l| l.stage != Stage::Over) {
            if phone.known {
                l.uids.retain(|uid| phone.calls.iter().any(|c| c.uid == *uid));
            }
            let there = || phone.calls.iter().filter(|c| phone.known && l.uids.contains(&c.uid));
            if on_line(&l.line_id).is_some() || (l.dialed.is_some() && l.uids.is_empty()) {
                // Below, with the new ones. One that was just dialed isn't anywhere yet.
            } else if there().any(|c| c.talking) {
                l.stage = Stage::Talking;
                l.record.talked = true;
                l.here = false;
            } else if there().next().is_some() {
                l.stage = Stage::Ringing;
            } else if phone.known && l.on_phone {
                match l.stage {
                    Stage::Ringing => l.stage = Stage::Stopped(now),
                    Stage::Dialing | Stage::Talking | Stage::Held => l.is_over(now, now, false),
                    _ => {}
                }
            } else if !matches!(l.stage, Stage::Lost(_)) {
                l.stage = Stage::Lost(now);
                l.here = false;
            }
        }

        // The line's calls.
        for (c, since) in &line_calls {
            let known = self.lines.iter().position(|l| l.line_id.as_deref() == Some(&c.id));
            let i = known
                .or_else(|| self.find_for_line(c, *since, |id| on_line(id).is_some()))
                .unwrap_or_else(|| {
                    let title = c.name.clone().unwrap_or_default();
                    self.new_line(*since, PHONE_APP, &title, c.state != LineCallState::Ringing)
                });
            let l = &mut self.lines[i];
            if l.stage == Stage::Over {
                continue;
            }
            l.line_id = Some(c.id.clone());
            l.dialed = None;
            if std::mem::take(&mut l.ends) {
                acts.push(Act::Line(LineOrder::End { id: c.id.clone() }));
                l.moved = true;
            }
            l.stage = match c.state {
                LineCallState::Ringing => Stage::Ringing,
                LineCallState::Dialing => Stage::Dialing,
                LineCallState::Talking => Stage::Talking,
                LineCallState::Held | LineCallState::Ended => Stage::Held,
            };
            let was_here = std::mem::replace(&mut l.here, c.here);
            l.muted = c.muted;
            if let Some(way) = c.direction {
                l.record.outgoing = way == Way::Out;
                l.way_sure = true;
            }
            if l.title.is_empty() {
                l.title = c.name.clone().unwrap_or_default();
            }
            if c.state == LineCallState::Talking {
                l.record.talked = true;
                l.record.connected_at.get_or_insert(now);
            }
            if let Some(number) = c
                .number
                .as_deref()
                .map(normalize)
                .filter(|n| n.chars().any(|c| c.is_ascii_digit()))
            {
                l.number_from_line(&number, &mut acts);
            }
            // A call stays on the iPhone unless you ask for it here: Answer or Record on this PC, or the CRM
            // called with its sound here. That's seen to when it begins and when somebody is on it. After that
            // only your own button moves it.
            let talks = c.state == LineCallState::Talking;
            let begins = (talks || c.state == LineCallState::Dialing)
                && !std::mem::replace(&mut l.began[usize::from(talks)], true);
            if begins {
                l.since = now;
            }
            let id = c.id.clone();
            if l.moved {
            } else if l.wants || l.answered || l.laptop == Some(true) {
                if begins && !c.here && self.line_plays {
                    acts.push(Act::Line(LineOrder::Here { id }));
                }
                l.moved = talks;
            } else if c.here && (begins || !was_here) && c.state != LineCallState::Ringing {
                // The iPhone does it also when it comes back into range during a call.
                if now - l.since.max(self.line_since) < BY_ITSELF {
                    acts.push(Act::Line(LineOrder::Phone { id }));
                } else {
                    l.moved = true;
                }
            }
        }

        // The iPhone's calls, once it has said whose they are.
        if phone.known {
            for c in phone.calls.iter().filter(|c| !c.app_id.is_empty()) {
                if self.lines.iter().any(|l| l.uids.contains(&c.uid)) {
                    continue;
                }
                let by_line = ready && c.app_id == PHONE_APP;
                // The line will say so in a moment. Only if it doesn't, the iPhone's word is all there is.
                let soon = by_line && now - c.since.max(self.line_since) < LINE_WITHIN;
                let i = match self.find_for_phone(c, by_line.then_some(&line_calls)) {
                    Some(i) if !soon || self.lines[i].dialed.is_none() => i,
                    _ if soon => continue,
                    _ => self.new_line(c.since, &c.app_id, &c.title, c.talking),
                };
                let l = &mut self.lines[i];
                l.dialed = None;
                l.uids.push(c.uid);
                if std::mem::take(&mut l.ends) {
                    acts.push(Act::End { uid: c.uid });
                }
                l.on_phone = true;
                l.title.clone_from(&c.title);
                if !l.asked && !l.asking {
                    l.asking = true;
                    acts.push(Act::WhoIs {
                        uuid: l.record.uuid.clone(),
                        title: c.title.clone(),
                    });
                }
                if on_line(&l.line_id).is_some() {
                    continue;
                }
                // Answered while this PC watched it ring: the only time the iPhone tells when.
                if c.talking && matches!(l.stage, Stage::Ringing | Stage::Stopped(_)) && l.was_ringing {
                    l.record.connected_at.get_or_insert(c.since);
                }
                l.record.talked |= c.talking;
                l.stage = if c.talking { Stage::Talking } else { Stage::Ringing };
            }
            // The iPhone is back, and these aren't on it any more.
            for l in self.lines.iter_mut().filter(|l| l.on_phone) {
                if let Stage::Lost(at) = l.stage {
                    l.is_over(at, now, true);
                }
            }
        }
        self.phone = phone;
        self.line_calls = line_calls;
        self.settle(now, &mut acts);
        acts
    }

    /// The call the line means, if the iPhone (or the line before it was started again) has told of it.
    fn find_for_line(&self, c: &LineCall, since: i64, on_line: impl Fn(&Option<String>) -> bool) -> Option<usize> {
        let rings = c.state == LineCallState::Ringing;
        let free = |l: &Line| {
            l.phone()
                && !on_line(&l.line_id)
                && match l.stage {
                    Stage::Ringing => true,
                    Stage::Stopped(_) => !rings,
                    // Answered and gone from the line for a moment, not one that starts to ring again.
                    Stage::Dialing | Stage::Talking | Stage::Held => !rings,
                    Stage::Lost(_) => !rings || !l.record.talked,
                    Stage::Over => false,
                }
        };
        let free: Vec<usize> = (0..self.lines.len()).filter(|&i| free(&self.lines[i])).collect();
        let number = c.number.as_deref().and_then(match_key);
        let same = |i: &&usize| number.is_some() && self.lines[**i].has_number(number.as_deref());
        // By its number. Else, if there's no other it could be, that one. Else the one that began with it.
        free.iter()
            .find(same)
            .or(match &free[..] {
                [only] => Some(only),
                many => many
                    .iter()
                    .min_by_key(|&&i| (self.lines[i].record.started_at - since).abs())
                    .filter(|&&i| (self.lines[i].record.started_at - since).abs() < LINE_WITHIN),
            })
            .copied()
    }

    /// The call the iPhone means. With `line`, those come first: the same call seen from the other side.
    fn find_for_phone(&self, c: &PhoneCall, line: Option<&Vec<(LineCall, i64)>>) -> Option<usize> {
        let same = |l: &Line| l.app == c.app_id && l.title == c.title;
        if let Some(calls) = line {
            let mine = |l: &Line| l.line_id.is_some() && calls.iter().any(|(k, _)| Some(&k.id) == l.line_id.as_ref());
            // One that the iPhone hasn't told of, or has as ringing while it now says it's going on.
            let open = |l: &Line| {
                l.stage != Stage::Over && mine(l) && (l.uids.is_empty() || (c.talking && l.was_ringing && same(l)))
            };
            let open: Vec<usize> = (0..self.lines.len()).filter(|&i| open(&self.lines[i])).collect();
            let number = match_key(&normalize(&c.title));
            let named = |i: &&usize| {
                let l = &self.lines[**i];
                l.title == c.title || (number.is_some() && l.has_number(number.as_deref()))
            };
            let fits = |i: &&usize| c.talking != (self.lines[**i].stage == Stage::Ringing);
            let found = open.iter().find(named).or(match &open[..] {
                [only] => Some(only),
                _ => open.iter().find(fits),
            });
            if let Some(&i) = found {
                return Some(i);
            }
        }
        let waiting = |l: &Line| match l.stage {
            Stage::Stopped(_) | Stage::Ringing => c.talking,
            Stage::Lost(_) => c.talking || !l.record.talked,
            _ => false,
        };
        let dialed = |l: &Line| l.dialed.is_some() && c.talking && l.app == c.app_id;
        let found = self.lines.iter().position(|l| dialed(l) || (waiting(l) && same(l)));
        found.or_else(|| {
            // The name can read differently once it's answered.
            let mut stopped = (0..self.lines.len()).filter(|&i| {
                let l = &self.lines[i];
                matches!(l.stage, Stage::Stopped(_)) && c.talking && l.app == c.app_id
            });
            stopped.next().filter(|_| stopped.next().is_none())
        })
    }

    fn new_line(&mut self, since: i64, app: &str, title: &str, yours: bool) -> usize {
        self.last_id = since.max(self.last_id + 1);
        self.lines
            .push(new_line((self.uuid)(), self.last_id, since, app, title, yours));
        self.lines.len() - 1
    }

    /// The CRM asked for a call that isn't made (`dials` without `goes`), for a reason it's told.
    pub fn wont_dial(&mut self, now: i64, call: &Asked, reason: Option<&'static str>) -> Vec<Act> {
        let acts = self.dials(now, call, false);
        if let Some(l) = self.lines.last_mut() {
            l.reason = reason;
        }
        acts
    }

    /// The CRM asked for this call. With `goes` the line is told to dial it now. Without, nothing is dialed,
    /// and all that's left to do is tell the CRM that it's over.
    pub fn dials(&mut self, now: i64, call: &Asked, goes: bool) -> Vec<Act> {
        let mut acts = Vec::new();
        let i = self.new_line(now, PHONE_APP, call.name.as_deref().unwrap_or_default(), true);
        let l = &mut self.lines[i];
        l.stage = Stage::Dialing;
        l.way_sure = true;
        l.laptop = Some(call.laptop);
        if goes {
            l.dialed = Some(now);
            l.number_from_line(&call.number, &mut acts);
            // What the CRM said with it, until it's asked.
            if let Some(name) = call.name.clone() {
                l.numbers[0].said = Some(Ok(Some(Found {
                    name,
                    place: call.place.clone(),
                    person: false,
                })));
            }
        } else {
            l.record.number = Some(call.number.clone());
            l.number_sure = true;
            l.asked = true;
            l.never = true;
            l.is_over(now, now, false);
        }
        l.record.name = l.name();
        self.settle(now, &mut acts);
        acts
    }

    /// The line didn't dial that call.
    pub fn didnt_dial(&mut self, now: i64) -> Vec<Act> {
        let mut acts = Vec::new();
        self.give_up_dialing(now, 0, &mut acts);
        self.settle(now, &mut acts);
        acts
    }

    fn give_up_dialing(&mut self, now: i64, after: i64, acts: &mut Vec<Act>) {
        for l in &mut self.lines {
            // One to hang up is waited for longer: it could still come, and would go on.
            let after = if l.ends { after * 3 } else { after };
            if l.dialed.is_some_and(|at| now - at >= after) {
                l.dialed = None;
                l.never = true;
                l.is_over(now, now, false);
                if !std::mem::take(&mut l.ends) {
                    acts.push(Act::DidntCall(l.record.name.clone()));
                }
            }
        }
    }

    /// The numbers this name can be.
    pub fn who(&mut self, now: i64, uuid: &str, numbers: Vec<String>) -> Vec<Act> {
        let mut acts = Vec::new();
        // The line's number is the surer one.
        if let Some(l) = self.line(uuid).filter(|l| !l.number_sure) {
            l.asked = true;
            if l.phone() {
                for number in &numbers {
                    acts.push(Act::LookUp {
                        uuid: uuid.into(),
                        number: number.clone(),
                    });
                }
            }
            l.numbers = numbers
                .into_iter()
                .map(|number| Candidate { number, said: None })
                .collect();
            if let [only] = &l.numbers[..] {
                l.record.number = Some(only.number.clone());
            }
            l.record.name = l.name();
        }
        self.settle(now, &mut acts);
        acts
    }

    /// The CRM's answer: who it has for the number, `Ok(None)` when it doesn't know it.
    pub fn looked_up(&mut self, now: i64, uuid: &str, number: &str, found: Result<Option<Found>, ()>) -> Vec<Act> {
        let mut acts = Vec::new();
        if let Some(l) = self.line(uuid) {
            if let Some(c) = l.numbers.iter_mut().find(|c| c.number == number) {
                c.said = Some(found);
            }
            l.record.name = l.name();
        }
        self.settle(now, &mut acts);
        acts
    }

    pub fn program(&mut self, now: i64, event: Event) -> Vec<Act> {
        let mut acts = Vec::new();
        match event {
            Event::Ready => {
                self.program = true;
                // It's a new one: what it was to close, it closes now.
                for l in &mut self.lines {
                    l.finish_told = false;
                }
            }
            Event::Gone => {
                self.program = false;
                for l in &mut self.lines {
                    l.on = None;
                    // The next one starts unmuted.
                    l.told_muted = false;
                }
            }
            Event::Levels {
                id,
                me,
                them,
                me_seconds,
                them_seconds,
            } => {
                if let Some(l) = self.lines.iter_mut().find(|l| l.on.is_some() && l.record.id == id) {
                    l.heard_at = now;
                    l.got_sound = true;
                    l.levels = Levels {
                        me,
                        them,
                        me_seconds,
                        them_seconds,
                    };
                }
            }
            Event::Recorded { id } => {
                if let Some(l) = self.lines.iter_mut().find(|l| l.record.id == id) {
                    l.closed = true;
                    l.got_sound = true;
                }
            }
            Event::Error { id } => {
                log::warn!("calls: the recorder reported a problem");
                if let Some(l) = self.lines.iter_mut().find(|l| Some(l.record.id) == id) {
                    if l.stage == Stage::Over {
                        // Nothing there to close.
                        l.closed = true;
                    } else if l.on.take().is_some() {
                        l.silent = true;
                        l.stop();
                    }
                }
            }
        }
        self.settle(now, &mut acts);
        acts
    }

    pub fn click(&mut self, now: i64, uuid: &str, click: Click) -> (Result<(), &'static str>, Vec<Act>) {
        let mut acts = Vec::new();
        // A note can still be finished after the call, until it's handed over.
        let late = matches!(click, Click::Note(_));
        let ready = self.line == LineState::Ready;
        let (records, plays) = (self.set.records(), self.line_plays);
        let crm = self.set.crm.is_some();
        let Some(l) = self
            .line(uuid)
            .filter(|l| l.phone() && !l.delivered && (late || l.stage != Stage::Over))
        else {
            return (Err(NO_CALL), acts);
        };
        let done = match click {
            Click::End => match (l.stage, &l.line_id, l.uids.last()) {
                (Stage::Dialing | Stage::Talking | Stage::Held, Some(id), _) if ready => {
                    acts.push(Act::Line(LineOrder::End { id: id.clone() }));
                    Ok(())
                }
                (Stage::Talking, _, Some(&uid)) => {
                    acts.push(Act::End { uid });
                    Ok(())
                }
                (Stage::Dialing, None, _) if l.dialed.is_some() => {
                    l.ends = true;
                    Ok(())
                }
                _ => Err(NO_CALL),
            },
            Click::Here(here) => match (l.stage, &l.line_id) {
                (Stage::Dialing | Stage::Talking | Stage::Held, Some(id)) if ready => {
                    // From here on it stays where you put it.
                    l.moved = true;
                    let id = id.clone();
                    acts.push(Act::Line(if here {
                        LineOrder::Here { id }
                    } else {
                        l.coming = None;
                        LineOrder::Phone { id }
                    }));
                    Ok(())
                }
                _ => Err(NO_LINE),
            },
            Click::Mute(on) => match (l.stage, &l.line_id) {
                (Stage::Talking | Stage::Held, Some(id)) if ready => {
                    acts.push(Act::Line(LineOrder::Mute { id: id.clone(), on }));
                    Ok(())
                }
                _ => Err(NO_LINE),
            },
            Click::Note(_) if !crm && !l.record.sound => Err(NO_CALL),
            Click::Note(text) => {
                l.record.note = text;
                acts.push(Act::Save(l.record.clone()));
                Ok(())
            }
            Click::Stop => {
                l.stop();
                l.pressed &= l.got_sound;
                Ok(())
            }
            Click::Record if !records => Err(NO_CRM),
            // One that rings is answered with it, from its card (`ring`).
            Click::Record => match (l.stage, &l.line_id) {
                (Stage::Dialing | Stage::Talking | Stage::Held, id) => {
                    let id = id.clone().filter(|_| ready && plays && !l.here);
                    l.record(now);
                    if let Some(id) = id {
                        l.moved = true;
                        acts.push(Act::Line(LineOrder::Here { id }));
                    }
                    Ok(())
                }
                _ => Err(NO_CALL),
            },
        };
        self.settle(now, &mut acts);
        (done, acts)
    }

    /// What the CRM's page wants, from the answer to a live update. It says the same again with every answer,
    /// also with something else in between, so each counts once until it wants the opposite or nothing at all:
    /// what you press in Pickup in between stays. One that couldn't be done yet is tried again.
    pub fn crm_wants(&mut self, now: i64, uuid: &str, want: Option<String>) -> Vec<Act> {
        let Some(l) = self.line(uuid) else { return Vec::new() };
        let Some(want) = want else {
            l.wished.clear();
            return Vec::new();
        };
        if l.wished.contains(&want) {
            return Vec::new();
        }
        // Never a call that was taken meanwhile, here or on the iPhone.
        let rings = l.phone() && l.stage == Stage::Ringing && !l.record.talked;
        let asks = l.asks.is_some();
        // With what it takes back.
        let (click, not) = match want.as_str() {
            "answer" | "decline" | "record" if rings => {
                let (answer, record) = (want != "decline", want == "record");
                l.wished.push(want);
                return self.rings_for_the_crm(now, uuid, answer, record);
            }
            "record" => (Click::Record, &["stop_recording", "dont_record"][..]),
            "stop_recording" => (Click::Stop, &["record"][..]),
            // Only the answer to the question. It never stops a recording.
            "dont_record" if asks => (Click::Stop, &["record"][..]),
            "hang_up" => (Click::End, &[][..]),
            "mute" => (Click::Mute(true), &["unmute"][..]),
            "unmute" => (Click::Mute(false), &["mute"][..]),
            "sound_to_laptop" => (Click::Here(true), &["sound_to_phone"][..]),
            "sound_to_phone" => (Click::Here(false), &["sound_to_laptop"][..]),
            _ => return Vec::new(),
        };
        let (said, acts) = self.click(now, uuid, click);
        if let (Ok(()), Some(l)) = (said, self.line(uuid)) {
            l.wished.retain(|w| !not.contains(&w.as_str()));
            l.wished.push(want);
        }
        acts
    }

    fn rings_for_the_crm(&mut self, now: i64, uuid: &str, answer: bool, record: bool) -> Vec<Act> {
        let uid = self.line(uuid).and_then(|l| l.uids.last().copied());
        let order = self.ring(now, |l| l.record.uuid == uuid, answer, record);
        let mut acts: Vec<Act> = match (order, uid) {
            (Some(order), _) => vec![Act::Line(order)],
            (None, Some(uid)) => vec![Act::Ring { uid, answer }],
            (None, None) => Vec::new(),
        };
        self.settle(now, &mut acts);
        acts
    }

    /// Saving failed, so nobody would find the recording again: no sound.
    pub fn not_saved(&mut self, now: i64, uuid: &str) -> Vec<Act> {
        let mut acts = Vec::new();
        if let Some(l) = self.line(uuid) {
            l.disk_failed = true;
            l.on = None;
            l.stop();
        }
        self.settle(now, &mut acts);
        acts
    }

    /// A finished call was tried on the CRM: whether it has it now, and whether with a recording.
    pub fn handed_over(&mut self, now: i64, uuid: &str, saved: bool, recorded: bool) {
        if let Some(l) = self.line(uuid) {
            l.sent = Some((saved, now));
            l.recorded = recorded && (saved || l.got_sound);
        }
    }

    /// Every 2 s. `recents` is the phone's own list of calls.
    pub fn tick(&mut self, now: i64, recents: &[Recent]) -> Vec<Act> {
        let mut acts = Vec::new();
        let more_to_come = self.phone.calls.iter().any(|c| c.talking && c.app_id.is_empty());
        for l in &mut self.lines {
            match l.stage {
                Stage::Stopped(at) if now - at >= ANSWERED_WITHIN && !more_to_come => l.is_over(at, now, false),
                Stage::Lost(at) if now - at >= LOST_FOR => l.is_over(at, now, true),
                Stage::Talking | Stage::Held if now - l.saved_at >= SAVE_EVERY && keeps(&self.set, l) => {
                    l.record.seen = now;
                    l.saved_at = now;
                    acts.push(Act::Save(l.record.clone()));
                }
                _ => {}
            }
            if !l.asked && now - l.record.started_at >= LINE_WITHIN && l.title.is_empty() {
                // Nobody gives it a name or a number.
                l.asked = true;
            }
            if l.stage == Stage::Over && !l.in_recents {
                // The line said it all, or else the phone's own list has to.
                l.in_recents = (l.way_sure && l.number_sure) || from_recents(l, recents);
            }
        }
        self.give_up_dialing(now, DIALS_WITHIN, &mut acts);
        // A call the line hasn't told of within its time, and one it lost when it was started again.
        let known_on_line = |l: &Line| self.line_calls.iter().any(|(c, _)| Some(&c.id) == l.line_id.as_ref());
        let settled = self.line == LineState::Ready && now - self.line_since >= LINE_WITHIN;
        let gone: Vec<bool> = self
            .lines
            .iter()
            .map(|l| settled && l.line_id.is_some() && !known_on_line(l))
            .collect();
        for (l, gone) in self.lines.iter_mut().zip(gone) {
            if let (Stage::Lost(at), true) = (l.stage, gone) {
                l.is_over(at, now, true);
            }
        }
        acts.extend(self.follow(now));
        acts
    }

    pub fn line_ready(&self) -> bool {
        self.line == LineState::Ready
    }

    /// Whether a call's sound can come to this PC. `None`: the line has only just come, and Windows says
    /// that a moment later.
    pub fn plays_here(&self, now: i64) -> Option<bool> {
        (self.line_plays || now - self.line_since >= PLAYS_WITHIN).then_some(self.line_plays)
    }

    /// Whether the iPhone is connected over Bluetooth. The line can't connect to one that isn't there.
    pub fn iphone_there(&mut self, now: i64, yes: bool) {
        if !yes && self.connecting.is_some() {
            self.connecting = Some(now);
        }
    }

    /// There's a call to record, or a file to close.
    pub fn recorder_needed(&self) -> bool {
        let open = |l: &Line| l.record.sound && !l.closed && !l.delivered;
        let soon = |l: &Line| self.set.records() && l.wants && l.stage != Stage::Over;
        self.lines.iter().any(|l| open(l) || soon(l))
    }

    /// Nothing is left to follow.
    pub fn idle(&self) -> bool {
        self.lines.is_empty()
    }

    /// There's a call on the line.
    pub fn line_busy(&self) -> bool {
        !self.line_calls.is_empty()
    }

    /// There's any call at all, ringing ones too.
    pub fn busy(&self) -> bool {
        self.lines.iter().any(|l| l.stage != Stage::Over)
    }

    /// Answer (with `record`, or without) or Decline on the call that rings with this notification: what to
    /// tell the line. `None` when it isn't on the line, so the notification has to do it.
    pub fn ring_uid(&mut self, now: i64, uid: u32, answer: bool, record: bool) -> Option<LineOrder> {
        self.ring(now, |l| l.uids.contains(&uid), answer, record)
    }

    fn ring(&mut self, now: i64, which: impl Fn(&Line) -> bool, answer: bool, record: bool) -> Option<LineOrder> {
        let (ready, records) = (self.line_ready(), self.set.records());
        let l = self.lines.iter_mut().find(|l| l.stage == Stage::Ringing && which(l))?;
        l.answered = answer;
        if answer && record && records && l.phone() {
            l.record(now);
        } else {
            l.stop();
            l.pressed = false;
        }
        let id = l.line_id.clone().filter(|_| ready)?;
        Some(if answer {
            LineOrder::Answer { id }
        } else {
            LineOrder::Decline { id }
        })
    }

    /// The line couldn't bring this call's sound here.
    pub fn didnt_come(&mut self, now: i64, line_id: &str) -> Vec<Act> {
        let mut acts = Vec::new();
        if let Some(l) = self.by_line(line_id).filter(|l| l.coming.is_some()) {
            l.stays_there();
        }
        self.settle(now, &mut acts);
        acts
    }

    /// The notification of a call on the line, while it's going on (`talking`) or while it rings.
    pub fn on_iphone(&self, line_id: &str, talking: bool) -> Option<u32> {
        let l = self.lines.iter().find(|l| l.line_id.as_deref() == Some(line_id))?;
        let fits = |uid: &&u32| self.phone.calls.iter().any(|c| c.uid == **uid && c.talking == talking);
        l.uids.iter().find(fits).copied()
    }

    fn line(&mut self, uuid: &str) -> Option<&mut Line> {
        self.lines.iter_mut().find(|l| l.record.uuid == uuid)
    }

    /// Everything that follows from how things are now.
    fn settle(&mut self, now: i64, acts: &mut Vec<Act>) {
        // Two calls going on at once, neither on hold: which is heard can't be told, so neither is recorded.
        let two = self.lines.iter().filter(|l| l.stage == Stage::Talking).count() > 1;
        let records = self.set.records();
        // A line that's still connecting may bring it yet.
        let may_come = match self.line {
            LineState::Ready => self.line_plays,
            LineState::Connecting => true,
            _ => false,
        };
        let can_record = records && self.line == LineState::Ready && self.line_plays;
        for l in &mut self.lines {
            let talks = l.phone() && l.stage == Stage::Talking;
            // Once for a call that came from the CRM or that it knows, when they're on it. Not if Record was
            // pressed before. Only the line tells for certain that somebody answered.
            let known = l.line_id.is_some() && (l.laptop.is_some() || l.found().is_some());
            if talks && !two && !l.asked_to_record && (l.pressed || (can_record && known)) {
                l.asked_to_record = true;
                l.asks = (!l.pressed).then_some(now);
            }
            if l.asks
                .is_some_and(|since| !talks || !can_record || now - since >= ASKS_FOR)
            {
                l.asks = None;
            }
            if let Some(since) = l.coming {
                if l.here {
                    l.coming = None;
                } else if !talks {
                    l.coming = Some(now);
                } else if !may_come || now - since >= COMES_WITHIN {
                    l.stays_there();
                }
            }
            // Stopped by something other than you: it stays off until you press something. A call that
            // only moved to the iPhone goes on once it's back. The line can drop a moment before the iPhone
            // does, so for that one it doesn't matter whether it's still recording.
            if (l.on.is_some() && two) || (l.wants && matches!(l.stage, Stage::Lost(_))) {
                l.stop();
            }
            let mut should = talks
                // The recorder hears a call only while its sound is on this PC.
                && l.here
                && !two
                && records
                && l.wants;
            if !should {
                l.should_since = None;
            } else if now - (*l.should_since.get_or_insert(now)).max(l.heard_at) >= NO_SOUND_AFTER {
                // A recorder that's there and says nothing is stuck.
                if self.program {
                    acts.push(Act::RestartProgram);
                }
                l.silent = true;
                l.stop();
                should = false;
            }
            if should && self.program && l.on.is_none() {
                let append = l.record.sound;
                l.on = Some(now);
                l.closed = false;
                l.record.sound = true;
                l.record.seen = now;
                l.saved_at = now;
                // In this order: the call is on disk before the first sound is.
                acts.push(Act::Save(l.record.clone()));
                acts.push(Act::Tell(Order::Record {
                    id: l.record.id,
                    path: sound_path(&self.dir, &l.record.uuid),
                    append,
                }));
                // A new recording starts unmuted, one that goes on keeps it.
                l.told_muted &= append;
            } else if !should && l.on.take().is_some() {
                acts.push(Act::Tell(Order::StopRecord { id: l.record.id }));
            }
            // What you say while they don't hear you isn't recorded.
            if l.on.is_some() && l.muted != l.told_muted {
                l.told_muted = l.muted;
                acts.push(Act::Tell(Order::Mute {
                    id: l.record.id,
                    on: l.muted,
                }));
            }
            if l.stage != Stage::Over || l.delivered {
                continue;
            }
            let kept = keeps(&self.set, l);
            if !l.filed && kept {
                l.filed = true;
                acts.push(Act::Save(l.record.clone()));
            }
            if l.record.sound && !l.closed && !l.finish_told && self.program {
                l.finish_told = true;
                acts.push(Act::Tell(Order::Finish {
                    id: l.record.id,
                    path: sound_path(&self.dir, &l.record.uuid),
                }));
            }
            let waited = now - l.over_at;
            let closed = !l.record.sound || l.closed || waited >= CLOSE_WITHIN;
            if closed && (l.in_recents || waited >= RECENTS_WITHIN) {
                l.delivered = true;
                if kept {
                    acts.push(Act::Deliver(l.record.clone()));
                }
            }
        }
        self.lines.retain(|l| {
            let said = match l.sent {
                Some((saved, at)) => saved && now - at >= SAID_FOR,
                // Nobody asked what became of these.
                None => !keeps(&self.set, l) || !l.record.talked,
            };
            // The line can be done with a call seconds before the iPhone takes its notification away. Out of
            // the list by then, that notification would be a new call.
            let shown = self.phone.calls.iter().any(|c| l.uids.contains(&c.uid));
            !(l.delivered && said && !shown)
        });
    }

    pub fn status(&self, now: i64) -> Status {
        let records = self.set.records();
        Status {
            on: self.set.on,
            crm: self.set.crm.is_some(),
            sound: self.program,
            card: None,
            line: self.line,
            line_stuck: self.connecting.is_some_and(|since| now - since >= LINE_STUCK_AFTER),
            can_play_here: self.line_plays,
            calls: self
                .lines
                .iter()
                .map(|l| View {
                    sound_so_far: (l.record.sound && l.stage != Stage::Over)
                        .then(|| part_of(&sound_path(&self.dir, &l.record.uuid))),
                    here: match l.laptop.filter(|_| l.stage == Stage::Dialing && !l.moved) {
                        _ if self.line != LineState::Ready => None,
                        Some(laptop) => Some(laptop && self.line_plays),
                        None => l.line_id.is_some().then_some(l.here),
                    },
                    ..view(l, records)
                })
                .collect(),
        }
    }
}

/// Where a call's recording goes.
pub fn sound_path(dir: &Path, uuid: &str) -> PathBuf {
    dir.join(uuid).join("sound.flac")
}

/// The same while it's being recorded.
pub fn part_of(sound: &Path) -> PathBuf {
    sound.with_extension("flac.part")
}

/// Whether a call goes to the CRM, and onto the disk until then. One that has a recording does either way.
fn keeps(set: &Settings, l: &Line) -> bool {
    l.phone() && !l.never && (set.crm.is_some() || l.record.sound)
}

/// `yours`: it didn't ring first, so you called.
fn new_line(uuid: String, id: i64, since: i64, app: &str, title: &str, yours: bool) -> Line {
    Line {
        record: Record {
            uuid,
            id,
            outgoing: yours,
            number: None,
            name: None,
            started_at: since,
            talked: false,
            connected_at: None,
            ended_at: None,
            seen: since,
            sound: false,
            cut: false,
            note: String::new(),
        },
        app: app.into(),
        title: title.into(),
        uids: Vec::new(),
        on_phone: false,
        line_id: None,
        here: false,
        muted: false,
        told_muted: false,
        moved: false,
        answered: false,
        laptop: None,
        began: [false; 2],
        since: 0,
        dialed: None,
        ends: false,
        never: false,
        reason: None,
        way_sure: false,
        number_sure: false,
        stage: Stage::Ringing,
        was_ringing: !yours,
        asking: false,
        asked: false,
        numbers: Vec::new(),
        wants: false,
        pressed: false,
        coming: None,
        asks: None,
        asked_to_record: false,
        stays: false,
        silent: false,
        got_sound: false,
        cut_short: false,
        on: None,
        levels: Levels::default(),
        heard_at: 0,
        should_since: None,
        closed: false,
        finish_told: false,
        over_at: 0,
        in_recents: false,
        filed: false,
        delivered: false,
        sent: None,
        recorded: false,
        disk_failed: false,
        wished: Vec::new(),
        saved_at: 0,
    }
}

/// Take the number, the direction and the time from the phone's own list, if this call is in it for
/// certain. Whether it is.
fn from_recents(l: &mut Line, recents: &[Recent]) -> bool {
    let answered = l.record.talked;
    let ended = l.record.ended_at.unwrap_or(l.record.seen);
    let title = normalize(&l.title);
    let mine = |r: &&Recent| {
        // The phone's times are whole seconds, and an unanswered call's is when it stopped ringing.
        let then = (l.record.started_at - 5_000..=ended + 5_000).contains(&r.at);
        let way = if r.outgoing {
            !l.was_ringing
        } else {
            r.missed != answered || !answered
        };
        let named = r
            .name
            .as_deref()
            .is_some_and(|n| crate::store::name_key(n) == crate::store::name_key(&l.title));
        let numbered = r
            .number
            .as_deref()
            .is_some_and(|n| n == title || l.numbers.iter().any(|c| c.number == n));
        then && way && (named || numbered)
    };
    let found: Vec<&Recent> = recents.iter().filter(mine).collect();
    let [r] = found[..] else { return false };
    l.record.outgoing = r.outgoing;
    if answered {
        l.record.started_at = r.at.min(ended);
    }
    if r.number.is_some() {
        l.record.number.clone_from(&r.number);
    }
    true
}

/// `records`: calls can be recorded.
fn view(l: &Line, records: bool) -> View {
    let state = match l.stage {
        Stage::Ringing | Stage::Stopped(_) => "ringing",
        Stage::Dialing => "dialing",
        Stage::Talking => "talking",
        Stage::Held => "held",
        Stage::Lost(_) => "unknown",
        Stage::Over => "over",
    };
    let talks = records && l.stage == Stage::Talking;
    let recorded = if l.sent.is_some() { l.recorded } else { l.got_sound };
    View {
        uuid: l.record.uuid.clone(),
        state,
        other_app: (!l.phone()).then(|| l.app.clone()),
        outgoing: l.record.outgoing,
        number: l.record.number.clone(),
        name: l.name(),
        in_crm: match () {
            () if l.found().is_some() => Some(true),
            () if l.asked && l.numbers.iter().all(|c| c.said == Some(Ok(None))) => Some(false),
            () => None,
        },
        place: l.found().and_then(|f| f.place.clone()),
        person: l.found().is_some_and(|f| f.person),
        connected_at: l.record.connected_at,
        here: None,
        muted: l.muted,
        after: (l.stage == Stage::Over).then(|| After {
            ended_at: l.record.ended_at.unwrap_or(l.record.seen),
            talked: l.record.talked,
            recorded,
            stopped: l.got_sound && l.cut_short,
            failed: l.record.talked && l.pressed && !recorded,
            saved: l.sent.map(|(saved, _)| saved),
            handed_over: l.delivered,
        }),
        recording: l.on.is_some(),
        asks: l.asks.is_some(),
        ending: l.ends,
        // Not for one you moved to the iPhone yourself: that goes on once it's back.
        armed: l.wants && l.on.is_none() && l.stage != Stage::Over && (l.here || l.coming.is_some()),
        problem: match () {
            () if talks && l.disk_failed => Some("disk"),
            () if talks && l.silent => Some("sound"),
            () if talks && l.stays && !l.here => Some("phone"),
            () => None,
        },
        levels: l.levels,
        sound_so_far: None,
        reason: l.reason,
        note: l.record.note.clone(),
    }
}
