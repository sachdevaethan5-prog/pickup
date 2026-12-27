//! Sign-ins on the phone. When a verification code or a request to approve a sign-in (Duo) arrives,
//! a small window comes up by itself, above everything else and without taking the keyboard, so the
//! browser's code box keeps its focus. It shows the code, already copied, or the request with the
//! buttons the iPhone offers for it. When it offers none, Approve and Deny are pressed on the
//! phone's own screen ([`answer`]), if that's set up. One window: a newer sign-in replaces the one
//! showing, but waits its turn if that one is being answered here.
//!
//! It comes up from the backend, so it works with the main window closed to the tray. The top half
//! is what's showing and the rules for it; the bottom half opens and closes the window
//! (`corner_window`, `sign-in.html`).

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter, LogicalSize, Manager};

use crate::allowed;
use crate::code_fill;
use crate::codes::{self, FoundCode};
use crate::corner_window::{give_keyboard_back, keyboard, CornerWindow};
use crate::messages::StoredMessage;
use crate::phone_link::duo::{self, Answered};
use crate::phone_link::waiting::{self, Patient};
use crate::phone_link::{Hold, PhoneLink, Trouble};
use crate::state::now_ms;
use crate::store::StoredNotification;

/// The window's label and the event that tells it what to show.
pub const LABEL: &str = "sign-in";
pub const EVENT: &str = "sign-in";

/// Sent to the window while a request is answered on the phone's screen: which part it's at.
const DOING: &str = "sign-in-doing";
/// How long it stays if nothing is pressed: as long as a copied code stays on the clipboard. Duo
/// gives up on a request sooner than that.
const STAYS: Duration = code_fill::CLEAR_AFTER;
/// How long it stays to say it's done, once it was answered on the phone's screen.
const SAYS_DONE: Duration = Duration::from_secs(4);
/// How long it stays to say what went wrong there, with something else waiting for the window.
const SAYS_WRONG: Duration = Duration::from_secs(10);
/// A code that waited is still shown if it came in no longer ago than this. Sites rarely end one
/// sooner than 5 minutes. A request that waited has only [`STAYS`].
const CODE_LASTS: Duration = Duration::from_secs(5 * 60);

/// A text older than this when it arrives is catch-up, not somebody signing in now.
const FRESH_MS: i64 = 2 * 60 * 1000;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SignIn {
    /// The notification's row, for the phone's own buttons. A text that came without one has none.
    pub notification_id: Option<i64>,
    pub app_id: String,
    pub app_name: Option<String>,
    /// Who it's from, as the phone titles it.
    pub from: String,
    pub text: String,
    /// The digits, and how the message writes them ("482 913").
    pub code: Option<String>,
    pub shown: Option<String>,
    /// The phone's names for its two actions, when it offers them.
    pub approve: Option<String>,
    pub deny: Option<String>,
    /// The phone offers no actions, but Pickup can press the buttons on its screen.
    pub on_screen: bool,
    /// Pickup could, once the phone's screen is set up.
    pub offer_screen: bool,
    /// The code is on the clipboard.
    pub copied: bool,
    /// The screen is being shared or presented, so the page covers the code until asked.
    pub hidden: bool,
    /// This PC's own authenticator codes instead of something from the phone.
    pub authenticator: Option<crate::authenticator::Live>,
}

impl SignIn {
    pub fn from_notification(n: &StoredNotification) -> Self {
        let text = if n.message.is_empty() { &n.subtitle } else { &n.message };
        let found = codes::code_in(&n.title, &n.subtitle, &n.message);
        // A code needs no answer on the phone. A request is answered with the phone's own two
        // actions, and only when it offers both: "Clear" alone turns nothing down.
        let ask = found.is_none() && n.flags.positive_action && n.flags.negative_action;
        let label = |l: &str| (ask && !l.is_empty()).then(|| l.to_string());
        let (code, shown) = split(found);
        Self {
            notification_id: Some(n.id),
            app_id: n.app_id.clone(),
            app_name: n.app_name.clone(),
            from: n.title.clone(),
            text: text.clone(),
            code,
            shown,
            approve: label(&n.positive_label),
            deny: label(&n.negative_label),
            ..Self::default()
        }
    }

    /// A text the notification didn't bring: only one with a code is a sign-in.
    pub fn from_text(m: &StoredMessage) -> Option<Self> {
        let (code, shown) = split(Some(codes::find_code(&m.body)?));
        Some(Self {
            app_id: "com.apple.MobileSMS".into(),
            app_name: Some("Messages".into()),
            from: m.contact_name.clone().unwrap_or_else(|| m.address.clone()),
            text: m.body.clone(),
            code,
            shown,
            ..Self::default()
        })
    }
}

fn split(found: Option<FoundCode>) -> (Option<String>, Option<String>) {
    found.map(|f| (f.code, f.shown)).unzip()
}

/// How an answer on the phone's screen ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum How {
    Done,
    NeedsNumber,
    /// It can be tried again.
    Failed,
    /// The request is gone from the phone, or it was turned down: only a new one helps.
    Over,
}

/// The box for the number the phone asks for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum NumberBox {
    #[default]
    None,
    /// The phone is waiting for the number right now.
    Wanted,
    /// A number didn't work. It can be typed again.
    Again,
    /// The same, but the request itself is over.
    Over,
}

/// The one showing is gone, and this is the turn of the one that waited and is up now, if any.
#[must_use]
#[derive(Debug, PartialEq, Eq)]
struct Closed(Option<u64>);

#[derive(Default)]
struct State {
    current: Option<SignIn>,
    /// Counts what's been shown, so an old one's timer can't close a newer one.
    turn: u64,
    /// When it closes by itself (Unix ms).
    until: i64,
    /// The turn being answered on the phone's screen right now. It stays up meanwhile, and nothing
    /// else touches the phone until it's over, even with the window closed.
    answering: Option<u64>,
    /// The one showing was answered from here, so what arrives waits until it's gone.
    pressed: bool,
    /// The phone cleared its notification during the answer.
    cleared: bool,
    number: NumberBox,
    /// Keeps the phone awake while it's being answered or waits for the number. Every way out of
    /// that drops it, and the window's own time limit is one.
    hold: Option<Hold>,
    /// What arrived meanwhile, and when. Newest last.
    waiting: Vec<(SignIn, i64)>,
    /// The last code shown and when. The notification and the text for one code both arrive.
    last_code: Option<(String, i64)>,
}

impl State {
    /// Show `s` and return its turn, or `None` if its code was shown already or it has to wait.
    fn show(&mut self, s: SignIn, now: i64) -> Option<u64> {
        if let Some(code) = &s.code {
            if matches!(&self.last_code, Some((c, at)) if c == code && now - at < FRESH_MS) {
                return None;
            }
            self.last_code = Some((code.clone(), now));
        }
        // The phone changed its notification for the one being answered: no news.
        let same = |c: &SignIn| s.code.is_none() && s.notification_id == c.notification_id && s.text == c.text;
        if self.pressed && self.current.as_ref().is_some_and(same) {
            return None;
        }
        if self.holds(&s) {
            self.drop_old(now);
            // An app's new request makes its last one worthless. A code stays.
            self.waiting.retain(|(w, _)| w.code.is_some() || w.app_id != s.app_id);
            self.waiting.push((s, now));
            if self.answering.is_none() && !self.keeps_the_box() {
                self.until = self.until.min(now + SAYS_WRONG.as_millis() as i64);
            }
            return None;
        }
        Some(self.put(s, now))
    }

    fn put(&mut self, s: SignIn, now: i64) -> u64 {
        self.current = Some(s);
        self.reset();
        self.turn += 1;
        self.until = now + STAYS.as_millis() as i64;
        self.turn
    }

    /// Nothing of the last one's answer is left.
    fn reset(&mut self) {
        self.pressed = false;
        self.cleared = false;
        self.number = NumberBox::None;
        if self.answering.is_none() {
            self.hold = None;
        }
    }

    /// The number can still be typed, so nothing may take its place.
    fn keeps_the_box(&self) -> bool {
        matches!(self.number, NumberBox::Wanted | NumberBox::Again)
    }

    /// Whether `s` has to wait for the one being answered. Once that press is over, a new request
    /// from the same app takes the old one's place.
    fn holds(&self, s: &SignIn) -> bool {
        let same_app = |c: &SignIn| s.code.is_none() && s.app_id == c.app_id;
        self.answering.is_some()
            || self.keeps_the_box()
            || (self.pressed && self.current.as_ref().is_some_and(|c| !same_app(c)))
    }

    fn drop_old(&mut self, now: i64) {
        self.waiting.retain(|(s, at)| {
            let lasts = if s.code.is_some() { CODE_LASTS } else { STAYS };
            now - at < lasts.as_millis() as i64
        });
    }

    /// Close the one showing and bring up what waited, in one go: nothing can get in between and
    /// leave it waiting. While the phone is still being used that comes with [`State::finish`].
    fn close(&mut self, now: i64) -> Closed {
        self.current = None;
        self.reset();
        if self.answering.is_some() {
            return Closed(None);
        }
        self.drop_old(now);
        let next = self.waiting.pop();
        Closed(next.map(|(s, _)| self.put(s, now)))
    }

    /// Close `turn` if its time is up. `Err` with how long to wait if it's not time yet, `None` if
    /// it's gone or something newer is showing.
    fn expire(&mut self, turn: u64, now: i64) -> Result<Option<Closed>, Duration> {
        if self.turn != turn || self.current.is_none() {
            return Ok(None);
        }
        if self.answering == Some(turn) {
            return Err(Duration::from_secs(1));
        }
        match u64::try_from(self.until - now) {
            Ok(left) if left > 0 => Err(Duration::from_millis(left)),
            _ => Ok(Some(self.close(now))),
        }
    }

    /// The owner pressed Approve or Deny: which app to answer in, and the turn it's for.
    fn begin(&mut self) -> Option<(u64, String)> {
        let s = self.current.as_ref().filter(|s| s.on_screen && s.code.is_none())?;
        if self.answering.is_some() {
            return None;
        }
        let app = s.app_id.clone();
        self.answering = Some(self.turn);
        self.pressed = true;
        self.cleared = false;
        Some((self.turn, app))
    }

    /// The press is over. `Some` if its window is closed with that: it was already, or a new request
    /// takes its place.
    fn finish(&mut self, how: How, now: i64) -> Option<Closed> {
        self.answering = None;
        if self.current.is_none() {
            return Some(self.close(now));
        }
        // Cleared and not by this answer: it was answered on the phone, so there's nothing left to
        // try. If the phone asks for the number, it was only cleared by being opened.
        let how = match how {
            How::Failed if self.cleared => How::Over,
            how => how,
        };
        // Once the phone has asked for the number, the box stays until the request is done.
        self.number = match (how, self.number) {
            (How::NeedsNumber, _) => NumberBox::Wanted,
            (How::Done, _) | (_, NumberBox::None) => NumberBox::None,
            (How::Failed, _) => NumberBox::Again,
            (How::Over, _) => NumberBox::Over,
        };
        if self.number != NumberBox::Wanted {
            self.hold = None;
        }
        self.drop_old(now);
        if how == How::Over && self.cleared && !self.waiting.is_empty() {
            return Some(self.close(now));
        }
        if how != How::Done {
            if let Some(i) = self.waiting.iter().position(|(w, _)| !self.holds(w)) {
                let new = self.waiting.remove(i);
                self.waiting.push(new);
                return Some(self.close(now));
            }
        }
        let stays = match how {
            How::Done => SAYS_DONE,
            // Long enough to read why.
            _ if self.cleared && how == How::Over => SAYS_WRONG,
            _ if self.keeps_the_box() || self.waiting.is_empty() => STAYS,
            _ => SAYS_WRONG,
        };
        self.until = now + stays.as_millis() as i64;
        None
    }

    /// The phone cleared a notification: a request that's gone was answered there. A code is still
    /// good after its notification is cleared.
    fn cleared_on_phone(&mut self, id: i64, now: i64) -> Option<Closed> {
        let gone = |s: &SignIn| s.notification_id == Some(id) && s.code.is_none();
        self.waiting.retain(|(w, _)| !gone(w));
        // The one being answered from here goes too, but its window still has to say how it went, or
        // take the number: opening the request is what clears it.
        if !self.current.as_ref().is_some_and(gone) {
            return None;
        }
        self.cleared = self.answering.is_some();
        let busy = self.cleared || self.number == NumberBox::Wanted;
        (!busy).then(|| self.close(now))
    }

    /// A request from the phone, not a code and not this PC's own authenticator. One that's being
    /// answered counts until that's over, also once its window is closed.
    fn is_asking(&self) -> bool {
        let current = self.current.as_ref();
        self.answering.is_some() || current.is_some_and(|s| s.code.is_none() && s.authenticator.is_none())
    }

    /// Whether this PC's own codes may have the window.
    fn free_for_codes(&self) -> bool {
        self.answering.is_none() && self.current.as_ref().is_none_or(|c| c.authenticator.is_some())
    }

    /// `code` went on the clipboard. Whether that's the code showing.
    fn copied(&mut self, code: &str) -> bool {
        for (w, _) in self.waiting.iter_mut().filter(|(w, _)| w.code.as_deref() == Some(code)) {
            w.copied = true;
        }
        let showing = self.current.as_mut().filter(|s| s.code.as_deref() == Some(code));
        showing.map(|s| s.copied = true).is_some()
    }

    fn covers(&self, id: i64, title: &str, code: Option<&str>) -> bool {
        self.current.as_ref().is_some_and(|s| {
            s.notification_id == Some(id) || s.code.as_deref().is_some_and(|c| code == Some(c) || title.contains(c))
        })
    }
}

/// Whether a text the phone sent at `sent` (UTC ms) is somebody signing in now. One whose time
/// isn't known might be days old, so it doesn't count.
pub fn is_fresh(sent: Option<i64>, now: i64) -> bool {
    sent.is_some_and(|at| (now - at).abs() < FRESH_MS)
}

/// Whether it's known to be from earlier. One whose time isn't known may just as well be new.
pub fn is_over(sent: Option<i64>, now: i64) -> bool {
    sent.is_some() && !is_fresh(sent, now)
}

static STATE: Mutex<State> = Mutex::new(State {
    current: None,
    turn: 0,
    until: 0,
    answering: None,
    pressed: false,
    cleared: false,
    number: NumberBox::None,
    hold: None,
    waiting: Vec::new(),
    last_code: None,
});

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What the window shows, for when its page loads.
pub fn showing() -> Option<SignIn> {
    let current = state().current.clone();
    current.map(|s| SignIn {
        hidden: crate::share_privacy::previews_hidden_now(),
        ..s
    })
}

/// Whether the window already says what a pop-up would: that notification, or that code.
pub fn covers(id: i64, title: &str, code: Option<&str>) -> bool {
    state().covers(id, title, code)
}

/// Whether a request to approve a sign-in is up right now. Nothing else touches the phone then.
pub fn is_asking() -> bool {
    state().is_asking()
}

/// Whether a request can be answered by pressing the buttons on the phone's screen: only in an app
/// that's there for it, and only when the phone doesn't offer both answers itself. A mail about a
/// sign-in is answered on the phone.
fn for_the_screen(s: &SignIn) -> bool {
    s.code.is_none() && (s.approve.is_none() || s.deny.is_none()) && allowed::is_sign_in_app(&s.app_id)
}

/// Somebody is signing in: bring the window up with it.
pub fn arrived(app: &AppHandle, mut s: SignIn) {
    let linked = || {
        app.try_state::<crate::commands::AppState>()
            .is_some_and(|a| a.phone.ready())
    };
    s.on_screen = for_the_screen(&s) && linked();
    s.offer_screen = for_the_screen(&s) && !s.on_screen;
    // Which of the phone's two actions came with it, never what it says.
    let kind = (s.code.is_some(), s.approve.is_some(), s.deny.is_some());
    let (up, answered) = {
        let mut state = state();
        (state.show(s, now_ms()), state.pressed.then_some(state.turn))
    };
    // One that has to wait can make the answered one close sooner, which its own timer doesn't know.
    if let Some(turn) = up.or(answered) {
        close_later(app, turn);
    }
    if up.is_none() {
        return;
    }
    log::info!(
        "sign-in window: up (code {}, approve {}, deny {})",
        kind.0,
        kind.1,
        kind.2
    );
    sync(app);
}

/// The one showing is gone: the window shows what waited for it, or closes.
fn closed_one(app: &AppHandle, Closed(next): Closed) {
    sync(app);
    if let Some(turn) = next {
        log::info!("sign-in window: up with the one that waited");
        close_later(app, turn);
    }
}

fn close_later(app: &AppHandle, turn: u64) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            let left = state().expire(turn, now_ms());
            match left {
                Err(left) => tokio::time::sleep(left).await,
                Ok(closed) => {
                    if let Some(closed) = closed {
                        closed_one(&app, closed);
                    }
                    return;
                }
            }
        }
    });
}

/// Bring the window up with this PC's own authenticator codes. False if a sign-in from the phone is
/// showing or being answered: that one stays. The authenticator closes its own window; there's no timer here.
pub fn show_authenticator(app: &AppHandle, live: crate::authenticator::Live) -> bool {
    let mut s = state();
    if !s.free_for_codes() {
        return false;
    }
    s.show(
        SignIn {
            authenticator: Some(live),
            ..SignIn::default()
        },
        now_ms(),
    );
    drop(s);
    sync(app);
    true
}

/// Change the codes showing. False if they aren't any more: closed, or a sign-in from the phone
/// took their place.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn update_authenticator(app: &AppHandle, live: crate::authenticator::Live) -> bool {
    let mut s = state();
    let Some(showing) = s.current.as_mut().and_then(|c| c.authenticator.as_mut()) else {
        return false;
    };
    if *showing != live {
        *showing = live;
        drop(s);
        sync(app);
    }
    true
}

pub fn close_authenticator(app: &AppHandle) {
    let mut s = state();
    if matches!(&s.current, Some(c) if c.authenticator.is_some()) {
        let closed = s.close(now_ms());
        drop(s);
        closed_one(app, closed);
    }
}

/// Somebody pressed something in the window: the keyboard goes back to where it was.
pub fn hand_keyboard_back(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(LABEL) {
        give_keyboard_back(&w);
    }
}

/// The owner pressed Approve or Deny in the window, for a request the phone offers no actions for:
/// press it on the phone's screen. `number` is what they typed, once the phone has asked for one.
/// Only the window's own command calls this, so nothing but that click can.
pub async fn answer(
    app: &AppHandle,
    link: &Arc<PhoneLink>,
    approve: bool,
    number: Option<&str>,
) -> Result<Answered, String> {
    let number = number.map(str::trim).filter(|n| !n.is_empty());
    if number.is_some_and(|n| n.len() > 8 || !n.bytes().all(|b| b.is_ascii_digit())) {
        return Err("Type just the digits your browser shows.".into());
    }
    let begun = {
        let mut s = state();
        let begun = s.begin();
        if begun.is_some() && s.hold.is_none() {
            s.hold = Some(link.hold());
        }
        begun
    };
    let Some((turn, app_id)) = begun else {
        return Err("Pickup is already on it.".into());
    };
    // Its own task, so it finishes, and is over, whatever happens to the window.
    let (link, number) = (link.clone(), number.map(str::to_string));
    let window = app.clone();
    let work = tokio::spawn(async move {
        // The app may want Face ID before it opens.
        let phone = Patient::new(&link, || Ok(()), waiting::owner(&window, &["main", LABEL]));
        let answer = async {
            link.clicked().await;
            duo::answer(&phone, &app_id, approve, number.as_deref(), |doing| {
                let _ = window.emit_to(LABEL, DOING, doing);
            })
            .await
        };
        // The app has given up on the request by then, and the owner has had their time to unlock it.
        tokio::time::timeout(STAYS + waiting::MOST, answer)
            .await
            .unwrap_or_else(|_| {
                Err(Trouble::Says(
                    "That took too long, so it may or may not have gone through. Check your iPhone.".into(),
                ))
            })
    });
    let (how, answered) = match work.await {
        Ok(Ok(Answered::NeedsNumber)) => (How::NeedsNumber, Ok(Answered::NeedsNumber)),
        Ok(Ok(done)) => (How::Done, Ok(done)),
        Ok(Err(t)) => (
            if duo::is_over(&t) { How::Over } else { How::Failed },
            Err(match t {
                Trouble::Locked => format!(
                    "Unlock your iPhone once, then press {} again.",
                    if approve { "Approve" } else { "Deny" }
                ),
                t => t.to_string(),
            }),
        ),
        Err(_) => (
            How::Failed,
            Err("Something went wrong in Pickup. Answer it on your iPhone.".into()),
        ),
    };
    match &answered {
        Ok(a) => log::info!("sign-in window: on the phone's screen: {a:?}"),
        Err(_) => log::info!("sign-in window: on the phone's screen: not done"),
    }
    let (closed, typing) = {
        let mut s = state();
        (s.finish(how, now_ms()), s.number != NumberBox::None)
    };
    if let Some(closed) = closed {
        closed_one(app, closed);
        return answered;
    }
    close_later(app, turn);
    // The digits have to be typed here, the one time this window takes the keyboard. It keeps it
    // for as long as the box is there, so a number that didn't work can be typed again.
    if let Some(w) = app.get_webview_window(LABEL) {
        if let Err(e) = keyboard(&w, typing) {
            log::warn!("sign-in window: {e}");
        }
        if !typing && how == How::Done {
            give_keyboard_back(&w);
        }
    }
    answered
}

/// Debug builds only: `PRETEND_SIGN_IN=code` (or `request`, or `screen` for a request the phone
/// offers no actions for) brings the window up with a made-up
/// sign-in 6 seconds after the app starts, to look at it without a phone.
#[cfg(debug_assertions)]
pub fn pretend(app: &AppHandle) {
    let s = match std::env::var("PRETEND_SIGN_IN").as_deref() {
        Ok("code") => SignIn {
            app_id: "com.apple.MobileSMS".into(),
            app_name: Some("Messages".into()),
            from: "72975".into(),
            text: "Your Acme verification code is 731 904.".into(),
            code: Some("731904".into()),
            shown: Some("731 904".into()),
            ..SignIn::default()
        },
        Ok(kind @ ("request" | "screen")) => SignIn {
            notification_id: Some(-1),
            app_id: "com.duosecurity.DuoMobile".into(),
            app_name: Some("Duo Mobile".into()),
            from: "Duo Mobile".into(),
            text: "Verify your identity".into(),
            approve: (kind == "request").then(|| "Approve".into()),
            deny: (kind == "request").then(|| "Deny".into()),
            ..SignIn::default()
        },
        _ => return,
    };
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(6));
        arrived(&app, s);
    });
}

/// Closed with its button.
pub fn dismiss(app: &AppHandle) {
    let closed = state().close(now_ms());
    closed_one(app, closed);
}

/// The phone cleared notification `id`.
pub fn cleared_on_phone(app: &AppHandle, id: i64) {
    let closed = state().cleared_on_phone(id, now_ms());
    if let Some(closed) = closed {
        closed_one(app, closed);
    }
}

/// `code` went on the clipboard.
pub fn copied(app: &AppHandle, code: &str) {
    if state().copied(code) {
        sync(app);
    }
}

pub const WINDOW: CornerWindow = CornerWindow {
    label: LABEL,
    page: "sign-in.html",
    title: "Sign-in from your iPhone",
    size: LogicalSize::new(360.0, 184.0),
};

/// Make the window match what's showing: open it, update it or close it. Always on its own thread,
/// one at a time: a window can't be made on the main thread's event loop from here, and two
/// sign-ins at once must not make two.
fn sync(app: &AppHandle) {
    static ONE: Mutex<()> = Mutex::new(());
    let app = app.clone();
    std::thread::spawn(move || {
        let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(w) = WINDOW.there(&app) {
            give_keyboard_back(&w);
            // Only the box for the number needs the keyboard, not what came after it.
            if state().number == NumberBox::None {
                let _ = keyboard(&w, false);
            }
        }
        let done = match (showing(), WINDOW.there(&app)) {
            (Some(s), Some(_)) => app.emit_to(LABEL, EVENT, s),
            (Some(_), None) => WINDOW.open(&app, |shown| {
                if let Err(e) = shown {
                    log::error!("sign-in window: {e}");
                }
            }),
            (None, Some(w)) => WINDOW.close(&app, &w),
            (None, None) => Ok(()),
        };
        if let Err(e) = done {
            log::error!("sign-in window: {e}");
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ancs::{Category, EventFlags, NotificationAttributes};
    use crate::store::{NewNotification, Store};

    fn code(code: &str) -> SignIn {
        SignIn {
            notification_id: Some(1),
            code: Some(code.into()),
            ..Default::default()
        }
    }

    fn request(id: i64) -> SignIn {
        SignIn {
            notification_id: Some(id),
            app_id: "com.duosecurity.DuoMobile".into(),
            ..Default::default()
        }
    }

    #[test]
    fn only_a_request_from_the_phone_keeps_ai_tools_off_it() {
        let mut s = State::default();
        assert!(!s.is_asking());
        s.show(code("482193"), 0);
        assert!(!s.is_asking());
        s.show(
            SignIn {
                authenticator: Some(crate::authenticator::Live::default()),
                ..Default::default()
            },
            0,
        );
        assert!(!s.is_asking(), "this PC's own codes");
        s.show(request(2), 0);
        assert!(s.is_asking());
    }

    #[test]
    fn the_notification_and_the_text_for_one_code_show_once() {
        let mut s = State::default();
        assert!(s.show(code("482193"), 0).is_some());
        assert!(s.show(code("482193"), 5_000).is_none());
        assert!(s.show(code("771204"), 6_000).is_some(), "a different code");
        assert!(s.show(code("771204"), 6_000 + FRESH_MS).is_some(), "sent again later");
    }

    #[test]
    fn an_old_timer_leaves_a_newer_sign_in_alone() {
        let mut s = State::default();
        let first = s.show(code("482193"), 0).unwrap();
        let second = s.show(request(7), 1).unwrap();
        let later = STAYS.as_millis() as i64 + 1;
        assert_eq!(s.expire(first, later), Ok(None));
        assert!(s.current.is_some());
        assert_eq!(s.expire(second, 1_001), Err(STAYS - Duration::from_secs(1)));
        assert_eq!(s.expire(second, later), Ok(Some(Closed(None))));
        assert_eq!(s.expire(second, later), Ok(None), "already closed");
    }

    #[test]
    fn it_stays_up_while_its_answered_on_the_phones_screen() {
        let mut s = State::default();
        s.show(request(7), 0);
        assert_eq!(s.begin(), None, "that isn't set up");
        s.show(
            SignIn {
                on_screen: true,
                ..request(7)
            },
            0,
        );
        let (turn, app) = s.begin().unwrap();
        assert_eq!(app, "com.duosecurity.DuoMobile");
        assert_eq!(s.begin(), None, "one press at a time");
        // The phone clears the notification because of what's being pressed there.
        assert_eq!(s.cleared_on_phone(7, 500), None);
        assert!(s.expire(turn, i64::MAX).is_err());
        assert_eq!(s.finish(How::Done, 1_000), None);
        assert_eq!(s.expire(turn, 1_000), Err(SAYS_DONE));
        assert!(s.expire(turn, 1_000 + ms(SAYS_DONE)).unwrap().is_some());
        // A code is never answered on the screen.
        s.show(
            SignIn {
                on_screen: true,
                ..code("482193")
            },
            0,
        );
        assert_eq!(s.begin(), None);
    }

    fn ms(d: Duration) -> i64 {
        d.as_millis() as i64
    }

    fn showing(s: &State) -> (Option<i64>, Option<&str>) {
        let c = s.current.as_ref().unwrap();
        (c.notification_id, c.code.as_deref())
    }

    fn on_screen(id: i64) -> SignIn {
        SignIn {
            on_screen: true,
            ..request(id)
        }
    }

    #[test]
    fn what_arrives_during_an_answer_waits_until_its_over() {
        let mut s = State::default();
        s.show(on_screen(7), 0);
        let (turn, _) = s.begin().unwrap();
        assert_eq!(s.show(code("482193"), 1_000), None);
        assert!(s.show(code("482193"), 1_500).is_none(), "its text, too");
        assert_eq!(showing(&s), (Some(7), None));
        s.copied("482193");
        assert_eq!(s.finish(How::Done, 12_000), None, "it says so first");
        let over = 12_000 + ms(SAYS_DONE);
        let Ok(Some(Closed(Some(after)))) = s.expire(turn, over) else {
            panic!("it's up in the same go")
        };
        assert!(after > turn);
        assert_eq!(showing(&s), (Some(1), Some("482193")));
        assert!(s.current.as_ref().unwrap().copied);
        assert_eq!(s.expire(after, over), Err(STAYS), "its time starts now");
        assert_eq!(s.close(over), Closed(None), "once");
    }

    #[test]
    fn nothing_takes_the_number_box_away_while_the_phone_waits_for_it() {
        let mut s = State::default();
        s.show(on_screen(7), 0);
        let (turn, _) = s.begin().unwrap();
        // The app says it again, and a code comes in.
        assert_eq!(s.show(on_screen(8), 1_000), None);
        assert_eq!(s.finish(How::NeedsNumber, 5_000), None);
        assert_eq!(s.show(on_screen(9), 6_000), None);
        assert_eq!(s.show(code("482193"), 6_500), None);
        assert_eq!(s.cleared_on_phone(7, 7_000), None, "opening it cleared it");
        assert_eq!(showing(&s), (Some(7), None));
        assert_eq!(
            s.expire(turn, 7_000),
            Err(STAYS - Duration::from_secs(2)),
            "all its time"
        );
        // A number that didn't work can be typed again.
        s.begin().unwrap();
        assert_eq!(s.finish(How::Failed, 10_000), None);
        assert_eq!(showing(&s), (Some(7), None));
        // Told to send a new one: the one that's here is it.
        s.begin().unwrap();
        assert!(s.finish(How::Over, 20_000).is_some());
        assert_eq!(showing(&s), (Some(9), None));
        assert_eq!(s.number, NumberBox::None);
        assert!(s.close(21_000).0.is_some());
        assert_eq!(showing(&s), (Some(1), Some("482193")), "and the code after it");
    }

    #[test]
    fn a_request_answered_on_the_phone_meanwhile_doesnt_stay() {
        let start = || {
            let mut s = State::default();
            s.show(on_screen(7), 0);
            let (turn, _) = s.begin().unwrap();
            assert_eq!(s.cleared_on_phone(7, 1_000), None);
            (s, turn)
        };
        for how in [How::Failed, How::Over] {
            // It says what went wrong, and not for longer than that takes to read.
            let (mut s, turn) = start();
            assert_eq!(s.finish(how, 5_000), None);
            assert!(s.expire(turn, 5_000 + ms(SAYS_WRONG)).unwrap().is_some());
            // Something waits: that's up right away.
            let (mut s, _) = start();
            s.show(code("482193"), 2_000);
            assert!(s.finish(how, 5_000).unwrap().0.is_some());
            assert_eq!(showing(&s), (Some(1), Some("482193")));
        }
        // Opening it cleared it, and it wants the number: it's alive.
        let (mut s, turn) = start();
        assert_eq!(s.finish(How::NeedsNumber, 5_000), None);
        assert_eq!(s.expire(turn, 5_000), Err(STAYS));
        s.begin().unwrap();
        assert_eq!(s.finish(How::Failed, 9_000), None);
        assert_eq!(s.number, NumberBox::Again, "that one wasn't cleared");
    }

    #[test]
    fn a_changed_notification_isnt_a_new_request() {
        let mut s = State::default();
        s.show(on_screen(7), 0);
        s.begin().unwrap();
        assert_eq!(s.show(on_screen(7), 1_000), None);
        assert_eq!(s.finish(How::Failed, 5_000), None);
        assert_eq!(s.close(6_000), Closed(None), "it isn't shown again");
    }

    #[test]
    fn the_phone_is_kept_awake_for_the_whole_answer_and_never_longer() {
        let dir = std::env::temp_dir().join(format!("pickup-sign-in-{}", std::process::id()));
        let link = PhoneLink::new(Arc::new(Store::in_memory().unwrap()), &dir);
        // As far as the number box, and how it ends from there.
        let ends = |end: &dyn Fn(&mut State, u64)| {
            let mut s = State::default();
            s.show(on_screen(7), 0);
            s.hold = Some(link.hold());
            let (turn, _) = s.begin().unwrap();
            assert_eq!(s.finish(How::NeedsNumber, 5_000), None);
            assert!(link.held(), "while the number is typed");
            end(&mut s, turn);
            assert!(!link.held());
        };
        for how in [How::Done, How::Failed, How::Over] {
            ends(&|s, _| {
                s.begin().unwrap();
                assert!(link.held());
                assert_eq!(s.finish(how, 9_000), None);
            });
        }
        ends(&|s, _| assert_eq!(s.close(6_000), Closed(None)));
        ends(&|s, turn| {
            assert!(s.expire(turn, 5_000 + ms(STAYS) - 1).is_err());
            assert!(link.held());
            assert!(s.expire(turn, 5_000 + ms(STAYS)).unwrap().is_some());
        });
        // Closed in the middle of a press: until that press is over.
        ends(&|s, _| {
            s.begin().unwrap();
            assert_eq!(s.close(6_000), Closed(None));
            assert!(link.held());
            assert!(s.finish(How::NeedsNumber, 9_000).is_some());
        });
    }

    #[test]
    fn a_failed_answer_doesnt_hold_a_code_up_for_long() {
        for before in [true, false] {
            let mut s = State::default();
            s.show(on_screen(7), 0);
            let (turn, _) = s.begin().unwrap();
            if before {
                s.show(code("482193"), 1_000);
            }
            assert_eq!(s.finish(How::Failed, 5_000), None, "it says what went wrong");
            if !before {
                assert_eq!(s.expire(turn, 5_000), Err(STAYS), "nothing is waiting");
                s.show(code("482193"), 5_000);
            }
            assert_eq!(s.expire(turn, 5_000), Err(SAYS_WRONG));
            assert!(s.expire(turn, 5_000 + ms(SAYS_WRONG)).unwrap().is_some());
            assert_eq!(showing(&s), (Some(1), Some("482193")));
        }
    }

    #[test]
    fn what_waited_isnt_shown_when_its_over_too() {
        let waited = |s: SignIn, until: i64| {
            let mut state = State::default();
            state.show(on_screen(7), 0);
            state.begin().unwrap();
            state.show(s, 1_000);
            assert_eq!(state.cleared_on_phone(8, 2_000), None);
            assert_eq!(state.close(3_000), Closed(None));
            state.finish(How::Done, until).unwrap().0.is_some()
        };
        assert!(!waited(on_screen(8), 4_000), "cleared on the phone meanwhile");
        assert!(waited(on_screen(9), 4_000));
        assert!(!waited(on_screen(9), 1_000 + ms(STAYS)), "Duo has given up on it");
        assert!(waited(code("482193"), 1_000 + ms(STAYS)));
        assert!(!waited(code("482193"), 1_000 + ms(CODE_LASTS)));
    }

    #[test]
    fn a_new_request_from_the_same_app_takes_over_from_one_that_didnt_work() {
        let mut s = State::default();
        s.show(on_screen(7), 0);
        s.begin().unwrap();
        s.show(on_screen(8), 1_000);
        s.show(code("482193"), 2_000);
        assert_eq!(showing(&s), (Some(7), None));
        assert!(s.finish(How::Failed, 5_000).is_some());
        assert_eq!(showing(&s), (Some(8), None));
        // Also one that comes after.
        s.begin().unwrap();
        assert_eq!(s.finish(How::Failed, 6_000), None);
        assert!(s.show(on_screen(9), 7_000).is_some());
    }

    #[test]
    fn the_box_for_the_number_keeps_the_keyboard_until_its_done() {
        let mut s = State::default();
        s.show(on_screen(7), 0);
        let mut press = |how| {
            s.begin().unwrap();
            let _ = s.finish(how, 0);
            s.number != NumberBox::None
        };
        assert!(!press(How::Failed), "a locked phone, before it asked");
        assert!(press(How::NeedsNumber));
        assert!(press(How::Failed), "a locked phone or no answer");
        assert!(press(How::Over), "a wrong number");
        assert!(press(How::NeedsNumber));
        assert!(!press(How::Done));
    }

    #[test]
    fn closing_the_window_doesnt_end_the_answer() {
        let mut s = State::default();
        s.show(on_screen(7), 0);
        s.begin().unwrap();
        assert_eq!(s.close(500), Closed(None));
        assert!(s.is_asking(), "still being pressed on the phone");
        assert!(!s.free_for_codes());
        assert_eq!(s.show(code("482193"), 1_000), None);
        // What waited has the window in the same go, before this PC's own codes could take it.
        assert!(s.finish(How::Done, 2_000).unwrap().0.is_some());
        assert!(!s.is_asking() && !s.free_for_codes());
        assert_eq!(showing(&s), (Some(1), Some("482193")));
    }

    #[test]
    fn only_a_sign_in_app_is_answered_on_the_phones_screen() {
        assert!(for_the_screen(&request(7)));
        let mail = SignIn {
            app_id: "com.google.Gmail".into(),
            text: "Approve sign-in".into(),
            ..request(7)
        };
        assert!(!for_the_screen(&mail));
        assert!(!for_the_screen(&code("482193")));
        let offered = SignIn {
            approve: Some("Approve".into()),
            deny: Some("Deny".into()),
            ..request(7)
        };
        assert!(!for_the_screen(&offered), "the phone has the buttons");
    }

    #[test]
    fn a_request_answered_on_the_phone_closes_but_a_code_stays() {
        let mut s = State::default();
        s.show(request(7), 0);
        assert_eq!(s.cleared_on_phone(8, 0), None);
        assert_eq!(s.cleared_on_phone(7, 0), Some(Closed(None)));
        s.show(code("482193"), 0);
        assert_eq!(s.cleared_on_phone(1, 0), None);
        assert!(s.current.is_some());
    }

    #[test]
    fn copied_only_marks_the_code_showing() {
        let mut s = State::default();
        s.show(code("482193"), 0);
        assert!(!s.copied("771204"));
        assert!(!s.current.as_ref().unwrap().copied);
        assert!(s.copied("482193"));
        assert!(s.current.unwrap().copied);
    }

    #[test]
    fn a_pop_up_saying_the_same_thing_is_covered() {
        let mut s = State::default();
        assert!(!s.covers(1, "Chase", Some("482193")), "nothing is showing");
        s.show(code("482193"), 0);
        assert!(s.covers(1, "Messages", None), "the same notification");
        assert!(s.covers(90, "482193 copied, from Chase", None), "its text, copied");
        assert!(s.covers(90, "Chase", Some("482193")), "its text, not copied");
        assert!(!s.covers(2, "Zoe", None));
    }

    fn notification(text: &str, positive: &str, negative: &str) -> StoredNotification {
        let flags = EventFlags {
            positive_action: !positive.is_empty(),
            negative_action: !negative.is_empty(),
            ..Default::default()
        };
        let attrs = NotificationAttributes {
            app_id: "com.duosecurity.DuoMobile".into(),
            title: "Login request".into(),
            message: text.into(),
            positive_label: positive.into(),
            negative_label: negative.into(),
            ..Default::default()
        };
        let store = Store::in_memory().unwrap();
        store
            .upsert_notification(&NewNotification {
                session: "s",
                uid: 1,
                category: Category::Other,
                flags,
                attrs: &attrs,
                received_at: 0,
            })
            .unwrap()
    }

    #[test]
    fn a_request_offers_the_phones_two_actions_and_nothing_less() {
        let both = SignIn::from_notification(&notification("Approve this sign-in?", "Approve", "Deny"));
        assert_eq!(
            (both.approve.as_deref(), both.deny.as_deref()),
            (Some("Approve"), Some("Deny"))
        );
        let clear_only = SignIn::from_notification(&notification("Approve this sign-in?", "", "Clear"));
        assert_eq!((clear_only.approve, clear_only.deny), (None, None));
        let code = SignIn::from_notification(&notification("Your code is 482 193", "Approve", "Deny"));
        assert_eq!(
            (code.code.as_deref(), code.shown.as_deref()),
            (Some("482193"), Some("482 193"))
        );
        assert_eq!((code.approve, code.deny), (None, None));
    }

    #[test]
    fn only_a_text_from_the_last_two_minutes_is_fresh() {
        let now = 1_800_000_000_000;
        assert!(is_fresh(Some(now - 5_000), now));
        assert!(is_fresh(Some(now + 5_000), now), "the phone's clock is a little ahead");
        assert!(!is_fresh(Some(now - FRESH_MS), now));
        assert!(!is_fresh(None, now));
        assert!(
            is_over(Some(now - 20 * 60 * 60 * 1000), now),
            "yesterday's, whatever the iPhone calls it"
        );
        assert!(!is_over(Some(now - 5_000), now));
        assert!(!is_over(None, now), "nobody knows, so it may be new");
    }
}
