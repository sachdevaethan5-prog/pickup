//! The bar's window: a small bitmap on the desktop, with a thread of its own that sleeps until Windows or
//! Pickup has something to say to it.
//!
//! It's drawn when what it says has changed, and then left alone: Windows keeps the picture. While it moves
//! it's drawn once for every picture the screen shows, and [`look::MOVES`] later that's over. Windows says
//! when another window comes to the front, when something fills the screen, when the PC is locked and when
//! the screen changes, so nobody has to look. Nothing is drawn while it can't be seen.
//!
//! **The mouse.** At rest it takes the mouse, so Windows tells it of the first move onto it. Then it goes
//! glass and lets everything through to what's under it, also the click that follows. From there on nobody
//! tells it about the mouse any more, so a timer looks every [`LOOKS_EVERY`] whether it has left. After that
//! there's no timer and it takes the mouse again. It never takes the keyboard.
//!
//! Held still for [`look::RESTS`] the mouse opens the card, in this same window. Its first line is the bar and
//! still lets clicks through, the rest of it takes them.

use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use windows::core::{w, BOOL, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM};
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromPoint, AC_SRC_ALPHA, AC_SRC_OVER, BLENDFUNCTION, MONITORINFO, MONITOR_DEFAULTTOPRIMARY,
};
use windows::Win32::System::Registry::{
    RegGetValueW, HKEY_CURRENT_USER, REG_VALUE_TYPE, RRF_RT_REG_BINARY, RRF_RT_REG_DWORD,
};
use windows::Win32::System::RemoteDesktop::{WTSRegisterSessionNotification, NOTIFY_FOR_THIS_SESSION};
use windows::Win32::UI::Accessibility::{SetWinEventHook, HWINEVENTHOOK};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Shell::{SHAppBarMessage, ABM_NEW, ABN_FULLSCREENAPP, APPBARDATA};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, GetWindowLongPtrW, KillTimer, LoadCursorW,
    PeekMessageW, PostMessageW, RegisterClassW, RegisterWindowMessageW, SetTimer, SetWindowDisplayAffinity,
    SetWindowLongPtrW, SetWindowPos, ShowWindow, SystemParametersInfoW, UpdateLayeredWindow, EVENT_SYSTEM_FOREGROUND,
    GWL_EXSTYLE, HWND_TOPMOST, IDC_ARROW, MA_NOACTIVATE, MSG, PM_REMOVE, SPI_GETCLIENTAREAANIMATION, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SW_HIDE, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, ULW_ALPHA,
    WDA_EXCLUDEFROMCAPTURE, WDA_NONE, WINEVENT_OUTOFCONTEXT, WM_APP, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_QUIT, WM_SETTINGCHANGE, WM_TIMER, WM_WTSSESSION_CHANGE, WNDCLASSW,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP, WTS_SESSION_LOCK,
    WTS_SESSION_UNLOCK,
};

use super::card::{self, Button, More};
use super::draw::{Canvas, Pen};
use super::strip::look::{self, Colors};
use super::strip::{over_the_edge, Frame, Motion, Strip};
use crate::share_privacy::{full_screen_now, idle_for, pc_locked};

/// Something to see to, posted to its own thread. What it is stands in the first number.
const WM_SEE: u32 = WM_APP + 1;
/// From the shell, for a window that asked to be told when something fills the screen.
const WM_SHELL: u32 = WM_APP + 2;

const LOOK: usize = 0;
const FRONT: usize = 1;
const SCREEN: usize = 2;
const LOCKED: usize = 3;
const UNLOCKED: usize = 4;
const SHELL_IS_BACK: usize = 5;
const FOLD: usize = 6;

const MOUSE_TIMER: usize = 1;
const LOOKS_EVERY: Duration = Duration::from_millis(100);
/// With the card open, where there's something to press right under the line that lets clicks through.
const LOOKS_AT_THE_CARD: Duration = Duration::from_millis(30);
/// Another window is in front, but it may take a moment until it fills the screen. Once.
const AGAIN_TIMER: usize = 2;
const LOOKS_AGAIN: Duration = Duration::from_millis(600);
/// A word has been there long enough. Once.
const WORD_TIMER: usize = 3;

/// What it should be.
#[derive(Debug, Clone, Default)]
pub struct Want {
    /// Nothing: it's switched off, or there's no iPhone.
    pub strip: Option<Strip>,
    /// For the card. Nothing: it doesn't open, while others see the screen.
    pub more: Option<More>,
    /// On the right side, not in the middle.
    pub right: bool,
    /// Left out of what other programs see of the screen: a meeting, a recording, a screenshot.
    pub private: bool,
}

static WANT: Mutex<Option<Want>> = Mutex::new(None);
/// Something else hangs there now.
static COVERED: AtomicBool = AtomicBool::new(false);
/// The card is open, or on its way back.
static OPEN: AtomicBool = AtomicBool::new(false);
static WINDOW: AtomicIsize = AtomicIsize::new(0);
/// How wide it is on the screen, before display scaling, as bits. 0: it isn't there.
static WIDTH: AtomicU32 = AtomicU32::new(0);
/// The box that goes back into it: how wide and how high.
static FROM: Mutex<Option<(f32, f32)>> = Mutex::new(None);

fn want() -> MutexGuard<'static, Option<Want>> {
    WANT.lock().unwrap_or_else(PoisonError::into_inner)
}

/// From any thread. The window is made the first time there's something to show.
pub fn show(new: Want) {
    let first = {
        let mut want = want();
        let there = want.is_some();
        if !there && new.strip.is_none() {
            return;
        }
        *want = Some(new);
        !there
    };
    if !first {
        return see_to(LOOK);
    }
    let spawned = std::thread::Builder::new().name("tug-bar".into()).spawn(run);
    if let Err(e) = spawned {
        log::error!("bar: {e}");
    }
}

/// Pickup's window with calls and pop-ups is there now, or gone. It hangs in the same place.
pub fn covered(on: bool) {
    if COVERED.swap(on, Ordering::SeqCst) != on {
        see_to(LOOK);
    }
}

/// How wide it is, while it's on the screen.
pub fn width() -> Option<f32> {
    Some(f32::from_bits(WIDTH.load(Ordering::SeqCst))).filter(|w| *w > 0.0)
}

/// What hung there goes back into it: it comes as a box of that size, right over it, and gets smaller. Once
/// it's on the screen this returns, and what's under it can go. Not at all if it can't be seen now.
pub fn returns(width: f32, height: f32) {
    if !there() || !COVERED.load(Ordering::SeqCst) {
        return covered(false);
    }
    *FROM.lock().unwrap_or_else(PoisonError::into_inner) = Some((width, height));
    covered(false);
    let since = Instant::now();
    while self::width().is_none() && since.elapsed() < Duration::from_millis(120) {
        std::thread::sleep(Duration::from_millis(4));
    }
    // SAFETY: no arguments.
    let _ = unsafe { DwmFlush() };
}

/// Something is about to hang there, which comes out of the bar and not out of its card. Returns once it's
/// only the bar.
pub fn folds() {
    if !OPEN.load(Ordering::SeqCst) {
        return;
    }
    see_to(FOLD);
    let since = Instant::now();
    while OPEN.load(Ordering::SeqCst) && since.elapsed() < 2 * look::MOVES {
        std::thread::sleep(Duration::from_millis(16));
    }
}

/// It hangs on the main screen, or will again: what else hangs from a screen's top does it there too.
pub fn there() -> bool {
    want().as_ref().is_some_and(|w| w.strip.is_some())
}

fn see_to(what: usize) {
    let hwnd = HWND(WINDOW.load(Ordering::SeqCst) as *mut _);
    if !hwnd.is_invalid() {
        // SAFETY: a plain message to Pickup's own window, which is never closed.
        let _ = unsafe { PostMessageW(Some(hwnd), WM_SEE, WPARAM(what), LPARAM(0)) };
    }
}

fn run() {
    #[cfg(test)]
    seen::move_there();
    match Ui::new() {
        Ok(mut ui) => ui.live(),
        Err(e) => log::error!("bar: {e}"),
    }
}

/// Where it hangs, in pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Place {
    top: i32,
    /// Its middle, or its right edge.
    x: i32,
    right: bool,
    scale: f32,
}

impl Place {
    /// On the main screen, under a taskbar that's at the top.
    fn now(right: bool) -> Place {
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let (mut dpi, mut same) = (96, 96);
        // SAFETY: they only write to what's passed, which outlives the calls.
        unsafe {
            let screen = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
            let _ = GetMonitorInfoW(screen, &mut info);
            let _ = GetDpiForMonitor(screen, MDT_EFFECTIVE_DPI, &mut dpi, &mut same);
        }
        let (area, scale) = (info.rcWork, dpi as f32 / 96.0);
        let x = if right {
            area.right - (look::RIGHT_BY * scale) as i32
        } else {
            area.left + (area.right - area.left) / 2
        };
        Place {
            top: area.top,
            x,
            right,
            scale,
        }
    }

    /// The left edge of something this wide.
    fn left(&self, width: f32) -> f32 {
        self.x as f32 - if self.right { width } else { width / 2.0 }
    }
}

/// How much of it shows, on its way from one to the other.
#[derive(Clone, Copy)]
struct Fade {
    from: f32,
    to: f32,
    since: Instant,
}

impl Fade {
    fn now(&self) -> f32 {
        let part = self.since.elapsed().as_secs_f32() / look::GLASS_TAKES.as_secs_f32();
        if part >= 1.0 {
            return self.to;
        }
        self.from + (self.to - self.from) * part
    }
}

struct Ui {
    hwnd: HWND,
    pen: Option<Pen>,
    canvas: Option<Canvas>,
    /// `canvas` has the picture of `frame`. A bar that only turns to glass isn't drawn again.
    drawn: bool,
    /// What it says now. Nothing: it isn't there.
    strip: Option<Strip>,
    /// Said for a moment, about a change.
    word: Option<String>,
    colors: Colors,
    place: Place,
    frame: Frame,
    motion: Option<(Motion, Instant)>,
    /// It comes down from the screen's edge, or goes up over it (`true`), since then. Going, it has no
    /// `strip` any more.
    slide: Option<(bool, Instant)>,
    solid: f32,
    fade: Option<Fade>,
    glass: bool,
    more: Option<More>,
    open: bool,
    /// The button the mouse is on, and the one it was pressed on.
    hot: Option<Button>,
    pressed: Option<Button>,
    /// Where the mouse has been still, and since when.
    rests: Option<(POINT, Instant)>,
    /// Not again before the mouse has left: something was pressed under it, or the card was closed.
    shut: bool,
    /// The mouse isn't on the card any more since then.
    left: Option<Instant>,
    /// Where the mouse was when the bar came. There it hasn't come to the bar.
    met: Option<POINT>,
    locked: bool,
    private: bool,
}

impl Ui {
    fn new() -> windows::core::Result<Ui> {
        // SAFETY: a class and a window of this thread. Their names are 'static, and the window is there for
        // the rest of Pickup's life, so nothing can come for one that's gone.
        let hwnd = unsafe {
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(proc),
                lpszClassName: w!("PickupBar"),
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                ..Default::default()
            });
            CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED,
                w!("PickupBar"),
                w!("Pickup"),
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                None,
                None,
            )?
        };
        WINDOW.store(hwnd.0 as isize, Ordering::SeqCst);
        // SAFETY: plain calls for the window just made. The hook's function is there as long as Pickup is.
        unsafe {
            if let Err(e) = WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION) {
                log::warn!("bar: won't hear when the PC is locked ({e})");
            }
            let (event, own) = (EVENT_SYSTEM_FOREGROUND, WINEVENT_OUTOFCONTEXT);
            SetWinEventHook(event, event, None, Some(another_in_front), 0, 0, own);
        }
        let ui = Ui {
            hwnd,
            pen: None,
            canvas: None,
            drawn: false,
            strip: None,
            word: None,
            colors: colors(),
            place: Place::now(false),
            frame: Frame::default(),
            motion: None,
            slide: None,
            solid: 1.0,
            fade: None,
            glass: false,
            more: None,
            open: false,
            hot: None,
            pressed: None,
            rests: None,
            shut: false,
            left: None,
            met: None,
            locked: pc_locked(),
            private: false,
        };
        ui.ask_the_shell();
        Ok(ui)
    }

    /// To be told when something fills the screen. That's told to bars at the screen's edge. This one takes
    /// no room there, so windows still go up to the top.
    fn ask_the_shell(&self) {
        let mut bar = APPBARDATA {
            cbSize: size_of::<APPBARDATA>() as u32,
            hWnd: self.hwnd,
            uCallbackMessage: WM_SHELL,
            ..Default::default()
        };
        // SAFETY: it reads a struct whose size is set.
        if unsafe { SHAppBarMessage(ABM_NEW, &mut bar) } == 0 {
            log::warn!("bar: won't hear when something fills the screen");
        }
    }

    fn live(&mut self) {
        // SAFETY: only its own class is looked up, by a 'static name.
        let shell_is_back = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
        SHELL.store(shell_is_back as isize, Ordering::SeqCst);
        self.see(LOOK);
        let mut msg = MSG::default();
        loop {
            // SAFETY: an ordinary message loop. In between pictures it only takes what's there.
            unsafe {
                if !self.moves() {
                    if GetMessageW(&mut msg, None, 0, 0).0 <= 0 {
                        return;
                    }
                    self.hear(&msg);
                }
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    if msg.message == WM_QUIT {
                        return;
                    }
                    self.hear(&msg);
                }
            }
            if self.moves() {
                self.step();
                // Until the screen has shown it.
                // SAFETY: no arguments.
                if unsafe { DwmFlush() }.is_err() {
                    std::thread::sleep(Duration::from_millis(16));
                }
            }
        }
    }

    fn hear(&mut self, msg: &MSG) {
        #[cfg(test)]
        seen::WAKES.fetch_add(1, Ordering::SeqCst);
        match msg.message {
            WM_SEE => self.see(msg.wParam.0),
            WM_MOUSEMOVE => self.mouse_is_on_it(mouse()),
            WM_LBUTTONDOWN => self.pressed = self.button_at(mouse()),
            WM_LBUTTONUP => {
                let button = self.pressed.take().filter(|b| self.button_at(mouse()) == Some(*b));
                if let Some(button) = button {
                    self.closes();
                    super::pressed(button);
                }
            }
            WM_TIMER if msg.wParam.0 == MOUSE_TIMER => self.where_is_the_mouse(),
            WM_TIMER if msg.wParam.0 == WORD_TIMER => {
                self.no_timer(WORD_TIMER);
                self.word = None;
                self.draws(true);
            }
            WM_TIMER => {
                self.no_timer(AGAIN_TIMER);
                self.see(LOOK);
            }
            // SAFETY: a message Windows gave for this thread's window.
            _ => {
                unsafe { DispatchMessageW(msg) };
            }
        }
    }

    fn timer(&self, which: usize, after: Duration) {
        // SAFETY: a timer of its own window, whose message comes to `hear`.
        unsafe { SetTimer(Some(self.hwnd), which, after.as_millis() as u32, None) };
    }

    fn no_timer(&self, which: usize) {
        // SAFETY: as above.
        let _ = unsafe { KillTimer(Some(self.hwnd), which) };
    }

    fn see(&mut self, what: usize) {
        match what {
            LOCKED => self.locked = true,
            UNLOCKED => self.locked = false,
            SHELL_IS_BACK => self.ask_the_shell(),
            FRONT if want().as_ref().is_some_and(|w| w.strip.is_some()) => self.timer(AGAIN_TIMER, LOOKS_AGAIN),
            _ => {}
        }
        let Some(want) = want().clone() else { return };
        if want.private != self.private {
            self.private = want.private;
            let who = if want.private { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE };
            // SAFETY: its own window.
            if let Err(e) = unsafe { SetWindowDisplayAffinity(self.hwnd, who) } {
                log::warn!("bar: can't be left out of screen sharing ({e})");
            }
        }
        if COVERED.load(Ordering::SeqCst) || self.unseen() {
            return self.goes();
        }
        let Some(strip) = want.strip else {
            return self.goes_up();
        };
        let says_more = std::mem::replace(&mut self.more, want.more) != self.more;
        if self.open && (what == FOLD || self.more.is_none()) {
            self.closes();
        }
        let place = Place::now(want.right);
        let colors = if what == SCREEN { colors() } else { self.colors };
        let looks_the_same = (self.place, self.colors) == (place, colors);
        if self.strip.as_ref() == Some(&strip) && looks_the_same && !(self.open && says_more) {
            return;
        }
        (self.place, self.colors) = (place, colors);
        let before = self.strip.replace(strip.clone());
        let word = before
            .as_ref()
            .and_then(|b| strip.word(b))
            .filter(|_| animated() && !self.open);
        if word.is_some() {
            self.word = word;
            self.timer(WORD_TIMER, look::WORD_STAYS);
        }
        if before.is_none() {
            let back = FROM.lock().unwrap_or_else(PoisonError::into_inner).is_some();
            self.slide = (!back && somebody_sees()).then(|| (false, Instant::now()));
        }
        self.draws(before.is_some() && looks_the_same);
        if before.is_none() {
            // What it says may be from before.
            super::look_again();
        }
    }

    #[cfg(not(test))]
    fn unseen(&self) -> bool {
        self.locked || full_screen_now()
    }

    #[cfg(test)]
    fn unseen(&self) -> bool {
        let _ = (self.locked, full_screen_now as fn() -> bool);
        false
    }

    fn draws(&mut self, moves: bool) {
        if let Err(e) = self.shows(moves) {
            log::error!("bar: {e}");
            self.goes();
        }
    }

    /// Draw what it says now. `moves`: on from the picture that's there.
    fn shows(&mut self, moves: bool) -> windows::core::Result<()> {
        let Some(strip) = &self.strip else { return Ok(()) };
        if self.pen.is_none() {
            self.pen = Some(Pen::new()?);
            // That took a while.
            self.slide = self.slide.map(|(out, _)| (out, Instant::now()));
        }
        let Some(pen) = &self.pen else { return Ok(()) };
        let Place { scale, right, .. } = self.place;
        let mut to = strip.laid_out(self.word.as_deref(), scale, |text, font| pen.wide(text, font));
        if let Some(more) = self.more.as_ref().filter(|_| self.open) {
            to = card::under(to, strip, more, (scale, right), |text, font, room| {
                pen.big(text, font, room)
            });
        }
        let back = FROM.lock().unwrap_or_else(PoisonError::into_inner).take();
        let from = match back.filter(|_| !moves) {
            Some((width, height)) => Some(Frame {
                width,
                height,
                ..Frame::default()
            }),
            None => {
                let same = (to.width, to.height) == (self.frame.width, self.frame.height);
                (moves && !same).then(|| self.frame.clone())
            }
        };
        self.motion = from.filter(|_| animated()).map(|from| {
            let to = to.clone();
            (Motion { from, to }, Instant::now())
        });
        self.canvas = None;
        let mut biggest = None;
        if let Some((motion, _)) = &self.motion {
            if moves {
                return Ok(());
            }
            self.frame = motion.from.clone();
            biggest = Some(motion.biggest());
        } else {
            self.frame = to;
            OPEN.store(self.open, Ordering::SeqCst);
        }
        self.drawn = false;
        self.present(biggest)?;
        if !moves {
            self.met = Some(mouse());
            // SAFETY: its own window, shown without taking the keyboard.
            unsafe {
                let how = SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW;
                SetWindowPos(self.hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, how)?;
            }
        }
        WIDTH.store(self.frame.width.to_bits(), Ordering::SeqCst);
        Ok(())
    }

    /// Switched off: up over the screen's edge, with its card if that's open.
    fn goes_up(&mut self) {
        if self.strip.is_some() {
            self.lets_go();
            self.slide = somebody_sees().then(|| (true, Instant::now()));
            if self.slide.is_none() {
                self.hides();
            }
        }
    }

    /// Gone in one picture.
    fn goes(&mut self) {
        if self.strip.is_some() || self.slide.is_some() {
            self.lets_go();
            self.hides();
        }
    }

    fn hides(&self) {
        // SAFETY: its own window.
        let _ = unsafe { ShowWindow(self.hwnd, SW_HIDE) };
    }

    /// It isn't there any more for anything but its last picture.
    fn lets_go(&mut self) {
        *FROM.lock().unwrap_or_else(PoisonError::into_inner) = None;
        (self.strip, self.slide) = (None, None);
        WIDTH.store(0, Ordering::SeqCst);
        (self.motion, self.fade, self.canvas) = (None, None, None);
        (self.solid, self.glass) = (1.0, false);
        (self.open, self.hot, self.pressed, self.left) = (false, None, None, None);
        (self.rests, self.shut) = (None, false);
        OPEN.store(false, Ordering::SeqCst);
        self.word = None;
        self.no_timer(MOUSE_TIMER);
        self.no_timer(WORD_TIMER);
        self.lets_through(false);
    }

    fn moves(&self) -> bool {
        self.motion.is_some() || self.fade.is_some() || self.slide.is_some()
    }

    /// The next picture of whatever is moving.
    fn step(&mut self) {
        if let Some((out, since)) = self.slide {
            let takes = if out { look::SLIDES_OUT } else { look::SLIDES_IN };
            if since.elapsed() >= takes {
                self.slide = None;
                if out {
                    self.canvas = None;
                    return self.hides();
                }
            }
        }
        if let Some(fade) = self.fade {
            self.solid = fade.now();
            if self.solid == fade.to {
                self.fade = None;
            }
        }
        let mut biggest = None;
        if let Some((motion, since)) = &self.motion {
            let (frame, more) = motion.at(since.elapsed());
            self.frame = frame;
            self.drawn = false;
            if more {
                biggest = Some(motion.biggest());
            } else {
                self.motion = None;
                OPEN.store(self.open, Ordering::SeqCst);
            }
        }
        if self.strip.is_some() {
            WIDTH.store(self.frame.width.to_bits(), Ordering::SeqCst);
        }
        if let Err(e) = self.present(biggest) {
            log::error!("bar: {e}");
            self.goes();
        }
    }

    /// Put the picture on the screen. While it changes its size, in a window that's as big as it can get.
    fn present(&mut self, biggest: Option<(f32, f32)>) -> windows::core::Result<()> {
        let Some(pen) = &self.pen else { return Ok(()) };
        let Place { top, scale, .. } = self.place;
        let width = self.frame.width * scale;
        let height = (biggest.map_or(self.frame.height, |b| b.1) * scale).round() as i32;
        let (window, left, inside) = match biggest {
            Some((widest, _)) => {
                let window = (widest * scale).ceil() + 2.0;
                let left = self.place.left(window).floor();
                (window as i32, left as i32, self.place.left(width) - left)
            }
            None => (width.round() as i32, self.place.left(width).round() as i32, 0.0),
        };
        let size = SIZE { cx: window, cy: height };
        if self.canvas.as_ref().is_none_or(|c| c.size != size) {
            self.canvas = Some(pen.canvas(size.cx, size.cy)?);
            self.drawn = false;
        }
        let Some(canvas) = &self.canvas else { return Ok(()) };
        if !std::mem::replace(&mut self.drawn, true) {
            pen.draw(canvas, &self.frame, &self.colors, (inside, scale), self.hot)?;
        }
        #[cfg(test)]
        seen::PICTURES.fetch_add(1, Ordering::SeqCst);
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            SourceConstantAlpha: (self.solid * 255.0).round() as u8,
            AlphaFormat: AC_SRC_ALPHA as u8,
            ..Default::default()
        };
        // What's over the edge is left out of it: another screen could be up there.
        let over = self
            .slide
            .map_or(0.0, |(out, since)| over_the_edge(out, since.elapsed()));
        let over = ((height as f32 * over).round() as i32).min(height - 1);
        let shown = SIZE {
            cx: window,
            cy: height - over,
        };
        // SAFETY: the bitmap lives in `canvas`, which outlives the call. Windows makes its own copy.
        unsafe {
            UpdateLayeredWindow(
                self.hwnd,
                None,
                Some(&POINT { x: left, y: top }),
                Some(&shown),
                Some(canvas.dc),
                Some(&POINT { x: 0, y: over }),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            )?;
        }
        if !self.moves() {
            // Windows has the picture.
            self.canvas = None;
        }
        Ok(())
    }

    fn lets_through(&self, on: bool) {
        // SAFETY: its own window's style.
        unsafe {
            let was = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE);
            let flag = WS_EX_TRANSPARENT.0 as isize;
            let new = if on { was | flag } else { was & !flag };
            if new != was {
                SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, new);
            }
        }
    }

    fn mouse_is_on_it(&mut self, mouse: POINT) {
        if self.strip.is_none() {
            return;
        }
        if self.open {
            // As below: back on the bar's line, a click is for what's under it.
            return self.on_the_card(mouse);
        }
        if self.glass {
            return;
        }
        // First of all, before the click that may be next.
        self.lets_through(true);
        self.timer(MOUSE_TIMER, LOOKS_EVERY);
        self.turns(true);
        // What was pressed before doesn't count.
        a_button_is_down();
        self.rests = (self.met != Some(mouse)).then(|| (mouse, Instant::now()));
    }

    /// Its left edge and how wide it is, in pixels.
    fn across(&self) -> (f32, f32) {
        let width = self.frame.width * self.place.scale;
        (self.place.left(width), width)
    }

    /// The mouse is no further than this from it.
    fn has(&self, mouse: POINT, near: f32) -> bool {
        let Place { top, scale, .. } = self.place;
        let ((left, width), near) = (self.across(), near * scale);
        (left - near..left + width + near).contains(&(mouse.x as f32))
            && (top as f32..top as f32 + self.frame.height * scale + near).contains(&(mouse.y as f32))
    }

    /// On the bar's own line.
    fn on_the_line(&self, mouse: POINT) -> bool {
        self.has(mouse, 0.0) && ((mouse.y - self.place.top) as f32) < card::size::HEAD * self.place.scale
    }

    fn button_at(&self, mouse: POINT) -> Option<Button> {
        let body = self.frame.body.as_ref().filter(|_| self.open)?;
        let Place { top, scale, .. } = self.place;
        let x = (mouse.x as f32 - self.across().0) / scale - body.x;
        body.card.button(x, (mouse.y - top) as f32 / scale)
    }

    fn where_is_the_mouse(&mut self) {
        let (mouse, down) = (mouse(), a_button_is_down());
        if self.open {
            if down && self.on_the_line(mouse) {
                // It was for what's under it.
                return self.closes();
            }
            self.on_the_card(mouse);
            if self.has(mouse, look::CLOSES_BEYOND) {
                self.left = None;
            } else if self.left.get_or_insert_with(Instant::now).elapsed() >= look::CLOSES_AFTER {
                self.closes();
            }
            return;
        }
        if !self.has(mouse, look::GLASS_WITHIN) {
            self.no_timer(MOUSE_TIMER);
            self.lets_through(false);
            self.turns(false);
            (self.rests, self.shut) = (None, false);
            return;
        }
        self.shut |= down;
        let (from, since) = match self.rests {
            Some(rests) => rests,
            None => (*self.met.get_or_insert(mouse), Instant::now()),
        };
        let gone = f32::hypot((mouse.x - from.x) as f32, (mouse.y - from.y) as f32);
        if gone >= look::RESTS_WITHIN * self.place.scale {
            self.rests = Some((mouse, Instant::now()));
        } else if since.elapsed() >= look::RESTS && !self.shut && self.more.is_some() {
            self.opens();
        }
    }

    fn on_the_card(&mut self, mouse: POINT) {
        self.lets_through(self.on_the_line(mouse));
        let hot = self.button_at(mouse);
        if self.pressed != hot {
            self.pressed = None;
        }
        if std::mem::replace(&mut self.hot, hot) != hot {
            self.drawn = false;
            // What moves is drawn anyway.
            if !self.moves() {
                if let Err(e) = self.present(None) {
                    log::error!("bar: {e}");
                    self.goes();
                }
            }
        }
    }

    fn opens(&mut self) {
        self.open = true;
        OPEN.store(true, Ordering::SeqCst);
        self.word = None;
        self.no_timer(WORD_TIMER);
        self.timer(MOUSE_TIMER, LOOKS_AT_THE_CARD);
        self.turns(false);
        self.draws(true);
    }

    /// Back to only the bar, which is glass if the mouse is on it.
    fn closes(&mut self) {
        (self.open, self.hot, self.pressed, self.left) = (false, None, None, None);
        (self.rests, self.shut) = (None, true);
        self.timer(MOUSE_TIMER, LOOKS_EVERY);
        self.draws(true);
        let on_it = self.on_the_line(mouse());
        self.lets_through(true);
        if on_it {
            self.turns(true);
        }
    }

    fn turns(&mut self, glass: bool) {
        self.glass = glass;
        let to = if glass { look::GLASS } else { 1.0 };
        let since = if animated() {
            Instant::now()
        } else {
            Instant::now()
                .checked_sub(look::GLASS_TAKES)
                .unwrap_or_else(Instant::now)
        };
        self.fade = Some(Fade {
            from: self.solid,
            to,
            since,
        });
    }
}

#[cfg(not(test))]
fn mouse() -> POINT {
    use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;
    let mut at = POINT { x: i32::MIN / 2, y: 0 };
    // SAFETY: it only writes to `at`. While Windows doesn't say, it's nowhere near.
    let _ = unsafe { GetCursorPos(&mut at) };
    at
}

#[cfg(test)]
use seen::{a_button_is_down, mouse};

/// Now, or since this was last asked.
#[cfg(not(test))]
fn a_button_is_down() -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_MBUTTON, VK_RBUTTON};
    // SAFETY: plain numbers. All three are asked, so that none is left for the next time.
    [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON]
        .map(|b| unsafe { GetAsyncKeyState(i32::from(b.0)) } != 0)
        .contains(&true)
}

/// Windows is set to dark or light, as the taskbar goes by it, and the accent picked there: the lighter step
/// of it on dark, the darker one on light, as Windows does it.
pub fn colors() -> Colors {
    let read = |key: PCWSTR, value: PCWSTR, kind, into: &mut [u8]| {
        let mut size = into.len() as u32;
        let mut found = REG_VALUE_TYPE::default();
        // SAFETY: it writes no more than `size` bytes into `into`, and the names are 'static.
        let r = unsafe {
            let into = Some(into.as_mut_ptr().cast());
            RegGetValueW(
                HKEY_CURRENT_USER,
                key,
                value,
                kind,
                Some(&mut found),
                into,
                Some(&mut size),
            )
        };
        r.is_ok() && size as usize == into.len()
    };
    let mut light = [0; 4];
    let mode = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
    let known = read(mode, w!("SystemUsesLightTheme"), RRF_RT_REG_DWORD, &mut light);
    let (mut colors, step) = if known && light[0] == 1 {
        (look::LIGHT, 4)
    } else {
        (look::DARK, 1)
    };
    // Eight of them, from the lightest on, each as red, green, blue and one more.
    let mut steps = [0; 32];
    let accent = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Accent");
    if read(accent, w!("AccentPalette"), RRF_RT_REG_BINARY, &mut steps) {
        let [r, g, b] = [0, 1, 2].map(|k| steps[step * 4 + k]);
        colors.accent = u32::from_be_bytes([0, r, g, b]);
    }
    colors
}

/// Windows' own "Animation effects".
pub fn animated() -> bool {
    let mut on = BOOL(1);
    let none = SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS::default();
    // SAFETY: this one writes a BOOL there.
    let asked = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some((&raw mut on).cast()), none) };
    asked.is_err() || on.as_bool()
}

/// It slides for somebody, and only if Windows is set to move things.
fn somebody_sees() -> bool {
    animated() && idle_for() < crate::calls::HERE_WITHIN
}

/// The number of the shell's message that it was started again.
static SHELL: AtomicIsize = AtomicIsize::new(-1);

unsafe extern "system" fn another_in_front(_: HWINEVENTHOOK, _: u32, _: HWND, _: i32, _: i32, _: u32, _: u32) {
    see_to(FRONT);
}

/// What Windows tells the window directly. All of it is seen to by its thread's own loop.
extern "system" fn proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let what = match msg {
        WM_SHELL if wparam.0 as u32 == ABN_FULLSCREENAPP => Some(FRONT),
        WM_DISPLAYCHANGE | WM_DPICHANGED | WM_SETTINGCHANGE => Some(SCREEN),
        WM_WTSSESSION_CHANGE if wparam.0 as u32 == WTS_SESSION_LOCK => Some(LOCKED),
        WM_WTSSESSION_CHANGE if wparam.0 as u32 == WTS_SESSION_UNLOCK => Some(UNLOCKED),
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        _ if msg as isize == SHELL.load(Ordering::SeqCst) => Some(SHELL_IS_BACK),
        _ => None,
    };
    if let Some(what) = what {
        see_to(what);
    }
    // SAFETY: Pickup's own window, on its thread, with the message Windows gave.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

/// For measuring it: what it did, and a desktop where nobody sees it.
#[cfg(test)]
pub mod seen {
    use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering};

    use std::sync::atomic::AtomicBool;
    use std::sync::Mutex;

    use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindowLongPtrW, GetWindowRect, IsWindowVisible, PostMessageW, GWL_EXSTYLE, WM_LBUTTONDOWN, WM_LBUTTONUP,
        WM_MOUSEMOVE, WS_EX_TRANSPARENT,
    };

    static MOUSE: Mutex<(i32, i32)> = Mutex::new((-1000, 500));
    static PRESSED: AtomicBool = AtomicBool::new(false);

    /// A made-up mouse.
    pub fn mouse() -> POINT {
        let (x, y) = *MOUSE.lock().unwrap();
        POINT { x, y }
    }

    pub fn a_button_is_down() -> bool {
        PRESSED.swap(false, Ordering::SeqCst)
    }

    fn hwnd() -> HWND {
        HWND(super::WINDOW.load(Ordering::SeqCst) as *mut _)
    }

    /// The window hears of the mouse as Windows tells it: only where it's in it and doesn't let it through.
    fn tell(what: u32) {
        let (at, m) = (bounds(), mouse());
        let on_it = (at.left..at.right).contains(&m.x) && (at.top..at.bottom).contains(&m.y);
        if on_it && !lets_through() {
            // SAFETY: a plain message to the window under test.
            unsafe { PostMessageW(Some(hwnd()), what, WPARAM(0), LPARAM(0)) }.unwrap();
        }
    }

    pub fn move_to(x: i32, y: i32) {
        *MOUSE.lock().unwrap() = (x, y);
        tell(WM_MOUSEMOVE);
    }

    pub fn click() {
        PRESSED.store(true, Ordering::SeqCst);
        tell(WM_LBUTTONDOWN);
        tell(WM_LBUTTONUP);
    }

    pub fn bounds() -> RECT {
        let mut at = RECT::default();
        // SAFETY: it only writes to `at`.
        unsafe { GetWindowRect(hwnd(), &mut at) }.unwrap();
        at
    }

    pub fn is_there() -> bool {
        // SAFETY: it only asks.
        unsafe { IsWindowVisible(hwnd()) }.as_bool()
    }

    pub fn lets_through() -> bool {
        // SAFETY: it only reads the window's style.
        unsafe { GetWindowLongPtrW(hwnd(), GWL_EXSTYLE) & WS_EX_TRANSPARENT.0 as isize != 0 }
    }

    pub static WAKES: AtomicU32 = AtomicU32::new(0);
    pub static PICTURES: AtomicU32 = AtomicU32::new(0);
    static DESKTOP: AtomicIsize = AtomicIsize::new(0);

    type Name = windows::core::PCWSTR;
    windows::core::link!("user32.dll" "system" fn CreateDesktopW(name: Name, device: Name, mode: isize, flags: u32, access: u32, security: isize) -> isize);
    windows::core::link!("user32.dll" "system" fn SetThreadDesktop(desktop: isize) -> i32);

    pub fn counts() -> (u32, u32) {
        (WAKES.load(Ordering::SeqCst), PICTURES.load(Ordering::SeqCst))
    }

    pub fn on_a_desktop_of_its_own() {
        const ALL: u32 = 0x1000_0000;
        // SAFETY: a 'static name, and nothing else is passed.
        let desktop = unsafe { CreateDesktopW(windows::core::w!("PickupBarTest"), Name::null(), 0, 0, ALL, 0) };
        assert_ne!(desktop, 0);
        DESKTOP.store(desktop, Ordering::SeqCst);
    }

    pub fn move_there() {
        // SAFETY: this thread has no window yet.
        unsafe { SetThreadDesktop(DESKTOP.load(Ordering::SeqCst)) };
    }
}
