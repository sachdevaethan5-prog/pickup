//! The phone's screen, seen and used from this PC through `agent-iphone` ([`engine`]), a separate
//! program the owner sets up. Three things use its screen, and they never mix:
//!
//! - AI tools, through the bridge: they may look, act only as [`gate`] says ([`steps`] does it), and
//!   have one conversation read to them as [`messages`] does it.
//! - The live phone: the owner's own hands, in a window of its own ([`live`]). No AI tool can reach
//!   that, and while they're at it an AI tool's touch waits or is refused.
//! - The sign-in window: the owner's own Approve or Deny there is carried out on the phone
//!   ([`duo`]). No AI tool can reach that. Nor their click on Call back ([`calls`]), or on Send in a
//!   group ([`to_group`]).
//!
//! What its status bar shows is read for a bar of Pickup's own, and that only reads ([`status`]).
//!
//! Setting it up is the owner's too ([`setup`], and [`air_pair`] for pairing without a cable).
//!
//! The engine runs only while it's needed: read-only for looking, and with control only from the
//! moment something is about to be done. Pictures stay in memory here. The engine writes each one
//! to its own folder first, and it's deleted as soon as the engine answers.

mod advert;
pub mod air_pair;
pub mod calls;
pub mod duo;
pub mod engine;
pub mod gate;
pub mod live;
pub mod messages;
mod photo;
pub mod screen;
pub mod setup;
pub mod status;
pub mod steps;
pub mod to_group;
pub mod waiting;
mod words;

use std::future::Future;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use tug_bridge::protocol::{BridgeError, Direction, ErrorCode, PhoneApp};

use crate::state::now_ms;
use crate::store::Store;
use engine::{Engine, Launch, Listing, Picture, Spent};
use screen::Screen;

const ENGINE: &str = "phone_link.engine";
const HOST: &str = "phone_link.host";
const TOOLS: &str = "phone_link.tools";
const EXE: &str = "agent-iphone-mcp.exe";
/// The working folder, in Pickup's own data folder. Emptied when Pickup starts.
const FOLDER: &str = "phone-screen";

const CALL: Duration = Duration::from_secs(20);
/// Connecting takes up to 6 seconds.
const CONNECT: Duration = Duration::from_secs(10);
/// The list of apps takes a second or two, and a picture up to 4. One that takes longer than this has
/// lost its connection.
const APPS: Duration = Duration::from_secs(5);
const PICTURE: Duration = Duration::from_secs(8);
/// The engine refuses an action sooner than 50 ms after the last one began.
const GAP: Duration = Duration::from_millis(60);
/// How long an app takes to come up. A list needs nothing after a drag: it doesn't glide on, and
/// the next look already has it in its place.
const SETTLE: Duration = Duration::from_millis(500);
/// Quick enough not to be a long press. A longer one goes no further.
const DRAG_SECS: f64 = 0.3;
/// The list takes a bit over a second over Wi-Fi. Some apps never answer, Duo Mobile among them.
const LIST: Duration = Duration::from_secs(4);
/// For an app that has answered before, so one slow answer isn't taken for none.
const LIST_AGAIN: Duration = Duration::from_secs(5);
/// The second question, after one that took too long.
const LIST_RETRY: Duration = Duration::from_millis(2500);
/// How long an app that doesn't answer isn't asked again, unless another one comes in front.
const SILENT: Duration = Duration::from_secs(20);
/// How long the engine stays connected after its last use. Connecting again over Wi-Fi takes seconds.
/// It has let go of the screen long before that.
const IDLE: Duration = Duration::from_secs(10 * 60);
/// After this long without an answer the phone may have left the Wi-Fi, or something else connected to
/// it, and then the connection only looks alive. It gets this long to prove it before the engine
/// connects again.
const QUIET: Duration = Duration::from_secs(10);
const STILL_THERE: Duration = Duration::from_secs(3);
/// A page of scrolling takes 1.3 seconds at most, with the screen it brought.
const PAGE: Duration = Duration::from_secs(5);
/// How long that screen counts as the next look.
const AHEAD: Duration = Duration::from_secs(1);
/// So often in a row an app may not scroll by a page before it's only dragged.
const NO_PAGE: u8 = 3;
/// How long after its last use the phone's screen is let go of when nobody said the job is done
/// ([`PhoneLink::done`]) and nothing holds it ([`PhoneLink::hold`]).
const LET_GO: Duration = Duration::from_secs(3);
/// The longest side of a picture: readable, and small enough to pass on.
const PICTURE_SIDE: u32 = 1200;
/// Longer than any iPhone's screen, for cutting photos out of it.
const WHOLE_SIDE: u32 = 4000;

/// Why something on the phone didn't work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trouble {
    NotSetUp,
    /// The program isn't where it was, or doesn't start.
    NoEngine,
    /// It started and then went wrong.
    Engine,
    Unreachable,
    /// It's there and won't talk to this PC: it's locked, or it has removed the pairing.
    Refused,
    /// It says it's locked, or it answers but shows nothing. iOS 27 often won't say which.
    Locked,
    /// This app wants Face ID before it opens, and the owner wasn't there for it.
    AppLocked(String),
    /// Apple's screen tools aren't loaded. They go whenever the phone restarts.
    NoTools,
    /// The phone didn't say what's on its screen.
    NoList,
    /// Something was sent and the phone didn't confirm it.
    Unsure,
    /// This screen, or this engine, can't scroll by a page. Nothing moved.
    NoPage,
    /// They're using the phone themselves in the live phone's window, so nothing was sent.
    OwnerActive,
    /// The owner took it back while they were waited for.
    CalledOff,
    /// Something of Pickup's own to say. Never the phone's words.
    Says(String),
}

impl std::fmt::Display for Trouble {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Trouble::NotSetUp => "The phone screen isn't set up yet. Set it up in Settings › AI tools.",
            Trouble::NoEngine => "Pickup can't start agent-iphone. Choose it again in Settings › AI tools.",
            Trouble::Engine => "The link to your iPhone's screen stopped working. Try again.",
            Trouble::Unreachable => "Pickup can't reach your iPhone. Check that it's on the same Wi-Fi as this PC.",
            Trouble::Refused => {
                "Your iPhone didn't let this PC in. Unlock it and try again. If that doesn't help, it may have removed this PC: go to Settings › AI tools and choose Pair without a cable."
            }
            Trouble::Locked => "Your iPhone seems to be locked. Unlock it once, then try again.",
            Trouble::AppLocked(app) => {
                return write!(
                    f,
                    "{app} is locked with Face ID on your iPhone. Look at your iPhone to open it, then try again. To turn that off, hold the app's icon and choose Don't Require Face ID."
                )
            }
            Trouble::NoTools => "Apple's screen tools aren't loaded on your iPhone. See Settings › AI tools.",
            Trouble::NoList => "Your iPhone didn't say what's on its screen. Try again.",
            Trouble::Unsure => "Your iPhone didn't confirm that, so it may or may not have happened.",
            Trouble::NoPage => "Your iPhone couldn't scroll that.",
            Trouble::OwnerActive => {
                "The owner is using their iPhone themselves right now, in Pickup's window. Nothing was done. Try again in a moment."
            }
            Trouble::CalledOff => "You chose Don't send.",
            Trouble::Says(s) => s,
        })
    }
}

impl From<Trouble> for BridgeError {
    fn from(t: Trouble) -> BridgeError {
        let code = match t {
            Trouble::Says(_) | Trouble::Unsure => ErrorCode::Invalid,
            _ => ErrorCode::Unavailable,
        };
        BridgeError::new(code, t.to_string())
    }
}

/// One thing sent to the phone, worked out and allowed.
#[derive(Debug, Clone, PartialEq)]
pub enum Act {
    /// In the phone's own points.
    Tap(f64, f64),
    Type(String),
    Swipe(Direction),
    /// Straight up or down the middle, from one height to another.
    Drag(f64, f64),
    /// A page of the list in front, without a touch, the way this drag goes. The drag itself where the
    /// engine or the app can't do that. Only `messages.rs` makes one.
    Page(f64, f64),
    Home,
    Open(String),
    /// The conversation with this number, in Messages. Only `messages.rs` makes one, and nothing an AI
    /// tool can ask for through the gate becomes one.
    Chat(String),
    /// Calls this number. Only `calls.rs` makes one, for the owner's own click on Call back, and nothing
    /// an AI tool can ask for becomes one.
    FaceTime {
        number: String,
        video: bool,
    },
}

/// A phone number as it may go into an address: digits, with a plus in front at most.
pub fn is_plain_number(s: &str) -> bool {
    let digits = s.strip_prefix('+').unwrap_or(s);
    (3..=15).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit())
}

/// What to do about a screen: a picture of it first, if it's wanted, and then an action, if any.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Step {
    pub picture: bool,
    pub act: Option<Act>,
    /// What it leads to takes a moment, like another screen coming in: the next look waits for it.
    pub slow: bool,
}

impl Act {
    /// `on` is the screen it was worked out for.
    fn call(&self, on: &Screen) -> Value {
        match self {
            // A picture is in its own pixels, so this is how far across and down it is.
            Act::Tap(x, y) if on.from_picture => json!({
                "action": "tap", "x": x / on.width, "y": y / on.height, "coord_space": "normalized", "confirm_risky": true
            }),
            // The engine has its own list of labels it wants a second yes for. The yes was given.
            Act::Tap(x, y) => json!({
                "action": "tap", "x": x.round(), "y": y.round(), "coord_space": "point", "confirm_risky": true
            }),
            Act::Type(text) => json!({"action": "type_text", "text": text, "confirm_risky": true}),
            Act::Swipe(d) => json!({"action": "swipe", "direction": d.word()}),
            Act::Drag(from, to) | Act::Page(from, to) => json!({
                "action": "swipe", "x": 0.5, "y": from / on.height, "x2": 0.5, "y2": to / on.height,
                "coord_space": "normalized", "duration": DRAG_SECS
            }),
            Act::Home => json!({"action": "home"}),
            Act::Open(app) => json!({"action": "launch_app", "bundle_id": app}),
            // Never with a text in it.
            Act::Chat(number) => {
                let number: String = number.chars().filter(|c| c.is_ascii_digit() || *c == '+').collect();
                json!({"action": "open_url", "uri": format!("sms:{number}"), "confirm_risky": true})
            }
            Act::FaceTime { number, video } => {
                let number: String = number.chars().filter(|c| c.is_ascii_digit() || *c == '+').collect();
                let scheme = if *video { "facetime" } else { "facetime-audio" };
                json!({"action": "open_url", "uri": format!("{scheme}://{number}"), "confirm_risky": true})
            }
        }
    }
}

/// A phone that can be looked at and used: the real one, or a made-up one in tests.
pub trait Phone: Sync {
    /// What's on it now, with a picture when asked for one.
    fn look(&self, picture: bool) -> impl Future<Output = Result<(Screen, Option<Picture>), Trouble>> + Send;

    /// Look, and do what `decide` says about what's there, if anything, with nothing in between. The
    /// picture it can ask for is as sharp as the screen.
    fn step(
        &self,
        decide: impl FnOnce(&Screen) -> Result<Step, Trouble> + Send,
    ) -> impl Future<Output = Result<Option<Picture>, Trouble>> + Send;

    fn act(
        &self,
        decide: impl FnOnce(&Screen) -> Result<Act, Trouble> + Send,
    ) -> impl Future<Output = Result<(), Trouble>> + Send {
        async {
            let act = |s: &Screen| decide(s).map(Some);
            self.step(|s| act(s).map(|act| Step { act, ..Step::default() }))
                .await
                .map(|_| ())
        }
    }

    fn apps(&self, query: Option<&str>) -> impl Future<Output = Result<Vec<PhoneApp>, Trouble>> + Send;

    /// Only a picture, for the owner's card.
    fn picture(&self) -> impl Future<Output = Result<Picture, Trouble>> + Send;

    /// How long it waited for the owner to unlock something. That's no time spent working.
    fn waited(&self) -> Duration {
        Duration::ZERO
    }
}

pub struct PhoneLink {
    store: Arc<Store>,
    dir: PathBuf,
    /// The engine's made-up phone instead of a real one.
    mock: bool,
    engine: tokio::sync::Mutex<Option<Engine>>,
    /// Counts uses, so an old idle timer leaves a busy engine alone.
    uses: AtomicU64,
    /// Jobs that hold the phone's screen right now.
    holds: AtomicUsize,
    /// The live phone's window has the phone.
    live: Mutex<Option<Hold>>,
    /// The last screen an AI tool was shown, and its number.
    shown: Mutex<Option<(u64, Arc<Screen>)>>,
}

impl PhoneLink {
    /// Debug builds only: `PICKUP_PHONE_MOCK=1` uses the engine's made-up phone.
    pub fn new(store: Arc<Store>, data: &Path) -> Arc<PhoneLink> {
        let mock = cfg!(debug_assertions) && std::env::var("PICKUP_PHONE_MOCK").is_ok_and(|v| v == "1");
        Self::with(store, data, mock)
    }

    fn with(store: Arc<Store>, data: &Path, mock: bool) -> Arc<PhoneLink> {
        let dir = data.join(FOLDER);
        // Left behind if Pickup was stopped in the middle of something.
        let _ = std::fs::remove_dir_all(&dir);
        Arc::new(PhoneLink {
            store,
            dir,
            mock,
            engine: tokio::sync::Mutex::new(None),
            uses: AtomicU64::new(0),
            holds: AtomicUsize::new(0),
            live: Mutex::new(None),
            shown: Mutex::new(None),
        })
    }

    fn live(&self) -> MutexGuard<'_, Option<Hold>> {
        self.live.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn setting(&self, key: &str) -> Option<String> {
        self.store.setting(key).ok().flatten()
    }

    /// The program the owner chose, if it's still there.
    fn exe(&self) -> Option<PathBuf> {
        self.setting(ENGINE).map(PathBuf::from).filter(|p| p.is_file())
    }

    fn host(&self) -> Option<IpAddr> {
        self.setting(HOST)?.parse().ok()
    }

    fn launch(&self) -> Option<Launch> {
        Some(Launch {
            exe: self.exe()?,
            host: self.host(),
            mock: self.mock,
            dir: self.dir.clone(),
        })
    }

    /// Set up far enough to use without the cable.
    pub fn ready(&self) -> bool {
        self.launch().is_some_and(|l| l.host.is_some() || l.mock)
    }

    /// The running engine, started or started again as needed. One that may act is only started
    /// for an action, and also does for looking.
    async fn engine<'a>(&self, slot: &'a mut Option<Engine>, control: bool) -> Result<&'a mut Engine, Trouble> {
        let launch = self.launch().ok_or(match self.setting(ENGINE) {
            Some(_) => Trouble::NoEngine,
            None => Trouble::NotSetUp,
        })?;
        let fits = slot
            .as_mut()
            .is_some_and(|e| e.launch == launch && (e.control || !control) && !e.ended());
        if !fits {
            if let Some(old) = slot.take() {
                old.stop().await;
            }
            *slot = Some(Engine::start(&launch, control).await?);
        }
        slot.as_mut().ok_or(Trouble::Engine)
    }

    /// After each use: an engine that went wrong goes. Not from under the live phone, which connects
    /// again by itself.
    async fn used(self: &Arc<Self>, slot: &mut Option<Engine>, trouble: Option<&Trouble>) {
        let wrong = matches!(trouble, Some(Trouble::Engine | Trouble::Unreachable | Trouble::Refused));
        if wrong && self.live().is_none() {
            Self::end(slot).await;
        }
        self.rest(LET_GO);
    }

    /// The job is done: let go of the phone's screen now, unless something else has started on it.
    pub fn done(self: &Arc<Self>) {
        self.rest(Duration::ZERO);
    }

    /// Keep the phone awake and its screen ours for one whole job, however long its steps take. It lets
    /// go the moment the job drops this, so whoever has one also has a time limit.
    pub fn hold(self: &Arc<Self>) -> Hold {
        self.holds.fetch_add(1, Ordering::SeqCst);
        Hold(self.clone())
    }

    pub fn held(&self) -> bool {
        self.holds.load(Ordering::SeqCst) > 0
    }

    /// Where the time went since this was last asked, or since the engine started.
    pub async fn spent(&self) -> Spent {
        let mut slot = self.engine.lock().await;
        slot.as_mut().map(|e| std::mem::take(&mut e.spent)).unwrap_or_default()
    }

    /// If nothing uses it from now on, let go of the phone's screen after `wait`, and stop it once it's
    /// idle.
    fn rest(self: &Arc<Self>, wait: Duration) {
        let turn = self.uses.fetch_add(1, Ordering::SeqCst) + 1;
        let link = self.clone();
        // A hold can end on any thread.
        tauri::async_runtime::spawn(async move {
            for (wait, idle) in [(wait, false), (IDLE, true)] {
                tokio::time::sleep(wait).await;
                let mut slot = link.engine.lock().await;
                // Only now that nothing else can start using it. The end of a hold comes back here.
                if link.held() || link.uses.load(Ordering::SeqCst) != turn {
                    return;
                }
                let let_go = match slot.as_mut() {
                    Some(e) if !idle => e.let_go().await,
                    _ => false,
                };
                if !let_go {
                    return Self::end(&mut slot).await;
                }
            }
        });
    }

    /// Stop it, and wait until it has hung up on the phone.
    async fn end(slot: &mut Option<Engine>) {
        if let Some(e) = slot.take() {
            e.stop().await;
        }
    }

    /// Look, and put right what doesn't need the owner: a Wi-Fi address that changed, and Apple's
    /// screen tools after the phone restarted.
    async fn see(
        self: &Arc<Self>,
        slot: &mut Option<Engine>,
        control: bool,
        picture: Option<u32>,
        again: bool,
    ) -> Result<(Screen, Option<Picture>), Trouble> {
        let (mut searched, mut loaded) = (false, false);
        loop {
            let seen = match self.engine(slot, control).await {
                Ok(e) => look_with(e, picture, again).await,
                Err(t) => Err(t),
            };
            match seen {
                // The owner has it in the live phone's window, which does this itself.
                Err(_) if self.live().is_some() => return seen,
                Err(Trouble::Unreachable) if !searched && self.host().is_some() => {
                    searched = true;
                    if !self.moved(slot).await {
                        return seen;
                    }
                }
                Err(Trouble::NoTools) if !loaded => {
                    loaded = true;
                    self.load_tools(slot).await?;
                }
                _ => return seen,
            }
        }
    }

    /// The owner just clicked for something on the phone: start it able to act straight away,
    /// rather than to look and then once more.
    pub async fn clicked(&self) {
        let _ = self.engine(&mut *self.engine.lock().await, true).await;
    }

    /// Stop now: the switch that allowed it went off, or its settings changed.
    pub fn stop(self: &Arc<Self>) {
        *self.shown.lock().unwrap_or_else(PoisonError::into_inner) = None;
        let link = self.clone();
        tauri::async_runtime::spawn(async move { Self::end(&mut *link.engine.lock().await).await });
    }

    /// Pickup is closing: nothing of this stays, on disk or running.
    pub fn shutdown_now(&self) {
        // A timer of `rest` can have it for an instant, so one try isn't enough.
        for _ in 0..20 {
            if let Ok(mut slot) = self.engine.try_lock() {
                if let Some(e) = slot.take() {
                    e.stop_now();
                }
                let _ = std::fs::remove_dir_all(&self.dir);
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        // Busy: it stops by itself when Pickup is gone, and the next start empties the folder.
    }

    /// Remember what an AI tool is being shown, and the number it can name it by.
    pub fn remember(&self, s: Screen) -> u64 {
        let number = now_ms() as u64;
        *self.shown.lock().unwrap_or_else(PoisonError::into_inner) = Some((number, Arc::new(s)));
        number
    }

    /// The screen with that number, if nothing newer was shown since.
    pub fn shown(&self, number: u64) -> Option<Arc<Screen>> {
        let shown = self.shown.lock().unwrap_or_else(PoisonError::into_inner);
        shown.as_ref().filter(|(n, _)| *n == number).map(|(_, s)| s.clone())
    }
}

/// See [`PhoneLink::hold`].
pub struct Hold(Arc<PhoneLink>);

impl Drop for Hold {
    fn drop(&mut self) {
        if self.0.holds.fetch_sub(1, Ordering::SeqCst) == 1 {
            self.0.done();
        }
    }
}

/// Connect, if it isn't. The first question does that, and a list's short limit has no room for it.
async fn connect(e: &mut Engine) -> Result<(), Trouble> {
    if !e.met {
        let status = e.call("phone_status", json!({}), CONNECT).await?.json;
        match why_dark(Ok(status)) {
            t @ (Trouble::Unreachable | Trouble::Refused | Trouble::NoTools) => return Err(t),
            _ => e.met = true,
        }
    }
    Ok(())
}

/// The apps on it. If the connection was gone, it's asked once more over a new one.
async fn apps_with(e: &mut Engine, query: Option<&str>) -> Result<Value, Trouble> {
    connect(e).await?;
    let ask = || json!({"query": query});
    let mut listed = e.call("phone_apps", ask(), APPS).await;
    if matches!(listed, Err(Trouble::Unreachable)) {
        connect(e).await?;
        listed = e.call("phone_apps", ask(), CALL).await;
    }
    listed.map(|a| a.json)
}

/// The phone's own list of what's on its screen, or the words on a picture where there's none.
/// `picture` is the longest side of the one that's wanted with it, and one that had to be taken comes
/// along either way. With `again` a look from just now does too, if nothing was touched since: only for
/// showing it, never right before a touch.
async fn look_with(e: &mut Engine, picture: Option<u32>, again: bool) -> Result<(Screen, Option<Picture>), Trouble> {
    // Nothing was asked since the page it came with.
    if let Some((s, _)) = e
        .ahead
        .take()
        .filter(|(_, at)| picture.is_none() && at.elapsed() < AHEAD)
    {
        return Ok((s, None));
    }
    // Asking and giving up makes the engine drop a dead connection, so the next question makes a new one.
    let quiet = e.met && e.answered.elapsed() > QUIET;
    if quiet {
        // An app that has no list wouldn't answer the other one.
        let ask = if e.list.slow { "phone_status" } else { "phone_read" };
        e.met = e.call(ask, json!({}), STILL_THERE).await.is_ok();
    }
    // Right after connecting everything is slower.
    let first = !e.met;
    connect(e).await?;
    if let Some(limit) = e.list.ask(first) {
        // Either question has just looked at the screen, and that look will do.
        let how = match first || quiet || (again && e.untouched) {
            true => json!({"max_age_ms": 1500}),
            false => json!({}),
        };
        let mut listed = e.call("phone_read", how, limit).await;
        if e.list.said && matches!(listed, Err(Trouble::Unreachable)) {
            // It did answer this before, so it may well be the connection that's gone.
            connect(e).await?;
            listed = e.call("phone_read", json!({}), LIST).await;
        }
        match listed.and_then(|a| Screen::read(&a.json)) {
            Ok(s) if !s.items.is_empty() => {
                (e.list.said, e.list.slow) = (true, false);
                e.untouched = true;
                let shot = match picture {
                    Some(side) => Some(shot(e, side).await?),
                    None => None,
                };
                return Ok((s, shot));
            }
            Err(Trouble::Locked) => return Err(Trouble::Locked),
            other => e.list.unanswered(matches!(other, Err(Trouble::Unreachable))),
        }
    }
    let shot = shot(e, PICTURE_SIDE).await?;
    let read = words::read(&shot).await?;
    e.list.pictured(&read);
    match read.items.is_empty() {
        true => Err(Trouble::Locked),
        false => Ok((read, Some(shot))),
    }
}

/// Scroll by a page, and keep the screen that comes with it as the next look. `false`: it takes a drag.
async fn page(e: &mut Engine, older: bool) -> Result<bool, Trouble> {
    if e.list.no_page >= NO_PAGE {
        return Ok(false);
    }
    let how = json!({"action": "scroll_page", "direction": if older { "up" } else { "down" }});
    let paged = e.call("phone_act", how, PAGE).await;
    e.list.no_page = if paged.is_ok() { 0 } else { e.list.no_page + 1 };
    match paged {
        Ok(a) => {
            let brought = Screen::read(&a.json).ok().filter(|s| !s.items.is_empty());
            e.ahead = brought.map(|s| (s, Instant::now()));
            Ok(true)
        }
        Err(Trouble::NoPage) => Ok(false),
        // Moved or not, that does no harm, and the next look shows it.
        Err(Trouble::Unreachable | Trouble::NoList) => Ok(true),
        Err(t) => Err(t),
    }
}

impl Listing {
    /// How long to wait for a list, or not to ask for one now.
    fn ask(&mut self, first: bool) -> Option<Duration> {
        if self.silent.is_some_and(|until| until > Instant::now()) {
            return None;
        }
        self.silent = None;
        Some(match (self.slow, self.said || first) {
            (true, _) => LIST_RETRY,
            (_, true) => LIST_AGAIN,
            _ => LIST,
        })
    }

    /// One slow answer can be the Wi-Fi. Two in a row, or an empty one, is an app that has none.
    fn unanswered(&mut self, late: bool) {
        if self.slow || !late {
            self.silent = Some(Instant::now() + SILENT);
            self.words.clear();
        }
        (self.said, self.slow) = (false, true);
    }

    /// Mostly other words than before is another app, which may well say what it shows.
    fn pictured(&mut self, s: &Screen) {
        let now: Vec<String> = s.items.iter().map(|i| i.label.clone()).collect();
        let kept = self.words.iter().filter(|w| now.contains(w)).count();
        if kept * 2 < self.words.len() {
            *self = Listing::default();
        }
        self.words = now;
    }
}

/// A picture of the phone's screen, or a photo from it, without the one-time codes on it. `seen` is what
/// the phone says is on it, if anything, and loses them too. `None` if the picture can't be checked, like
/// on a PC without Windows' text recognition.
pub async fn without_codes(seen: &mut Screen, picture: Picture) -> Option<Picture> {
    let mut places = seen.hide_codes();
    if !seen.from_picture {
        // There can be more in it than the phone has words for: a photo of a letter.
        places.extend(words::read(&picture).await.ok()?.hide_codes());
    }
    match places.is_empty() {
        true => Some(picture),
        false => photo::cover(&picture, places).await,
    }
}

/// Only the picture. With "ax" the engine would cover one-time codes on it, but it reads the whole list
/// once more for that. [`without_codes`] does it with the list there is and the words on the picture.
async fn shot(e: &mut Engine, side: u32) -> Result<Picture, Trouble> {
    connect(e).await?;
    let how = json!({"elements_mode": "none", "image_format": "jpeg", "max_dim": side});
    let shot = e.call("phone_observe", how, PICTURE).await;
    let late = matches!(shot, Err(Trouble::Unreachable));
    if let Ok(Some(p)) = shot.map(|a| a.image) {
        return Ok(p);
    }
    Err(
        match why_dark(e.call("phone_status", json!({}), CONNECT).await.map(|a| a.json)) {
            // The connection was gone, which says nothing about the phone.
            Trouble::Locked if late => Trouble::NoList,
            why => why,
        },
    )
}

/// Why there was nothing to see, from the phone's status. It won't always say it's locked, and
/// not saying isn't being unlocked, so that's the answer whenever nothing else explains it.
fn why_dark(status: Result<Value, Trouble>) -> Trouble {
    let status = match status {
        Ok(s) => s,
        Err(t) => return t,
    };
    let no = |key: &str| status.get(key).and_then(Value::as_bool) == Some(false);
    if no("connected") {
        Trouble::Unreachable
    } else if no("ddi_mounted") {
        Trouble::NoTools
    } else {
        Trouble::Locked
    }
}

impl Phone for Arc<PhoneLink> {
    async fn look(&self, picture: bool) -> Result<(Screen, Option<Picture>), Trouble> {
        let mut slot = self.engine.lock().await;
        let seen = self.see(&mut slot, false, picture.then_some(PICTURE_SIDE), true).await;
        self.used(&mut slot, seen.as_ref().err()).await;
        seen
    }

    async fn step(
        &self,
        decide: impl FnOnce(&Screen) -> Result<Step, Trouble> + Send,
    ) -> Result<Option<Picture>, Trouble> {
        let mut slot = self.engine.lock().await;
        let done = async {
            let began = Instant::now();
            let ms = |since: Instant| since.elapsed().as_millis();
            let (now, _) = self.see(&mut slot, true, None, false).await?;
            let looked = ms(began);
            let Step { picture, act, slow } = decide(&now)?;
            let e = slot.as_mut().ok_or(Trouble::Engine)?;
            let since = Instant::now();
            let picture = match picture {
                // Without it the rest is still worth having.
                true => shot(e, WHOLE_SIDE).await.ok(),
                false => None,
            };
            let pictured = ms(since);
            let Some(act) = act else {
                log::debug!("phone screen: look {looked} ms, picture {pictured} ms");
                return Ok(picture);
            };
            let since = Instant::now();
            let paged = match act {
                Act::Page(from, to) => page(e, to > from).await,
                _ => Ok(false),
            };
            let how = act.call(&now);
            let what = if paged == Ok(true) {
                "page"
            } else {
                how["action"].as_str().unwrap_or_default()
            };
            // Never what was typed or opened.
            let what = what.to_string();
            let sent = match paged {
                Ok(false) => e.call("phone_act", how, CALL).await.map(|_| ()),
                paged => paged.map(|_| ()),
            };
            log::debug!(
                "phone screen: look {looked} ms, picture {pictured} ms, {what} {} ms",
                ms(since)
            );
            // Another app may well say what it shows.
            if matches!(act, Act::Open(_) | Act::Chat(_) | Act::FaceTime { .. } | Act::Home) {
                e.list = Listing::default();
            }
            let wait = match act {
                Act::Open(_) => SETTLE,
                _ if slow => SETTLE,
                Act::Drag(..) | Act::Page(..) => GAP.saturating_sub(since.elapsed()),
                _ => GAP,
            };
            tokio::time::sleep(wait).await;
            e.spent.waits += wait;
            sent.map(|_| picture).map_err(|t| match t {
                Trouble::Locked | Trouble::OwnerActive => t,
                // It was sent, so it may have worked.
                _ => Trouble::Unsure,
            })
        }
        .await;
        self.used(&mut slot, done.as_ref().err()).await;
        done
    }

    async fn apps(&self, query: Option<&str>) -> Result<Vec<PhoneApp>, Trouble> {
        let mut slot = self.engine.lock().await;
        let found = match self.engine(&mut slot, false).await {
            Ok(e) => apps_with(e, query).await,
            Err(t) => Err(t),
        };
        self.used(&mut slot, found.as_ref().err()).await;
        let list = found?;
        let list = list.get("apps").and_then(Value::as_array).into_iter().flatten();
        Ok(list
            .filter_map(|a| {
                let id = screen::words(a, "bundle_id")?;
                Some(PhoneApp {
                    name: screen::words(a, "name").unwrap_or_else(|| id.clone()),
                    id,
                })
            })
            .collect())
    }

    async fn picture(&self) -> Result<Picture, Trouble> {
        let mut slot = self.engine.lock().await;
        let shot = match self.engine(&mut slot, false).await {
            Ok(e) => shot(e, PICTURE_SIDE).await,
            Err(t) => Err(t),
        };
        self.used(&mut slot, shot.as_ref().err()).await;
        shot
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A phone that shows one screen after another, a new one for each look, and stays on the
    /// last. It keeps what was done to it.
    pub struct MadeUpPhone {
        screens: Mutex<Vec<Screen>>,
        done: Mutex<Vec<Act>>,
        /// Looks that no touch could follow.
        pub looks: AtomicUsize,
        pub pictures: AtomicUsize,
        /// What's wrong when there's nothing to see.
        why: Trouble,
    }

    fn picture() -> Picture {
        Picture {
            base64: "AAAA".into(),
            mime: "image/jpeg".into(),
        }
    }

    impl MadeUpPhone {
        pub fn showing(screens: impl IntoIterator<Item = Screen>) -> MadeUpPhone {
            let mut screens: Vec<Screen> = screens.into_iter().collect();
            screens.reverse();
            MadeUpPhone {
                screens: Mutex::new(screens),
                done: Mutex::default(),
                looks: AtomicUsize::new(0),
                pictures: AtomicUsize::new(0),
                // Like the real one: nothing on it could be a locked phone.
                why: Trouble::Locked,
            }
        }

        pub fn locked() -> MadeUpPhone {
            MadeUpPhone::showing([])
        }

        pub fn stuck(why: Trouble) -> MadeUpPhone {
            MadeUpPhone {
                why,
                ..MadeUpPhone::locked()
            }
        }

        pub fn done(&self) -> Vec<Act> {
            self.done.lock().unwrap().clone()
        }

        fn next(&self) -> Result<Screen, Trouble> {
            let mut screens = self.screens.lock().unwrap();
            let now = match screens.len() {
                0 | 1 => screens.first().cloned(),
                _ => screens.pop(),
            };
            now.filter(|s| !s.items.is_empty()).ok_or(self.why.clone())
        }
    }

    impl Phone for MadeUpPhone {
        async fn look(&self, picture: bool) -> Result<(Screen, Option<Picture>), Trouble> {
            self.looks.fetch_add(1, Ordering::SeqCst);
            let seen = self.next()?;
            let shot = match picture || seen.from_picture {
                true => Some(self.picture().await?),
                false => None,
            };
            Ok((seen, shot))
        }

        async fn step(
            &self,
            decide: impl FnOnce(&Screen) -> Result<Step, Trouble> + Send,
        ) -> Result<Option<Picture>, Trouble> {
            let step = decide(&self.next()?)?;
            let unsure = step.act == Some(Act::Type("unsure".into()));
            self.done.lock().unwrap().extend(step.act);
            match unsure {
                true => Err(Trouble::Unsure),
                false => Ok(step.picture.then(picture)),
            }
        }

        async fn apps(&self, _: Option<&str>) -> Result<Vec<PhoneApp>, Trouble> {
            let app = |id: &str, name: &str| PhoneApp {
                id: id.into(),
                name: name.into(),
            };
            Ok(vec![
                app("com.apple.calculator", "Calculator"),
                app("com.duosecurity.DuoMobile", "Duo Mobile"),
                app("com.example.notes", "Notes"),
                app("com.apple.MobileSMS", "Messages"),
                app("com.example.one", "Timer"),
                app("com.example.two", "Timer"),
            ])
        }

        async fn picture(&self) -> Result<Picture, Trouble> {
            self.pictures.fetch_add(1, Ordering::SeqCst);
            Ok(self::picture())
        }
    }

    #[tokio::test]
    async fn a_connection_that_went_quiet_has_to_prove_itself() {
        let mut e = Engine::touched_and_gone();
        assert!(look_with(&mut e, None, false).await.is_err());
        assert!(e.met, "it just answered: one failure isn't a lost connection");
        let mut e = Engine::touched_and_gone();
        e.answered = Instant::now().checked_sub(QUIET * 2).unwrap();
        assert!(look_with(&mut e, None, false).await.is_err());
        assert!(!e.met, "it connects again");
    }

    /// Stands in for the engine: answers each tool with what `says` has for it, or not at all, like over
    /// a connection that's gone.
    struct Stand<F> {
        says: F,
        line: Vec<u8>,
        answers: tokio::sync::mpsc::UnboundedSender<Value>,
    }

    impl<F: FnMut(&str) -> Option<Value>> std::io::Write for Stand<F> {
        fn write(&mut self, some: &[u8]) -> std::io::Result<usize> {
            self.line.extend(some);
            Ok(some.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            let asked: Value = serde_json::from_slice(&std::mem::take(&mut self.line)).unwrap();
            let answer = asked["params"]["name"].as_str().and_then(&mut self.says);
            if let Some(answer) = answer {
                let content = json!([{"type": "text", "text": answer.to_string()}]);
                let no = answer.get("error").is_some();
                let _ = self
                    .answers
                    .send(json!({"id": asked["id"], "result": {"content": content, "isError": no}}));
            }
            Ok(())
        }
    }

    /// An engine that was connected, and lost it: nothing answers until it's asked for the status, which
    /// connects again. What it was asked is kept.
    fn cut_off() -> (Engine, Arc<Mutex<Vec<String>>>) {
        let asked = Arc::new(Mutex::new(Vec::new()));
        let (kept, mut back) = (asked.clone(), false);
        let (answers, lines) = tokio::sync::mpsc::unbounded_channel();
        let says = move |tool: &str| {
            kept.lock().unwrap().push(tool.to_string());
            back |= tool == "phone_status";
            back.then(|| match tool {
                "phone_read" => json!({
                    "width": 390, "height": 844, "apps": [{"bundle_id": "com.example.notes"}],
                    "elements": [{"role": "button", "label": "Milk", "frame": {"x": 20, "y": 100, "w": 350, "h": 40}}]
                }),
                "phone_apps" => json!({"apps": []}),
                _ => json!({"connected": true, "ddi_mounted": true}),
            })
        };
        let stand = Stand {
            says,
            line: Vec::new(),
            answers,
        };
        (Engine::made_up(Some(Box::new(stand)), lines), asked)
    }

    #[tokio::test(start_paused = true)]
    async fn a_dead_connection_costs_five_seconds_at_most() {
        let began = tokio::time::Instant::now;
        let long_ago = Instant::now().checked_sub(QUIET * 2).unwrap();
        // Quiet for a while: it's asked for a sign of life first.
        let (mut e, asked) = cut_off();
        (e.answered, e.list.said) = (long_ago, true);
        let at = began();
        assert!(look_with(&mut e, None, false).await.is_ok());
        assert_eq!(*asked.lock().unwrap(), ["phone_read", "phone_status", "phone_read"]);
        assert_eq!(at.elapsed().as_secs(), STILL_THERE.as_secs());
        // It went right after an answer, in an app that always has one.
        let (mut e, asked) = cut_off();
        e.list.said = true;
        let at = began();
        assert_eq!(look_with(&mut e, None, false).await.unwrap().0.items[0].label, "Milk");
        assert_eq!(*asked.lock().unwrap(), ["phone_read", "phone_status", "phone_read"]);
        assert_eq!(at.elapsed().as_secs(), 5);
        // In one that was just opened, which may have no list.
        let (mut e, asked) = cut_off();
        let at = began();
        assert!(look_with(&mut e, None, false).await.is_err(), "there's no picture here");
        assert_eq!(
            asked.lock().unwrap()[..3],
            ["phone_read", "phone_status", "phone_observe"]
        );
        assert_eq!(at.elapsed().as_secs(), 4);
        // The list of apps comes before any look.
        let (mut e, asked) = cut_off();
        let at = began();
        assert!(apps_with(&mut e, None).await.is_ok());
        assert_eq!(*asked.lock().unwrap(), ["phone_apps", "phone_status", "phone_apps"]);
        assert_eq!(at.elapsed().as_secs(), 5);
        // An app without a list wouldn't answer the first question, and then it would connect for nothing.
        let (mut e, asked) = cut_off();
        (e.answered, e.list.slow) = (long_ago, true);
        let _ = look_with(&mut e, None, false).await;
        assert_eq!(asked.lock().unwrap()[..2], ["phone_status", "phone_read"]);
    }

    #[tokio::test]
    async fn a_page_brings_the_next_look_with_it() {
        let engine = |page: Value| {
            let asked = Arc::new(Mutex::new(Vec::new()));
            let (kept, (answers, lines)) = (asked.clone(), tokio::sync::mpsc::unbounded_channel());
            let list = |label: &str| {
                json!({
                    "width": 390, "height": 844, "apps": [{"bundle_id": "com.example.notes"}],
                    "elements": [{"role": "button", "label": label, "frame": {"x": 20, "y": 100, "w": 350, "h": 40}}]
                })
            };
            let (mut paged, read) = (list("Milk"), list("Bread"));
            paged.as_object_mut().unwrap().extend(page.as_object().unwrap().clone());
            let says = move |tool: &str| {
                kept.lock().unwrap().push(tool.to_string());
                Some(if tool == "phone_act" {
                    paged.clone()
                } else {
                    read.clone()
                })
            };
            let stand = Stand {
                says,
                line: Vec::new(),
                answers,
            };
            (Engine::made_up(Some(Box::new(stand)), lines), asked)
        };
        let label = |seen: (Screen, Option<Picture>)| (seen.0.items[0].label.clone(), seen.0.moved);
        let (mut e, asked) = engine(json!({"moved": 600.0, "at_end": false}));
        assert_eq!(page(&mut e, true).await, Ok(true));
        let seen = look_with(&mut e, None, false).await.unwrap();
        assert_eq!(label(seen), ("Milk".into(), Some(600.0)));
        assert_eq!(*asked.lock().unwrap(), ["phone_act"], "it isn't asked again");
        // Only once, not after anything else, and not when it's old.
        let seen = look_with(&mut e, None, false).await.unwrap();
        assert_eq!(label(seen), ("Bread".into(), None));
        for old in [false, true] {
            page(&mut e, true).await.unwrap();
            match old {
                true => e.ahead.as_mut().unwrap().1 -= AHEAD,
                false => drop(e.call("phone_status", json!({}), CALL).await),
            }
            assert_eq!(label(look_with(&mut e, None, false).await.unwrap()).0, "Bread", "{old}");
        }

        // One that doesn't know pages, or can't here, takes a drag, and isn't asked for ever.
        for code in ["UNKNOWN_ACTION", "PAGE_SCROLL_UNAVAILABLE"] {
            let (mut e, asked) = engine(json!({"error": code}));
            for _ in 0..5 {
                assert_eq!(page(&mut e, true).await, Ok(false), "{code}");
            }
            assert_eq!(asked.lock().unwrap().len(), usize::from(NO_PAGE));
        }
        let (mut e, _) = engine(json!({"error": "OWNER_ACTIVE"}));
        assert_eq!(page(&mut e, true).await, Err(Trouble::OwnerActive));
    }

    #[tokio::test(start_paused = true)]
    async fn an_action_that_came_too_soon_is_sent_once_more() {
        // How often it says no, how often it's asked, and what comes of it.
        for (noes, asked, ok) in [(0, 1, true), (1, 2, true), (9, 2, false)] {
            let count = Arc::new(AtomicUsize::new(0));
            let (counts, (answers, lines)) = (count.clone(), tokio::sync::mpsc::unbounded_channel());
            let stand = Stand {
                says: move |_: &str| {
                    let no = counts.fetch_add(1, Ordering::SeqCst) < noes;
                    Some(if no {
                        json!({"error": "RATE_LIMITED"})
                    } else {
                        json!({"ok": true})
                    })
                },
                line: Vec::new(),
                answers,
            };
            let mut e = Engine::made_up(Some(Box::new(stand)), lines);
            let at = tokio::time::Instant::now();
            let sent = e.call("phone_act", json!({"action": "home"}), CALL).await;
            assert_eq!((count.load(Ordering::SeqCst), sent.is_ok()), (asked, ok));
            assert_eq!(at.elapsed() >= GAP, noes > 0);
        }
    }

    #[tokio::test]
    async fn a_job_holds_the_screen_until_its_over() {
        let data = std::env::temp_dir().join(format!("pickup-hold-{}", std::process::id()));
        let link = PhoneLink::with(Arc::new(Store::in_memory().unwrap()), &data, true);
        let soon = Duration::from_millis(10);
        let ours = || async {
            tokio::time::sleep(soon * 20).await;
            link.engine.lock().await.is_some()
        };
        *link.engine.lock().await = Some(Engine::touched_and_gone());
        let (one, two) = (link.hold(), link.hold());
        link.rest(soon);
        assert!(ours().await, "a step that takes long, or a number that's being typed");
        drop(one);
        assert!(ours().await, "the other job isn't done");
        drop(two);
        assert!(!ours().await, "let go at once");
        // Without a hold the short wait still does it.
        *link.engine.lock().await = Some(Engine::touched_and_gone());
        link.rest(soon);
        assert!(!ours().await);
    }

    #[test]
    fn a_dark_screen_is_explained_and_not_knowing_is_not_unlocked() {
        let why = |s: Value| why_dark(Ok(s));
        assert_eq!(why(json!({"connected": false, "locked": null})), Trouble::Unreachable);
        assert_eq!(why(json!({"connected": true, "ddi_mounted": false})), Trouble::NoTools);
        // Over Wi-Fi iOS 27 won't say, and over the cable what it says can be wrong.
        for locked in [Value::Null, json!(false), json!(true)] {
            let s = json!({"connected": true, "ddi_mounted": true, "locked": locked});
            assert_eq!(why(s), Trouble::Locked);
        }
        assert_eq!(why_dark(Err(Trouble::Engine)), Trouble::Engine);
    }

    #[test]
    fn one_slow_answer_is_not_silence_and_silence_ends_with_the_app() {
        let words = |w: &[&str]| screen::tests::words(&w.iter().map(|w| (*w, 100.0)).collect::<Vec<_>>());
        let mut l = Listing::default();
        assert_eq!(l.ask(true), Some(LIST_AGAIN));
        l.unanswered(true);
        l.pictured(&words(&["Acme", "Enter 47", "Cancel"]));
        assert_eq!(l.ask(false), Some(LIST_RETRY), "asked again right away");
        l.unanswered(true);
        assert_eq!(l.ask(false), None);
        l.pictured(&words(&["Acme", "Enter 47", "Cancel"]));
        l.pictured(&words(&["Acme", "Enter 47", "Cancel", "10:42"]));
        assert_eq!(l.ask(false), None, "still the same app");
        l.pictured(&words(&["Messages", "Robin"]));
        assert_eq!(l.ask(false), Some(LIST));
        // An answer with nothing in it is no slow one.
        l.unanswered(false);
        assert_eq!(l.ask(false), None);
        l.silent = Some(Instant::now());
        assert_eq!(l.ask(false), Some(LIST_RETRY));
    }

    #[test]
    fn a_tap_on_a_picture_is_sent_as_a_share_of_it() {
        let call = |video| {
            let number = "+1 (555) 010-0199;x".into();
            Act::FaceTime { number, video }.call(&screen::tests::words(&[]))["uri"].clone()
        };
        assert_eq!(call(true), "facetime://+15550100199");
        assert_eq!(call(false), "facetime-audio://+15550100199");
        let chat = |n: &str| Act::Chat(n.into()).call(&screen::tests::words(&[]))["uri"].clone();
        assert_eq!(chat("+15550100199"), "sms:+15550100199");
        assert_eq!(chat("+1555&body=hi 7"), "sms:+15557", "nothing but the number");
        for (n, plain) in [
            ("711711", true),
            ("+15550100199", true),
            ("dana@example.com", false),
            ("1 555", false),
            ("+", false),
        ] {
            assert_eq!(is_plain_number(n), plain, "{n}");
        }
        let on = |s: Screen| Act::Tap(195.0, 211.0).call(&s);
        let sent = on(screen::tests::screen("com.example.notes", &[]));
        assert_eq!((&sent["x"], &sent["coord_space"]), (&json!(195.0), &json!("point")));
        let sent = on(screen::tests::words(&[]));
        assert_eq!((&sent["x"], &sent["y"]), (&json!(0.5), &json!(0.25)));
        assert_eq!(sent["coord_space"], "normalized");
    }

    /// The whole way through the real program with its made-up phone. No iPhone is involved. Needs
    /// `AGENT_IPHONE_EXE` to say where the program is.
    #[tokio::test]
    async fn end_to_end_with_the_engines_made_up_phone() {
        use crate::devtools::confirm::{Ask, Resolution};
        use tug_bridge::protocol::{PhoneAction, PhoneOutcome};

        let Some(exe) = std::env::var_os("AGENT_IPHONE_EXE") else {
            eprintln!("skipped: AGENT_IPHONE_EXE isn't set");
            return;
        };
        let data = std::env::temp_dir().join(format!("pickup-phone-link-{}", std::process::id()));
        let store = Arc::new(Store::in_memory().unwrap());
        let link = PhoneLink::with(store, &data, true);
        assert_eq!(link.look(false).await.unwrap_err(), Trouble::NotSetUp);
        // Not through `choose`: that also stops the engine, a moment later, on another thread.
        link.store.set_setting(ENGINE, &exe.to_string_lossy()).unwrap();
        assert!(link.ready());

        assert_eq!(link.spent().await, Spent::default(), "nothing runs yet");
        let (seen, picture) = link.look(true).await.unwrap();
        assert_eq!(seen.front().unwrap().id.as_deref(), Some("com.apple.Preferences"));
        assert!(picture.unwrap().base64.len() > 1000);
        let general = seen.items.iter().position(|i| i.label == "General").unwrap() as u32 + 1;
        // Looking never starts it with control, and leaves no picture on disk.
        let run = async |link: &Arc<PhoneLink>| {
            let slot = link.engine.lock().await;
            (slot.as_ref().unwrap().control, slot.as_ref().unwrap().pictures())
        };
        assert_eq!(run(&link).await, (false, 0));
        {
            let mut slot = link.engine.lock().await;
            let sent = slot
                .as_mut()
                .unwrap()
                .call("phone_act", Act::Home.call(&seen), CALL)
                .await;
            assert!(sent.is_err(), "the engine itself refuses without control");
        }

        let number = link.remember(seen);
        let shown = link.shown(number).unwrap();
        assert!(link.shown(number + 1).is_none());
        let tap = [PhoneAction::Tap {
            screen: number,
            item: general,
        }];
        let mut said = None;
        let done = steps::run(
            &link,
            &tap,
            Some(&shown),
            false,
            false,
            || Ok(()),
            |ask, shot| {
                said = Some(ask);
                async move {
                    assert!(shot.await.unwrap().len() > 1000);
                    Ok(Resolution::Approved)
                }
            },
        )
        .await
        .unwrap();
        assert_eq!(done.outcome, PhoneOutcome::Done);
        let Some(Ask::Phone { sentence, mark, .. }) = said else {
            panic!("no card");
        };
        assert_eq!(sentence, "Tap \"General\" in Settings.");
        assert!(mark.is_some());
        assert_eq!(run(&link).await, (true, 0));

        // It's in Settings, so even going home waits for a click, and gets none here.
        let no = |_, _| async { Ok(Resolution::Declined) };
        let home = steps::run(&link, &[PhoneAction::Home], None, false, false, || Ok(()), no)
            .await
            .unwrap();
        assert_eq!(home.outcome, PhoneOutcome::Declined);
        for (action, args) in [
            ("open", Act::Open("com.apple.calculator".into())),
            ("swipe", Act::Swipe(Direction::Up)),
            ("drag", Act::Drag(300.0, 500.0)),
            // By a page if it can, and else by that drag.
            ("page", Act::Page(300.0, 500.0)),
            ("type", Act::Type("milk".into())),
            ("home", Act::Home),
        ] {
            assert_eq!(link.act(|_| Ok(args)).await, Ok(()), "{action}");
        }

        // All since it was started to act, and from zero again. The card's picture came before that.
        let spent = link.spent().await;
        assert!(spent.start > Duration::ZERO && spent.waits >= SETTLE, "{spent:?}");
        assert_eq!(spent.pictures.0, 0, "{spent:?}");
        assert!((7..=8).contains(&spent.touches.0), "{spent:?}");
        assert!(spent.looks.0 >= 6, "{spent:?}");
        assert_eq!(link.spent().await, Spent::default());

        // The job is done: it lets go of the screen and stays connected.
        assert!(link.engine.lock().await.as_ref().unwrap().touched);
        link.done();
        tokio::time::sleep(LET_GO / 2).await;
        {
            let slot = link.engine.lock().await;
            let e = slot.as_ref().expect("it's still there");
            assert!(!e.touched && e.met);
        }

        // Only looking keeps the phone awake too, once it may act, so it lets go of that as well.
        let awake = async || {
            let mut slot = link.engine.lock().await;
            let ask = json!({"operation": "status"});
            let e = slot.as_mut().unwrap();
            e.call("phone_control_lock", ask, CALL).await.unwrap().json["keep_awake_active"] == true
        };
        assert!(!awake().await);
        // It has been quiet for a while, so it asks whether the phone is still there.
        let _ = link.spent().await;
        link.engine.lock().await.as_mut().unwrap().answered = Instant::now().checked_sub(QUIET * 2).unwrap();
        link.look(false).await.unwrap();
        assert_eq!(link.spent().await.looks.0, 2);
        assert!(awake().await);
        link.done();
        tokio::time::sleep(LET_GO / 2).await;
        assert!(!awake().await);

        // An app that doesn't answer: the words come from its picture, and a tap still lands.
        link.look(false).await.unwrap();
        link.engine.lock().await.as_mut().unwrap().list.silent = Some(Instant::now() + SILENT);
        match link.look(true).await {
            Ok((seen, picture)) => {
                assert!(seen.from_picture && picture.is_some());
                let press = |now: &Screen| {
                    let (x, y) = now.items[0].frame.center();
                    Ok(Act::Tap(x, y))
                };
                assert_eq!(link.act(press).await, Ok(()));
            }
            // No words on the made-up picture, or a Windows with no text recognition.
            Err(t) => assert!(matches!(t, Trouble::Locked | Trouble::NoList), "{t:?}"),
        }

        // Apple's screen tools, from a folder that only looks right. The made-up phone takes them.
        let tools = data.join("tools");
        std::fs::create_dir_all(&tools).unwrap();
        assert!(link.choose_tools(&tools).is_err());
        for name in [
            "BuildManifest.plist",
            "Image.dmg",
            "Image.dmg.cryptex_info",
            "Image.dmg.root_hash",
            "Image.dmg.trustcache",
        ] {
            std::fs::write(tools.join(name), b"x").unwrap();
        }
        link.store.set_setting(TOOLS, &tools.to_string_lossy()).unwrap();
        assert_eq!(link.load_tools(&mut *link.engine.lock().await).await, Ok(()));

        let checked = link.check().await;
        assert!(
            checked.steps.iter().all(|s| s.state == setup::State::Done),
            "{checked:?}"
        );
        assert_eq!(link.find().await.unwrap().host.as_deref(), Some("192.168.0.14"));

        // Closing Pickup leaves nothing behind.
        link.look(true).await.unwrap();
        link.shutdown_now();
        assert!(!data.join(FOLDER).exists());
        let _ = std::fs::remove_dir_all(data);
    }
}
