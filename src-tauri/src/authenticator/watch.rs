//! Notices when a code box gets the keyboard in a browser, brings the sign-in window up for it and
//! types the code. Windows says when the keyboard moves (a UI Automation event), so nothing runs
//! while nothing happens; only while the window is up does this look again every second.
//!
//! The rules live in `site` (whose page, which box) and `super::fill_now`; this file asks Windows
//! and does what they say. Anything it can't read counts as no.

use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

use windows::core::{implement, Interface, BSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::{
    CUIAutomation8, IUIAutomation, IUIAutomation2, IUIAutomationElement, IUIAutomationFocusChangedEventHandler,
    IUIAutomationFocusChangedEventHandler_Impl, IUIAutomationTreeWalker, UIA_ControlTypePropertyId,
    UIA_DocumentControlTypeId, UIA_EditControlTypeId, UIA_IsValuePatternAvailablePropertyId, UIA_SpinnerControlTypeId,
    UIA_ValueIsReadOnlyPropertyId, UIA_ValueValuePropertyId, UIA_PROPERTY_ID,
};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

use super::site::{self, TextBox};
use super::{fill_now, lock, now_secs, Authenticator, Facts, Fill, Past, Up, Used};
use crate::code_fill;
use crate::share_privacy::exe_name;

const BROWSERS: &[&str] = &["msedge.exe", "chrome.exe", "firefox.exe", "brave.exe"];
/// The keyboard moves a few times while a page loads: look once it has settled.
const SETTLE: Duration = Duration::from_millis(150);
const SETTLE_MOST: Duration = Duration::from_secs(1);
const TICK: Duration = Duration::from_secs(1);
/// How long the window stays for a box, after the box is left, and after the code is typed.
const STAYS: Duration = code_fill::CLEAR_AFTER;
const AFTER_LEAVING: Duration = Duration::from_secs(8);
const AFTER_TYPING: Duration = Duration::from_secs(6);

enum Msg {
    /// The keyboard moved, or the window came up for an AI tool.
    Look,
    /// An account was pressed in the window. How it went goes back to who pressed it.
    Press(Pressed),
    Stop,
}

struct Pressed {
    id: u32,
    answer: Sender<Result<(), String>>,
}

/// Dropped, it stops the watcher.
pub struct Handle(Sender<Msg>);

impl Handle {
    pub fn nudge(&self) {
        let _ = self.0.send(Msg::Look);
    }

    /// Where the answer comes, or `None` if the watcher isn't running.
    pub fn press(&self, id: u32) -> Option<Receiver<Result<(), String>>> {
        let (answer, rx) = mpsc::channel();
        self.0.send(Msg::Press(Pressed { id, answer })).ok().map(|()| rx)
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        let _ = self.0.send(Msg::Stop);
    }
}

pub fn start(auth: Arc<Authenticator>) -> Option<Handle> {
    let (tx, rx) = mpsc::channel();
    let handle = Handle(tx.clone());
    std::thread::Builder::new()
        .name("tug-code-box".into())
        .spawn(move || {
            // SAFETY: paired with the uninitialize below, after every COM object here is dropped.
            if let Err(e) = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.ok() {
                return log::warn!("authenticator: codes won't come up by themselves: {e}");
            }
            if let Err(e) = watch(auth, tx, &rx) {
                log::warn!("authenticator: codes won't come up by themselves: {e}");
            }
            // SAFETY: as above.
            unsafe { CoUninitialize() };
        })
        .map_err(|e| log::warn!("authenticator: codes won't come up by themselves: {e}"))
        .ok()?;
    Some(handle)
}

#[implement(IUIAutomationFocusChangedEventHandler)]
struct Moved(Sender<Msg>);

impl IUIAutomationFocusChangedEventHandler_Impl for Moved_Impl {
    fn HandleFocusChangedEvent(&self, _: windows::core::Ref<IUIAutomationElement>) -> windows::core::Result<()> {
        // Windows calls this on a thread of its own and waits: say so and get out.
        let _ = self.0.send(Msg::Look);
        Ok(())
    }
}

fn watch(auth: Arc<Authenticator>, tx: Sender<Msg>, rx: &Receiver<Msg>) -> windows::core::Result<()> {
    let handler: IUIAutomationFocusChangedEventHandler = Moved(tx).into();
    // SAFETY: COM calls on an initialized thread, with objects that outlive them.
    let eyes = unsafe {
        let uia: IUIAutomation = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
        // A browser that hangs must not hold this up for the default 20 seconds.
        if let Ok(two) = uia.cast::<IUIAutomation2>() {
            let _ = two.SetConnectionTimeout(2000);
            let _ = two.SetTransactionTimeout(2000);
        }
        let documents =
            uia.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(UIA_DocumentControlTypeId.0))?;
        uia.AddFocusChangedEventHandler(None, &handler)?;
        Eyes {
            walker: uia.CreateTreeWalker(&documents)?,
            uia,
        }
    };
    log::info!("authenticator: watching for code boxes");
    let mut watcher = Watcher {
        auth,
        eyes,
        visit: None,
        past: Past::default(),
    };
    while let Some(pressed) = watcher.wait(rx) {
        for p in pressed {
            let _ = p.answer.send(watcher.press(p.id));
        }
        watcher.look();
    }
    // SAFETY: as above.
    unsafe { watcher.eyes.uia.RemoveFocusChangedEventHandler(&handler) }
}

struct Eyes {
    uia: IUIAutomation,
    /// Steps from Document to Document, skipping what's between.
    walker: IUIAutomationTreeWalker,
}

/// A code box with the keyboard, on a page whose hosts could be read.
struct CodeBox {
    element: IUIAutomationElement,
    hosts: Vec<String>,
    empty: bool,
}

enum Seen {
    CodeBox(CodeBox),
    /// Pickup's own window has the keyboard: somebody is pressing something in it.
    Ourselves,
    Nothing,
}

impl Eyes {
    fn look(&self) -> Seen {
        let Some((pid, browser)) = in_front() else {
            return Seen::Nothing;
        };
        // SAFETY: a plain query.
        if pid == unsafe { GetCurrentProcessId() } {
            return Seen::Ourselves;
        }
        if !browser {
            return Seen::Nothing;
        }
        self.code_box(pid).ok().flatten().map_or(Seen::Nothing, Seen::CodeBox)
    }

    /// The box with the keyboard, if it's a code box in the process in front. An error is a no.
    fn code_box(&self, pid: u32) -> windows::core::Result<Option<CodeBox>> {
        // SAFETY: COM calls on the thread that made these, with objects that outlive them.
        unsafe {
            let element = self.uia.GetFocusedElement()?;
            let kind = element.CurrentControlType()?;
            if element.CurrentProcessId()? as u32 != pid
                || ![UIA_EditControlTypeId, UIA_SpinnerControlTypeId].contains(&kind)
                || !yes(&element, UIA_IsValuePatternAvailablePropertyId)?
                || yes(&element, UIA_ValueIsReadOnlyPropertyId)?
            {
                return Ok(None);
            }
            let about = TextBox {
                name: element.CurrentName()?.to_string(),
                help: element.CurrentHelpText()?.to_string(),
                id: element.CurrentAutomationId()?.to_string(),
                password: element.CurrentIsPassword()?.as_bool(),
            };
            if !site::is_code_box(&about) {
                return Ok(None);
            }
            let firefox = element.CurrentFrameworkId()? == "Gecko";
            let mut documents = Vec::new();
            let mut at = parent(&self.walker, &element)?;
            while let Some(d) = at {
                // No real page is this deep. One that pretends to be would only waste time.
                if documents.len() == 20 {
                    return Ok(None);
                }
                let address = match yes(&d, UIA_IsValuePatternAvailablePropertyId)? {
                    true => Some(text(&d, UIA_ValueValuePropertyId)?),
                    false => None,
                };
                documents.push(site::document(firefox, d.CurrentAutomationId()?.to_string(), address));
                at = parent(&self.walker, &d)?;
            }
            let Some(hosts) = site::hosts(&documents) else {
                return Ok(None);
            };
            Ok(Some(CodeBox {
                empty: text(&element, UIA_ValueValuePropertyId)?.is_empty(),
                element,
                hosts,
            }))
        }
    }

    fn same(&self, a: &IUIAutomationElement, b: &IUIAutomationElement) -> bool {
        // SAFETY: as above. A box that's gone makes this fail, and then it isn't the same.
        unsafe { self.uia.CompareElements(a, b) }.is_ok_and(|same| same.as_bool())
    }
}

/// The next Document out, or `None` at the top. Windows says "none" with an empty success.
unsafe fn parent(
    walker: &IUIAutomationTreeWalker,
    from: &IUIAutomationElement,
) -> windows::core::Result<Option<IUIAutomationElement>> {
    match walker.GetParentElement(from) {
        Ok(e) => Ok(Some(e)),
        Err(e) if e.code().is_ok() => Ok(None),
        Err(e) => Err(e),
    }
}

unsafe fn text(e: &IUIAutomationElement, p: UIA_PROPERTY_ID) -> windows::core::Result<String> {
    Ok(BSTR::try_from(&e.GetCurrentPropertyValue(p)?)?.to_string())
}

unsafe fn yes(e: &IUIAutomationElement, p: UIA_PROPERTY_ID) -> windows::core::Result<bool> {
    bool::try_from(&e.GetCurrentPropertyValue(p)?)
}

/// The process in front, and whether it's a browser.
fn in_front() -> Option<(u32, bool)> {
    let mut pid = 0;
    // SAFETY: read-only queries with a valid out-pointer.
    unsafe {
        let window: HWND = GetForegroundWindow();
        GetWindowThreadProcessId(window, Some(&mut pid));
    }
    (pid != 0).then(|| (pid, BROWSERS.contains(&exe_name(pid).as_str())))
}

/// One code box, from when it got the keyboard.
struct Visit {
    element: IUIAutomationElement,
    accounts: Vec<u32>,
    since: Instant,
    left_at: Option<Instant>,
    /// The window came up for it.
    shown: bool,
    /// The window was closed, or its time was up: leave this box alone.
    closed: bool,
    /// A code was typed in it, or the person typed something.
    done: bool,
    typed_at: Option<Instant>,
    /// What last kept the code from being typed, so the log says it once.
    held_back: Option<Facts>,
}

impl Visit {
    fn active(&self) -> bool {
        self.left_at.is_none() && !self.closed
    }
}

struct Watcher {
    auth: Arc<Authenticator>,
    eyes: Eyes,
    visit: Option<Visit>,
    past: Past,
}

impl Watcher {
    /// Sleep until there's something to look at: the accounts pressed meanwhile, or `None` to stop.
    fn wait(&self, rx: &Receiver<Msg>) -> Option<Vec<Pressed>> {
        let busy = lock(&self.auth.up).is_some() || self.visit.as_ref().is_some_and(Visit::active);
        let mut next = match busy {
            true => rx.recv_timeout(TICK),
            false => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        let (mut pressed, started) = (Vec::new(), Instant::now());
        loop {
            match next {
                Ok(Msg::Stop) | Err(RecvTimeoutError::Disconnected) => return None,
                Err(RecvTimeoutError::Timeout) => return Some(pressed),
                Ok(Msg::Press(p)) => pressed.push(p),
                Ok(Msg::Look) => {}
            }
            if started.elapsed() > SETTLE_MOST {
                return Some(pressed);
            }
            next = rx.recv_timeout(SETTLE);
        }
    }

    fn look(&mut self) {
        match self.eyes.look() {
            Seen::CodeBox(b) => self.found(b),
            Seen::Ourselves if self.visit.as_ref().is_some_and(|v| v.since.elapsed() <= STAYS) => {}
            Seen::Ourselves | Seen::Nothing => self.left(),
        }
        let active = self.visit.as_ref().is_some_and(Visit::active);
        if !active && lock(&self.auth.up).is_none() {
            return;
        }
        let near = self.auth.near();
        if !active {
            self.auth.refresh(near);
            return;
        }
        self.show(near);
        self.fill();
    }

    fn found(&mut self, b: CodeBox) {
        let accounts = self.belonging(&b.hosts);
        if accounts.is_empty() {
            self.left();
            // Another site asks for a code: this one's code has no business next to it.
            return self.auth.close_in(Duration::ZERO);
        }
        // A site with a box per digit moves the keyboard along as the code goes in: one visit.
        let going_in = |v: &&mut Visit| !b.empty && v.typed_at.is_some_and(|t| t.elapsed() < AFTER_TYPING);
        if let Some(v) = self.visit.as_mut().filter(going_in) {
            v.element = b.element;
            v.left_at = None;
            return;
        }
        match self.visit.as_mut().filter(|v| self.eyes.same(&v.element, &b.element)) {
            Some(v) => {
                v.accounts = accounts;
                v.done |= !b.empty;
                if v.left_at.take().is_some() {
                    // Back in the same box. One that has its code needs nothing more, unless the
                    // site emptied it again: then the next code is there to press.
                    v.since = Instant::now();
                    v.closed = if v.done { !b.empty } else { v.closed };
                    v.shown = !v.closed && self.auth.stay_up();
                }
                v.closed |= v.since.elapsed() > STAYS;
                if v.closed {
                    self.auth.close_in(Duration::ZERO);
                }
            }
            None => {
                log::info!("authenticator: a code box for {} saved account(s)", accounts.len());
                self.visit = Some(Visit {
                    element: b.element,
                    accounts,
                    since: Instant::now(),
                    left_at: None,
                    shown: false,
                    closed: false,
                    done: !b.empty,
                    typed_at: None,
                    held_back: None,
                });
            }
        }
    }

    fn belonging(&self, hosts: &[String]) -> Vec<u32> {
        let vault = lock(&self.auth.vault);
        let ours = vault.accounts().iter().filter(|a| site::belongs(hosts, &a.sites));
        ours.map(|a| a.id).collect()
    }

    fn left(&mut self) {
        let Some(v) = &mut self.visit else { return };
        match v.left_at {
            None => {
                v.left_at = Some(Instant::now());
                self.auth.close_in(AFTER_LEAVING);
            }
            Some(at) if at.elapsed() > STAYS => self.visit = None,
            Some(_) => {}
        }
    }

    fn show(&mut self, near: bool) {
        let Some(v) = &mut self.visit else { return };
        // An AI tool's code keeps the window for its few seconds, and a sign-in from the phone until
        // it's done. A window still up for the box before this one is taken over: a page may make
        // its box anew while it loads.
        let tools = lock(&self.auth.up).as_ref().is_some_and(|up| up.tool.is_some());
        if v.shown {
            v.closed = !self.auth.refresh(near);
        } else if !(tools && self.auth.refresh(near)) {
            let up = Up {
                ids: v.accounts.clone(),
                ..Up::default()
            };
            v.shown = self.auth.put_up(up, near);
        }
    }

    /// Type the code by itself, if there's exactly one account it could be and it says so.
    fn fill(&mut self) {
        let Some(v) = &self.visit else { return };
        let [id] = v.accounts[..] else { return };
        let wanted = lock(&self.auth.vault).accounts().iter().any(|a| a.id == id && a.fill);
        if wanted && v.shown && !v.closed && !v.done {
            self.type_code(id, true);
        }
    }

    /// Pressed in the window: type it if the box is still there and empty, else copy it. The window
    /// stays if neither worked, to say so.
    fn press(&mut self, id: u32) -> Result<(), String> {
        // The window that was pressed had the keyboard for a moment.
        let started = Instant::now();
        while matches!(self.eyes.look(), Seen::Ourselves) && started.elapsed() < SETTLE_MOST {
            std::thread::sleep(Duration::from_millis(30));
        }
        self.auth.ready(id)?;
        if !self.type_code(id, false) {
            self.auth.copy(id)?;
            self.auth.used(id, Used::Copied);
        }
        self.auth.close_in(AFTER_TYPING);
        Ok(())
    }

    /// Everything is checked here, right before typing, whatever was true a moment ago.
    fn type_code(&mut self, id: u32, by_itself: bool) -> bool {
        // Held Ctrl or Alt would turn the digits into shortcuts.
        if !code_fill::wait_for_release() {
            log::info!("authenticator: not typed yet (Ctrl, Shift, Alt or Windows is held down)");
            return false;
        }
        let near = self.auth.near();
        let Seen::CodeBox(b) = self.eyes.look() else {
            return false;
        };
        let Some(v) = &mut self.visit else { return false };
        let now = now_secs();
        let account = {
            let vault = lock(&self.auth.vault);
            let found = vault.accounts().iter().find(|a| a.id == id).cloned();
            let Some(a) = found else { return false };
            a
        };
        let step = account.key.step(now);
        let facts = Facts {
            same_box: self.eyes.same(&v.element, &b.element),
            empty: b.empty,
            site_ok: site::belongs(&b.hosts, &account.sites),
            near,
            done: spent(v.done, by_itself),
            left: account.key.left(now),
            period: account.key.period,
        };
        let allowed = !by_itself || self.past.allows(id, step, now);
        if fill_now(facts) != Fill::Now || !allowed {
            // The seconds change all the time: they aren't news.
            let why = Facts { left: 0, ..facts };
            if v.held_back.replace(why) != Some(why) {
                log::info!("authenticator: not typed yet ({facts:?}, not too often {allowed})");
            }
            return false;
        }
        v.done = true;
        self.past.typed(id, step, now);
        if !code_fill::type_text(&account.key.code(now)) {
            log::warn!("authenticator: Windows didn't take the keystrokes");
            return false;
        }
        log::info!(
            "authenticator: code typed ({})",
            if by_itself { "by itself" } else { "pressed" }
        );
        v.typed_at = Some(Instant::now());
        self.auth.used(id, Used::Typed);
        self.auth.close_in(AFTER_TYPING);
        // Say so now, not at the next tick.
        self.auth.refresh(near);
        true
    }
}

/// Whether this box had its one code. A site that turned it down empties the box, and then the
/// owner's own press types the next one. By itself it never types twice.
fn spent(done: bool, by_itself: bool) -> bool {
    done && by_itself
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_his_own_press_types_again() {
        assert!(spent(true, true));
        assert!(!spent(true, false));
        assert!(!spent(false, true));
    }

    #[test]
    fn a_press_hears_how_it_went() {
        let (tx, rx) = mpsc::channel();
        let handle = Handle(tx);
        let answer = handle.press(7).unwrap();
        let Ok(Msg::Press(p)) = rx.recv() else {
            panic!("no press")
        };
        assert_eq!(p.id, 7);
        p.answer.send(Err("Bring your iPhone closer.".into())).unwrap();
        assert!(answer.recv().unwrap().is_err());
        drop(rx);
        assert!(handle.press(7).is_none(), "the watcher isn't running");
    }

    /// What Windows really says of something with no value, the way a `role="document"` has none.
    #[test]
    fn a_thing_without_a_value_can_be_asked() {
        // SAFETY: plain queries on a thread set up for COM.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let uia: IUIAutomation = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER).unwrap();
            let desktop = uia.GetRootElement().unwrap();
            assert!(!yes(&desktop, UIA_IsValuePatternAvailablePropertyId).unwrap());
            println!("its value: {:?}", text(&desktop, UIA_ValueValuePropertyId));
        }
    }
}
