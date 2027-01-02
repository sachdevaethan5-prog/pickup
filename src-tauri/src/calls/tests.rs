//! Whole calls, with a made-up iPhone, CRM and recorder.

use std::path::PathBuf;

use serde_json::json;

use super::engine::{Record, View, NO_CALL, NO_CRM, NO_LINE, PHONE_APP};
use super::line::{LineCall, LineCallState, LineState, Way};
use super::link::Asked;
use super::*;
use crate::ancs::Category;
use crate::phone_calls::PhoneCalls;

const NJ: &str = "+12015550142";
const PA: &str = "+12155550142";
const T: i64 = 1_766_692_800_000;

/// Whom the CRM wanted called and why that wasn't done, instead of a pop-up.
static SAID: Mutex<Vec<(Option<String>, &str)>> = Mutex::new(Vec::new());

/// Everything on.
fn all_on() -> Settings {
    Settings {
        on: true,
        crm: Some("http://127.0.0.1:1".into()),
        crm_name: "Corner Desk".into(),
    }
}

/// The engine with a phone in front of it, and all it wanted done.
struct Desk {
    engine: Engine,
    phone: PhoneCalls,
    now: i64,
    acts: Vec<Act>,
    /// The phone line is on this PC. Without it there's only what the iPhone itself says.
    line: bool,
    /// The iPhone is connected.
    near: bool,
    /// The recorder says its levels while it records, as it always does.
    hears: bool,
    /// What the contacts say a name's numbers are.
    numbers: Vec<String>,
    /// What the CRM says.
    found: Option<Result<Option<Found>, ()>>,
}

impl Desk {
    /// Everything is on, the CRM knows whoever calls from `number`, the recorder is there, and so is the line. It
    /// doesn't tell the number.
    fn new(number: &str) -> Self {
        let mut d = Self::without_a_line(number);
        d.line = true;
        d.line_is(LineState::Ready);
        d
    }

    /// The same with only the iPhone's own word.
    fn without_a_line(number: &str) -> Self {
        let mut made = 0;
        let uuid = move || {
            made += 1;
            format!("call-{made}")
        };
        let mut d = Self {
            engine: Engine::new(PathBuf::from("calls"), uuid),
            phone: PhoneCalls::default(),
            now: T,
            acts: Vec::new(),
            line: false,
            near: true,
            hears: true,
            numbers: vec![number.into()],
            found: Some(Ok(Some(dana()))),
        };
        d.set(all_on());
        d.phone.trust(true);
        d.program(Event::Ready);
        d
    }

    /// Carry out what needs an answer, and keep everything.
    fn take(&mut self, acts: Vec<Act>) {
        for act in acts {
            self.acts.push(act.clone());
            match act {
                Act::WhoIs { uuid, .. } => {
                    let next = self.engine.who(self.now, &uuid, self.numbers.clone());
                    self.take(next);
                }
                Act::LookUp { uuid, number } => {
                    if let Some(found) = self.found.clone() {
                        let next = self.engine.looked_up(self.now, &uuid, &number, found);
                        self.take(next);
                    }
                }
                _ => {}
            }
        }
    }

    /// The levels up to now, for whatever is being recorded.
    fn hear(&mut self) {
        let last = self.acts.iter().rev().find_map(|a| match a {
            Act::Tell(Order::Record { id, .. }) => Some(Some(*id)),
            Act::Tell(Order::StopRecord { .. }) => Some(None),
            _ => None,
        });
        if let (true, Some(Some(id))) = (self.hears, last) {
            let acts = self.engine.program(
                self.now,
                Event::Levels {
                    id,
                    me: 0.2,
                    them: None,
                    me_seconds: None,
                    them_seconds: None,
                },
            );
            self.take(acts);
        }
    }

    fn set(&mut self, set: Settings) {
        self.hear();
        let acts = self.engine.set(self.now, set);
        self.take(acts);
    }

    fn wish(&mut self, uuid: &str, want: Option<&str>) {
        self.hear();
        let acts = self.engine.crm_wants(self.now, uuid, want.map(str::to_string));
        self.take(acts);
    }

    fn look(&mut self) {
        self.hear();
        let acts = self.engine.phone(self.now, &self.phone);
        self.take(acts);
    }

    fn says(&mut self, event: LineEvent) {
        self.hear();
        let acts = self.engine.line_says(self.now, event);
        self.take(acts);
    }

    fn line_is(&mut self, state: LineState) {
        self.says(LineEvent::Line {
            state,
            can_play_here: true,
        });
    }

    /// The line tells of a call, or of what changed about it.
    fn call(&mut self, id: &str, state: LineCallState, change: impl Fn(&mut LineCall)) {
        let mut c = LineCall {
            id: id.into(),
            state,
            direction: None,
            number: None,
            name: None,
            here: state == LineCallState::Talking,
            muted: false,
        };
        change(&mut c);
        self.says(LineEvent::Call(c));
    }

    fn on_line(&mut self, uid: u32, state: LineCallState) {
        if self.line {
            self.call(&format!("w{uid}"), state, |_| {});
        }
    }

    fn add(&mut self, uid: u32, category: Category, app: &str, title: &str) {
        self.phone.added(uid, category, self.now);
        self.look();
        self.phone.details(uid, app, title);
        self.look();
    }

    fn rings(&mut self, uid: u32) {
        self.add(uid, Category::IncomingCall, PHONE_APP, "Dana Miller");
        self.on_line(uid, LineCallState::Ringing);
    }

    fn talks(&mut self, uid: u32) {
        self.add(uid, Category::ActiveCall, PHONE_APP, "Dana Miller");
        self.on_line(uid, LineCallState::Talking);
    }

    /// A call that's going on, with Record pressed.
    fn records(&mut self, uid: u32) {
        self.talks(uid);
        self.press("call-1", Click::Record).unwrap();
    }

    /// Answer or Record on the ringing call's card. Whether the line does it.
    fn answers(&mut self, uid: u32, record: bool) -> bool {
        let order = self.engine.ring_uid(self.now, uid, true, record);
        self.acts.extend(order.clone().map(Act::Line));
        order.is_some()
    }

    /// The ringing `from` is answered: iOS takes one notification away and puts up another.
    fn answered(&mut self, from: u32, to: u32) {
        self.phone.removed(from);
        self.look();
        self.add(to, Category::ActiveCall, PHONE_APP, "Dana Miller");
        self.on_line(from, LineCallState::Talking);
    }

    /// The call with this notification is over, on the line as `w`.
    fn ends(&mut self, uid: u32, w: u32) {
        self.on_line(w, LineCallState::Ended);
        self.phone.removed(uid);
        self.look();
    }

    fn gone(&mut self, uid: u32) {
        self.ends(uid, uid);
    }

    /// Bluetooth drops. The line says "ended" for what it had.
    fn drops(&mut self) {
        if self.line {
            self.line_is(LineState::Connecting);
        }
        self.phone.lost();
        self.look();
    }

    fn back(&mut self) {
        self.phone.trust(true);
        self.look();
        if self.line {
            self.line_is(LineState::Ready);
        }
    }

    fn program(&mut self, event: Event) {
        let acts = self.engine.program(self.now, event);
        self.take(acts);
    }

    fn pass(&mut self, ms: i64) {
        self.pass_with(ms, &[]);
    }

    fn pass_with(&mut self, ms: i64, recents: &[Recent]) {
        let until = self.now + ms;
        while self.now < until {
            self.now = (self.now + 2_000).min(until);
            self.hear();
            self.engine.iphone_there(self.now, self.near);
            let acts = self.engine.tick(self.now, recents);
            self.take(acts);
        }
    }

    fn press(&mut self, uuid: &str, click: Click) -> Result<(), &'static str> {
        self.hear();
        let (said, acts) = self.engine.click(self.now, uuid, click);
        self.take(acts);
        said
    }

    fn calls(&self) -> Vec<View> {
        self.engine.status(self.now).calls
    }

    fn view(&self, uuid: &str) -> View {
        self.calls().into_iter().find(|c| c.uuid == uuid).expect(uuid)
    }

    /// What the recorder was told, in short.
    fn orders(&self) -> Vec<&'static str> {
        let orders = self.acts.iter().filter_map(|a| match a {
            Act::Tell(Order::Record { append: false, .. }) => Some("record"),
            Act::Tell(Order::Record { append: true, .. }) => Some("go on"),
            Act::Tell(Order::StopRecord { .. }) => Some("stop"),
            Act::Tell(Order::Mute { on: true, .. }) => Some("mute"),
            Act::Tell(Order::Mute { on: false, .. }) => Some("unmute"),
            Act::Tell(Order::Finish { .. }) => Some("finish"),
            _ => None,
        });
        orders.collect()
    }

    /// What the line was told.
    fn to_line(&self) -> Vec<LineOrder> {
        let orders = self.acts.iter().filter_map(|a| match a {
            Act::Line(order) => Some(order.clone()),
            _ => None,
        });
        orders.collect()
    }

    fn delivered(&self) -> Vec<&Record> {
        let all = self.acts.iter().filter_map(|a| match a {
            Act::Deliver(r) => Some(r),
            _ => None,
        });
        all.collect()
    }

    fn closes_the_file(&mut self) {
        let id = self.acts.iter().rev().find_map(|a| match a {
            Act::Tell(Order::Finish { id, .. }) => Some(*id),
            _ => None,
        });
        self.program(Event::Recorded {
            id: id.expect("told to finish"),
        });
    }
}

fn dana() -> Found {
    Found {
        name: "Dana Whitlock".into(),
        place: Some("Cedar Room".into()),
        person: true,
    }
}

fn recent(outgoing: bool, number: &str, at: i64) -> Recent {
    Recent {
        outgoing,
        missed: false,
        number: Some(number.into()),
        name: Some("Dana Miller".into()),
        at,
    }
}

#[test]
fn a_call_is_recorded_from_your_press_to_its_end() {
    let mut d = Desk::new(NJ);
    d.rings(1);
    let v = d.view("call-1");
    assert_eq!((v.state, v.recording, v.armed), ("ringing", false, false));
    assert_eq!(v.name.as_deref(), Some("Dana Whitlock"), "the CRM's name");
    assert_eq!(
        (v.place.as_deref(), v.person, v.in_crm),
        (Some("Cedar Room"), true, Some(true))
    );
    assert!(d.orders().is_empty(), "nothing while it only rings");
    d.now += 5_000;
    // iOS: one goes and the other comes, in the same second.
    d.answered(1, 2);
    let v = d.view("call-1");
    assert_eq!(
        (v.state, v.outgoing, v.connected_at),
        ("talking", false, Some(T + 5_000))
    );
    d.pass(20_000);
    assert!(d.orders().is_empty(), "nobody is recorded by itself, in the CRM or not");
    assert!(!d.engine.recorder_needed(), "nothing that could even runs");
    assert!(!d.view("call-1").armed);
    d.press("call-1", Click::Record).unwrap();
    assert!(d.view("call-1").recording && d.engine.recorder_needed());
    d.now += 40_000;
    d.ends(2, 1);
    assert_eq!(d.orders(), ["record", "stop", "finish"]);
    d.closes_the_file();
    assert!(d.delivered().is_empty(), "the phone's own list comes first");
    d.pass_with(2_000, &[recent(false, NJ, T + 1_000)]);
    let [r] = d.delivered()[..] else {
        panic!("{:?}", d.delivered())
    };
    assert_eq!(
        (r.started_at, r.connected_at, r.ended_at),
        (T + 1_000, Some(T + 5_000), Some(T + 65_000))
    );
    assert_eq!(
        (r.number.as_deref(), r.outgoing, r.sound, r.cut),
        (Some(NJ), false, true, false)
    );
    assert_eq!(
        d.view("call-1").after.unwrap().saved,
        None,
        "the CRM hasn't said so yet"
    );
}

#[test]
fn record_while_it_rings_answers_brings_the_sound_here_and_records_in_that_order() {
    let order = |d: &Desk| {
        let short = |a: &Act| match a {
            Act::Line(LineOrder::Answer { .. }) => Some("answer"),
            Act::Line(LineOrder::Here { .. }) => Some("here"),
            Act::Tell(Order::Record { .. }) => Some("record"),
            _ => None,
        };
        d.acts.iter().filter_map(short).collect::<Vec<_>>()
    };
    // From a state where everyone has to agree it's the same one press.
    for number in [NJ, PA] {
        let mut d = Desk::new(number);
        d.rings(1);
        assert!(d.answers(1, true));
        assert_eq!((d.view("call-1").state, d.view("call-1").armed), ("ringing", true));
        d.call("w1", LineCallState::Talking, |c| c.here = false);
        assert_eq!(
            order(&d),
            ["answer", "here"],
            "nobody was at this PC, and it comes all the same"
        );
        d.pass(4_000);
        assert!(d.view("call-1").armed && !d.view("call-1").recording);
        d.call("w1", LineCallState::Talking, |_| {});
        assert_eq!(order(&d), ["answer", "here", "record"]);
        let v = d.view("call-1");
        assert_eq!((v.recording, v.armed, v.problem), (true, false, None));
    }
    // Answer never records, not even after a Record that didn't get through.
    let mut d = Desk::new(NJ);
    d.rings(1);
    d.answers(1, true);
    d.answers(1, false);
    d.answered(1, 2);
    d.pass(20_000);
    assert!(d.orders().is_empty() && !d.view("call-1").armed);
}

#[test]
fn a_call_you_make_is_recorded_once_they_answer() {
    let mut d = Desk::new(NJ);
    d.call("w1", LineCallState::Dialing, |c| c.direction = Some(Way::Out));
    d.press("call-1", Click::Record).unwrap();
    d.pass(30_000);
    assert!(d.view("call-1").armed && d.orders().is_empty(), "their phone rings");
    d.on_line(1, LineCallState::Talking);
    assert_eq!(d.orders(), ["record"]);
    // Thought better of it before they answered.
    let mut d = Desk::new(NJ);
    d.on_line(1, LineCallState::Dialing);
    d.press("call-1", Click::Record).unwrap();
    d.press("call-1", Click::Stop).unwrap();
    d.on_line(1, LineCallState::Talking);
    d.pass(20_000);
    assert!(d.orders().is_empty());
    d.on_line(1, LineCallState::Ended);
    assert!(!d.view("call-1").after.unwrap().failed);
}

#[test]
fn record_on_a_call_on_the_iphone_brings_it_here_first() {
    let mut d = Desk::new(NJ);
    d.call("w1", LineCallState::Talking, |c| c.here = false);
    d.pass(60_000);
    d.press("call-1", Click::Record).unwrap();
    assert_eq!(d.to_line(), [LineOrder::Here { id: "w1".into() }]);
    assert!(d.orders().is_empty());
    d.on_line(1, LineCallState::Talking);
    assert_eq!(d.orders(), ["record"]);
    // You move it back: it goes on once it's here again, and until then it says nothing is wrong.
    d.press("call-1", Click::Here(false)).unwrap();
    d.call("w1", LineCallState::Talking, |c| c.here = false);
    d.pass(30_000);
    let v = d.view("call-1");
    assert_eq!((v.recording, v.armed, v.problem), (false, false, None));
    d.press("call-1", Click::Record).unwrap();
    d.on_line(1, LineCallState::Talking);
    assert_eq!(d.orders(), ["record", "stop", "go on"]);
}

#[test]
fn a_sound_that_cannot_come_here_is_said_and_can_be_tried_again() {
    let on_phone = |d: &mut Desk| d.call("w1", LineCallState::Talking, |c| c.here = false);
    let says = |d: &Desk| {
        let v = d.view("call-1");
        assert!(!v.recording);
        (v.state, v.armed, v.problem)
    };
    let stays = ("talking", false, Some("phone"));
    // Windows refuses.
    let mut d = Desk::new(NJ);
    d.rings(1);
    d.answers(1, true);
    on_phone(&mut d);
    let acts = d.engine.didnt_come(d.now, "w1");
    d.take(acts);
    assert_eq!(says(&d), stays, "answered, on the iPhone");
    d.press("call-1", Click::Record).unwrap();
    assert_eq!(says(&d), ("talking", true, None));
    assert_eq!(d.to_line().len(), 3, "answer, here, and here again");
    d.on_line(1, LineCallState::Talking);
    assert_eq!(d.orders(), ["record"]);
    // It says yes, and the sound never comes.
    let mut d = Desk::new(NJ);
    d.rings(1);
    d.answers(1, true);
    d.pass(20_000);
    on_phone(&mut d);
    d.pass(8_000);
    assert_eq!(
        says(&d),
        ("talking", true, None),
        "counted from when they were connected"
    );
    d.pass(4_000);
    assert_eq!(says(&d), stays);
    // It comes later after all: that's no press on Record.
    d.on_line(1, LineCallState::Talking);
    d.pass(10_000);
    assert_eq!(says(&d), ("talking", false, None));
    // This PC can't play it.
    let mut d = Desk::new(NJ);
    d.says(LineEvent::Line {
        state: LineState::Ready,
        can_play_here: false,
    });
    on_phone(&mut d);
    d.press("call-1", Click::Record).unwrap();
    assert_eq!(says(&d), stays);
    // There's no line at all, so the notification answers it. It's still said, and the call goes on.
    let mut d = Desk::without_a_line(NJ);
    d.rings(1);
    assert!(!d.answers(1, true), "the notification has to");
    d.answered(1, 2);
    assert_eq!(says(&d), stays);
    d.gone(2);
    d.pass(4_000);
    let after = d.view("call-1").after.unwrap();
    assert_eq!((after.recorded, after.failed), (false, true));
}

#[test]
fn what_is_not_on_disk_has_no_sound() {
    let mut d = Desk::new(NJ);
    d.records(1);
    let acts = d.engine.not_saved(d.now, "call-1");
    d.take(acts);
    assert_eq!(
        (d.view("call-1").recording, d.view("call-1").problem),
        (false, Some("disk"))
    );
    d.pass(20_000);
    assert_eq!(d.orders(), ["record"], "the one the driver holds back, and no other");
    // Pressing Record tries again, and again it's saved before there's sound.
    d.acts.clear();
    d.press("call-1", Click::Record).unwrap();
    assert!(matches!(d.acts[..], [Act::Save(_), Act::Tell(Order::Record { .. })]));
    assert_eq!((d.view("call-1").recording, d.view("call-1").problem), (true, None));
}

#[test]
fn a_second_call_ringing_changes_nothing_and_two_at_once_stop_it() {
    let mut d = Desk::new(NJ);
    d.records(1);
    d.add(2, Category::IncomingCall, PHONE_APP, "Sam Rivera");
    d.call("s", LineCallState::Ringing, |_| {});
    assert_eq!((d.calls().len(), d.view("call-2").state), (2, "ringing"));
    assert_eq!(d.orders(), ["record"], "call waiting: the first one goes on");
    d.phone.removed(2);
    d.add(3, Category::ActiveCall, PHONE_APP, "Sam Rivera");
    d.call("s", LineCallState::Talking, |_| {});
    assert_eq!(d.calls().len(), 2);
    assert_eq!(
        d.orders(),
        ["record", "stop"],
        "which of the two is heard can't be told"
    );
    assert!(!d.view("call-1").recording && !d.view("call-2").recording);
    d.call("s", LineCallState::Ended, |_| {});
    d.phone.removed(3);
    d.look();
    d.pass(10_000);
    assert_eq!(d.orders().len(), 2, "it stays off until you press something");
    d.press("call-1", Click::Record).unwrap();
    assert_eq!(d.orders()[2..], ["go on"], "and then goes on in the same file");
    d.gone(1);
    d.pass(30_000);
    let names: Vec<_> = d.delivered().iter().map(|r| (r.uuid.as_str(), r.sound)).collect();
    assert_eq!(names, [("call-2", false), ("call-1", true)], "each once it's over");
}

#[test]
fn an_unanswered_call_is_over_and_not_answered() {
    let mut d = Desk::without_a_line(NJ);
    d.rings(1);
    d.now += 20_000;
    d.gone(1);
    assert_eq!(d.view("call-1").state, "ringing", "it may have been answered: a moment");
    d.pass(30_000);
    let [r] = d.delivered()[..] else { panic!() };
    assert_eq!(
        (r.connected_at, r.ended_at, r.sound, r.outgoing),
        (None, Some(T + 20_000), false, false)
    );
    assert!(d.orders().is_empty());
}

#[test]
fn a_missed_call_whose_notification_outlasts_the_line_is_one_call() {
    let mut d = Desk::new(NJ);
    d.add(1, Category::IncomingCall, PHONE_APP, "Dana Miller");
    d.now += 2_800;
    d.call("w1", LineCallState::Ringing, |c| {
        c.direction = Some(Way::In);
        c.number = Some(NJ.into());
    });
    d.pass(13_000);
    d.on_line(1, LineCallState::Ended);
    let ended = d.now;
    // The iPhone takes its notification away 5 s later.
    d.pass(5_000);
    d.phone.removed(1);
    d.look();
    d.pass(30_000);
    let [r] = d.delivered()[..] else {
        panic!("{:?}", d.delivered())
    };
    assert_eq!((r.ended_at, r.talked), (Some(ended), false));
    assert!(
        d.engine.idle(),
        "gone from the list once the iPhone is done with it too"
    );
}

#[test]
fn answered_in_either_order_is_one_call() {
    let mut d = Desk::without_a_line(NJ);
    d.rings(1);
    d.talks(2);
    d.gone(1);
    d.pass(10_000);
    assert_eq!(
        (d.calls().len(), d.view("call-1").state, d.view("call-1").outgoing),
        (1, "talking", false)
    );
    // The phone says whose it is only after the ringing was gone for long.
    let mut d = Desk::without_a_line(NJ);
    d.rings(1);
    d.gone(1);
    d.phone.added(2, Category::ActiveCall, d.now);
    d.look();
    d.pass(6_000);
    d.phone.details(2, PHONE_APP, "Dana Miller");
    d.look();
    assert_eq!((d.calls().len(), d.view("call-1").state), (1, "talking"));
}

#[test]
fn a_dropped_link_stops_the_sound_and_never_leaves_a_call_running() {
    let mut d = Desk::new(NJ);
    d.records(1);
    d.now += 10_000;
    d.drops();
    assert_eq!((d.view("call-1").state, d.view("call-1").recording), ("unknown", false));
    assert_eq!(d.orders(), ["record", "stop"]);
    // Back with the same call: it's off until you press something.
    d.now += 20_000;
    d.talks(7);
    assert_eq!(
        d.view("call-1").state,
        "unknown",
        "not before the phone has said everything"
    );
    d.back();
    assert_eq!((d.calls().len(), d.view("call-1").state), (1, "talking"));
    assert_eq!(
        (d.view("call-1").here, d.view("call-1").recording),
        (Some(false), false),
        "until the line has it again"
    );
    d.call("w1", LineCallState::Talking, |_| {});
    assert_eq!(d.orders(), ["record", "stop"]);
    d.press("call-1", Click::Record).unwrap();
    assert_eq!(d.orders(), ["record", "stop", "go on"]);
    // Gone again, and back without it: it ended somewhere in there.
    d.now += 10_000;
    let dropped = d.now;
    d.drops();
    d.now += 30_000;
    d.back();
    d.closes_the_file();
    d.pass(30_000);
    let [r] = d.delivered()[..] else { panic!() };
    assert_eq!((r.ended_at, r.cut), (Some(dropped), true));
}

#[test]
fn a_phone_that_never_comes_back_ends_the_call_too() {
    let mut d = Desk::new(NJ);
    d.talks(1);
    d.now += 10_000;
    d.drops();
    d.pass(100_000);
    assert_eq!(d.view("call-1").state, "unknown");
    d.pass(60_000);
    let [r] = d.delivered()[..] else {
        panic!("still running")
    };
    assert_eq!((r.ended_at, r.cut), (Some(T + 10_000), true));
}

#[test]
fn a_crashed_recorder_goes_on_where_it_stopped() {
    let mut d = Desk::new(NJ);
    d.records(1);
    d.program(Event::Gone);
    let v = d.view("call-1");
    assert_eq!(
        (v.state, v.recording, v.problem),
        ("talking", false, None),
        "it's started again at once"
    );
    d.program(Event::Ready);
    assert_eq!(d.orders(), ["record", "go on"]);
    // It dies while closing: the next one closes it.
    d.gone(1);
    d.program(Event::Gone);
    d.program(Event::Ready);
    assert_eq!(d.orders()[2..], ["stop", "finish", "finish"]);
    d.closes_the_file();
    d.pass(30_000);
    assert!(d.delivered()[0].sound);
}

#[test]
fn it_never_claims_to_record_when_no_sound_comes() {
    let says = |d: &Desk| (d.view("call-1").recording, d.view("call-1").problem);
    let restarts = |d: &Desk| d.acts.iter().filter(|a| **a == Act::RestartProgram).count();
    // The recorder is there and says nothing: it's stuck, and starts anew. This call waits for a press.
    let mut d = Desk::new(NJ);
    d.records(1);
    d.pass(6_000);
    d.hears = false;
    d.pass(6_000);
    assert_eq!((says(&d), restarts(&d)), ((true, None), 0));
    d.pass(4_000);
    assert_eq!((says(&d), restarts(&d)), ((false, Some("sound")), 1));
    d.pass(60_000);
    assert_eq!((d.orders(), restarts(&d)), (vec!["record", "stop"], 1));
    d.hears = true;
    d.press("call-1", Click::Record).unwrap();
    assert_eq!((says(&d), d.orders()), ((true, None), vec!["record", "stop", "go on"]));
    // It isn't there at all.
    let mut d = Desk::new(NJ);
    d.program(Event::Gone);
    d.records(1);
    d.pass(4_000);
    assert_eq!(says(&d), (false, None), "a moment to start");
    d.pass(6_000);
    assert_eq!((says(&d), restarts(&d)), ((false, Some("sound")), 0));
    // It says itself that it can't.
    let mut d = Desk::new(NJ);
    d.records(1);
    d.program(Event::Error { id: Some(T) });
    assert_eq!(says(&d), (false, Some("sound")));
    d.pass(12_000);
    assert_eq!(d.orders(), ["record"]);
    d.press("call-1", Click::Record).unwrap();
    assert_eq!(d.orders(), ["record", "go on"]);
}

#[test]
fn calls_of_other_apps_show_and_are_never_recorded() {
    let mut d = Desk::new(NJ);
    d.add(1, Category::ActiveCall, "com.apple.facetime", "Dana Miller");
    let v = d.view("call-1");
    assert_eq!(
        (v.other_app.as_deref(), v.state),
        (Some("com.apple.facetime"), "talking")
    );
    assert_eq!(live_body(&v), None, "and the CRM isn't told");
    assert_eq!(d.press("call-1", Click::Record), Err(NO_CALL));
    d.gone(1);
    d.pass(30_000);
    assert!(d.orders().is_empty() && d.delivered().is_empty());
}

#[test]
fn the_crms_wishes_are_presses_on_the_call_it_means() {
    let mut d = Desk::new(NJ);
    d.rings(5);
    let want = |d: &mut Desk, w: Option<&str>| {
        let acts = d.engine.crm_wants(d.now, "call-1", w.map(str::to_string));
        d.take(acts.clone());
        acts
    };
    for too_soon in ["hang_up", "mute", "sound_to_laptop", "dont_record"] {
        assert!(want(&mut d, Some(too_soon)).is_empty(), "{too_soon}");
    }
    let id = || "w5".to_string();
    assert_eq!(
        want(&mut d, Some("record")),
        [Act::Line(LineOrder::Answer { id: id() })],
        "answered, and recorded as soon as it's here"
    );
    assert!(want(&mut d, Some("record")).is_empty(), "once");
    d.answered(5, 6);
    assert_eq!(d.orders(), ["record"]);
    assert!(
        want(&mut d, Some("dont_record")).is_empty(),
        "that's an answer to a question, not a stop"
    );
    assert_eq!(want(&mut d, Some("stop_recording")).len(), 1);
    for (wish, order) in [
        ("mute", LineOrder::Mute { id: id(), on: true }),
        ("unmute", LineOrder::Mute { id: id(), on: false }),
        ("sound_to_phone", LineOrder::Phone { id: id() }),
        ("sound_to_laptop", LineOrder::Here { id: id() }),
    ] {
        assert_eq!(want(&mut d, Some(wish)), [Act::Line(order)], "{wish}");
        assert!(want(&mut d, Some(wish)).is_empty(), "{wish} counts once");
    }
    // Too late for these: somebody is on it.
    for other in ["answer", "decline", "dial", "RECORD", ""] {
        assert!(want(&mut d, Some(other)).is_empty(), "{other}");
    }
    assert_eq!(
        want(&mut d, Some("hang_up")),
        [Act::Line(LineOrder::End { id: "w5".into() })]
    );
}

#[test]
fn a_wish_that_comes_back_undoes_nothing_you_did_since() {
    let mut d = Desk::new(NJ);
    d.rings(1);
    d.answered(1, 2);
    let want = |d: &mut Desk, w: Option<&str>| {
        let acts = d.engine.crm_wants(d.now, "call-1", w.map(str::to_string));
        d.take(acts.clone());
        acts
    };
    want(&mut d, Some("record"));
    want(&mut d, Some("mute"));
    d.on_line(1, LineCallState::Talking);
    want(&mut d, Some("record"));
    assert_eq!(d.orders(), ["record"], "one recording, once");
    // Stopped, and unmuted, in Pickup. The CRM says both again, with something else in between.
    d.press("call-1", Click::Stop).unwrap();
    d.press("call-1", Click::Mute(false)).unwrap();
    let sent = d.to_line().len();
    for old in ["mute", "record", "sound_to_laptop", "record", "mute", "record"] {
        let acts = want(&mut d, Some(old));
        assert!(old == "sound_to_laptop" || acts.is_empty(), "{old}: {acts:?}");
    }
    assert_eq!(d.orders(), ["record", "stop"]);
    assert!(d.to_line().len() <= sent + 1, "only the sound");
    // It has nothing left to say. Then a press there is a new one.
    want(&mut d, None);
    want(&mut d, Some("record"));
    assert_eq!(d.orders(), ["record", "stop", "go on"]);
    // Taking it back and forth in the CRM counts each time.
    for (wish, on) in [("unmute", false), ("mute", true), ("unmute", false)] {
        let id = "w1".to_string();
        assert_eq!(want(&mut d, Some(wish)), [Act::Line(LineOrder::Mute { id, on })]);
    }
}

#[test]
fn the_crm_answers_and_declines_only_a_call_that_rings() {
    let wish = |d: &mut Desk, w: &str| d.engine.crm_wants(d.now, "call-1", Some(w.into()));
    let id = || "w1".to_string();
    let mut d = Desk::new(NJ);
    d.rings(1);
    assert_eq!(wish(&mut d, "decline"), [Act::Line(LineOrder::Decline { id: id() })]);
    let mut d = Desk::new(NJ);
    d.rings(1);
    assert_eq!(wish(&mut d, "answer"), [Act::Line(LineOrder::Answer { id: id() })]);
    d.answered(1, 2);
    assert!(d.orders().is_empty(), "answering isn't recording");
    // Taken on the iPhone a moment before: a late press on the CRM's page doesn't end it.
    for late in ["decline", "answer"] {
        let mut d = Desk::new(NJ);
        d.rings(1);
        d.answered(1, 2);
        assert!(wish(&mut d, late).is_empty(), "{late}");
        let mut d = Desk::new(NJ);
        d.rings(1);
        d.phone.removed(1);
        d.phone.added(2, Category::ActiveCall, d.now);
        d.on_line(1, LineCallState::Talking);
        assert!(wish(&mut d, late).is_empty(), "{late}, by the line alone");
    }
    // Without the line it's the notification's own button, and there's nothing to record.
    let mut d = Desk::without_a_line(NJ);
    d.rings(1);
    assert_eq!(wish(&mut d, "decline"), [Act::Ring { uid: 1, answer: false }]);
}

#[test]
fn it_asks_once_whether_to_record_and_no_answer_is_no() {
    let mut d = Desk::new(NJ);
    d.rings(1);
    d.pass(6_000);
    assert!(!d.view("call-1").asks, "not while it rings");
    d.answered(1, 2);
    let body = live_body(&d.view("call-1")).unwrap();
    assert!(d.view("call-1").asks);
    assert_eq!(
        (&body["asks_to_record"], &body["muted"], &body["sound_on"]),
        (&json!(true), &json!(false), &json!("laptop"))
    );
    d.pass(18_000);
    assert!(d.view("call-1").asks);
    d.pass(4_000);
    assert!(!d.view("call-1").asks, "left alone it goes away");
    d.pass(60_000);
    assert!(d.orders().is_empty() && !d.view("call-1").asks, "and that's not a yes");
    d.press("call-1", Click::Record).unwrap();
    assert_eq!(d.orders(), ["record"], "the button is still there");

    // Either place answers for both.
    let asked = || {
        let mut d = Desk::new(NJ);
        d.talks(1);
        assert!(d.view("call-1").asks);
        d
    };
    let mut d = asked();
    d.wish("call-1", Some("dont_record"));
    d.pass(30_000);
    assert!(!d.view("call-1").asks && d.orders().is_empty());
    let mut d = asked();
    d.press("call-1", Click::Stop).unwrap();
    d.pass(30_000);
    assert!(!d.view("call-1").asks && d.orders().is_empty());
    assert!(!d.view("call-1").armed);
    let mut d = asked();
    d.wish("call-1", Some("record"));
    assert!(!d.view("call-1").asks && d.view("call-1").recording);
    d.wish("call-1", Some("dont_record"));
    assert!(d.view("call-1").recording, "too late: Record was pressed");
}

#[test]
fn it_asks_only_where_a_yes_could_work() {
    // Somebody the CRM doesn't know.
    let mut d = Desk::new(NJ);
    d.found = Some(Ok(None));
    d.talks(1);
    assert!(!d.view("call-1").asks);
    // Record was pressed while it rang.
    let mut d = Desk::new(NJ);
    d.rings(1);
    d.answers(1, true);
    d.answered(1, 2);
    d.press("call-1", Click::Stop).unwrap();
    d.pass(6_000);
    assert!(!d.view("call-1").asks);
    // Without the line, nobody can tell whether they answered.
    let mut d = Desk::without_a_line(NJ);
    d.talks(1);
    assert!(!d.view("call-1").asks);
    // Its end is the question's end.
    let mut d = Desk::new(NJ);
    d.talks(1);
    d.on_line(1, LineCallState::Ended);
    assert!(!d.view("call-1").asks);
}

fn from_the_crm(laptop: bool) -> Asked {
    Asked {
        number: NJ.into(),
        name: Some("Dana Reyes".into()),
        place: Some("Riverside Bar".into()),
        laptop,
    }
}

#[test]
fn a_call_from_the_crm_is_one_call_and_plays_where_it_was_asked_to() {
    for laptop in [true, false] {
        let mut d = Desk::new(NJ);
        d.found = Some(Ok(None));
        let acts = d.engine.dials(d.now, &from_the_crm(laptop), true);
        d.take(acts);
        let v = d.view("call-1");
        assert_eq!((v.state, v.outgoing, v.number.as_deref()), ("dialing", true, Some(NJ)));
        assert_eq!(
            live_body(&v).unwrap()["state"],
            "dialing",
            "the CRM hears of it at once"
        );
        d.pass(2_000);
        // The line has it, on the other side of where it should be.
        let call = |d: &mut Desk, state, here| {
            d.call("w1", state, |c| {
                c.direction = Some(Way::Out);
                c.number = Some(NJ.into());
                c.here = here;
            });
        };
        let id = || "w1".to_string();
        let order = match laptop {
            true => LineOrder::Here { id: id() },
            false => LineOrder::Phone { id: id() },
        };
        assert_eq!(d.view("call-1").here, Some(laptop), "it says where it will play");
        call(&mut d, LineCallState::Dialing, !laptop);
        assert_eq!(d.view("call-1").here, Some(laptop), "and doesn't jump there and back");
        assert_eq!(d.calls().len(), 1, "the same call");
        assert_eq!(d.to_line(), [order], "as soon as there's a call");
        // The iPhone says it's going on while their phone still rings.
        d.add(1, Category::ActiveCall, PHONE_APP, "Dana M.");
        call(&mut d, LineCallState::Dialing, laptop);
        d.pass(8_000);
        assert_eq!((d.calls().len(), d.view("call-1").state), (1, "dialing"));
        assert!(!d.view("call-1").asks, "nobody is on it yet");
        call(&mut d, LineCallState::Talking, laptop);
        assert_eq!(d.to_line().len(), 1, "and it stays there");
        assert!(d.view("call-1").asks, "although the lookup doesn't know the number");
        d.press("call-1", Click::Record).unwrap();
        assert_eq!(
            d.to_line().len(),
            if laptop { 1 } else { 2 },
            "Record brings it here from anywhere"
        );
    }
}

#[test]
fn end_pressed_right_after_dialing_hangs_up_as_soon_as_there_is_a_call() {
    let id = || "w1".to_string();
    // The line has it later than it would wait for one that isn't hung up.
    for wait in [0, 2_000, 14_000] {
        let mut d = Desk::new(NJ);
        let acts = d.engine.dials(d.now, &from_the_crm(true), true);
        d.take(acts);
        d.press("call-1", Click::End).unwrap();
        assert!(d.view("call-1").ending, "the button shows it was pressed");
        d.pass(wait);
        assert!(d.to_line().is_empty());
        d.call("w1", LineCallState::Dialing, |c| c.direction = Some(Way::Out));
        assert_eq!(
            d.to_line(),
            [LineOrder::End { id: id() }],
            "and nothing plays here first"
        );
        assert!(!d.view("call-1").ending);
        d.pass(2_000);
        assert_eq!(d.to_line().len(), 1, "once");
        assert_eq!(d.calls().len(), 1);
    }
    // Only the iPhone tells of it.
    let mut d = Desk::new(NJ);
    let acts = d.engine.dials(d.now, &from_the_crm(true), true);
    d.take(acts);
    let acts = d.engine.crm_wants(d.now, "call-1", Some("hang_up".into()));
    d.take(acts);
    d.add(1, Category::ActiveCall, PHONE_APP, "Dana M.");
    d.pass(12_000);
    assert!(d.acts.contains(&Act::End { uid: 1 }), "pressed in the CRM");
    // It never came. Then there's nothing to say: it was to end anyway.
    let mut d = Desk::new(NJ);
    let acts = d.engine.dials(d.now, &from_the_crm(true), true);
    d.take(acts);
    d.press("call-1", Click::End).unwrap();
    d.pass(30_000);
    assert_eq!(live_body(&d.view("call-1")).unwrap()["state"], "ended");
    assert!(!d.acts.iter().any(|a| matches!(a, Act::DidntCall(_))));
}

#[test]
fn a_call_from_the_crm_that_never_starts_is_over_and_never_handed_over() {
    // The line said yes, and there's no call.
    let mut d = Desk::new(NJ);
    let acts = d.engine.dials(d.now, &from_the_crm(true), true);
    d.take(acts);
    d.pass(8_000);
    assert_eq!(d.view("call-1").state, "dialing");
    d.pass(2_000);
    assert!(d.acts.contains(&Act::DidntCall(d.view("call-1").name)));
    assert!(d.view("call-1").name.is_some());
    assert_eq!(
        live_body(&d.view("call-1")).unwrap()["state"],
        "ended",
        "the CRM is told"
    );
    d.pass(30_000);
    assert!(d.calls().is_empty() && d.delivered().is_empty());
    // The line said no, and one that wasn't even tried.
    for goes in [true, false] {
        let mut d = Desk::new(NJ);
        let acts = d.engine.dials(d.now, &from_the_crm(true), goes);
        d.take(acts);
        let acts = d.engine.didnt_dial(d.now);
        d.take(acts);
        let body = live_body(&d.view("call-1")).unwrap();
        assert_eq!((&body["state"], &body["direction"]), (&json!("ended"), &json!("out")));
        assert!(!d.engine.busy());
        d.pass(4_000);
        assert!(d.calls().is_empty() && d.delivered().is_empty() && d.to_line().is_empty());
    }
}

/// The CRM repeats a wish in every answer until it sees it happen, for up to 10 seconds.
#[test]
fn a_repeated_wish_counts_once_and_never_undoes_your_press() {
    let mut d = Desk::new(NJ);
    d.records(5);
    let again = |d: &mut Desk, want: &str| {
        for _ in 0..5 {
            d.now += 2_000;
            d.program(Event::Levels {
                id: T,
                me: 0.1,
                them: None,
                me_seconds: None,
                them_seconds: None,
            });
            d.wish("call-1", Some(want));
        }
    };
    d.wish("call-1", Some("stop_recording"));
    d.press("call-1", Click::Record).unwrap();
    again(&mut d, "stop_recording");
    assert_eq!(d.orders(), ["record", "stop", "go on"]);
    assert!(d.view("call-1").recording);
    d.press("call-1", Click::Stop).unwrap();
    d.wish("call-1", None);
    d.wish("call-1", Some("record"));
    d.press("call-1", Click::Stop).unwrap();
    again(&mut d, "record");
    assert_eq!(d.orders()[3..], ["stop", "go on", "stop"]);
    d.wish("call-1", None);
    again(&mut d, "hang_up");
    // The first is the call going back to the iPhone, which had put it here.
    assert_eq!(d.to_line()[1..], [LineOrder::End { id: "w5".into() }], "once");
    // The same wish, made again after the first was done, is a new one.
    d.wish("call-1", None);
    d.wish("call-1", Some("record"));
    assert_eq!(d.orders().last(), Some(&"go on"));
}

#[test]
fn without_a_crm_nothing_is_recorded_or_said_about_it() {
    let mut d = Desk::new(NJ);
    d.set(Settings { crm: None, ..all_on() });
    d.rings(1);
    d.answers(1, true);
    d.answered(1, 2);
    d.pass(12_000);
    let v = d.view("call-1");
    assert_eq!(
        (v.state, v.recording, v.armed, v.problem, v.here),
        ("talking", false, false, None, Some(true)),
        "the call itself works"
    );
    assert!(!d.engine.status(d.now).crm);
    assert!(!d.engine.recorder_needed(), "so it doesn't even run");
    assert_eq!(d.press("call-1", Click::Record), Err(NO_CRM));
    d.wish("call-1", Some("record"));
    d.press("call-1", Click::Mute(true)).unwrap();
    d.press("call-1", Click::End).unwrap();
    d.ends(2, 1);
    d.pass(30_000);
    assert!(d.orders().is_empty() && d.delivered().is_empty());
    assert!(
        !d.acts.iter().any(|a| matches!(a, Act::Save(_))),
        "nothing is even written down"
    );
    assert!(d.calls().is_empty(), "nothing left to say");
}

#[test]
fn disconnecting_the_crm_stops_a_recording_and_keeps_what_is_there() {
    let mut d = Desk::new(NJ);
    d.records(1);
    d.set(Settings { crm: None, ..all_on() });
    assert_eq!(d.orders(), ["record", "stop"]);
    d.gone(1);
    assert!(d.engine.recorder_needed(), "to close the file");
    d.closes_the_file();
    d.pass(30_000);
    assert!(d.delivered()[0].sound);
}

#[test]
fn the_crm_can_read_along_only_from_the_first_sound_to_the_end() {
    let path = |d: &Desk| live_body(&d.view("call-1")).unwrap()["sound_so_far"].clone();
    let mut d = Desk::new(PA);
    d.rings(1);
    assert_eq!(path(&d), Value::Null);
    d.answered(1, 2);
    assert_eq!(path(&d), Value::Null, "Record wasn't pressed");
    d.press("call-1", Click::Record).unwrap();
    let file = Path::new("calls").join("call-1").join("sound.flac.part");
    assert_eq!(path(&d), file.to_string_lossy().as_ref());
    d.press("call-1", Click::Stop).unwrap();
    assert_eq!(path(&d), file.to_string_lossy().as_ref(), "also while it's paused");
    d.ends(2, 1);
    assert_eq!(path(&d), Value::Null);
    // Pickup's own page has no use for it.
    assert!(!serde_json::to_string(&d.engine.status(d.now))
        .unwrap()
        .contains("sound.flac"));
}

#[test]
fn a_line_that_keeps_connecting_says_so_after_a_minute() {
    let stuck = |d: &Desk| d.engine.status(d.now).line_stuck;
    let mut d = Desk::without_a_line(NJ);
    d.line_is(LineState::Connecting);
    d.pass(58_000);
    assert!(!stuck(&d));
    d.pass(4_000);
    assert!(stuck(&d));
    d.line_is(LineState::Ready);
    assert!(!stuck(&d));
    // Without the iPhone there it can only wait.
    let mut d = Desk::without_a_line(NJ);
    d.near = false;
    d.line_is(LineState::Connecting);
    d.pass(120_000);
    assert!(!stuck(&d));
    d.near = true;
    d.pass(30_000);
    assert!(!stuck(&d), "counted from when it came");
}

#[test]
fn a_name_gives_each_of_its_numbers_once() {
    let by_name = || {
        ["+12015550142", "2015550142", "dana@example.com", "+12125550142"]
            .map(String::from)
            .into_iter()
    };
    assert_eq!(numbers("Dana Miller", by_name()), ["+12015550142", "+12125550142"]);
    // A number as the title is the number, whatever the contacts say.
    assert_eq!(
        numbers("\u{202A}+1 (201) 555-0142\u{202C}", by_name()),
        ["+12015550142"]
    );
    assert!(numbers("Unknown", std::iter::empty()).is_empty());
    assert!(numbers("", std::iter::empty()).is_empty());
}

#[test]
fn the_line_knows_when_they_answered_and_the_iphone_does_not() {
    // Without the line a call out counts as talking from the start. Nothing is made up about when.
    let mut d = Desk::without_a_line(NJ);
    d.talks(1);
    let v = d.view("call-1");
    assert_eq!(
        (v.state, v.outgoing, v.connected_at, v.here),
        ("talking", true, None, None)
    );
    assert_eq!(live_body(&v).unwrap()["connected_at"], Value::Null);
    assert!(
        !v.recording && v.problem.is_none(),
        "no sound without the line, and that's no fault"
    );
    // One that rang while Bluetooth was down, and is going on now: nobody saw when.
    let mut d = Desk::without_a_line(NJ);
    d.rings(1);
    d.drops();
    d.now += 9_000;
    d.talks(2);
    d.back();
    let v = d.view("call-1");
    assert_eq!(
        (d.calls().len(), v.state, v.outgoing, v.connected_at),
        (1, "talking", false, None)
    );
    // With it: dialing, and then talking.
    let mut d = Desk::new(NJ);
    d.call("w1", LineCallState::Dialing, |c| c.direction = Some(Way::Out));
    d.now += 1_000;
    d.add(1, Category::ActiveCall, PHONE_APP, "Dana Miller");
    let v = d.view("call-1");
    assert_eq!((d.calls().len(), v.state, v.connected_at), (1, "dialing", None));
    assert!(d.orders().is_empty(), "nothing is recorded before they answer");
    d.now += 11_000;
    d.on_line(1, LineCallState::Talking);
    d.now += 5_000;
    d.press("call-1", Click::Record).unwrap();
    d.on_line(1, LineCallState::Held);
    d.on_line(1, LineCallState::Talking);
    assert_eq!(d.view("call-1").connected_at, Some(T + 12_000), "the first time only");
    assert_eq!(d.orders(), ["record", "stop", "go on"], "not while it's on hold");
}

#[test]
fn both_tell_of_one_call_in_any_order() {
    type Step = fn(&mut Desk);
    let phone: Step = |d| d.add(1, Category::ActiveCall, PHONE_APP, "Dana Miller");
    let line: Step = |d| {
        d.call("a", LineCallState::Talking, |c| {
            c.direction = Some(Way::Out);
            c.number = Some(NJ.into());
        })
    };
    for steps in [[phone, line], [line, phone]] {
        let mut d = Desk::new(PA);
        steps[0](&mut d);
        d.now += 1_500;
        steps[1](&mut d);
        d.pass(10_000);
        let v = d.view("call-1");
        assert_eq!((d.calls().len(), v.number.as_deref(), v.outgoing), (1, Some(NJ), true));
        assert_eq!(v.name.as_deref(), Some("Dana Whitlock"));
        // Over once, whoever says so first.
        d.call("a", LineCallState::Ended, |_| {});
        d.pass(2_000);
        d.phone.removed(1);
        d.look();
        d.pass(12_000);
        assert_eq!(d.calls().len(), 1);
        assert_eq!(d.delivered().len(), 1, "nothing left to wait for");
    }
    // Incoming, with the iPhone's two notifications.
    let mut d = Desk::new(NJ);
    d.call("a", LineCallState::Ringing, |c| c.direction = Some(Way::In));
    d.add(1, Category::IncomingCall, PHONE_APP, "Dana Miller");
    d.call("a", LineCallState::Talking, |_| {});
    d.add(2, Category::ActiveCall, PHONE_APP, "Dana Miller");
    d.phone.removed(1);
    d.look();
    d.pass(10_000);
    assert_eq!((d.calls().len(), d.view("call-1").outgoing), (1, false));
}

#[test]
fn two_calls_on_the_line_stay_two() {
    let mut d = Desk::new(NJ);
    d.found = Some(Ok(None));
    d.numbers = vec![];
    d.add(1, Category::ActiveCall, PHONE_APP, "(201) 555-0142");
    d.add(2, Category::IncomingCall, PHONE_APP, "(215) 555-0142");
    d.call("b", LineCallState::Ringing, |c| c.number = Some(PA.into()));
    d.call("a", LineCallState::Talking, |c| c.number = Some(NJ.into()));
    d.pass(10_000);
    let calls: Vec<_> = d.calls().into_iter().map(|c| (c.state, c.number.unwrap())).collect();
    assert_eq!(calls.len(), 2);
    assert!(
        calls.contains(&("talking", NJ.into())) && calls.contains(&("ringing", PA.into())),
        "{calls:?}"
    );
    // You take the second one: the first is on hold, and which is heard is known.
    d.call("a", LineCallState::Held, |c| c.number = Some(NJ.into()));
    d.call("b", LineCallState::Talking, |c| c.number = Some(PA.into()));
    let held = d.calls().into_iter().find(|c| c.state == "held").unwrap();
    assert_eq!(held.number.as_deref(), Some(NJ));
    assert_eq!(live_body(&held).unwrap()["state"], "talking", "the CRM knows no hold");
}

#[test]
fn a_call_the_line_never_tells_of_still_shows() {
    let mut d = Desk::new(NJ);
    d.add(1, Category::ActiveCall, PHONE_APP, "Dana Miller");
    assert!(d.calls().is_empty(), "the line gets a moment");
    d.pass(4_000);
    assert_eq!((d.calls().len(), d.view("call-1").state), (1, "talking"));
    // And if it does tell of it later, it's that one.
    d.on_line(1, LineCallState::Talking);
    assert_eq!((d.calls().len(), d.view("call-1").here), (1, Some(true)));
}

#[test]
fn a_line_that_drops_ends_no_call() {
    let mut d = Desk::new(NJ);
    d.records(1);
    // The program loses the line: it says so, and "ended" for every call it had.
    d.line_is(LineState::Connecting);
    d.on_line(1, LineCallState::Ended);
    let v = d.view("call-1");
    assert_eq!(
        (v.state, v.here, v.recording),
        ("talking", None, false),
        "the iPhone still says so"
    );
    assert_eq!(d.orders(), ["record", "stop"]);
    d.line_is(LineState::Ready);
    d.on_line(1, LineCallState::Talking);
    assert_eq!((d.calls().len(), d.view("call-1").recording), (1, true));
    // The program itself crashes, and the call is over when the next one runs.
    d.says(LineEvent::Gone);
    d.gone(1);
    assert_eq!(d.view("call-1").state, "over");
    // With only the line to go by: unknown, and over once a new line doesn't have it.
    let mut d = Desk::new(NJ);
    d.on_line(1, LineCallState::Talking);
    d.says(LineEvent::Gone);
    assert_eq!(d.view("call-1").state, "unknown");
    let lost = d.now;
    d.now += 20_000;
    d.line_is(LineState::Ready);
    d.pass(2_000);
    assert_eq!(d.view("call-1").state, "unknown", "it gets a moment to say so");
    d.pass(4_000);
    let after = d.view("call-1").after.expect("over");
    assert_eq!(after.ended_at, lost);
}

#[test]
fn a_call_stays_on_the_iphone_unless_you_ask_for_it_here() {
    let id = || "a".to_string();
    let (to_pc, to_phone) = (|| LineOrder::Here { id: id() }, || LineOrder::Phone { id: id() });
    let sound = |d: &mut Desk, state, here| d.call("a", state, |c| c.here = here);
    use LineCallState::{Dialing, Held, Ringing, Talking};

    // Dialed or answered on the iPhone.
    let mut d = Desk::new(NJ);
    for state in [Dialing, Talking, Held, Talking] {
        sound(&mut d, state, false);
        d.pass(5_000);
    }
    assert!(d.to_line().is_empty());
    // Your own button, both ways.
    d.press("call-1", Click::Here(true)).unwrap();
    sound(&mut d, Talking, true);
    d.pass(5_000);
    d.press("call-1", Click::Here(false)).unwrap();
    assert_eq!(d.to_line(), [to_pc(), to_phone()]);

    // The iPhone puts it here by itself, when it's dialed and again when they answer: back, once each time.
    let mut d = Desk::new(NJ);
    sound(&mut d, Dialing, true);
    sound(&mut d, Dialing, true);
    assert_eq!(d.to_line(), [to_phone()]);
    sound(&mut d, Dialing, false);
    d.pass(8_000);
    sound(&mut d, Talking, false);
    d.now += 700;
    sound(&mut d, Talking, true);
    assert_eq!(d.to_line(), [to_phone(), to_phone()]);
    sound(&mut d, Talking, false);
    // Later than that you chose this PC on the iPhone. It stays, whatever comes.
    d.pass(5_000);
    for (state, here) in [(Talking, true), (Held, true), (Talking, false), (Talking, true)] {
        sound(&mut d, state, here);
    }
    assert_eq!(d.to_line().len(), 2);

    // Chosen there while it still rang at theirs: it stays when they answer.
    let mut d = Desk::new(NJ);
    sound(&mut d, Dialing, false);
    d.pass(5_000);
    sound(&mut d, Dialing, true);
    sound(&mut d, Talking, true);
    assert!(d.to_line().is_empty());

    // Out of reach and back during a call: the iPhone puts it here again.
    let mut d = Desk::new(NJ);
    sound(&mut d, Talking, false);
    d.pass(30_000);
    d.line_is(LineState::Connecting);
    d.pass(2_000);
    d.line_is(LineState::Ready);
    sound(&mut d, Talking, true);
    assert_eq!(d.to_line(), [to_phone()]);

    // Answer on this PC asks for it here. On the iPhone it doesn't, and its ringing here is no call yet.
    for answer in [true, false] {
        let mut d = Desk::new(NJ);
        d.add(1, Category::IncomingCall, PHONE_APP, "Dana Miller");
        sound(&mut d, Ringing, true);
        if answer {
            assert_eq!(
                d.engine.ring_uid(d.now, 1, true, false),
                Some(LineOrder::Answer { id: id() })
            );
        }
        assert!(d.to_line().is_empty());
        sound(&mut d, Talking, !answer);
        assert_eq!(d.to_line(), [if answer { to_pc() } else { to_phone() }]);
    }
}

#[test]
fn it_records_only_while_the_call_is_here_and_not_what_you_say_muted() {
    let mut d = Desk::new(NJ);
    d.add(1, Category::ActiveCall, PHONE_APP, "Dana Miller");
    let say = |d: &mut Desk, here, muted| {
        d.call("a", LineCallState::Talking, |c| (c.here, c.muted) = (here, muted));
    };
    say(&mut d, false, false);
    let v = d.view("call-1");
    assert_eq!((v.here, v.recording, v.problem), (Some(false), false, None));
    say(&mut d, true, true);
    d.press("call-1", Click::Record).unwrap();
    assert_eq!(d.orders(), ["record", "mute"], "muted before it began");
    say(&mut d, true, false);
    say(&mut d, false, false);
    // Muted while it was away: told when it goes on, and only then.
    say(&mut d, false, true);
    say(&mut d, true, true);
    say(&mut d, true, true);
    assert_eq!(d.orders()[2..], ["unmute", "stop", "go on", "mute"]);
    assert_eq!((d.view("call-1").muted, d.view("call-1").recording), (true, true));
    // A new recorder starts unmuted.
    d.program(Event::Gone);
    d.program(Event::Ready);
    assert_eq!(d.orders()[6..], ["go on", "mute"]);
    d.press("call-1", Click::Mute(false)).unwrap();
    assert_eq!(
        d.to_line()[1..],
        [LineOrder::Mute {
            id: "a".into(),
            on: false
        }]
    );
}

#[test]
fn the_lines_number_needs_no_second_opinion() {
    // The contact has a number in New Jersey, but they call from Pennsylvania.
    let mut d = Desk::new(NJ);
    d.add(1, Category::IncomingCall, PHONE_APP, "Dana Miller");
    let from_pa = |c: &mut LineCall| {
        c.number = Some(PA.into());
        c.direction = Some(Way::In);
    };
    d.call("a", LineCallState::Ringing, from_pa);
    d.phone.removed(1);
    d.add(2, Category::ActiveCall, PHONE_APP, "Dana Miller");
    d.call("a", LineCallState::Talking, from_pa);
    let v = d.view("call-1");
    assert_eq!(v.number.as_deref(), Some(PA));
    // A hidden number stays one, though the iPhone shows "No Caller ID" as a name.
    let mut d = Desk::new(NJ);
    d.numbers = vec![];
    d.add(1, Category::ActiveCall, PHONE_APP, "No Caller ID");
    d.on_line(1, LineCallState::Talking);
    assert_eq!(d.view("call-1").number, None);
}

#[test]
fn a_card_takes_the_links_words_only_until_it_knows_better() {
    let card = |number: &str, known: Option<&str>| {
        let wanted = Wanted {
            number: number.into(),
            name: Some("Dana from the link".into()),
            place: Some("Some Bar".into()),
        };
        Card::new(wanted, known.map(String::from))
    };
    let from_link = card(PA, None);
    assert_eq!(
        (from_link.name.as_deref(), from_link.place.as_deref(), from_link.in_crm),
        (Some("Dana from the link"), Some("Some Bar"), None)
    );
    let mut card_pa = card(PA, Some("Dana Miller"));
    assert_eq!(card_pa.name.as_deref(), Some("Dana Miller"), "your contacts know");
    card_pa.found(Ok(Some(dana())));
    assert_eq!(
        (card_pa.name.as_deref(), card_pa.place.as_deref(), card_pa.in_crm),
        (Some("Dana Whitlock"), Some("Cedar Room"), Some(true))
    );
    let mut nj = card(NJ, None);
    nj.found(Err(()));
    assert_eq!((nj.name.as_deref(), nj.in_crm), (Some("Dana from the link"), None));
}

#[test]
fn a_call_without_a_recording_just_goes_with_its_note() {
    for note in ["", "Call back Tuesday"] {
        let mut d = Desk::new(NJ);
        d.talks(1);
        if !note.is_empty() {
            d.press("call-1", Click::Note(note.into())).unwrap();
        }
        d.gone(1);
        let after = d.view("call-1").after.unwrap();
        assert_eq!((after.talked, after.recorded, after.failed), (true, false, false));
        // On disk it's finished, so a restart of Pickup hands it over.
        assert!(d.acts.iter().any(|a| matches!(a, Act::Save(r) if r.ended_at.is_some())));
        d.pass(26_000);
        assert_eq!(d.delivered()[0].note, note);
        assert_eq!(d.press("call-1", Click::Note("Late".into())), Err(NO_CALL));
        // With the CRM closed nothing is said of a recording.
        d.engine.handed_over(d.now, "call-1", false, true);
        let after = d.view("call-1").after.unwrap();
        assert_eq!((after.recorded, after.failed, after.saved), (false, false, Some(false)));
    }
}

#[test]
fn it_says_what_became_of_a_call() {
    let mut d = Desk::new(NJ);
    d.records(1);
    d.press("call-1", Click::Stop).unwrap();
    d.gone(1);
    d.closes_the_file();
    d.pass(26_000);
    let after = |d: &Desk| d.view("call-1").after.unwrap();
    assert_eq!(
        (after(&d).recorded, after(&d).stopped, after(&d).saved),
        (true, true, None)
    );
    assert_eq!(
        live_body(&d.view("call-1")),
        None,
        "nothing live after the finished call"
    );
    // The CRM is closed: it says so for as long as that is.
    d.engine.handed_over(d.now, "call-1", false, true);
    d.pass(3_600_000);
    assert_eq!((after(&d).recorded, after(&d).saved), (true, Some(false)));
    assert_eq!(d.delivered().len(), 1, "and it isn't finished twice");
    d.engine.handed_over(d.now, "call-1", true, true);
    d.pass(30_000);
    assert_eq!(after(&d).saved, Some(true));
    d.engine.handed_over(d.now, "call-1", true, false);
    assert!(after(&d).failed, "its recording never got there");
    d.pass(62_000);
    assert!(d.engine.status(d.now).calls.is_empty());
}

#[test]
fn end_call_ends_the_one_going_on() {
    let mut d = Desk::new(NJ);
    d.rings(1);
    assert_eq!(d.press("call-1", Click::End), Err(NO_CALL), "ringing has its own card");
    let decline = LineOrder::Decline { id: "w1".into() };
    assert_eq!(d.engine.ring_uid(T, 1, false, false), Some(decline));
    d.answered(1, 2);
    assert_eq!(d.engine.ring_uid(T, 1, false, false), None);
    d.press("call-1", Click::End).unwrap();
    assert_eq!(d.to_line()[1..], [LineOrder::End { id: "w1".into() }]);
    assert_eq!(
        d.engine.on_iphone("w1", true),
        Some(2),
        "whose button is there if the line fails"
    );
    assert_eq!(d.view("call-1").state, "talking", "until it's said to be over");
    // Without a line, that button at once. And nothing that needs the line.
    let mut d = Desk::without_a_line(NJ);
    d.rings(1);
    assert_eq!(d.engine.ring_uid(T, 1, true, false), None);
    d.answered(1, 2);
    d.press("call-1", Click::End).unwrap();
    assert_eq!(d.acts.last(), Some(&Act::End { uid: 2 }));
    for click in [Click::Here(true), Click::Mute(true)] {
        assert_eq!(d.press("call-1", click), Err(NO_LINE));
    }
}

/// A press about a call comes from Pickup's own window and nowhere else: not from another window, and
/// not from an AI tool, the `pickup` command or the browser extension, which all go through the bridge.
#[test]
fn no_ai_tool_can_touch_a_call() {
    assert!(from_pickups_window("main").is_ok() && from_pickups_window("desktop").is_ok());
    assert!(from_the_main_window("main").is_ok() && from_the_main_window("desktop").is_err());
    for other in ["live", "sign-in", "", "main2"] {
        assert!(from_pickups_window(other).is_err(), "{other}");
        assert!(from_the_main_window(other).is_err(), "{other}");
    }
    // Every command asks, one way or the other.
    let me = include_str!("mod.rs");
    let commands: Vec<&str> = me.split("#[tauri::command]").skip(1).collect();
    assert_eq!(commands.len(), 13);
    for c in commands {
        let c: String = c.split_whitespace().collect();
        assert!(
            c.contains("calls.click(&window,")
                || c.contains("from_pickups_window(window.label())?")
                || c.contains("from_the_main_window(window.label())?"),
            "{c}"
        );
        // The call window has the buttons of a call, and nothing else.
        let name = c.split("fncalls_").nth(1).unwrap().split('(').next().unwrap();
        let for_both = ["status", "record", "stop", "end", "here", "mute", "open_crm"];
        assert_eq!(!c.contains("from_the_main_window"), for_both.contains(&name), "{name}");
    }
    // So do the two ways in from today's buttons, before anything else. A link brings up a card, or has
    // Pickup ask the CRM.
    for (way_in, asks) in [
        ("pub async fn ring(", "from_pickups_window"),
        ("pub async fn dial(", "from_the_main_window"),
    ] {
        let body = me.split(way_in).nth(1).unwrap().split(" {\n").nth(1).unwrap();
        assert!(
            body.trim_start().starts_with(&format!("{asks}(window.label()).ok()?;")),
            "{way_in}"
        );
    }
    let link = me
        .split("pub fn opened_by_link(")
        .nth(1)
        .unwrap()
        .split("\n}\n")
        .next()
        .unwrap();
    assert_eq!(link.matches("Msg::").count(), 3);
    for only in ["Msg::Card(wanted)", "Msg::Request(Some(id))", "Msg::Request(None)"] {
        assert!(link.contains(only), "{only}");
    }
    // The bridge knows no such tool.
    for tool in [
        "record",
        "record_call",
        "start_recording",
        "stop_recording",
        "calls_record",
        "answer",
        "answer_call",
        "dial",
        "call",
        "place_call",
        "end_call",
        "hang_up",
        "calls_status",
        "calls_here",
        "calls_mute",
        "calls_card",
        "calls_settings",
        "calls_set",
        "calls_connect_crm",
        "calls_install",
        "calls_open_crm",
        "mute",
        "unmute",
        "decline",
        "decline_call",
        "move_call",
        "here",
        "phone",
        "open_link",
        "calls_not_now",
        "dont_record",
        "request",
        "sound_to_laptop",
        "sound_to_phone",
    ] {
        let call = serde_json::json!({"tool": tool, "uuid": "call-1", "number": NJ});
        assert!(
            serde_json::from_value::<tug_bridge::protocol::Call>(call).is_err(),
            "{tool}"
        );
    }
    // And nothing behind it reaches in here.
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    for dir in ["src/devtools", "crates/tug-cli/src", "crates/tug-bridge/src"] {
        for file in std::fs::read_dir(manifest.join(dir)).unwrap().flatten() {
            let text = std::fs::read_to_string(file.path()).unwrap_or_default();
            for word in [
                "calls::Calls",
                "crate::calls",
                "calls-now",
                "calls.on",
                "calls.record",
                "calls_set",
                "calls_install",
                "calls_connect_crm",
                "--install-calls",
                "EndCall",
                "calls_record",
                "calls_here",
                "calls_mute",
                "calls_card",
                "pickup-line",
                "opened_by_link",
                "RingingCall",
                "crm_wants",
                "pickup:call",
            ] {
                assert!(!text.contains(word), "{:?}: {word}", file.path());
            }
        }
    }
}

/// Through the real wiring: contacts, the made-up recorder as a child, the files on disk and a
/// made-up CRM.
#[test]
fn a_whole_call_through_the_real_wiring() {
    whole_call("card", false);
}

/// The same for a call the CRM asked for, with its sound here.
#[test]
fn a_whole_call_the_crm_asked_for() {
    whole_call("asked", true);
}

/// Pickup without a window, with Dana Miller in its contacts.
fn an_app() -> (tauri::App, Arc<Shared>) {
    let mut context = tauri::generate_context!();
    context.config_mut().app.windows.clear();
    let app = tauri::Builder::default().any_thread().build(context).unwrap();
    let store = Arc::new(Store::in_memory().unwrap());
    store
        .conn()
        .execute(
            "INSERT INTO contacts (address, name, match_key) VALUES (?1, 'Dana Miller', match_key(?1))",
            [NJ],
        )
        .unwrap();
    let shared = Arc::new(Shared::new(app.handle().clone(), store));
    (app, shared)
}

fn whole_call(name: &str, crm_asks: bool) {
    let (_app, shared) = an_app();
    let dir = crm::tests::temp(name);
    let at = Mutex::new("the start");
    let whole = async {
        let (crm, fake) = crm::tests::fake().await;
        let set = Settings {
            crm: Some(crm.address.clone()),
            ..all_on()
        };
        let for_crm = ForCrm::new(dir.clone(), None);
        let (ble, mut commands) = BleHandle::to_a_test();
        let (tx, rx) = mpsc::unbounded_channel();
        let (to_driver, from_line, press) = (tx.clone(), tx.clone(), tx.clone());
        let driver = Driver {
            shared: shared.clone(),
            ble,
            engine: Engine::new(dir.clone(), new_uuid),
            set: Settings::default(),
            program: Program::new(
                "the made-up recorder",
                || Some(program::tests::made_up()),
                move |line| match line {
                    None => to_driver.send(Msg::Program(Event::Gone)).is_ok(),
                    Some(line) => serde_json::from_str(line).map_or(true, |e| to_driver.send(Msg::Program(e)).is_ok()),
                },
            ),
            unclosed: false,
            paused: false,
            line: Program::new(
                "the made-up line",
                || Some(line::tests::made_up()),
                move |line| match line {
                    None => from_line.send(Msg::Line(LineEvent::Gone)).is_ok(),
                    Some(line) => serde_json::from_str(line).map_or(true, |e| from_line.send(Msg::Line(e)).is_ok()),
                },
            ),
            waiting: Vec::new(),
            card: None,
            requests: HashSet::new(),
            wanted: None,
            say: |_, who, why| lock(&SAID).push((who, why)),
            phone_seen: Some(Instant::now()),
            headset: || true,
            outbox: Outbox::new(dir.clone()),
            tx: tx.clone(),
            status: Arc::default(),
            for_crm: for_crm.clone(),
        };
        let status = driver.status.clone();
        tauri::async_runtime::spawn(tell_crm(driver.outbox.clone(), for_crm, tx));
        tauri::async_runtime::spawn(driver.run(rx));
        let until = async |what: &'static str, done: &dyn Fn() -> bool| {
            *lock(&at) = what;
            for _ in 0..600 {
                if done() {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            panic!("{what}: {:?}", lock(&status));
        };
        let put = |end: &str| {
            let fake = fake.lock().unwrap();
            let found = fake
                .got
                .iter()
                .rev()
                .find(|(p, _)| p.starts_with("PUT") && p.ends_with(end));
            found.map(|(_, body)| body.to_vec())
        };

        let ready = || {
            let s = lock(&status);
            s.line == LineState::Ready
        };
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(
            lock(&status).line,
            LineState::Off,
            "nothing runs until it's switched on"
        );
        press.send(Msg::Set(set)).unwrap();
        until("the line", &ready).await;
        let first = || lock(&status).calls.first().cloned();
        let going_on = || lock(&status).calls.iter().filter(|c| c.state != "over").count();
        let click = async |click: Click| {
            let (reply, said) = oneshot::channel();
            let uuid = first().unwrap().uuid;
            press.send(Msg::Click { uuid, click, reply }).unwrap();
            said.await.unwrap()
        };

        if crm_asks {
            // The CRM asked its own question: its link has an id, and that's looked up there.
            const KNOWN: &str = "7d3f1c52-8a5e-4a37-9d0c-2f6f4b1f9a10";
            const UNKNOWN: &str = "7d3f1c52-8a5e-4a37-9d0c-2f6f4b1f9a11";
            let asked = |id: &str| {
                let fake = fake.lock().unwrap();
                fake.got.iter().filter(|(p, _)| p.ends_with(id)).count()
            };
            let request = |id: Option<&str>| press.send(Msg::Request(id.map(String::from))).unwrap();
            let said = |who: Option<&str>, why: &str| lock(&SAID).contains(&(who.map(String::from), why));
            const LATER: &str = "7d3f1c52-8a5e-4a37-9d0c-2f6f4b1f9a12";
            const HEADSETS: &str = "7d3f1c52-8a5e-4a37-9d0c-2f6f4b1f9a13";
            fake.lock().unwrap().next = vec![
                (UNKNOWN, 404, r#"{"number": "+12015550142", "where": "laptop"}"#),
                (
                    HEADSETS,
                    200,
                    r#"{"number": "+12015550142", "name": "Dana Reyes", "where": "laptop"}"#,
                ),
                (
                    KNOWN,
                    200,
                    r#"{"number": "+12015550142", "name": "Dana Reyes", "where": "laptop"}"#,
                ),
                (
                    LATER,
                    200,
                    r#"{"number": "+12015550143", "name": "Marcus Bell", "where": "phone"}"#,
                ),
            ];
            request(Some(UNKNOWN));
            until("no such call", &|| said(None, NOT_THERE)).await;
            lock(&SAID).clear();
            request(None);
            until("no id", &|| said(None, NOT_THERE)).await;
            tokio::time::sleep(Duration::from_millis(500)).await;
            assert!(first().is_none(), "nobody is called");
            // It should play here, and a headset keeps it on the iPhone: said before anybody is called.
            let plays = |can_play_here| {
                let state = LineState::Ready;
                press.send(Msg::Line(LineEvent::Line { state, can_play_here })).unwrap();
            };
            plays(false);
            request(Some(HEADSETS));
            until("a headset", &|| said(Some("Dana Reyes"), HEADSET)).await;
            until("the CRM knows why", &|| {
                put("/live").is_some_and(|b| {
                    let b = serde_json::from_slice::<serde_json::Value>(&b).unwrap();
                    b["state"] == "ended" && b["reason"] == "headset"
                })
            })
            .await;
            assert_eq!(going_on(), 0, "nobody is called");
            until("it's gone from the list", &|| first().is_none()).await;
            plays(true);
            for _ in 0..3 {
                request(Some(KNOWN));
            }
            until("talking", &|| first().is_some_and(|c| c.state == "talking")).await;
            request(Some(KNOWN));
            request(Some(LATER));
            until("not over a call", &|| said(Some("Marcus Bell"), ON_A_CALL)).await;
            assert_eq!((asked(UNKNOWN), asked(KNOWN), asked(LATER)), (1, 1, 1));
            assert_eq!(going_on(), 1, "one id, one call");
        } else {
            // A link from the CRM, and a press on Call.
            let wanted = Wanted {
                number: NJ.into(),
                name: None,
                place: None,
            };
            press.send(Msg::Card(wanted)).unwrap();
            until("the card, with the CRM's answer", &|| {
                lock(&status)
                    .card
                    .as_ref()
                    .is_some_and(|c| c.name.as_deref() == Some("Dana Miller"))
            })
            .await;
            assert!(first().is_none(), "nobody is called by a link");
            let (reply, said) = oneshot::channel();
            press.send(Msg::CardPress { call: true, reply }).unwrap();
            *lock(&at) = "Call on the card";
            assert_eq!(said.await.unwrap(), Ok(()));
            until("talking", &|| first().is_some_and(|c| c.state == "talking")).await;
            assert!(lock(&status).card.is_none());
        }
        // The iPhone tells of it as well.
        shared.update_phone_calls(|p| p.trust(true) | p.added(4, Category::ActiveCall, now_ms()));
        shared.update_phone_calls(|p| p.details(4, PHONE_APP, "Dana Miller"));
        // Wherever its sound is, it's one press.
        click(Click::Record).await.unwrap();
        until("recording", &|| {
            first().is_some_and(|c| c.recording && c.levels.them == Some(0.25))
        })
        .await;
        assert_eq!(going_on(), 1);
        until("live", &|| {
            put("/live").is_some_and(|b| String::from_utf8_lossy(&b).contains("\"recording\":true"))
        })
        .await;

        // Every 2 s and when something changes, not one after the other.
        let updates = || {
            let fake = fake.lock().unwrap();
            fake.got.iter().filter(|(p, _)| p.ends_with("/live")).count()
        };
        let before = updates();
        tokio::time::sleep(Duration::from_secs(3)).await;
        let sent = updates() - before;
        assert!((1..=3).contains(&sent), "{sent} updates in 3 s");

        // The line refuses to end it (this one does so the first time): the iPhone's own button does it.
        fake.lock().unwrap().next = vec![("/live", 200, r#"{"want":"hang_up"}"#)];
        *lock(&at) = "the CRM's wish to hang up";
        let Some(Command::EndCall { uid: 4, reply }) = commands.recv().await else {
            panic!("hang up")
        };
        let _ = reply.send(Ok(()));
        *lock(&at) = "End call";
        assert_eq!(click(Click::End).await, Ok(()));
        until("over", &|| first().is_some_and(|c| c.state == "over")).await;
        shared.update_phone_calls(|p| p.removed(4));
        let uuid = first().unwrap().uuid;
        until("handed over", &|| put(&uuid).is_some()).await;
        assert_eq!(put("/sound").unwrap(), b"sound\n");
        let call: Value = serde_json::from_slice(&put(&uuid).unwrap()).unwrap();
        assert_eq!(
            (&call["recorded"], &call["number"], &call["answered"]),
            (&true.into(), &NJ.into(), &true.into())
        );
        until("let go", &|| {
            let after = lock(&status).calls[0].after.clone();
            !dir.join(&uuid).exists() && after.is_some_and(|a| a.saved == Some(true) && a.recorded)
        })
        .await;
    };
    let done = tauri::async_runtime::block_on(async { tokio::time::timeout(Duration::from_secs(50), whole).await });
    assert!(done.is_ok(), "stuck after: {}", lock(&at));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A CRM that runs as a program of its own, for as long as this lives.
struct Running(std::process::Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// One call through the real wiring and a CRM that's a program of its own: it rings, is answered and
/// recorded, the CRM closes in the middle, the call ends, and the CRM gets it all once it's back. `flac`
/// is what the made-up recorder hands in. `patient` waits until Pickup tries again by itself. `wishes` has
/// the CRM's own page ask for something, if it can. Answers with the call's id, and the CRM still running.
fn a_call_with(
    name: &str,
    address: &str,
    start: impl Fn() -> std::process::Command,
    flac: &Path,
    patient: bool,
    wishes: impl AsyncFn(&str, &str) -> bool,
) -> (String, Running) {
    let (_app, shared) = an_app();
    let dir = crm::tests::temp(name);
    let at = Mutex::new("the start");
    let start = || Running(start().spawn().unwrap());
    let whole = async {
        let running = start();
        let real = Crm::at(address).expect("on this PC");
        for _ in 0..100 {
            if real.is_there().await {
                break;
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        let Reached::Connected { name } = real.ping().await else {
            panic!("the CRM didn't start")
        };
        let set = Settings {
            crm: Some(address.into()),
            crm_name: name,
            ..all_on()
        };
        let for_crm = ForCrm::new(dir.clone(), set.crm.as_deref());
        let (ble, _commands) = BleHandle::to_a_test();
        let (tx, rx) = mpsc::unbounded_channel();
        let (to_driver, flac) = (tx.clone(), flac.to_path_buf());
        let mut driver = Driver {
            shared: shared.clone(),
            ble,
            engine: Engine::new(dir.clone(), new_uuid),
            set: set.clone(),
            program: Program::new(
                "the made-up recorder",
                move || {
                    let mut command = program::tests::made_up();
                    command.env("PICKUP_TEST_FLAC", &flac);
                    Some(command)
                },
                move |line| match line {
                    None => to_driver.send(Msg::Program(Event::Gone)).is_ok(),
                    Some(line) => serde_json::from_str(line).map_or(true, |e| to_driver.send(Msg::Program(e)).is_ok()),
                },
            ),
            unclosed: false,
            paused: false,
            // The test speaks for the line itself.
            line: Program::new("no line", || None, |_| true),
            waiting: Vec::new(),
            card: None,
            requests: HashSet::new(),
            wanted: None,
            say: |_, who, why| lock(&SAID).push((who, why)),
            phone_seen: None,
            headset: || false,
            outbox: Outbox::new(dir.clone()),
            tx: tx.clone(),
            status: Arc::default(),
            for_crm: for_crm.clone(),
        };
        driver.engine.set(now_ms(), set);
        let (status, outbox) = (driver.status.clone(), driver.outbox.clone());
        tauri::async_runtime::spawn(tell_crm(outbox.clone(), for_crm.clone(), tx.clone()));
        tauri::async_runtime::spawn(driver.run(rx));
        let first = || lock(&status).calls.first().cloned();
        let until = async |what: &'static str, done: &dyn Fn(View) -> bool| {
            *lock(&at) = what;
            for _ in 0..1_400 {
                if first().is_some_and(done) {
                    return first().unwrap().uuid;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            panic!("{what}: {:?}", lock(&status));
        };
        let click = async |click: Click| {
            let (reply, said) = oneshot::channel();
            let uuid = first().unwrap().uuid;
            tx.send(Msg::Click { uuid, click, reply }).unwrap();
            said.await.unwrap()
        };
        let line = |event| tx.send(Msg::Line(event)).unwrap();
        let call = |state| {
            line(LineEvent::Call(LineCall {
                id: "w1".into(),
                state,
                direction: Some(Way::In),
                number: Some(NJ.into()),
                name: None,
                here: state == LineCallState::Talking,
                muted: false,
            }))
        };

        line(LineEvent::Line {
            state: LineState::Ready,
            can_play_here: true,
        });
        call(LineCallState::Ringing);
        shared.update_phone_calls(|p| p.trust(true) | p.added(1, Category::IncomingCall, now_ms()));
        shared.update_phone_calls(|p| p.details(1, PHONE_APP, "Dana Miller"));
        until("ringing, and the CRM knows or doesn't", &|c| {
            c.state == "ringing" && c.in_crm.is_some()
        })
        .await;
        tokio::time::sleep(Duration::from_secs(3)).await;
        call(LineCallState::Talking);
        shared.update_phone_calls(|p| p.removed(1) | p.added(2, Category::ActiveCall, now_ms()));
        shared.update_phone_calls(|p| p.details(2, PHONE_APP, "Dana Miller"));
        until("talking", &|c| c.state == "talking").await;
        click(Click::Record).await.unwrap();
        let uuid = until("recording", &|c| c.recording && c.levels.them.is_some()).await;
        // The CRM hears of it before its page can want something.
        tokio::time::sleep(Duration::from_secs(3)).await;
        if wishes(&uuid, "stop_recording").await {
            until("the CRM's wish to stop recording", &|c| !c.recording).await;
            assert!(wishes(&uuid, "record").await);
            until("the CRM's wish to record", &|c| c.recording).await;
        }
        click(Click::Note("Wants a table for six".into())).await.unwrap();

        // It closes in the middle. The call goes on, and waits here once it's over.
        drop(running);
        tokio::time::sleep(Duration::from_secs(4)).await;
        assert!(
            first().unwrap().recording,
            "a closed CRM changes nothing about the call"
        );
        call(LineCallState::Ended);
        shared.update_phone_calls(|p| p.removed(2));
        until("the call waits", &|c| {
            c.after.is_some_and(|a| a.recorded && a.saved == Some(false))
        })
        .await;
        assert_eq!(outbox.waiting(|_| true), 1);
        let running = start();
        if !patient {
            while !real.is_there().await {
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
            for_crm.finished();
        }
        until("the CRM is back and has it", &|c| {
            c.after.is_some_and(|a| a.recorded && a.saved == Some(true))
        })
        .await;
        assert!(!dir.join(&uuid).exists(), "so Pickup's own copy is gone");
        assert_eq!(outbox.waiting(|_| true), 0);
        (uuid, running)
    };
    let done = tauri::async_runtime::block_on(async { tokio::time::timeout(Duration::from_secs(150), whole).await });
    let _ = std::fs::remove_dir_all(&dir);
    done.unwrap_or_else(|_| panic!("stuck after: {}", lock(&at)))
}

/// The CRM people start from: examples/local_crm.py, as it is. Skipped on a PC without Python.
#[test]
fn a_call_reaches_the_example_crm() {
    let python = || {
        let mut python = program::hidden(Path::new("python"));
        python.arg("-B").stdout(std::process::Stdio::null());
        python
    };
    if !python().arg("--version").status().is_ok_and(|s| s.success()) {
        return eprintln!("no Python here, so nothing was tested");
    }
    let folder = crm::tests::temp("example-crm");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("people.csv"), "(201) 555-0142,Dana Reyes,Riverside Bar\n").unwrap();
    let flac = folder.join("made-up.flac");
    std::fs::write(&flac, b"fLaC and the rest").unwrap();
    let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = free.local_addr().unwrap().port();
    drop(free);
    // On a port of its own: the usual one may be taken by a CRM somebody uses.
    let start = || {
        let mut python = python();
        python
            .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../examples"))
            .args(["-c", "import sys, pathlib, local_crm as c; c.CRM.folder = pathlib.Path(sys.argv[1]); c.ThreadingHTTPServer(('127.0.0.1', int(sys.argv[2])), c.CRM).serve_forever()"])
            .arg(&folder)
            .arg(port.to_string());
        python
    };
    let (uuid, running) = a_call_with(
        "example-call",
        &format!("http://127.0.0.1:{port}"),
        start,
        &flac,
        false,
        async |_: &str, _: &str| false,
    );
    drop(running);
    let calls = folder.join("calls");
    let call: Value = serde_json::from_slice(&std::fs::read(calls.join(format!("{uuid}.json"))).unwrap()).unwrap();
    assert_eq!(
        (&call["name"], &call["number"], &call["direction"], &call["answered"]),
        (&json!("Dana Reyes"), &json!(NJ), &json!("in"), &json!(true))
    );
    assert_eq!(
        (&call["recorded"], &call["note"]),
        (&json!(true), &json!("Wants a table for six"))
    );
    assert_eq!(
        std::fs::read(calls.join(format!("{uuid}.flac"))).unwrap(),
        std::fs::read(&flac).unwrap()
    );
    let _ = std::fs::remove_dir_all(&folder);
}

/// By hand, against a CRM that's on this PC: PICKUP_TEST_CRM is its address, PICKUP_TEST_CRM_START its
/// program and arguments with | between them, PICKUP_TEST_FLAC a recording. Only ever with a copy of its data.
/// The header its own page sends is in PICKUP_TEST_CRM_PAGE; then `/want` is pressed too.
#[test]
#[ignore = "needs a CRM"]
fn a_call_reaches_a_crm_on_this_pc() {
    let given = |name: &str| std::env::var(name).unwrap_or_else(|_| panic!("{name}"));
    let (address, flac) = (given("PICKUP_TEST_CRM"), PathBuf::from(given("PICKUP_TEST_FLAC")));
    let page = std::env::var("PICKUP_TEST_CRM_PAGE").ok();
    let start = || {
        let line = given("PICKUP_TEST_CRM_START");
        let mut parts = line.split('|');
        let mut command = program::hidden(Path::new(parts.next().unwrap()));
        command.args(parts).stdout(std::process::Stdio::null());
        command
    };
    let web = reqwest::Client::new();
    let wishes = async |uuid: &str, want: &str| {
        let Some(page) = &page else { return false };
        let ask = web
            .post(format!("{address}/api/calls/{uuid}/want"))
            .header(page, "1")
            .body(json!({ "want": want }).to_string());
        ask.send().await.unwrap().status().is_success()
    };
    let (uuid, _running) = a_call_with("a-crm", &address, start, &flac, true, wishes);
    let get = |path: String| {
        tauri::async_runtime::block_on(async {
            let answer = web.get(format!("{address}{path}")).send().await.unwrap();
            answer.bytes().await.unwrap()
        })
    };
    let calls: Value = serde_json::from_slice(&get("/api/calls".into())).unwrap();
    let mine = calls["calls"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == uuid.as_str());
    println!("{:#}", mine.expect("the CRM has the call"));
    println!(
        "the same sound: {}",
        get(format!("/api/calls/{uuid}/sound")) == std::fs::read(&flac).unwrap()
    );
}
