//! Pickup's own window on the desktop: a phone call while Pickup isn't in front, and under it everything
//! that pops up (`toast`). It takes the place of Windows' pop-ups, which are left for when it can't open.
//! What an AI tool asks (`devtools`) comes here too, and in Pickup's own window only when that's in front or
//! this one can't open.
//!
//! Whether a call may come up is the pop-ups' rule (`src/lib/popup.ts`), so the page decides it: for a
//! ringing call by asking for its pop-up (`rings`), for one that didn't ring here with `desktop_ask`.
//! From then on it's up until the call is over, but not while Pickup's own window is in front, which says
//! the same. What it shows of a call is `calls`' own status, and the buttons are `calls`' commands. What
//! else is up, and for how long, is `toast::list`'s. Under a full-screen program only a call shows.
//!
//! It hangs from the middle of the screen's top edge and is as big as what it shows: its page says how big
//! that is, and the window only comes up once it did. By its body it can be dragged somewhere else.
//!
//! It takes the keyboard only for a reply box, when someone clicks into one, and gives it back. What's
//! typed there stays in the page until it's sent. So with a reply begun the window can hide, but it isn't
//! closed.

use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Listener, LogicalSize, Manager, PhysicalPosition, PhysicalSize, WebviewWindow};

use crate::corner_window::{
    self, give_keyboard_back, keyboard, only_shapes, show, under_the_mouse, CornerWindow, Shape,
};
use crate::phone_calls::PhoneCalls;
use crate::share_privacy::{full_screen_now, idle_for, pc_locked, previews_hidden_now, watch_desktop};
use crate::state::now_ms;
use crate::store::StoredNotification;
use crate::toast::list::{Around, Card, Fresh, List, Press, Why};
use crate::toast::spec::{ToastKind, ToastSpec};

pub const LABEL: &str = "desktop";
/// Tells the page what to show.
const EVENT: &str = "desktop";
/// Tells it to go. `false`: what's in the shapes fades, and the first one goes back into the bar. `true`:
/// all of it slides up over the screen's edge.
const LEAVES: &str = "desktop-leaves";
/// How long that takes. The slide is 200 ms, and the page needs a moment to hear of it.
const FADES: Duration = Duration::from_millis(80);
const SLIDES: Duration = Duration::from_millis(240);
/// The page says when it has drawn itself over the bar. If it doesn't, the bar goes after this long.
const DRAWS_WITHIN: Duration = Duration::from_secs(2);
const WINDOW: CornerWindow = CornerWindow {
    label: LABEL,
    page: "desktop.html",
    title: "Pickup on the desktop",
    size: LogicalSize::new(WIDEST, 200.0),
};
/// No shape is wider, with the room around it that it needs while it moves. The window is always this wide:
/// if it changed, what's in it would jump to the side for a picture or two.
const WIDEST: f64 = 464.0;
/// Dropped this close to the top edge it hangs there again.
const HANGS_WITHIN: f64 = 24.0;
/// The longest it stays after a call to say what became of it: the notch's 40 seconds until that's known
/// and 8 to read it. Its page closes it sooner.
const STAYS_MS: i64 = 48_000;
/// How long it may take until its page says how big it is, which is what brings it up. After that a ringing
/// call and a code come as Windows' own pop-up. The window goes on loading.
const LOADS_WITHIN: Duration = Duration::from_secs(4);
/// Not there after this long, it's closed and tried again later.
const GIVES_UP_AFTER: Duration = Duration::from_secs(30);
/// With nothing to show it's kept hidden this long, for the next one.
const KEPT: Duration = Duration::from_secs(60);
/// It couldn't be opened: this long until pop-ups try again. A call always does.
const TRIES_AGAIN_MS: i64 = 60_000;
/// How often it looks whether somebody could see the pop-ups.
const LOOKS_EVERY: Duration = Duration::from_millis(500);
/// With "Right" in Settings it hangs this far from the screen's right edge, so a window's own buttons there
/// stay free.
const RIGHT_BY: f64 = 152.0;
/// The setting: "right", or the middle.
const PLACE: &str = "ui.desktopPlace";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Shown {
    /// The call may show here.
    call: bool,
    /// The ringing call's notification: what its Answer and Decline act on.
    ring: Option<StoredNotification>,
    /// What an AI tool asks (`devtools::confirm::ConfirmRequest`).
    ask: Option<serde_json::Value>,
    /// The pop-ups, in order.
    cards: Vec<Card>,
    /// How many more there are than fit.
    more: usize,
    /// The screen is being shared: names stay covered. Changes come as `screen-share`.
    hidden: bool,
    /// Windows is set to light, and its accent.
    light: bool,
    accent: String,
}

/// How big it may be, and whether it hangs from the top edge.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Placed {
    hangs: bool,
    /// On the right side, so what's narrower than the rest ends there too.
    right: bool,
    /// Before display scaling.
    room: f64,
    /// It comes out of the bar, which is this wide. Nothing: the bar isn't there, or it hangs elsewhere.
    bar: Option<f32>,
}

/// The call's part.
#[derive(Debug, Default)]
struct Call {
    /// The pop-ups' rule lets this call come up.
    may: bool,
    /// You closed it. It's back with the next call that rings.
    put_away: bool,
    /// With the pop-up for when the window doesn't come, until that's used.
    ring: Option<(StoredNotification, Option<ToastSpec>)>,
    /// `calls` has one that isn't over.
    going_on: bool,
    /// Until when it says what became of the last one.
    until: i64,
}

impl Call {
    fn rings(&mut self, ring: StoredNotification, popup: ToastSpec) {
        self.ring = Some((ring, Some(popup)));
        self.may = true;
        self.put_away = false;
    }

    /// The phone's calls changed. Whether its ringing one is gone with that.
    fn phone(&mut self, phone: &PhoneCalls, now: i64) -> bool {
        let rings = |r: &StoredNotification| phone.calls.iter().any(|c| c.uid == r.uid && !c.talking);
        let gone = self.ring.as_ref().is_some_and(|(r, _)| !rings(r));
        if gone {
            self.ring = None;
            self.settle(now);
        }
        gone
    }

    /// What `calls` has now. Whether that can change anything for the window.
    fn calls(&mut self, going_on: bool, results: bool, now: i64) -> bool {
        let changed = self.going_on != going_on;
        if changed && !going_on && results {
            self.until = now + STAYS_MS;
        }
        self.going_on = going_on;
        self.settle(now);
        changed
    }

    /// The next call starts from nothing.
    fn settle(&mut self, now: i64) {
        if self.ring.is_none() && !self.going_on && now >= self.until {
            *self = Self::default();
        }
    }

    /// Closed with its button, or its page has nothing more to say.
    fn put_away(&mut self, now: i64) {
        self.put_away = true;
        self.until = 0;
        self.settle(now);
    }

    fn up(&self) -> bool {
        self.may && !self.put_away
    }

    fn is_there(&self) -> bool {
        self.ring.is_some() || self.going_on
    }

    /// It comes up for a call, and only stays for what became of it.
    fn opens(&self) -> bool {
        self.up() && self.is_there()
    }
}

/// How it leaves the screen.
#[derive(Debug, PartialEq)]
enum Goes {
    /// Into the bar, out of a shape this wide and this high.
    IntoTheBar(f32, f32),
    /// Up over the screen's edge, with no bar there.
    Up,
    /// Nobody sees it, or it doesn't hang there.
    AtOnce,
}

/// The window should be up, and its page hasn't answered yet.
#[derive(Debug, Default)]
struct Asked {
    since: i64,
    /// Something came that makes a sound.
    sound: bool,
    /// The codes that came meanwhile.
    codes: Vec<ToastSpec>,
    /// Pickup's own window came for the question instead.
    forward: bool,
}

#[derive(Default)]
struct State {
    call: Call,
    /// What an AI tool asks now.
    ask: Option<serde_json::Value>,
    list: List,
    /// The group whose conversation is open in Pickup's own window ([`reads_group`]).
    open_group: Option<i64>,
    /// What's on the screen now, or about to be.
    shows_call: bool,
    shows_ask: bool,
    shows_cards: bool,
    /// The question can't show here, so Pickup's own window has to come forward with it.
    forward: bool,
    /// The screen is shared, so they show with less in them.
    hidden: bool,
    /// Its top middle on the screen, once it's there. With `right`, its top right corner.
    at: Option<(i32, i32)>,
    right: bool,
    /// How big the page is, before display scaling, and what on it isn't see-through.
    size: (f64, f64),
    shapes: Vec<Shape>,
    /// It hangs where the bar does.
    at_the_bar: bool,
    /// When it went back into the bar while Pickup's own window took the call.
    returned: Option<Instant>,
    /// The shapes the window has now, and at which scaling.
    cut: Option<(Vec<Shape>, f64)>,
    /// It came up and its page hasn't drawn yet (`desktop_drawn`): nothing of it is on the screen, or Windows
    /// shows an empty white window for a moment.
    blank: bool,
    /// While it's dragged: how far the mouse is from `at`.
    grip: Option<(i32, i32)>,
    /// Someone is in a reply box.
    keyboard: bool,
    /// The thread that lets time pass for the pop-ups is there.
    ticking: bool,
    /// Pop-ups don't try to open it before this.
    not_before: i64,
    asked: Option<Asked>,
}

impl State {
    /// What it shows from now on. Also what the pop-ups that just came want, but not while they're held:
    /// afterwards they're still news.
    fn look(&mut self, now: i64, main_in_front: bool, held: bool, hidden: bool) -> Fresh {
        self.call.settle(now);
        self.hidden = hidden;
        // What became of a call only shows where the call did.
        self.shows_call = self.call.up() && !main_in_front && (self.call.opens() || self.shows_call);
        // As a call does, over a film too: it's gone in two minutes.
        self.shows_ask = self.ask.is_some() && !main_in_front;
        self.list.under_a_call(self.shows_call || self.shows_ask);
        self.list.reading(self.open_group.filter(|_| main_in_front));
        let may = self.may_show_cards(held);
        self.shows_cards = may && now >= self.not_before;
        if may {
            self.list.take_fresh()
        } else {
            Fresh::default()
        }
    }

    /// Once nothing holds them any more, `list` sums them up first.
    fn may_show_cards(&self, held: bool) -> bool {
        self.list.shows() && !held && !self.list.held()
    }

    fn shows(&self) -> bool {
        self.shows_call || self.shows_ask || self.shows_cards
    }

    fn showing(&self) -> Shown {
        let ring = self.call.ring.as_ref().filter(|_| self.shows_call);
        let (light, accent) = crate::bar::scheme();
        Shown {
            call: self.shows_call,
            ring: ring.map(|(r, _)| r.clone()),
            ask: self.ask.clone().filter(|_| self.shows_ask),
            cards: if self.shows_cards {
                self.list.cards(self.hidden)
            } else {
                Vec::new()
            },
            more: if self.shows_cards { self.list.more() } else { 0 },
            hidden: self.hidden,
            light,
            accent,
        }
    }

    /// The first shape, while it hangs: how wide and how high it is.
    fn hangs(&self) -> Option<(f32, f32)> {
        let first = self.shapes.first().filter(|s| s.y < 0.0)?;
        Some((first.width as f32, (first.height + first.y) as f32))
    }

    /// `bar`: it's switched on.
    fn goes(&self, held: Option<Why>, bar: bool) -> Goes {
        match self.hangs() {
            Some(_) if held == Some(Why::Away) => Goes::AtOnce,
            Some((w, h)) if held.is_none() && bar && self.at_the_bar => Goes::IntoTheBar(w, h),
            Some(_) => Goes::Up,
            None => Goes::AtOnce,
        }
    }

    /// `bare`: Pickup's own window has the call, so the bar goes too, but not before what hung there is
    /// back in it.
    fn no_bar(&self, bare: bool, now: Instant) -> bool {
        bare && self.returned.is_none_or(|at| now - at >= crate::bar::MOVES)
    }

    /// It should be up and isn't. Whether that's new.
    fn asks(&mut self, now: i64) -> bool {
        let new = self.asked.is_none();
        self.asked.get_or_insert_with(|| Asked {
            since: now,
            ..Asked::default()
        });
        new
    }

    /// What just came: whether it makes its sound now, and what comes as a Windows pop-up. While the window
    /// is on its way both wait for it.
    fn news(&mut self, fresh: Fresh, now: i64) -> (bool, Vec<ToastSpec>) {
        match &mut self.asked {
            Some(asked) => {
                asked.sound |= fresh.sound;
                asked.codes.extend(fresh.urgent);
                (false, self.late(now))
            }
            None if self.shows_cards => (fresh.sound, Vec::new()),
            None => (false, fresh.urgent),
        }
    }

    /// The window takes too long. What can't wait any longer, each of it once.
    fn late(&mut self, now: i64) -> Vec<ToastSpec> {
        match &mut self.asked {
            Some(asked) if now - asked.since >= LOADS_WITHIN.as_millis() as i64 => {
                let mut out = std::mem::take(&mut asked.codes);
                self.forward |= self.shows_ask && !std::mem::replace(&mut asked.forward, true);
                let ring = self.call.ring.as_mut().filter(|_| self.shows_call);
                out.extend(ring.and_then(|(_, popup)| popup.take()));
                out
            }
            _ => Vec::new(),
        }
    }

    fn gives_up(&self, now: i64) -> bool {
        let since = self.asked.as_ref().map(|a| a.since);
        since.is_some_and(|since| now - since >= GIVES_UP_AFTER.as_millis() as i64)
    }

    /// It's there. Whether something makes its sound now.
    fn came_up(&mut self) -> bool {
        self.not_before = 0;
        self.asked.take().is_some_and(|a| a.sound)
    }

    /// It can't be opened. What still has to come as a Windows pop-up.
    fn failed(&mut self, now: i64) -> Vec<ToastSpec> {
        let out = self.late(i64::MAX);
        self.asked = None;
        self.not_before = now + TRIES_AGAIN_MS;
        (self.shows_ask, self.shows_cards) = (false, false);
        self.call.put_away |= std::mem::take(&mut self.shows_call);
        out
    }
}

static STATE: LazyLock<Mutex<State>> = LazyLock::new(Mutex::default);

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The page wants a pop-up. For a call that rings the window comes instead; anything else is given back.
pub fn rings(app: &AppHandle, popup: ToastSpec) -> Option<ToastSpec> {
    let ring = (popup.kind == ToastKind::Call)
        .then(|| app.try_state::<crate::AppState>())
        .flatten()
        .and_then(|s| {
            #[cfg(debug_assertions)]
            if let Some(n) = crate::calls::pretend::notification(app, popup.id) {
                return Some(n);
            }
            let n = s.shared.store.get(popup.id, None).ok()??;
            let calls = s.shared.phone_calls().calls;
            calls.iter().any(|c| c.uid == n.uid && !c.talking).then_some(n)
        });
    let Some(ring) = ring else { return Some(popup) };
    state().call.rings(ring, popup);
    sync(app);
    None
}

pub fn phone(app: &AppHandle, phone: &PhoneCalls) {
    // A made-up call isn't on a phone that connects meanwhile.
    #[cfg(debug_assertions)]
    if crate::calls::pretend::on() {
        return;
    }
    rings_as(app, phone);
}

/// Whether the call still rings, by what's on the phone.
pub fn rings_as(app: &AppHandle, phone: &PhoneCalls) {
    if state().call.phone(phone, now_ms()) {
        log::info!("desktop window: the call stopped ringing");
        sync(app);
    }
}

/// What `calls` has now: one that isn't over, and one that is.
pub fn calls(app: &AppHandle, going_on: bool, results: bool) {
    let mut s = state();
    let changed = s.call.calls(going_on, results, now_ms());
    let left = s.call.until - now_ms();
    drop(s);
    if !changed {
        return;
    }
    sync(app);
    if let (false, Ok(left @ 1..)) = (going_on, u64::try_from(left)) {
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(Duration::from_millis(left + 50)).await;
            sync(&app);
        });
    }
}

/// Hear what an AI tool asks, and when that's over. `devtools` tells every window the same, and knows nothing
/// of this one.
pub fn hear_questions(app: &AppHandle) {
    let to = app.clone();
    app.listen_any(crate::devtools::CONFIRM_EVENT, move |e| {
        state().ask = serde_json::from_str(e.payload()).unwrap_or_default();
        sync(&to);
    });
}

/// Change which pop-ups are up. `f` says whether it did.
pub fn popups(app: &AppHandle, f: impl FnOnce(&mut List) -> bool) {
    let in_it = in_it(app);
    let changed = {
        let mut s = state();
        s.list.point(in_it) | f(&mut s.list)
    };
    if changed {
        sync(app);
        let_time_pass(app);
    }
}

/// Pickup's own window came to the front or went back, or the screen is shared now or isn't any more.
pub fn look_again(app: &AppHandle) {
    let something = {
        let s = state();
        s.call.up() || s.call.is_there() || s.ask.is_some() || !s.list.is_empty()
    };
    if something {
        sync(app);
    }
}

/// Pickup's window shows this group's conversation now, or none.
pub fn reads_group(app: &AppHandle, group: Option<i64>) {
    state().open_group = group;
    look_again(app);
}

/// Whether Pickup's own window is the one you're in.
fn main_in_front(app: &AppHandle) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, IsWindowVisible};
    let main = app.get_webview_window("main").and_then(|w| w.hwnd().ok());
    // Hidden in the tray, Windows can still call it the one in front.
    // SAFETY: no pointers.
    main.is_some_and(|w| unsafe { GetForegroundWindow() == w && IsWindowVisible(w).as_bool() })
}

/// Why pop-ups have to wait now.
pub fn held() -> Option<Why> {
    #[cfg(debug_assertions)]
    if let Some(why) = crate::toast::pretend::held() {
        return Some(why);
    }
    if pc_locked() || idle_for() >= crate::calls::HERE_WITHIN {
        Some(Why::Away)
    } else {
        full_screen_now().then_some(Why::FullScreen)
    }
}

/// One at a time.
fn alone() -> MutexGuard<'static, ()> {
    static ONE: Mutex<()> = Mutex::new(());
    ONE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Make the window match: open it, tell it what to show, or hide it. On its own thread and one at a time,
/// as for a sign-in.
fn sync(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        let _one = alone();
        // From one window to the next there's a moment with none in front.
        std::thread::sleep(Duration::from_millis(80));
        // Looked at fresh every time, before anything is shown.
        let (front, held, hidden) = (main_in_front(&app), held(), previews_hidden_now());
        let (fresh, shows) = {
            let mut s = state();
            let fresh = s.look(now_ms(), front, held.is_some(), hidden);
            (fresh, s.shows())
        };
        if !shows {
            state().asked = None;
        } else if !visible(&app) && state().asks(now_ms()) {
            wait_for_it(&app);
        }
        if shows && !visible(&app) {
            crate::bar::folds();
        }
        // With a call in Pickup's own window in front, that has it, and nothing hangs up there.
        let bare = front && state().call.is_there();
        let done = match (shows, WINDOW.there(&app)) {
            // Its page answers with how big it is, and that shows it.
            (true, Some(w)) => {
                keyboard_back(&w);
                app.emit_to(LABEL, EVENT, state().showing())
            }
            (true, None) => open(&app),
            (false, Some(w)) => hide(&app, &w, held, bare),
            (false, None) => Ok(()),
        };
        if !shows {
            let gone = state().no_bar(bare, Instant::now());
            crate::bar::covered(gone);
        }
        // None for a call: the iPhone rings.
        let (sound, popups) = state().news(fresh, now_ms());
        if sound {
            crate::toast::sound(&app);
        }
        plain(&app, &popups);
        if let Err(e) = done {
            log::error!("desktop window: {e}");
            if state().asked.is_some() {
                give_up(&app);
            }
        }
    });
}

fn visible(app: &AppHandle) -> bool {
    WINDOW.there(app).is_some_and(|w| w.is_visible().unwrap_or(false))
}

/// What can't wait for the window, or can't come in it.
fn plain(app: &AppHandle, popups: &[ToastSpec]) {
    if std::mem::take(&mut state().forward) {
        crate::tray::show(app);
    }
    for popup in popups {
        crate::toast::plain(app, popup);
    }
}

fn open(app: &AppHandle) -> tauri::Result<()> {
    #[cfg(debug_assertions)]
    if crate::calls::pretend::window_cant_open() || crate::toast::pretend::window_cant_open() {
        return Ok(());
    }
    #[cfg(debug_assertions)]
    if let Some(slow) = crate::toast::pretend::window_is_slow() {
        let app = app.clone();
        std::thread::spawn(move || {
            std::thread::sleep(slow);
            let _one = alone();
            if WINDOW.there(&app).is_none() {
                let _ = build(&app);
            }
        });
        return Ok(());
    }
    build(app)
}

fn build(app: &AppHandle) -> tauri::Result<()> {
    state().cut = None;
    // Around the shape there's nothing: its lower corners are round.
    WINDOW.builder(app).transparent(true).build()?;
    Ok(())
}

/// Look whether it came up in time.
fn wait_for_it(app: &AppHandle) {
    let since = |s: &State| s.asked.as_ref().map(|a| a.since);
    let (app, this) = (app.clone(), since(&state()));
    std::thread::spawn(move || {
        for wait in [LOADS_WITHIN, GIVES_UP_AFTER - LOADS_WITHIN] {
            std::thread::sleep(wait + Duration::from_millis(50));
            let _one = alone();
            if since(&state()) != this {
                return;
            }
            log::warn!("desktop window: still not there");
            let popups = state().late(now_ms());
            plain(&app, &popups);
        }
        let _one = alone();
        if state().gives_up(now_ms()) {
            give_up(&app);
        }
    });
}

fn give_up(app: &AppHandle) {
    if let Some(w) = WINDOW.there(app) {
        let _ = WINDOW.close(app, &w);
    }
    let popups = state().failed(now_ms());
    plain(app, &popups);
}

/// What comes meanwhile waits in `state` until this one is gone, and then the next `sync` brings it up.
fn hide(app: &AppHandle, w: &WebviewWindow, held: Option<Why>, bare: bool) -> tauri::Result<()> {
    if w.is_visible()? {
        watch_desktop(false);
        give_keyboard_back(w);
        keyboard(w, false)?;
        let goes = match crate::bar::animated() {
            true => state().goes(held, crate::bar::there()),
            false => Goes::AtOnce,
        };
        match goes {
            Goes::IntoTheBar(width, height) => {
                app.emit_to(LABEL, LEAVES, false)?;
                std::thread::sleep(FADES);
                crate::bar::returns(width, height);
                if bare {
                    state().returned = Some(Instant::now());
                    let app = app.clone();
                    std::thread::spawn(move || {
                        std::thread::sleep(crate::bar::MOVES);
                        sync(&app);
                    });
                }
            }
            Goes::Up => {
                // Between two shapes the window is cut out, and now they move through there.
                state().cut = None;
                only_shapes(w, &[EVERYWHERE], 1.0)?;
                app.emit_to(LABEL, LEAVES, true)?;
                std::thread::sleep(SLIDES);
                crate::bar::covered(bare);
            }
            Goes::AtOnce => crate::bar::covered(bare),
        }
        app.emit_to(LABEL, EVENT, state().showing())?;
        corner_window::hide(w)?;
        make_room(app)?;
    }
    let nothing_left = {
        let mut s = state();
        s.keyboard = false;
        let nothing = s.list.is_empty();
        if nothing {
            // The next one hangs in the middle again, on the screen the mouse is on then.
            (s.at, s.grip) = (None, None);
        }
        nothing
    };
    if nothing_left {
        let app = app.clone();
        std::thread::spawn(move || {
            std::thread::sleep(KEPT);
            let _one = alone();
            let idle = {
                let s = state();
                !s.shows() && s.list.is_empty()
            };
            let hidden = |w: &WebviewWindow| !w.is_visible().unwrap_or(true);
            if let Some(w) = WINDOW.there(&app).filter(|w| idle && hidden(w)) {
                if let Err(e) = WINDOW.close(&app, &w) {
                    log::error!("desktop window: {e}");
                }
            }
        });
    }
    Ok(())
}

/// The sign-in's window steps aside.
fn make_room(app: &AppHandle) -> tauri::Result<()> {
    crate::sign_in::WINDOW.make_room(app)
}

/// Not while someone is in a reply box.
fn keyboard_back(w: &WebviewWindow) {
    let typing = state().keyboard;
    if !typing {
        give_keyboard_back(w);
    }
}

/// Pop-ups go after a while. How that counts is `toast::list`'s.
fn let_time_pass(app: &AppHandle) {
    if std::mem::replace(&mut state().ticking, true) {
        return;
    }
    let app = app.clone();
    let spawned = std::thread::Builder::new().name("popups".into()).spawn(move || {
        let mut last = Instant::now();
        loop {
            std::thread::sleep(LOOKS_EVERY);
            // The PC may have slept meanwhile. Nobody saw anything then.
            let passed = last.elapsed().min(LOOKS_EVERY * 2);
            last = Instant::now();
            let around = Around {
                held: held(),
                idle: idle_for(),
                in_it: in_it(&app),
                up: visible(&app),
            };
            let now = now_ms();
            let mut s = state();
            let changed = s.list.tick(passed, now, around);
            let there = !s.list.is_done();
            s.ticking = there;
            let may = s.may_show_cards(around.held.is_some());
            let look = changed || s.shows_cards != (may && now >= s.not_before);
            drop(s);
            if look {
                sync(&app);
            }
            if !there {
                return;
            }
        }
    });
    if spawned.is_err() {
        state().ticking = false;
    }
}

/// The mouse is over it, or something is being typed in it.
fn in_it(app: &AppHandle) -> bool {
    let Some(w) = WINDOW.there(app).filter(|w| w.is_visible().unwrap_or(false)) else {
        return false;
    };
    let over = || {
        let (mouse, at, scale) = (
            app.cursor_position().ok()?,
            w.outer_position().ok()?,
            w.scale_factor().ok()?,
        );
        let (x, y) = ((mouse.x - f64::from(at.x)) / scale, (mouse.y - f64::from(at.y)) / scale);
        Some(among(&state().shapes, x, y))
    };
    state().keyboard || over().unwrap_or(false)
}

/// On one of the shapes or between them.
fn among(shapes: &[Shape], x: f64, y: f64) -> bool {
    let span = |from: fn(&Shape) -> f64, long: fn(&Shape) -> f64, at: f64| {
        shapes.iter().any(|s| from(s) <= at) && shapes.iter().any(|s| at < from(s) + long(s))
    };
    span(|s| s.x, |s| s.width, x) && span(|s| s.y, |s| s.height, y)
}

/// Beside the window, so nothing of it.
const NOWHERE: Shape = Shape {
    x: -20.0,
    y: -20.0,
    width: 0.0,
    height: 0.0,
};

/// All of the window, however big it is.
const EVERYWHERE: Shape = Shape {
    x: -20.0,
    y: -20.0,
    width: 10_000.0,
    height: 10_000.0,
};

/// Put it where it belongs, as big as its page is.
fn place(app: &AppHandle, w: &WebviewWindow) -> tauri::Result<Placed> {
    let (at, size, grip, right) = {
        let mut s = state();
        if s.at.is_none() {
            s.right = hangs_right(app);
        }
        (s.at, s.size, s.grip, s.right)
    };
    // While it's dragged, the mouse says which screen it's on.
    let monitor = match at.filter(|_| grip.is_none()) {
        Some((x, y)) => app.monitor_from_point(x.into(), y.into())?,
        None => None,
    };
    // With the bar on, everything that comes hangs where the bar does.
    let screen = || match crate::bar::there() {
        true if grip.is_none() => app.primary_monitor(),
        _ => under_the_mouse(app),
    };
    let Some(m) = monitor.map_or_else(screen, |m| Ok(Some(m)))? else {
        return Ok(Placed {
            hangs: true,
            right,
            room: size.1,
            bar: None,
        });
    };
    let (area, scale) = (m.work_area(), m.scale_factor());
    let room = f64::from(area.size.height) / scale;
    let size: PhysicalSize<u32> = LogicalSize::<f64>::from((size.0, size.1.min(room))).to_physical(scale);
    let near = if grip.is_none() { HANGS_WITHIN * scale } else { 0.0 };
    let side = right.then_some((RIGHT_BY * scale) as i32);
    let screen = (area.position, area.size);
    let top = place_in(screen, size, near as i32, at, side);
    let main = app.primary_monitor()?;
    let at_the_bar = main.is_some_and(|p| p.position() == m.position())
        && right == hangs_right(app)
        && top == place_in(screen, size, 0, None, side);
    {
        let mut s = state();
        s.at = Some((top.x + its_x(size, right), top.y));
        s.at_the_bar = at_the_bar;
    }
    let wide = LogicalSize::new(WIDEST, 1.0).to_physical::<u32>(scale).width;
    let window = PhysicalSize::new(wide, size.height);
    w.set_position(PhysicalPosition::new(
        top.x + its_x(size, right) - its_x(window, right),
        top.y,
    ))?;
    if w.outer_size()? != window {
        w.set_size(window)?;
    }
    let shapes = {
        let s = state();
        let cut = (if s.blank { vec![NOWHERE] } else { s.shapes.clone() }, scale);
        (s.cut.as_ref() != Some(&cut)).then_some(cut.0)
    };
    if let Some(shapes) = shapes {
        only_shapes(w, &shapes, scale)?;
        state().cut = Some((shapes, scale));
    }
    Ok(Placed {
        hangs: top.y == area.position.y,
        right,
        room,
        bar: crate::bar::width().filter(|_| at_the_bar),
    })
}

pub(crate) fn hangs_right(app: &AppHandle) -> bool {
    let state = app.try_state::<crate::AppState>();
    let place = state.and_then(|s| s.shared.store.setting(PLACE).ok().flatten());
    place.as_deref() == Some("right")
}

/// From its left edge to the point that stays where it is when it grows.
fn its_x(size: PhysicalSize<u32>, right: bool) -> i32 {
    let width = size.width as i32;
    if right {
        width
    } else {
        width / 2
    }
}

/// Its top left corner: the middle of the top edge, or `side` from the right, or where it was dragged. All
/// of it on the screen.
fn place_in(
    (screen, area): (PhysicalPosition<i32>, PhysicalSize<u32>),
    size: PhysicalSize<u32>,
    near: i32,
    at: Option<(i32, i32)>,
    side: Option<i32>,
) -> PhysicalPosition<i32> {
    let hangs = side.map_or(area.width as i32 / 2, |by| area.width as i32 - by);
    let (point, top) = at.unwrap_or((screen.x + hangs, screen.y));
    let most = |long: u32, its: u32| (long as i32 - its as i32).max(0);
    let x = (point - its_x(size, side.is_some())).clamp(screen.x, screen.x + most(area.width, size.width));
    let y = top.clamp(screen.y, screen.y + most(area.height, size.height));
    PhysicalPosition::new(x, if y - screen.y < near { screen.y } else { y })
}

fn only(label: &str, window: &WebviewWindow) -> Result<(), String> {
    match window.label() == label {
        true => Ok(()),
        false => Err("Only Pickup's own window can do that.".into()),
    }
}

/// What to show, asked by the window's page when it loads. Changes come as `desktop`.
#[tauri::command]
pub fn desktop_showing(window: WebviewWindow) -> Result<Shown, String> {
    only(LABEL, &window)?;
    Ok(state().showing())
}

/// The page has drawn what it was told, and it's this big. That brings the window up.
#[tauri::command]
pub fn desktop_size(
    app: AppHandle,
    window: WebviewWindow,
    width: f64,
    height: f64,
    shapes: Vec<Shape>,
) -> Result<Placed, String> {
    only(LABEL, &window)?;
    if !(width >= 1.0 && height >= 1.0) {
        return Err("There's nothing to show.".into());
    }
    let comes = !window.is_visible().unwrap_or(false);
    let shows = {
        let mut s = state();
        s.size = (width.min(WIDEST), height);
        s.shapes = shapes;
        s.blank |= comes;
        s.shows()
    };
    let placed = place(&app, &window);
    if placed.is_ok() && shows && comes {
        watch_desktop(true);
        corner_window::no_fade(&window);
        match show(&window) {
            Ok(()) => {
                came_up(&app);
                // Its page draws first, a box as big as the bar right over it if that's there (`desktop_drawn`).
                let app = app.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(DRAWS_WITHIN);
                    let _one = alone();
                    drawn(&app);
                });
            }
            Err(e) => log::error!("desktop window: {e}"),
        }
    }
    make_room(&app).and(placed).map_err(|e| e.to_string())
}

/// Its page is on the screen, and the bar can go.
fn drawn(app: &AppHandle) {
    let Some(window) = WINDOW.there(app).filter(|_| visible(app)) else {
        return;
    };
    state().blank = false;
    if let Err(e) = place(app, &window) {
        log::error!("desktop window: {e}");
    }
    crate::bar::covered(true);
}

/// The page has drawn itself, over the bar if that's there. What it shows grows out of there.
#[tauri::command]
pub fn desktop_drawn(app: AppHandle, window: WebviewWindow) -> Result<(), String> {
    only(LABEL, &window)?;
    drawn(&app);
    Ok(())
}

/// What came as a Windows pop-up meanwhile is here now, and isn't said twice.
fn came_up(app: &AppHandle) {
    let sound = state().came_up();
    let app = app.clone();
    std::thread::spawn(move || {
        if sound {
            crate::toast::sound(&app);
        }
        let _one = alone();
        crate::toast::plain_back(&app);
    });
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Drag {
    Grab,
    Move,
    /// Let go, also of a button: a press gives the window the keyboard, and it goes back.
    Drop,
}

/// Dragged by its body.
#[tauri::command]
pub fn desktop_drag(app: AppHandle, window: WebviewWindow, drag: Drag) -> Result<Placed, String> {
    only(LABEL, &window)?;
    let mouse = app.cursor_position().map_err(|e| e.to_string())?;
    let mouse = (mouse.x as i32, mouse.y as i32);
    {
        let mut s = state();
        match (drag, s.grip, s.at) {
            (Drag::Grab, _, Some(at)) => s.grip = Some((mouse.0 - at.0, mouse.1 - at.1)),
            (Drag::Move, Some(grip), _) => s.at = Some((mouse.0 - grip.0, mouse.1 - grip.1)),
            (Drag::Drop, ..) => s.grip = None,
            _ => {}
        }
    }
    let placed = place(&app, &window).map_err(|e| e.to_string())?;
    if drag == Drag::Drop {
        keyboard_back(&window);
        make_room(&app).map_err(|e| e.to_string())?;
    }
    Ok(placed)
}

/// "Note for this call": that's written in Pickup, which comes up with its field ready.
#[tauri::command]
pub fn desktop_note(app: AppHandle, window: WebviewWindow) -> Result<(), String> {
    only(LABEL, &window)?;
    crate::tray::show(&app);
    app.emit_to("main", "call-note", ()).map_err(|e| e.to_string())
}

/// A call that didn't ring here is going on, and the pop-ups' rule lets it come up.
#[tauri::command]
pub fn desktop_ask(app: AppHandle, window: WebviewWindow) -> Result<(), String> {
    only("main", &window)?;
    let asked = {
        let mut s = state();
        let new = s.call.going_on && !s.call.may;
        s.call.may |= new;
        new
    };
    if asked {
        sync(&app);
    }
    Ok(())
}

/// The call was closed with its button and goes on. Or it's over and everything about it was said.
#[tauri::command]
pub fn desktop_dismiss(app: AppHandle, window: WebviewWindow) -> Result<(), String> {
    only(LABEL, &window)?;
    state().call.put_away(now_ms());
    sync(&app);
    Ok(())
}

/// A click on a pop-up. Only this window's page can say so, and only what it was on: who a reply goes to
/// and what a code is are known here.
#[tauri::command]
pub fn desktop_press(app: AppHandle, window: WebviewWindow, key: u64, press: Press) -> Result<(), String> {
    only(LABEL, &window)?;
    let action = {
        let mut s = state();
        let hidden = s.hidden;
        s.list.press(key, press, hidden)
    };
    let action = action.map_err(|_| "That isn't there any more.".to_string())?;
    sync(&app);
    if let Some(action) = action {
        tauri::async_runtime::spawn(crate::toast::act(app, action));
    }
    Ok(())
}

/// The reply box of a pop-up has something in it (`on`), or it's empty again. Never what.
#[tauri::command]
pub fn desktop_typing(app: AppHandle, window: WebviewWindow, key: u64, on: bool) -> Result<(), String> {
    only(LABEL, &window)?;
    popups(&app, |l| l.typing(key, on));
    Ok(())
}

/// Someone clicked into a reply box (`on`), or is done there: sent, Esc, or they clicked elsewhere.
#[tauri::command]
pub fn desktop_keyboard(window: WebviewWindow, on: bool) -> Result<(), String> {
    only(LABEL, &window)?;
    state().keyboard = on;
    if !on {
        give_keyboard_back(&window);
    }
    keyboard(&window, on).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ancs::Category;

    fn rung(s: &mut Call, uid: u32) {
        let mut n = crate::calls::pretend::ringing("Dana Miller".into());
        (n.id, n.uid) = (i64::from(uid) + 100, uid);
        s.rings(n, ToastSpec::default());
    }

    #[test]
    fn the_mouse_is_in_it_on_a_shape_and_between_two_but_not_beside_them() {
        let shape = |x, y, width, height| Shape { x, y, width, height };
        let shapes = [shape(100.0, -8.0, 236.0, 44.0), shape(32.0, 42.0, 400.0, 81.0)];
        let on = |x, y| among(&shapes, x, y);
        assert!(on(200.0, 10.0) && on(200.0, 39.0) && on(40.0, 100.0));
        assert!(!on(10.0, 60.0) && !on(200.0, 130.0) && !on(440.0, 60.0));
        assert!(!among(&shapes[..1], 40.0, 10.0) && !among(&[], 0.0, 0.0));
    }

    #[test]
    fn hangs_in_the_middle_of_the_top_edge_and_stays_on_the_screen() {
        // The second screen, left of the first, with its taskbar at the top.
        let screen = (PhysicalPosition::new(-1920, 40), PhysicalSize::new(1920, 1040));
        let place = |w, h, near, at| {
            let p = place_in(screen, PhysicalSize::new(w, h), near, at, None);
            (p.x, p.y)
        };
        let right = |w, at| place_in(screen, PhysicalSize::new(w, 100), 24, at, Some(152)).x;
        assert_eq!((right(400, None), right(300, Some((-152, 40)))), (-552, -452));
        assert_eq!(place(300, 36, 24, None), (-1110, 40));
        assert_eq!(
            place(400, 200, 24, Some((-960, 40))),
            (-1160, 40),
            "it grows from its middle"
        );
        assert_eq!(place(300, 36, 24, Some((-500, 500))), (-650, 500));
        assert_eq!(
            place(300, 36, 24, Some((-500, 63))),
            (-650, 40),
            "dropped near the edge"
        );
        assert_eq!(
            place(300, 36, 0, Some((-500, 63))),
            (-650, 63),
            "not while it's dragged"
        );
        assert_eq!(place(300, 36, 24, Some((10, 2000))), (-300, 1044));
    }

    #[test]
    fn is_up_from_the_ring_to_a_moment_after_the_call() {
        let (mut s, mut phone) = (Call::default(), PhoneCalls::default());
        assert!(!s.up());
        phone.added(1, Category::IncomingCall, 0);
        rung(&mut s, 1);
        assert!(s.calls(true, false, 0) && s.up());
        assert!(!s.phone(&phone, 10), "it still rings");
        phone.removed(1);
        phone.added(2, Category::ActiveCall, 5_000);
        assert!(s.phone(&phone, 5_000) && s.up(), "answered");
        assert!(!s.calls(true, false, 6_000), "a word about the same call moves nothing");
        assert!(s.opens());
        assert!(s.calls(false, true, 60_000) && s.up(), "what became of it");
        assert!(!s.opens(), "only if it's there already");
        s.settle(60_000 + STAYS_MS - 1);
        assert!(s.up());
        s.settle(60_000 + STAYS_MS);
        assert!(!s.up());
    }

    #[test]
    fn a_call_nobody_answers_goes_at_once_without_calls_on_this_pc() {
        let (mut s, mut phone) = (Call::default(), PhoneCalls::default());
        phone.added(1, Category::IncomingCall, 0);
        rung(&mut s, 1);
        assert!(s.up());
        // Bluetooth is gone, and the list with it.
        phone.lost();
        assert!(s.phone(&phone, 20_000) && !s.up());
    }

    #[test]
    fn one_the_rule_holds_never_comes_up() {
        let mut s = Call::default();
        assert!(s.calls(true, false, 0) && !s.up());
        assert!(s.calls(false, true, 9_000) && !s.up());
    }

    #[test]
    fn closed_it_stays_away_until_the_next_one_rings() {
        let mut s = Call::default();
        rung(&mut s, 1);
        s.phone(&PhoneCalls::default(), 0);
        s.calls(true, false, 0);
        s.put_away(1);
        assert!(!s.up());
        s.may |= true;
        assert!(!s.up(), "asking for it doesn't bring it back");
        rung(&mut s, 7);
        assert!(s.up(), "a second call");
        s.put_away(5);
        s.phone(&PhoneCalls::default(), 5);
        s.calls(false, false, 10);
        assert!(!s.put_away, "and the next call starts from nothing");
        rung(&mut s, 8);
        s.calls(true, false, 20);
        s.phone(&PhoneCalls::default(), 30);
        s.calls(false, true, 40);
        s.put_away(50);
        s.calls(true, false, 60);
        s.may = true;
        assert!(s.up(), "read and closed: the next one isn't kept away");
    }

    /// Only the page of the window itself, and Pickup's own, get an answer.
    #[test]
    fn its_commands_ask_where_the_press_came_from() {
        let me = include_str!("desktop.rs").split("mod tests").next().unwrap();
        let commands: Vec<&str> = me.split("#[tauri::command]").skip(1).collect();
        assert_eq!(commands.len(), 10);
        for c in commands {
            // The main window may only ask for a call to come up.
            let who = if c.contains("fn desktop_ask(") {
                "\"main\""
            } else {
                "LABEL"
            };
            let body = c.split_once("{\n").unwrap().1.trim_start();
            assert!(body.starts_with(&format!("only({who}, &window)?;")), "{c}");
        }
    }

    /// An AI tool, the `pickup` command and the browser extension can't press a button here, and
    /// can't read a reply that's still being written.
    #[test]
    fn what_a_groups_text_waits_for_is_said_in_one_place() {
        let mut s = State::default();
        let to_send = crate::toast::list::ToSend {
            to: "Bakery crew".into(),
            group: 7,
            message: 9,
        };
        s.list.waiting("Unlock your iPhone".into(), Some(to_send), 0);
        // Which conversation is open, whether Pickup is in front, and whether it shows here.
        for (open, front, here) in [
            (Some(7), true, false),
            (Some(7), false, true),
            (Some(8), true, true),
            (None, true, true),
            (Some(7), true, false),
        ] {
            s.open_group = open;
            s.look(0, front, false, false);
            assert_eq!(s.shows(), here, "{open:?} {front}");
            assert_eq!(s.showing().cards.len(), usize::from(here));
        }
    }

    #[test]
    fn no_ai_tool_reaches_a_pop_up() {
        for tool in [
            "desktop_press",
            "desktop_typing",
            "desktop_showing",
            "desktop_dismiss",
            "press",
            "press_send",
            "send_reply",
            "mark_read",
            "drafts",
            "read_draft",
            "list_popups",
            "show_toast",
        ] {
            let call = serde_json::json!({"tool": tool, "key": 1, "press": {"kind": "send"}, "text": "Hi"});
            assert!(
                serde_json::from_value::<tug_bridge::protocol::Call>(call).is_err(),
                "{tool}"
            );
        }
        let mut folders: Vec<_> = [
            "src/devtools",
            "crates/tug-cli/src",
            "crates/tug-bridge/src",
            "../extension",
        ]
        .map(|f| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(f))
        .into();
        let mut read = 0;
        while let Some(folder) = folders.pop() {
            for file in std::fs::read_dir(folder).unwrap().flatten() {
                if file.path().is_dir() {
                    folders.push(file.path());
                    continue;
                }
                let text = std::fs::read_to_string(file.path()).unwrap_or_default();
                read += 1;
                for word in [
                    "desktop::",
                    "desktop_",
                    "crate::toast",
                    "toast::",
                    "toast-pressed",
                    "draft",
                ] {
                    assert!(!text.contains(word), "{:?}: {word}", file.path());
                }
            }
        }
        assert!(read > 5);
    }

    fn code(id: i64) -> ToastSpec {
        ToastSpec {
            id,
            title: "Dana Miller".into(),
            code: Some("482913".into()),
            ..ToastSpec::default()
        }
    }

    #[test]
    fn a_call_and_pop_ups_share_it_and_only_the_call_covers_a_film() {
        let mut s = State::default();
        rung(&mut s.call, 1);
        s.list.popup(code(1), 0);
        let fresh = s.look(0, false, true, false);
        assert_eq!((s.shows_call, s.shows_cards), (true, false));
        assert_eq!(fresh, Fresh::default(), "said when the film is over");
        assert!(s.showing().cards.is_empty());
        let fresh = s.look(0, false, false, false);
        assert!(s.shows_cards && fresh.sound && fresh.urgent.len() == 1);
        // Pickup in front has the call. The pop-ups go on.
        s.look(0, true, false, true);
        let now = s.showing();
        assert!(!now.call && now.ring.is_none() && now.cards.len() == 1);
        assert!(now.hidden && now.cards[0].title != "Dana Miller");
        // There's room for three of them, and for one under a call.
        for id in 2..=3 {
            s.list.popup(code(id), 0);
        }
        s.look(0, true, false, false);
        assert_eq!(s.showing().cards.len(), 3);
        s.look(0, false, false, false);
        assert_eq!((s.showing().cards.len(), s.showing().more), (1, 2));
    }

    /// It takes 200 ms to leave, and nothing is looked at again before it's gone.
    #[test]
    fn what_comes_while_the_last_one_leaves_doesnt_go_with_it() {
        let mut s = State::default();
        s.list.popup(code(1), 0);
        s.look(0, false, false, false);
        s.at = Some((960, 0));
        let key = serde_json::to_value(s.showing()).unwrap()["cards"][0]["key"]
            .as_u64()
            .unwrap();
        s.list.press(key, Press::Dismiss { text: None }, false).unwrap();
        s.look(10, false, false, false);
        assert!(!s.shows(), "it leaves");
        s.list.popup(code(2), 100);
        rung(&mut s.call, 1);
        let told = s.showing();
        assert!(
            !told.call && told.cards.is_empty(),
            "nothing new is put into the window that's about to be hidden"
        );
        assert!(!s.list.is_empty(), "so it stays where it was dragged to");
        let fresh = s.look(300, false, false, false);
        assert!(s.shows() && s.asks(300) && fresh.sound && fresh.urgent.len() == 1);
        assert!(s.showing().call && s.showing().cards.len() == 1, "both come up next");
    }

    #[test]
    fn a_question_shows_here_and_not_while_pickup_itself_is_in_front() {
        let mut s = State {
            ask: Some(serde_json::json!({"id": 4})),
            ..State::default()
        };
        for id in 1..=3 {
            s.list.popup(code(id), 0);
        }
        s.look(0, false, true, false);
        assert_eq!((s.shows(), s.showing().cards.len()), (true, 0), "over a film too");
        assert_eq!(s.showing().ask.unwrap()["id"], 4);
        s.look(0, false, false, false);
        assert_eq!((s.showing().cards.len(), s.showing().more), (1, 2), "there's less room");
        s.look(0, true, false, false);
        assert!(s.showing().ask.is_none(), "Pickup's own window has it");
        s.ask = None;
        s.look(0, false, true, false);
        assert!(!s.shows());
    }

    #[test]
    fn only_a_window_that_doesnt_come_brings_pickup_forward_for_a_question() {
        let late = LOADS_WITHIN.as_millis() as i64;
        let asks = || {
            let mut s = State {
                ask: Some(serde_json::json!({"id": 4})),
                ..State::default()
            };
            s.look(0, false, false, false);
            s.asks(0);
            s
        };
        let mut s = asks();
        s.late(late - 1);
        s.came_up();
        s.late(late);
        assert!(!s.forward, "it came in time");
        let mut s = asks();
        s.late(late);
        assert!(std::mem::take(&mut s.forward));
        s.late(late + 1);
        assert!(!s.forward, "once");
        let mut s = asks();
        s.failed(0);
        assert!(s.forward && !s.shows());
    }

    #[test]
    fn it_goes_into_the_bar_or_up_over_the_edge() {
        let shape = |y| Shape {
            x: 0.0,
            y,
            width: 400.0,
            height: 69.0,
        };
        let mut s = State {
            at_the_bar: true,
            shapes: vec![shape(-8.0)],
            ..State::default()
        };
        assert_eq!(s.goes(None, true), Goes::IntoTheBar(400.0, 61.0));
        assert_eq!(s.goes(None, false), Goes::Up, "the bar is switched off");
        assert_eq!(s.goes(Some(Why::FullScreen), true), Goes::Up);
        for bar in [true, false] {
            assert_eq!(s.goes(Some(Why::Away), bar), Goes::AtOnce, "nobody sees it");
        }
        s.at_the_bar = false;
        assert_eq!(s.goes(None, true), Goes::Up, "dragged along the edge");
        s.shapes = vec![shape(0.0)];
        assert_eq!(s.goes(None, false), Goes::AtOnce, "it floats");
    }

    #[test]
    fn when_pickups_own_window_takes_the_call_the_bar_waits_for_it() {
        let (mut s, start) = (State::default(), Instant::now());
        assert!(s.no_bar(true, start), "nothing hung there");
        s.returned = Some(start);
        assert!(
            !s.no_bar(true, start + crate::bar::MOVES / 2),
            "it's still on its way in"
        );
        assert!(s.no_bar(true, start + crate::bar::MOVES));
        assert!(!s.no_bar(false, start + crate::bar::MOVES), "the call is over");
    }

    #[test]
    fn what_was_held_waits_until_its_summed_up() {
        let mut s = State::default();
        let around = |held| Around {
            held,
            idle: Duration::ZERO,
            in_it: false,
            up: true,
        };
        s.list.popup(code(1), 0);
        s.list.popup(code(2), 0);
        s.list.tick(LOOKS_EVERY, 0, around(Some(Why::Away)));
        s.look(0, false, false, false);
        assert!(!s.shows_cards, "back, but not looked at yet");
        s.list.tick(LOOKS_EVERY, 0, around(None));
        assert!(s.look(0, false, false, false).sound && s.showing().cards.len() == 1);
    }

    #[test]
    fn what_became_of_a_call_only_shows_where_the_call_did() {
        for seen in [true, false] {
            let mut s = State::default();
            rung(&mut s.call, 1);
            s.call.calls(true, false, 0);
            s.call.phone(&PhoneCalls::default(), 0);
            s.look(0, !seen, false, false);
            s.call.calls(false, true, 10);
            s.look(10, false, false, false);
            assert_eq!(s.shows_call, seen);
        }
    }

    #[test]
    fn a_window_that_comes_late_shows_all_of_it_and_only_what_cant_wait_comes_before() {
        let mut s = State::default();
        let late = LOADS_WITHIN.as_millis() as i64;
        rung(&mut s.call, 1);
        s.list.popup(
            ToastSpec {
                id: 5,
                ..ToastSpec::default()
            },
            0,
        );
        s.list.popup(code(1), 0);
        let fresh = s.look(0, false, false, false);
        assert!(s.asks(0) && !s.asks(1), "it's asked for once");
        assert_eq!(s.news(fresh, 0), (false, vec![]));
        assert_eq!(s.late(late - 1), vec![]);
        let ids = |popups: Vec<ToastSpec>| popups.iter().map(|p| p.code.is_some()).collect::<Vec<_>>();
        assert_eq!(ids(s.late(late)), [true, false], "the code and the call, not the text");
        assert_eq!(s.late(late + 1), vec![], "once");
        s.list.popup(code(2), 0);
        let fresh = s.look(late + 2, false, false, false);
        assert_eq!(
            ids(s.news(fresh, late + 2).1),
            [true],
            "the next code doesn't wait again"
        );
        // Its page is there.
        assert!(!s.gives_up(29_999) && s.gives_up(30_000));
        assert!(s.came_up(), "with the sound that was due");
        assert!(!s.gives_up(30_000) && s.shows_call && s.shows_cards);
        assert_eq!((s.showing().cards.len(), s.showing().more), (1, 2));
    }

    #[test]
    fn when_it_cant_open_a_ringing_call_and_a_code_still_come() {
        let mut s = State::default();
        rung(&mut s.call, 1);
        s.list.popup(code(1), 0);
        let fresh = s.look(0, false, false, false);
        s.asks(0);
        s.news(fresh, 0);
        assert_eq!(s.failed(0).len(), 2);
        assert!(!s.shows());
        // Pop-ups wait a while with the next try. Another code doesn't.
        s.list.popup(code(2), 0);
        assert_eq!(s.look(1_000, false, false, false).urgent.len(), 1);
        assert!(!s.shows());
        s.look(TRIES_AGAIN_MS, false, false, false);
        assert!(s.shows_cards && s.list.cards(false).len() == 2);
    }
}
