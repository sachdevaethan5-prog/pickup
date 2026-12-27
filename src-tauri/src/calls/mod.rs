//! Calls on this PC: Pickup knows who you're talking to, carries the iPhone's call here, records it when you
//! press Record and hands each call to your own CRM (docs/CRM.md). All of it is off until it's switched on
//! in Settings › Calls, and recording needs a CRM.
//!
//! - `settings` is what was chosen there, `trouble` why calls don't come here.
//! - `phone_calls` (outside this folder) says which calls the iPhone has right now.
//! - `engine` puts it together: pure, everything comes in with the time.
//! - `line` is the iPhone's phone line on this PC, which knows each call exactly and carries its sound.
//! - `link` is the CRM's way to ask for a call.
//! - `program` runs the line and the recorder, `helper` installs what the line needs.
//! - `crm` talks to the CRM and keeps what it hasn't got yet.
//! - This file connects them and has the commands of Pickup's window.
//!
//! Nothing here is offered to AI tools (`no_ai_tool_can_touch_a_call`).

mod crm;
mod engine;
mod helper;
mod line;
mod link;
#[cfg(debug_assertions)]
pub mod pretend;
mod program;
mod settings;
mod trouble;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::Value;
use tauri::{Emitter, Manager, State};
use tokio::sync::{mpsc, oneshot, Notify};
use windows::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, ASFW_ANY};

use crate::ble::{BleHandle, Command};
use crate::map::address::normalize;
use crate::map::calls::CallDirection;
use crate::state::{now_ms, ConnectionState, Shared};
use crate::store::{match_key, name_key, Store};
use rusqlite::OptionalExtension;

use crm::{live_body, Crm, Outbox, Reached};
use engine::{Act, Click, Engine, Found, Recent, Status, View};
use line::{LineEvent, LineOrder};
use link::{Asked, Link, Wanted};
use program::{Event, Order, Program};
use settings::{Change, Settings};
use trouble::Trouble;

pub use helper::run_step as run_install_step;

/// The event with `Status`, for the window.
const EVENT: &str = "calls-now";
/// Windows' box got a yes, and the helper is being installed.
const INSTALLING: &str = "calls-installing";
/// How often a running call is looked at and told to the CRM.
const TICK: Duration = Duration::from_secs(2);
/// How often finished calls that wait are tried again.
const RETRY: Duration = Duration::from_secs(60);

/// Somebody is at this PC who used its mouse or keyboard within this time.
pub const HERE_WITHIN: Duration = Duration::from_secs(2 * 60);
/// The pop-up about a call that wasn't made. No notification has this id.
const NOTE_ID: i64 = -2;
/// How long the phone line may take to answer an order.
const ANSWERS_WITHIN: Duration = Duration::from_secs(10);
/// How long the iPhone may be gone before the line is closed.
const PHONE_AWAY: Duration = Duration::from_secs(60);
/// A CRM that has just been started: how long until it has to answer.
const CRM_STARTS: Duration = Duration::from_secs(15);
/// The CRM asked for a call and the line is still connecting: it's never dialed later than this.
const LINE_COMES_WITHIN: Duration = Duration::from_secs(15);
/// How long Windows may take to say whether a headset is connected.
const HEADSET_WITHIN: Duration = Duration::from_secs(3);
const CLOSING: &str = "Pickup is closing.";
const LINE_FAILED: &str = "Your iPhone's line didn't do that. Try again, or use your iPhone.";

type Said = Result<(), String>;

enum Msg {
    /// The settings changed.
    Set(Settings),
    /// Let go of the line, so its program can be replaced (`true`), or take it up again.
    Pause(bool),
    Program(Event),
    Line(LineEvent),
    LookedUp {
        uuid: String,
        number: String,
        found: Result<Option<Found>, ()>,
    },
    /// A finished call was tried on the CRM.
    HandedOver {
        uuid: String,
        saved: bool,
        recorded: bool,
    },
    CrmWants {
        uuid: String,
        want: Option<String>,
    },
    Click {
        uuid: String,
        click: Click,
        reply: oneshot::Sender<Said>,
    },
    /// Answer or Decline on a ringing call's notification. `None`: the line can't, so the notification
    /// has to.
    Ring {
        uid: u32,
        answer: bool,
        /// Answered with Record.
        record: bool,
        reply: oneshot::Sender<Option<Said>>,
    },
    Dial {
        number: String,
        reply: oneshot::Sender<Option<Said>>,
    },
    /// A link asks for a call: show the card.
    Card(Wanted),
    /// A link has an id for a call. `None`: it's no id.
    Request(Option<String>),
    /// What the CRM says it stands for, and until when it may be dialed.
    Requested(Option<Asked>, Instant),
    CardFound {
        number: String,
        found: Result<Option<Found>, ()>,
    },
    CardPress {
        call: bool,
        reply: oneshot::Sender<Said>,
    },
}

/// Why a call the CRM asked for isn't made. Said in a pop-up.
const SWITCHED_OFF: &str = "Calls on this PC are switched off in Settings.";
const NOT_CONNECTED: &str = "No CRM is connected. You can connect yours in Settings.";
const NOT_THERE: &str = "Your CRM didn't confirm it. Press Call there again.";
const ON_A_CALL: &str = "You're already on a call.";
const NO_LINE_CAME: &str = "Pickup can't reach your iPhone right now.";
const HEADSET: &str =
    "A Bluetooth headset is connected to this PC, so the call can't come here. Disconnect it, or choose your iPhone.";
const DIDNT_CALL: &str = "Your iPhone didn't make the call. Try again.";

/// The question a link from the CRM brings up: "Call Dana at Riverside Bar?"
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Card {
    number: String,
    /// What the CRM says, once it answered. Before that your contacts' name for the number, or else the
    /// link's own.
    name: Option<String>,
    place: Option<String>,
    person: bool,
    in_crm: Option<bool>,
}

/// An order the line hasn't answered yet.
struct Waiting {
    order: LineOrder,
    since: Instant,
    reply: Option<oneshot::Sender<Said>>,
}

/// Tauri's state for it.
pub struct Calls {
    tx: mpsc::UnboundedSender<Msg>,
    status: Arc<Mutex<Status>>,
    for_crm: Arc<ForCrm>,
    outbox: Outbox,
}

struct Driver {
    shared: Arc<Shared>,
    ble: BleHandle,
    engine: Engine,
    set: Settings,
    program: Program,
    /// An earlier run left a recording open.
    unclosed: bool,
    line: Program,
    paused: bool,
    waiting: Vec<Waiting>,
    card: Option<Card>,
    /// The ids from links that were asked about. None is used twice.
    requests: HashSet<String>,
    /// A call the CRM asked for that waits for the line, until then.
    wanted: Option<(Asked, Instant)>,
    /// When the iPhone was last connected.
    phone_seen: Option<Instant>,
    /// Whether a Bluetooth headset is connected to this PC (`trouble::headset`). Asks Windows.
    headset: fn() -> bool,
    /// Shows why a call the CRM asked for isn't made (`say_why`).
    say: fn(&tauri::AppHandle, Option<String>, &'static str),
    outbox: Outbox,
    tx: mpsc::UnboundedSender<Msg>,
    status: Arc<Mutex<Status>>,
    for_crm: Arc<ForCrm>,
}

/// The CRM, and what `tell_crm` has to do.
#[derive(Default)]
struct ForCrm {
    crm: Mutex<Option<Crm>>,
    /// Where the command to start it is (`settings::crm_command`).
    dir: PathBuf,
    /// One start at a time.
    starting: tokio::sync::Mutex<()>,
    /// The newest word on each call.
    live: Mutex<HashMap<String, Value>>,
    /// Calls on disk that aren't ready to go: still running, or just over.
    open: Mutex<HashSet<String>>,
    /// A call was finished, or its recording closed.
    finished: AtomicBool,
    nudge: Notify,
}

impl ForCrm {
    fn new(dir: PathBuf, address: Option<&str>) -> Arc<Self> {
        let me = Self { dir, ..Self::default() };
        *lock(&me.crm) = address.and_then(Crm::at);
        Arc::new(me)
    }

    fn crm(&self) -> Option<Crm> {
        lock(&self.crm).clone()
    }

    /// The CRM for a call: started first, if it isn't running and Pickup knows how.
    async fn awake(&self) -> Option<Crm> {
        let crm = self.crm()?;
        let _one = self.starting.lock().await;
        if crm.is_there().await {
            return Some(crm);
        }
        let Some(mut command) = settings::crm_command(&self.dir) else {
            return Some(crm);
        };
        match command.spawn() {
            Ok(_) => log::info!("calls: started the CRM"),
            Err(e) => {
                log::warn!("calls: the CRM didn't start: {}", e.kind());
                return Some(crm);
            }
        }
        let until = Instant::now() + CRM_STARTS;
        while Instant::now() < until && !crm.is_there().await {
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
        Some(crm)
    }

    async fn look_up(&self, number: &str) -> Result<Option<Found>, ()> {
        match self.awake().await {
            Some(crm) => crm.look_up(number).await,
            None => Err(()),
        }
    }

    fn finished(&self) {
        self.finished.store(true, Ordering::SeqCst);
        self.nudge.notify_one();
    }
}

impl Calls {
    pub fn start(shared: Arc<Shared>, ble: BleHandle, local_dir: &Path) -> Self {
        let dir = local_dir.join("calls");
        let _ = std::fs::create_dir_all(&dir);
        let (tx, rx) = mpsc::unbounded_channel();
        let status = Arc::<Mutex<Status>>::default();
        let set = Settings::read(&shared.store);
        let outbox = Outbox::new(dir.clone());
        outbox.recover();
        let program = {
            let tx = tx.clone();
            Program::new("the recorder", program::recorder, move |line| match line {
                None => tx.send(Msg::Program(Event::Gone)).is_ok(),
                Some(line) => serde_json::from_str(line).map_or(true, |e| tx.send(Msg::Program(e)).is_ok()),
            })
        };
        let line = {
            let tx = tx.clone();
            Program::new("the phone line", line::command, move |line| match line {
                None => tx.send(Msg::Line(LineEvent::Gone)).is_ok(),
                Some(line) => serde_json::from_str(line).map_or(true, |e| tx.send(Msg::Line(e)).is_ok()),
            })
        };
        let for_crm = ForCrm::new(dir.clone(), set.crm.as_deref());
        let mut driver = Driver {
            shared,
            ble,
            engine: Engine::new(dir, new_uuid),
            set: set.clone(),
            program,
            unclosed: !outbox.unclosed().is_empty(),
            line,
            paused: false,
            waiting: Vec::new(),
            card: None,
            requests: HashSet::new(),
            wanted: None,
            phone_seen: None,
            headset: || trouble::headset().is_some(),
            say: say_why,
            outbox: outbox.clone(),
            tx: tx.clone(),
            status: status.clone(),
            for_crm: for_crm.clone(),
        };
        driver.engine.set(now_ms(), set);
        // With a made-up call nothing real runs.
        #[cfg(debug_assertions)]
        let real = !pretend::on();
        #[cfg(not(debug_assertions))]
        let real = true;
        if real {
            tauri::async_runtime::spawn(tell_crm(outbox.clone(), for_crm.clone(), tx.clone()));
            tauri::async_runtime::spawn(driver.run(rx));
        }
        Self {
            tx,
            status,
            for_crm,
            outbox,
        }
    }

    async fn click(&self, window: &tauri::WebviewWindow, uuid: String, click: Click) -> Said {
        from_pickups_window(window.label())?;
        #[cfg(debug_assertions)]
        if pretend::on() {
            return pretend::click(window.app_handle(), click);
        }
        let (reply, said) = oneshot::channel();
        let _ = self.tx.send(Msg::Click { uuid, click, reply });
        said.await.unwrap_or_else(|_| Err(CLOSING.into()))
    }
}

/// `who`: the name the CRM said. Without one it could be about anybody, so the title names nobody.
fn say_why(app: &tauri::AppHandle, who: Option<String>, why: &'static str) {
    let (title, generic) = match &who {
        Some(who) => (format!("Couldn't call {who}"), "Couldn't call"),
        None => ("Call not made".into(), "Call not made"),
    };
    let note = crate::toast::list::Note {
        id: NOTE_ID,
        title,
        generic,
        body: why.into(),
        to: who.unwrap_or_default(),
        came: Default::default(),
        again: None,
    };
    crate::toast::note(app, note);
}

/// The only places a press about a call may come from: Pickup's window and the call window.
fn from_pickups_window(label: &str) -> Said {
    match label {
        crate::desktop::LABEL => Ok(()),
        _ => from_the_main_window(label),
    }
}

/// For everything else: settings, notes, and calling someone.
fn from_the_main_window(label: &str) -> Said {
    match label {
        "main" => Ok(()),
        _ => Err("Only Pickup's own window can do that.".into()),
    }
}

impl Driver {
    async fn run(mut self, mut rx: mpsc::UnboundedReceiver<Msg>) {
        let mut tick = tokio::time::interval(TICK);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let shared = self.shared.clone();
        // What the iPhone had before this ran.
        shared.phone_calls_changed.notify_one();
        self.run_programs();
        loop {
            let mut every_2_s = false;
            let acts = tokio::select! {
                msg = rx.recv() => match msg {
                    Some(msg) => self.on(msg),
                    None => return,
                },
                () = shared.phone_calls_changed.notified() => self.phone(),
                // Switched off there's nothing to look after, but a call that was going on.
                _ = tick.tick(), if self.set.on || !self.engine.idle() => {
                    every_2_s = true;
                    self.look_after_the_line();
                    let recents = self.recents();
                    self.engine.tick(now_ms(), &recents)
                }
            };
            self.carry_out(acts);
            self.call_for_the_crm().await;
            self.run_programs();
            self.publish(every_2_s);
        }
    }

    /// The iPhone's own word on its calls. Switched off, there are none.
    fn phone(&mut self) -> Vec<Act> {
        let phone = if self.set.on {
            self.shared.phone_calls()
        } else {
            Default::default()
        };
        self.engine.phone(now_ms(), &phone)
    }

    /// Whether this PC may take the iPhone's calls: it's switched on, and this isn't the PC that leaves
    /// calls to another one.
    fn line_allowed(&self) -> bool {
        self.set.on && !self.paused && !self.shared.status().texts_off
    }

    fn run_programs(&self) {
        let recorder = self.unclosed || self.engine.recorder_needed();
        self.program.want(recorder);
        // Closing the line gives the phone back, and with it a call's sound. So not for a short gap in
        // Bluetooth, and not while there's a call on it, unless you switched it off.
        let there = self.phone_seen.is_some_and(|t| t.elapsed() < PHONE_AWAY) || self.engine.line_busy();
        self.line.want(self.line_allowed() && there);
    }

    fn on(&mut self, msg: Msg) -> Vec<Act> {
        let now = now_ms();
        match msg {
            Msg::Set(set) => {
                if set.crm != self.set.crm {
                    *lock(&self.for_crm.crm) = set.crm.as_deref().and_then(Crm::at);
                    // What waits goes to this one.
                    self.for_crm.finished();
                    self.wanted = None;
                }
                if set.on != self.set.on {
                    self.card = None;
                }
                self.set = set.clone();
                let mut acts = self.engine.set(now, set);
                acts.extend(self.phone());
                acts
            }
            Msg::Pause(yes) => {
                self.paused = yes;
                self.line.look_again();
                Vec::new()
            }
            Msg::Program(event) => {
                match event {
                    // What an earlier run left open, it closes now.
                    Event::Ready => {
                        for (id, path) in self.outbox.unclosed() {
                            self.program.send(&Order::Finish { id, path });
                        }
                    }
                    Event::Recorded { .. } | Event::Error { .. } => {
                        self.unclosed = self.unclosed && !self.outbox.unclosed().is_empty();
                        self.for_crm.finished();
                    }
                    _ => {}
                }
                self.engine.program(now, event)
            }
            Msg::Line(LineEvent::Done { order, ok, .. }) => {
                self.answered(&order, ok);
                Vec::new()
            }
            Msg::Line(event) => {
                if event == LineEvent::Gone {
                    for w in std::mem::take(&mut self.waiting) {
                        self.failed(w);
                    }
                }
                self.engine.line_says(now, event)
            }
            Msg::Ring {
                uid,
                answer,
                record,
                reply,
            } => {
                match self.engine.ring_uid(now, uid, answer, record) {
                    None => drop(reply.send(None)),
                    Some(order) => self.order(order, Some(in_an_option(reply))),
                }
                Vec::new()
            }
            Msg::Dial { number, reply } => {
                if self.engine.line_ready() {
                    self.dial(number, None, in_an_option(reply));
                } else {
                    let _ = reply.send(None);
                }
                Vec::new()
            }
            Msg::Card(wanted) => {
                self.ask_to_call(wanted);
                Vec::new()
            }
            Msg::Request(id) => {
                self.ask_what_to_call(id);
                Vec::new()
            }
            Msg::Requested(call, until) => {
                match call {
                    // Another one is still waiting for the line.
                    Some(call) if self.wanted.is_some() => self.wont_call(call, ON_A_CALL, None),
                    Some(call) => self.wanted = Some((call, until)),
                    None => self.didnt_call(None, NOT_THERE),
                }
                Vec::new()
            }
            Msg::CardFound { number, found } => {
                if let Some(card) = self.card.as_mut().filter(|c| c.number == number) {
                    card.found(found);
                }
                Vec::new()
            }
            Msg::CardPress { call, reply } => {
                match self.card.take().filter(|_| call) {
                    None => drop(reply.send(if call { Err(engine::NO_CALL.into()) } else { Ok(()) })),
                    Some(card) if self.engine.line_ready() => self.dial(card.number, card.name, reply),
                    Some(_) => drop(reply.send(Err(engine::NO_LINE.into()))),
                }
                Vec::new()
            }
            Msg::LookedUp { uuid, number, found } => self.engine.looked_up(now, &uuid, &number, found),
            Msg::HandedOver { uuid, saved, recorded } => {
                self.engine.handed_over(now, &uuid, saved, recorded);
                Vec::new()
            }
            Msg::CrmWants { uuid, want } => self.engine.crm_wants(now, &uuid, want),
            Msg::Click { uuid, click, reply } => {
                let (said, acts) = self.engine.click(now, &uuid, click);
                let _ = reply.send(said.map_err(str::to_string));
                acts
            }
        }
    }

    fn carry_out(&mut self, acts: Vec<Act>) {
        let mut todo = std::collections::VecDeque::from(acts);
        let mut unsaved = HashSet::new();
        while let Some(act) = todo.pop_front() {
            match act {
                Act::WhoIs { uuid, title } => {
                    let numbers = self.numbers(&title);
                    todo.extend(self.engine.who(now_ms(), &uuid, numbers));
                }
                Act::LookUp { uuid, number } => {
                    let (crm, tx) = (self.for_crm.clone(), self.tx.clone());
                    tauri::async_runtime::spawn(async move {
                        let found = crm.look_up(&number).await;
                        let _ = tx.send(Msg::LookedUp { uuid, number, found });
                    });
                }
                Act::Save(record) => {
                    lock(&self.for_crm.open).insert(record.uuid.clone());
                    if !self.outbox.save(&record) {
                        unsaved.insert(record.id);
                        todo.extend(self.engine.not_saved(now_ms(), &record.uuid));
                    }
                }
                // It isn't on disk, so not a sound.
                Act::Tell(Order::Record { id, .. }) if unsaved.contains(&id) => {}
                Act::Tell(order) => {
                    if !self.program.send(&order) {
                        log::warn!("calls: the recorder didn't take an order");
                    }
                }
                Act::Line(order) => self.order(order, None),
                Act::End { uid } => {
                    let ble = self.ble.clone();
                    tauri::async_runtime::spawn(async move {
                        if let Err(e) = ble.request(|reply| Command::EndCall { uid, reply }).await {
                            log::warn!("calls: couldn't end the call: {e}");
                        }
                    });
                }
                Act::Ring { uid, answer } => {
                    let ble = self.ble.clone();
                    tauri::async_runtime::spawn(async move {
                        if let Err(e) = ble.request(|reply| Command::RingingCall { uid, answer, reply }).await {
                            log::warn!("calls: couldn't answer or decline: {e}");
                        }
                    });
                }
                Act::DidntCall(who) => self.didnt_call(who, DIDNT_CALL),
                Act::Deliver(record) => {
                    self.outbox.save(&record);
                    lock(&self.for_crm.open).remove(&record.uuid);
                    self.for_crm.finished();
                }
                Act::RestartProgram => self.program.restart(),
            }
        }
    }

    /// Send the line an order. Its answer goes to `reply`.
    fn order(&mut self, order: LineOrder, reply: Option<oneshot::Sender<Said>>) {
        let waiting = Waiting {
            since: Instant::now(),
            reply,
            order,
        };
        if self.line.send(&waiting.order) {
            self.waiting.push(waiting);
        } else {
            self.failed(waiting);
        }
    }

    fn dial(&mut self, number: String, name: Option<String>, reply: oneshot::Sender<Said>) {
        self.order(LineOrder::Dial { number, name }, Some(reply));
    }

    /// The line answers its orders in turn, so it's the oldest of that name.
    fn answered(&mut self, order: &str, ok: bool) {
        let Some(i) = self.waiting.iter().position(|w| w.order.name() == order) else {
            return;
        };
        let w = self.waiting.remove(i);
        if !ok {
            self.failed(w);
        } else if let Some(reply) = w.reply {
            let _ = reply.send(Ok(()));
        }
    }

    fn failed(&mut self, w: Waiting) {
        // Never why: that could say who.
        log::warn!("calls: the phone line didn't do \"{}\"", w.order.name());
        // Its notification has a button for that, too.
        if let LineOrder::End { id } = &w.order {
            if let Some(uid) = self.engine.on_iphone(id, true) {
                self.carry_out(vec![Act::End { uid }]);
            }
        }
        if w.reply.is_none() {
            // These came from the CRM. For a press in Pickup its window goes on with the notification.
            let answer = matches!(w.order, LineOrder::Answer { .. });
            if let LineOrder::Answer { id } | LineOrder::Decline { id } = &w.order {
                if let Some(uid) = self.engine.on_iphone(id, false) {
                    self.carry_out(vec![Act::Ring { uid, answer }]);
                }
            }
            if let LineOrder::Dial { .. } = &w.order {
                let acts = self.engine.didnt_dial(now_ms());
                self.carry_out(acts);
            }
        }
        // So it can't be recorded, if that's what it was for.
        if let LineOrder::Here { id } = &w.order {
            let acts = self.engine.didnt_come(now_ms(), id);
            self.carry_out(acts);
        }
        if let Some(reply) = w.reply {
            let _ = reply.send(Err(LINE_FAILED.into()));
        }
    }

    /// Every 2 s: give up on orders without an answer, and see whether the iPhone is there.
    fn look_after_the_line(&mut self) {
        let late = self.waiting.iter().position(|w| w.since.elapsed() >= ANSWERS_WITHIN);
        if let Some(i) = late {
            let w = self.waiting.remove(i);
            self.failed(w);
        }
        let there = self.shared.status().connection == ConnectionState::Connected;
        if there {
            self.phone_seen = Some(Instant::now());
        }
        self.engine.iphone_there(now_ms(), there);
    }

    /// A link has an id: ask the CRM what it stands for, at once, because that's only good for a moment.
    fn ask_what_to_call(&mut self, id: Option<String>) {
        let crm = self.for_crm.crm();
        let (id, crm) = match (id, crm) {
            _ if !self.set.on => return self.didnt_call(None, SWITCHED_OFF),
            (_, None) => return self.didnt_call(None, NOT_CONNECTED),
            (None, _) => return self.didnt_call(None, NOT_THERE),
            // The same link again, from a double click.
            (Some(id), _) if self.requests.contains(&id) => return,
            (Some(id), Some(crm)) => (id, crm),
        };
        self.requests.insert(id.clone());
        let until = Instant::now() + LINE_COMES_WITHIN;
        let tx = self.tx.clone();
        tauri::async_runtime::spawn(async move {
            let call = crm.wanted(&id).await;
            let _ = tx.send(Msg::Requested(call, until));
        });
    }

    /// Dial what the CRM asked for as soon as the line is there, or give up on it.
    async fn call_for_the_crm(&mut self) {
        let Some((call, until)) = &self.wanted else { return };
        let (late, busy) = (Instant::now() >= *until, self.engine.busy());
        // On the iPhone it doesn't matter what this PC can do.
        let plays = if call.laptop {
            self.engine.plays_here(now_ms())
        } else {
            Some(true)
        };
        if !late && !busy && (!self.engine.line_ready() || plays.is_none()) {
            return;
        }
        let Some((call, _)) = self.wanted.take() else { return };
        if late || busy {
            return self.wont_call(call, if busy { ON_A_CALL } else { NO_LINE_CAME }, None);
        }
        if plays == Some(false) {
            let asked = tauri::async_runtime::spawn_blocking(self.headset);
            // Without an answer it's as if there were none: the call is made, and stays on the iPhone.
            if let Ok(Ok(true)) = tokio::time::timeout(HEADSET_WITHIN, asked).await {
                return self.wont_call(call, HEADSET, Some("headset"));
            }
        }
        let acts = self.engine.dials(now_ms(), &call, true);
        self.carry_out(acts);
        self.order(
            LineOrder::Dial {
                number: call.number,
                name: call.name,
            },
            None,
        );
    }

    /// The CRM named a call, and it can't be made now: say so here and there. `reason` is for the CRM.
    fn wont_call(&mut self, call: Asked, why: &'static str, reason: Option<&'static str>) {
        let acts = self.engine.wont_dial(now_ms(), &call, reason);
        self.carry_out(acts);
        self.didnt_call(call.name, why);
    }

    fn didnt_call(&self, who: Option<String>, why: &'static str) {
        log::info!("calls: a call from the CRM wasn't made: {why}");
        (self.say)(&self.shared.app, who, why);
    }

    /// Bring up the card for a number from a link, and ask the CRM who that is.
    fn ask_to_call(&mut self, wanted: Wanted) {
        let number = wanted.number.clone();
        if !self.set.on {
            return crate::tray::show(&self.shared.app);
        }
        // Not over a call, and not again and again from a page that keeps opening it.
        if self.engine.busy() || self.card.as_ref().is_some_and(|c| c.number == number) {
            return;
        }
        crate::tray::show(&self.shared.app);
        let known = contact_name(&self.shared.store, &number).unwrap_or_default();
        self.card = Some(Card::new(wanted, known));
        let (crm, tx) = (self.for_crm.clone(), self.tx.clone());
        tauri::async_runtime::spawn(async move {
            let found = crm.look_up(&number).await;
            let _ = tx.send(Msg::CardFound { number, found });
        });
    }

    /// Tell the window what changed, and the CRM how a call is going: when something about it changed,
    /// and else only with `every_2_s`. Its answers come through here too, so without that each answer
    /// would send the next update at once.
    fn publish(&mut self, every_2_s: bool) {
        let mut new = self.engine.status(now_ms());
        new.card.clone_from(&self.card);
        if !self.set.on {
            // A call that was going on is still followed to its end, but not shown.
            new.calls.clear();
        }
        let mut status = lock(&self.status);
        let mut live = lock(&self.for_crm.live);
        let mut told = false;
        for v in &new.calls {
            let before = status.calls.iter().find(|old| old.uuid == v.uuid);
            let but_for_levels = |old: &View| {
                View {
                    levels: v.levels,
                    ..old.clone()
                } == *v
            };
            if !every_2_s && before.is_some_and(but_for_levels) {
                continue;
            }
            if let Some(body) = live_body(v) {
                live.insert(v.uuid.clone(), body);
                told = true;
            }
        }
        tell(&self.shared, &mut status, new);
        if told {
            self.for_crm.nudge.notify_one();
        }
    }

    /// Which numbers a call with this title can be from: the title itself if it's a number, else every
    /// number of the contacts and the recent calls with that name.
    fn numbers(&self, title: &str) -> Vec<String> {
        let of_contacts = contact_numbers(&self.shared.store, title).unwrap_or_else(|e| {
            log::warn!("calls: couldn't read the contacts: {e}");
            Vec::new()
        });
        let calls = self.shared.calls();
        let of_calls = calls
            .into_iter()
            .filter(|c| c.name.as_deref().is_some_and(|n| name_key(n) == name_key(title)))
            .filter_map(|c| c.number);
        numbers(title, of_contacts.into_iter().chain(of_calls))
    }

    fn recents(&self) -> Vec<Recent> {
        if lock(&self.status).calls.is_empty() {
            return Vec::new();
        }
        let zone = self.shared.store.local_zone().resolver();
        let calls = self.shared.calls().into_iter().filter_map(|c| {
            Some(Recent {
                outgoing: c.direction == CallDirection::Outgoing,
                missed: c.direction == CallDirection::Missed,
                at: crate::backup::import::phone_time(c.at.as_deref(), zone)?,
                number: c.number,
                name: c.name,
            })
        });
        calls.collect()
    }
}

/// What the windows show of the calls from now on.
fn tell(shared: &Shared, status: &mut Status, new: Status) {
    if *status == new {
        return;
    }
    // Before the page hears of it, which asks for the window by it.
    let mine = |over: bool| {
        let mut calls = new.calls.iter().filter(|c| c.other_app.is_none());
        calls.any(|c| (c.state == "over") == over)
    };
    crate::desktop::calls(&shared.app, mine(false), mine(true));
    shared.emit(EVENT, &new);
    *status = new;
}

/// An answer for someone who also takes "not here".
fn in_an_option(reply: oneshot::Sender<Option<Said>>) -> oneshot::Sender<Said> {
    let (tx, rx) = oneshot::channel();
    tauri::async_runtime::spawn(async move {
        let _ = reply.send(rx.await.ok());
    });
    tx
}

impl Card {
    /// `known`: your contacts' name for the number.
    fn new(wanted: Wanted, known: Option<String>) -> Self {
        Self {
            name: known.or(wanted.name),
            number: wanted.number,
            place: wanted.place,
            person: false,
            in_crm: None,
        }
    }

    fn found(&mut self, found: Result<Option<Found>, ()>) {
        self.in_crm = found.as_ref().ok().map(Option::is_some);
        if let Ok(Some(found)) = found {
            if !found.name.trim().is_empty() {
                self.name = Some(found.name);
            }
            self.place = found.place;
            self.person = found.person;
        }
    }
}

/// A launch for a link (`link`): whether it was one. Shows the card, or asks the CRM about its id.
pub fn opened_by_link(app: &tauri::AppHandle, args: &[String]) -> bool {
    let Some(link) = link::asked(args) else { return false };
    let msg = link.map(|link| match link {
        Link::Card(wanted) => Msg::Card(wanted),
        Link::Request(id) => Msg::Request(Some(id)),
        Link::BadRequest => Msg::Request(None),
    });
    match (msg, app.try_state::<Calls>()) {
        (Some(msg), Some(calls)) => drop(calls.tx.send(msg)),
        _ => log::info!("calls: ignored a link that isn't a call"),
    }
    true
}

/// A launch for a link with an id: the call window shows that call, so Pickup's own stays away.
pub fn from_the_crm(args: &[String]) -> bool {
    matches!(link::asked(args), Some(Some(Link::Request(_) | Link::BadRequest)))
}

/// A call that isn't over yet, also while Bluetooth is away for a moment.
pub fn going_on(app: &tauri::AppHandle) -> bool {
    app.try_state::<Calls>()
        .is_some_and(|c| lock(&c.status).calls.iter().any(|c| c.state != "over"))
}

/// The uninstaller's step.
pub fn tidy_before_uninstall() {
    link::unregister();
    helper::remove();
}

/// Answer or decline a ringing call over the line, from its notification's buttons in Pickup's window. With
/// `record` it's recorded as soon as its sound is on this PC, whoever answers it in the end.
/// `None` when the line can't, or didn't: then the notification itself does it, as without a line.
pub async fn ring(
    app: &tauri::AppHandle,
    window: &tauri::WebviewWindow,
    uid: u32,
    answer: bool,
    record: bool,
) -> Option<()> {
    from_pickups_window(window.label()).ok()?;
    let (reply, said) = oneshot::channel();
    let calls = app.try_state::<Calls>()?;
    let ring = Msg::Ring {
        uid,
        answer,
        record,
        reply,
    };
    calls.tx.send(ring).ok()?;
    said.await.ok()??.ok()
}

/// Call a number over the line, from a call button in Pickup's window. `None` when there's no line, for
/// the way without one. Without a number it only says whether there is.
pub async fn dial(app: &tauri::AppHandle, window: &tauri::WebviewWindow, number: Option<&str>) -> Option<Said> {
    from_the_main_window(window.label()).ok()?;
    let calls = app.try_state::<Calls>()?;
    let ready = lock(&calls.status).line == line::LineState::Ready;
    let Some(number) = number else {
        return ready.then_some(Ok(()));
    };
    if !ready {
        return None;
    }
    let number = normalize(number);
    if !crate::phone_link::is_plain_number(&number) {
        return Some(Err("That number can't be dialed.".into()));
    }
    let (reply, said) = oneshot::channel();
    calls.tx.send(Msg::Dial { number, reply }).ok()?;
    said.await.ok()?
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn contact_numbers(store: &Store, name: &str) -> rusqlite::Result<Vec<String>> {
    let conn = store.conn();
    let mut found = conn.prepare("SELECT address FROM contacts WHERE name_key(name) = name_key(?1)")?;
    let rows = found.query_map([name], |r| r.get(0))?;
    rows.collect()
}

fn contact_name(store: &Store, number: &str) -> rusqlite::Result<Option<String>> {
    let sql = "SELECT name FROM contacts WHERE match_key = match_key(?1) AND name <> '' ORDER BY address LIMIT 1";
    store.conn().query_row(sql, [number], |r| r.get(0)).optional()
}

fn numbers(title: &str, by_name: impl Iterator<Item = String>) -> Vec<String> {
    if !title.chars().any(char::is_alphabetic) {
        let number = normalize(title);
        return if number.chars().any(|c| c.is_ascii_digit()) {
            vec![number]
        } else {
            Vec::new()
        };
    }
    let mut seen = HashSet::new();
    by_name
        .filter(|n| !n.contains('@') && n.chars().any(|c| c.is_ascii_digit()))
        // The same number written another way is one number.
        .filter(|n| seen.insert(match_key(n).unwrap_or_else(|| n.clone())))
        .collect()
}

fn new_uuid() -> String {
    let id = windows::core::GUID::new().map_or_else(|_| now_ms() as u128, |g| g.to_u128());
    let hex = format!("{id:032x}");
    let parts = [&hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..]];
    parts.join("-")
}

/// Everything the CRM is told, one thing after the other, so a late "talking" can't arrive after the
/// finished call.
async fn tell_crm(outbox: Outbox, todo: Arc<ForCrm>, tx: mpsc::UnboundedSender<Msg>) {
    // The call it was last started for, if it wasn't running.
    let mut started_for = String::new();
    // What an earlier run couldn't hand over goes first.
    todo.finished();
    let mut waiting = 0;
    let mut next_try = tokio::time::Instant::now();
    loop {
        let updates = std::mem::take(&mut *lock(&todo.live));
        for (uuid, body) in updates {
            let Some(crm) = todo.crm() else { continue };
            if started_for != uuid && body["state"] != "ended" {
                started_for.clone_from(&uuid);
                todo.awake().await;
            }
            if let Ok(want) = crm.live(&uuid, &body).await {
                if tx.send(Msg::CrmWants { uuid, want }).is_err() {
                    return;
                }
            }
        }
        let due = waiting > 0 && tokio::time::Instant::now() >= next_try;
        if todo.finished.swap(false, Ordering::SeqCst) || due {
            let tried = match todo.crm() {
                Some(crm) => outbox.deliver(&crm, |uuid| !lock(&todo.open).contains(uuid)).await,
                // Without a CRM they wait until there's one.
                None => Vec::new(),
            };
            waiting = tried.iter().filter(|(_, done)| done.is_err()).count();
            for (uuid, done) in tried {
                let (saved, recorded) = match done {
                    Ok(recorded) => (true, recorded),
                    Err(crm::Waits::Crm) => (false, true),
                    // Not the CRM's doing: nothing to say yet.
                    Err(_) => continue,
                };
                if tx.send(Msg::HandedOver { uuid, saved, recorded }).is_err() {
                    return;
                }
            }
            next_try = tokio::time::Instant::now() + RETRY;
        }
        if waiting > 0 {
            let _ = tokio::time::timeout_at(next_try, todo.nudge.notified()).await;
        } else {
            todo.nudge.notified().await;
        }
    }
}

#[tauri::command]
pub fn calls_status(window: tauri::WebviewWindow, calls: State<'_, Calls>) -> Result<Status, String> {
    from_pickups_window(window.label())?;
    Ok(lock(&calls.status).clone())
}

/// "Record" during a call: its sound comes to this PC if it isn't here, and it records. Also goes on after Stop.
#[tauri::command]
pub async fn calls_record(window: tauri::WebviewWindow, calls: State<'_, Calls>, uuid: String) -> Said {
    calls.click(&window, uuid, Click::Record).await
}

#[tauri::command]
pub async fn calls_stop(window: tauri::WebviewWindow, calls: State<'_, Calls>, uuid: String) -> Said {
    calls.click(&window, uuid, Click::Stop).await
}

#[tauri::command]
pub async fn calls_note(window: tauri::WebviewWindow, calls: State<'_, Calls>, uuid: String, text: String) -> Said {
    from_the_main_window(window.label())?;
    calls
        .click(&window, uuid, Click::Note(text.chars().take(10_000).collect()))
        .await
}

/// "End call".
#[tauri::command]
pub async fn calls_end(window: tauri::WebviewWindow, calls: State<'_, Calls>, uuid: String) -> Said {
    calls.click(&window, uuid, Click::End).await
}

/// "Open in CRM": it shows this call's person.
#[tauri::command]
pub async fn calls_open_crm(window: tauri::WebviewWindow, calls: State<'_, Calls>, uuid: String) -> Said {
    from_pickups_window(window.label())?;
    let number = lock(&calls.status)
        .calls
        .iter()
        .find(|c| c.uuid == uuid)
        .and_then(|c| c.number.clone());
    let crm = calls.for_crm.awake().await.ok_or("There's no CRM.")?;
    // Or Windows would keep its window behind Pickup.
    // SAFETY: no pointers.
    let _ = unsafe { AllowSetForegroundWindow(ASFW_ANY) };
    match crm.open(number.as_deref()).await {
        true => Ok(()),
        false => Err("Your CRM didn't open.".into()),
    }
}

/// The call's sound to this PC, or back to the iPhone.
#[tauri::command]
pub async fn calls_here(window: tauri::WebviewWindow, calls: State<'_, Calls>, uuid: String, on: bool) -> Said {
    calls.click(&window, uuid, Click::Here(on)).await
}

/// Whether they hear you.
#[tauri::command]
pub async fn calls_mute(window: tauri::WebviewWindow, calls: State<'_, Calls>, uuid: String, on: bool) -> Said {
    calls.click(&window, uuid, Click::Mute(on)).await
}

/// "Call" on the card a link brought up (`call`), or away with it.
#[tauri::command]
pub async fn calls_card(window: tauri::WebviewWindow, calls: State<'_, Calls>, call: bool) -> Said {
    from_the_main_window(window.label())?;
    let (reply, said) = oneshot::channel();
    let _ = calls.tx.send(Msg::CardPress { call, reply });
    said.await.unwrap_or_else(|_| Err(CLOSING.into()))
}

/// What Settings › Calls shows.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Shown {
    on: bool,
    crm: Option<ShownCrm>,
    helper: helper::Helper,
    troubles: Vec<Trouble>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShownCrm {
    name: String,
    address: String,
    running: bool,
    /// Finished calls it doesn't have yet.
    waiting: usize,
}

#[tauri::command]
pub async fn calls_settings(
    window: tauri::WebviewWindow,
    state: State<'_, crate::AppState>,
    calls: State<'_, Calls>,
) -> Result<Shown, String> {
    from_the_main_window(window.label())?;
    let set = Settings::read(&state.shared.store);
    let status = lock(&calls.status).clone();
    let (outbox, for_crm) = (calls.outbox.clone(), calls.for_crm.clone());
    let asked = tauri::async_runtime::spawn_blocking(move || {
        let waiting = outbox.waiting(|uuid| !lock(&for_crm.open).contains(uuid));
        (helper::check(), trouble::look(&status), waiting)
    });
    let crm = match set.crm.as_deref().and_then(Crm::at) {
        Some(crm) => Some(crm.ping().await),
        None => None,
    };
    let (helper, troubles, waiting) = asked.await.map_err(|e| e.to_string())?;
    Ok(Shown {
        on: set.on,
        crm: set.crm.zip(crm).map(|(address, now)| ShownCrm {
            running: matches!(now, Reached::Connected { .. }),
            name: match now {
                Reached::Connected { name } => name,
                _ => set.crm_name,
            },
            address,
            waiting,
        }),
        helper,
        troubles,
    })
}

#[tauri::command]
pub fn calls_set(
    window: tauri::WebviewWindow,
    state: State<'_, crate::AppState>,
    calls: State<'_, Calls>,
    change: Change,
) -> Said {
    from_the_main_window(window.label())?;
    change.save(&state.shared.store)?;
    let _ = calls.tx.send(Msg::Set(Settings::read(&state.shared.store)));
    Ok(())
}

/// Ask a CRM at this address for its name, and connect to it if it's one.
#[tauri::command]
pub async fn calls_connect_crm(
    window: tauri::WebviewWindow,
    state: State<'_, crate::AppState>,
    calls: State<'_, Calls>,
    address: String,
) -> Result<Reached, String> {
    from_the_main_window(window.label())?;
    let Some(crm) = Crm::at(&address) else {
        return Ok(crm::not_one_here(&address));
    };
    let reached = crm.ping().await;
    if let Reached::Connected { name } = &reached {
        settings::connect(&state.shared.store, &address, name)?;
        let _ = calls.tx.send(Msg::Set(Settings::read(&state.shared.store)));
    }
    Ok(reached)
}

/// The one OK from Windows that puts the helper program on this PC (`helper`), or a newer one.
#[tauri::command]
pub async fn calls_install(window: tauri::WebviewWindow, calls: State<'_, Calls>) -> Result<helper::Installed, String> {
    from_the_main_window(window.label())?;
    if lock(&calls.status).calls.iter().any(|c| c.after.is_none()) {
        return Err("Finish your call first.".into());
    }
    let handle = window.hwnd().map(|h| h.0 as isize).unwrap_or(0);
    // One that runs can't be replaced.
    let _ = calls.tx.send(Msg::Pause(true));
    for _ in 0..40 {
        if lock(&calls.status).line == line::LineState::Off {
            break;
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    let said_yes = move || drop(window.emit(INSTALLING, ()));
    let done = tauri::async_runtime::spawn_blocking(move || helper::install(handle, said_yes)).await;
    let _ = calls.tx.send(Msg::Pause(false));
    done.map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests;
