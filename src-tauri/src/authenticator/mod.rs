//! The owner's own authenticator codes, made on this PC. The rules, in the order they matter:
//!
//! - Keys stay here: encrypted by Windows in one file (`vault`), never in the database, a log, an
//!   error or the webview, which sends a key in once and can't read it back.
//! - A code is made only while the iPhone is near, meaning its Bluetooth link is up right now
//!   ([`near::is_near`]).
//! - A code is only for its own site (`site`), checked again right before it's typed ([`fill_now`]).
//!
//! When a code box gets the keyboard in a browser (`watch`), the sign-in window comes up with the
//! code and, if the account says so, the code is typed in, once. AI tools can ask for a code too
//! (`devtools`), behind their own switch, and the same window says which one did.

mod near;
pub mod site;
pub mod totp;
mod vault;
#[cfg(windows)]
mod watch;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, State};
use tug_bridge::protocol::{AuthenticatorAccount, AuthenticatorCode, AuthenticatorResult, BridgeError, ErrorCode};

use crate::sign_in;
use crate::state::{now_ms, Shared};
use vault::{Account, Vault};

const COME_CLOSER: &str = "Bring your iPhone closer. Pickup makes codes only while it's near.";
const GONE: &str = "That account isn't here any more.";
/// How long the window says which AI tool used a code.
const TOOL_STAYS: Duration = Duration::from_secs(20);
/// How long a press in the window waits to hear how it went. Longer than all it can take.
#[cfg(windows)]
const PRESS_LIMIT: Duration = Duration::from_secs(30);

/// An account as the webview sees it: never its key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AccountInfo {
    pub id: u32,
    pub name: String,
    pub sites: Vec<String>,
    pub fill: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Status {
    pub accounts: Vec<AccountInfo>,
    /// The saved accounts can't be read. They're kept, and nothing can be added until that's fixed.
    pub unreadable: bool,
}

/// What a pasted key or link is for, offered as the name and site to save it under.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Suggestion {
    pub name: String,
    pub sites: Vec<String>,
}

/// One account's code right now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveCode {
    pub id: u32,
    pub name: String,
    pub site: String,
    /// The digits in two halves. `None` while the iPhone isn't near.
    pub shown: Option<String>,
    /// When the next code starts (UTC ms), and the seconds each one lasts.
    pub ends_at: i64,
    pub period: u64,
    /// What Pickup did with it.
    pub used: Option<Used>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Used {
    Typed,
    Copied,
}

/// The codes on the Codes page, or in the sign-in window.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Live {
    pub near: bool,
    /// The AI tool that asked, when one did.
    pub tool: Option<String>,
    pub codes: Vec<LiveCode>,
}

/// What the sign-in window is up for.
#[derive(Default)]
struct Up {
    ids: Vec<u32>,
    tool: Option<String>,
    used: Option<(u32, Used)>,
    /// When it closes by itself. `None`: when the box it's for is left.
    until: Option<Instant>,
}

impl Up {
    /// Nothing to show any more: its time is up, or its accounts were removed.
    fn over(&self, now: Instant, codes: usize) -> bool {
        codes == 0 || self.until.is_some_and(|t| now >= t)
    }
}

/// Look after the window for as long as it's up, whoever else does or doesn't: the watcher may not
/// have started, or stops with the last account.
fn keep_up(up: &Mutex<Option<Up>>, kept: &AtomicBool, every: Duration, refresh: impl Fn()) {
    loop {
        std::thread::sleep(every);
        refresh();
        let up = lock(up);
        if up.is_none() {
            // Said while it's locked, so the next window knows it needs one of its own.
            kept.store(false, Ordering::SeqCst);
            return;
        }
    }
}

pub struct Authenticator {
    app: AppHandle,
    shared: Arc<Shared>,
    vault: Mutex<Vault>,
    up: Mutex<Option<Up>>,
    /// [`keep_up`] is running.
    kept: AtomicBool,
    #[cfg(windows)]
    watch: Mutex<Option<watch::Handle>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn now_secs() -> u64 {
    (now_ms() / 1000).max(0) as u64
}

/// What has to be true for a code to be typed by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Facts {
    /// The box that asked still has the keyboard.
    pub same_box: bool,
    pub empty: bool,
    /// The page (and every page around it) still belongs to the account.
    pub site_ok: bool,
    pub near: bool,
    /// A code was typed in this box already, or the person started typing. It's empty again if they
    /// press for another one, so this only stops the code that types itself.
    pub done: bool,
    /// Seconds left on the code, and how long each lasts.
    pub left: u64,
    pub period: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fill {
    Now,
    /// Nothing's wrong, but not yet: the iPhone isn't near, or the code is about to change.
    Later,
    Never,
}

/// Whether a code is about to change: by the time it's sent it would be the old one.
fn ending(left: u64, period: u64) -> bool {
    left < 4.min(period)
}

/// How long until `key` has a code that will last: nothing, or until the next one.
fn until_good(key: &totp::Key, now_ms: i64) -> Duration {
    let now = (now_ms / 1000).max(0) as u64;
    let left = key.left(now);
    if !ending(left, key.period) {
        return Duration::ZERO;
    }
    Duration::from_millis(((now + left) * 1000).saturating_sub(now_ms.max(0) as u64))
}

/// Pure, and asked twice: when the box comes up, and again right before typing.
pub fn fill_now(f: Facts) -> Fill {
    if !f.same_box || !f.empty || !f.site_ok || f.done {
        Fill::Never
    } else if !f.near || ending(f.left, f.period) {
        Fill::Later
    } else {
        Fill::Now
    }
}

/// The codes typed by themselves lately, so a page that keeps asking (a wrong key, a page that
/// reloads) can't be fed one after another.
#[derive(Default)]
pub struct Past(Vec<(u32, u64, u64)>);

impl Past {
    const WINDOW: u64 = 10 * 60;
    const MOST: usize = 3;

    /// Whether `id`'s code number `step` may be typed at `now` (seconds).
    pub fn allows(&self, id: u32, step: u64, now: u64) -> bool {
        let mut lately = self.0.iter().filter(|(i, _, at)| *i == id && now < at + Self::WINDOW);
        self.0.iter().all(|(i, s, _)| (*i, *s) != (id, step)) && lately.by_ref().count() < Self::MOST
    }

    pub fn typed(&mut self, id: u32, step: u64, now: u64) {
        self.0.retain(|(_, _, at)| now < at + Self::WINDOW);
        self.0.push((id, step, now));
    }
}

/// The accounts an AI tool means by `wanted`: a site, an exact name, or part of a name.
fn find<'a>(accounts: &'a [Account], wanted: &str) -> Vec<&'a Account> {
    let some = |f: &dyn Fn(&Account) -> bool| accounts.iter().filter(|a| f(a)).collect::<Vec<_>>();
    if let Some(host) = site::clean(wanted) {
        let there = some(&|a| {
            a.sites
                .iter()
                .any(|s| site::matches(&host, s) || site::matches(s, &host))
        });
        // A name can look like a site too ("Acme.dev").
        if !there.is_empty() {
            return there;
        }
    }
    let name = wanted.to_lowercase();
    let exact = some(&|a| a.name.to_lowercase() == name);
    if exact.is_empty() {
        some(&|a| a.name.to_lowercase().contains(&name))
    } else {
        exact
    }
}

fn info(a: &Account) -> AccountInfo {
    AccountInfo {
        id: a.id,
        name: a.name.clone(),
        sites: a.sites.clone(),
        fill: a.fill,
    }
}

fn live_code(a: &Account, now: u64, near: bool, used: Option<Used>) -> LiveCode {
    LiveCode {
        id: a.id,
        name: a.name.clone(),
        site: a.sites.first().cloned().unwrap_or_default(),
        shown: near.then(|| totp::spaced(&a.key.code(now))),
        ends_at: ((now + a.key.left(now)) * 1000) as i64,
        period: a.key.period,
        used,
    }
}

/// The name and sites to save an account under, as typed: checked and tidied.
fn checked(name: &str, sites: &[String]) -> Result<(String, Vec<String>), String> {
    let name = totp::tidy(name).ok_or("Give the account a name.")?;
    let mut clean: Vec<String> = Vec::new();
    for typed in sites.iter().filter(|s| !s.trim().is_empty()) {
        let site = site::clean(typed).ok_or("Type the site the way its address starts, like cloudflare.com.")?;
        if !clean.contains(&site) {
            clean.push(site);
        }
    }
    if clean.is_empty() || clean.len() > 10 {
        return Err("Say which site the code is for, like cloudflare.com.".into());
    }
    Ok((name, clean))
}

impl Authenticator {
    pub fn start(app: AppHandle, shared: Arc<Shared>, folder: &std::path::Path) -> Arc<Self> {
        let auth = Arc::new(Self {
            app,
            shared,
            vault: Mutex::new(Vault::open(folder)),
            up: Mutex::new(None),
            kept: AtomicBool::new(false),
            #[cfg(windows)]
            watch: Mutex::new(None),
        });
        auth.watch_if_needed();
        auth
    }

    /// Watch for code boxes only while there's an account to have a code for.
    fn watch_if_needed(self: &Arc<Self>) {
        #[cfg(windows)]
        {
            let any = !lock(&self.vault).accounts().is_empty();
            let mut watching = lock(&self.watch);
            if any && watching.is_none() {
                *watching = watch::start(self.clone());
            } else if !any {
                *watching = None;
            }
        }
    }

    /// Whether the iPhone's Bluetooth link is up right now. Asks Windows each time, so it can take
    /// a moment: never on the main thread.
    fn near(&self) -> bool {
        near::now(&self.shared.status())
    }

    fn status(&self) -> Status {
        let vault = lock(&self.vault);
        Status {
            accounts: vault.accounts().iter().map(info).collect(),
            unreadable: vault.unreadable(),
        }
    }

    fn add(&self, setup: &str, name: &str, sites: &[String]) -> Result<u32, String> {
        let key = totp::read(setup)?.key;
        let (name, sites) = checked(name, sites)?;
        lock(&self.vault).change(|accounts| {
            if accounts.iter().any(|a| a.key == key) {
                return Err("That account is already here.".into());
            }
            let id = accounts.iter().map(|a| a.id).max().unwrap_or(0) + 1;
            accounts.push(Account {
                id,
                name,
                sites,
                fill: true,
                key,
            });
            Ok(id)
        })
    }

    fn change(&self, id: u32, f: impl FnOnce(&mut Account)) -> Result<(), String> {
        lock(&self.vault).change(|accounts| {
            f(accounts.iter_mut().find(|a| a.id == id).ok_or(GONE)?);
            Ok(())
        })
    }

    fn live(&self, near: bool, only: Option<&Up>) -> Live {
        let (vault, now) = (lock(&self.vault), now_secs());
        let codes = vault
            .accounts()
            .iter()
            .filter(|a| only.is_none_or(|u| u.ids.contains(&a.id)));
        Live {
            near,
            tool: only.and_then(|u| u.tool.clone()),
            codes: codes
                .map(|a| {
                    let used = only.and_then(|u| u.used).filter(|(id, _)| *id == a.id);
                    live_code(a, now, near, used.map(|(_, used)| used))
                })
                .collect(),
        }
    }

    /// Bring the sign-in window up. False if a sign-in from the phone is showing: that one stays.
    fn put_up(self: &Arc<Self>, up: Up, near: bool) -> bool {
        let mut current = lock(&self.up);
        let shown = sign_in::show_authenticator(&self.app, self.live(near, Some(&up)));
        if shown {
            *current = Some(up);
            if !self.kept.swap(true, Ordering::SeqCst) {
                let auth = self.clone();
                std::thread::spawn(move || {
                    keep_up(&auth.up, &auth.kept, Duration::from_secs(1), || {
                        auth.refresh(auth.near());
                    });
                });
            }
        }
        shown
    }

    /// Bring what's in the window up to date. False once it's closed, by itself or by the person.
    fn refresh(&self, near: bool) -> bool {
        let mut current = lock(&self.up);
        let Some(up) = current.as_ref() else { return false };
        let live = self.live(near, Some(up));
        let over = up.over(Instant::now(), live.codes.len());
        let still = !over && sign_in::update_authenticator(&self.app, live);
        if !still {
            *current = None;
            drop(current);
            sign_in::close_authenticator(&self.app);
        }
        still
    }

    /// An AI tool's window has its own few seconds: what the boxes do doesn't cut them short.
    #[cfg_attr(not(windows), allow(dead_code))]
    fn close_in(&self, wait: Duration) {
        if let Some(up) = lock(&self.up).as_mut().filter(|up| up.tool.is_none()) {
            let at = Instant::now() + wait;
            up.until = Some(up.until.map_or(at, |t| t.min(at)));
        }
    }

    /// The box it's up for has the keyboard again before it closed. False if it isn't up for one.
    #[cfg(windows)]
    fn stay_up(&self) -> bool {
        let mut current = lock(&self.up);
        let up = current.as_mut().filter(|up| up.tool.is_none());
        up.map(|up| up.until = None).is_some()
    }

    fn used(&self, id: u32, how: Used) {
        if let Some(up) = lock(&self.up).as_mut() {
            up.used = Some((id, how));
        }
    }

    /// The account, once the iPhone is near and its code isn't about to change. Waits for the next
    /// one if it is, a few seconds at most.
    fn ready(&self, id: u32) -> Result<Account, String> {
        loop {
            if !self.near() {
                return Err(COME_CLOSER.into());
            }
            let found = lock(&self.vault).accounts().iter().find(|a| a.id == id).cloned();
            let account = found.ok_or(GONE)?;
            match until_good(&account.key, now_ms()) {
                Duration::ZERO => return Ok(account),
                wait => std::thread::sleep(wait),
            }
        }
    }

    /// Put an account's code on the clipboard, the way every copied code goes there.
    fn copy(&self, id: u32) -> Result<(), String> {
        let code = self.ready(id)?.key.code(now_secs());
        let (tx, rx) = std::sync::mpsc::channel();
        let text = code.clone();
        // The clipboard wants the main thread.
        let asked = self.app.run_on_main_thread(move || {
            let _ = tx.send(crate::clipboard::set_text_private(&text));
        });
        match asked.map(|()| rx.recv_timeout(Duration::from_secs(5))) {
            Ok(Ok(Ok(()))) => {}
            _ => return Err("Couldn't copy the code.".into()),
        }
        log::info!("authenticator: code copied (kept out of clipboard history)");
        crate::code_fill::clear_later(code);
        Ok(())
    }

    /// `get_authenticator_code`: an AI tool's way in. The switch and the rate limit are checked
    /// before this. Takes a moment (`near`), so not on an async thread.
    pub fn for_tool(self: &Arc<Self>, wanted: Option<&str>, asker: String) -> Result<AuthenticatorResult, BridgeError> {
        let account = |a: &Account| AuthenticatorAccount {
            name: a.name.clone(),
            sites: a.sites.clone(),
        };
        let accounts = lock(&self.vault).accounts().to_vec();
        let Some(wanted) = wanted else {
            return Ok(AuthenticatorResult {
                accounts: accounts.iter().map(account).collect(),
                code: None,
            });
        };
        let found = find(&accounts, wanted);
        let [a] = found[..] else {
            return Err(BridgeError::new(
                ErrorCode::NotFound,
                match found.len() {
                    0 => "No authenticator account matches that. Leave `account` out to see the accounts.".into(),
                    _ => {
                        let names: Vec<_> = found.iter().map(|a| a.name.as_str()).collect();
                        format!(
                            "More than one account matches: {}. Ask for one by name.",
                            names.join(", ")
                        )
                    }
                },
            ));
        };
        if !self.near() {
            return Err(BridgeError::new(ErrorCode::Unavailable, COME_CLOSER));
        }
        let up = Up {
            ids: vec![a.id],
            tool: Some(asker),
            until: Some(Instant::now() + TOOL_STAYS),
            ..Up::default()
        };
        // Never without the window saying so.
        if !self.put_up(up, true) {
            return Err(BridgeError::new(
                ErrorCode::Busy,
                "Pickup is showing a sign-in from the iPhone. Try again in a moment.",
            ));
        }
        #[cfg(windows)]
        if let Some(w) = lock(&self.watch).as_ref() {
            w.nudge();
        }
        let now = now_secs();
        Ok(AuthenticatorResult {
            accounts: vec![account(a)],
            code: Some(AuthenticatorCode {
                code: a.key.code(now),
                seconds_left: a.key.left(now),
            }),
        })
    }
}

type Auth<'a> = State<'a, Arc<Authenticator>>;
type Result<T, E = String> = std::result::Result<T, E>;

/// Off the main thread: a file, Windows' encryption or a question to the Bluetooth stack.
async fn apart<T: Send + 'static>(
    auth: Auth<'_>,
    f: impl FnOnce(&Arc<Authenticator>) -> Result<T> + Send + 'static,
) -> Result<T> {
    let auth = auth.inner().clone();
    tauri::async_runtime::spawn_blocking(move || f(&auth))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn authenticator_status(auth: Auth<'_>) -> Result<Status> {
    apart(auth, |a| Ok(a.status())).await
}

/// The codes for the Codes page.
#[tauri::command]
pub async fn authenticator_codes(auth: Auth<'_>) -> Result<Live> {
    apart(auth, |a| Ok(a.live(a.near(), None))).await
}

/// What a pasted key or link is for. Says if it can't be used, and never gives the key back.
#[tauri::command]
pub fn authenticator_read(setup: String) -> Result<Suggestion> {
    let setup = totp::read(&zeroize::Zeroizing::new(setup))?;
    let sites = setup.issuer.as_deref().map_or(&[][..], site::suggest);
    let name = match (setup.issuer, setup.account) {
        (Some(i), Some(a)) => format!("{i} ({a})"),
        (one, other) => one.or(other).unwrap_or_default(),
    };
    Ok(Suggestion {
        name,
        sites: sites.iter().map(|s| s.to_string()).collect(),
    })
}

/// Sites for a name typed by hand.
#[tauri::command]
pub fn authenticator_sites(name: String) -> &'static [&'static str] {
    site::suggest(&name)
}

#[tauri::command]
pub async fn authenticator_add(auth: Auth<'_>, setup: String, name: String, sites: Vec<String>) -> Result<u32> {
    let setup = zeroize::Zeroizing::new(setup);
    apart(auth, move |a| {
        let id = a.add(&setup, &name, &sites)?;
        log::info!("authenticator: account added");
        a.watch_if_needed();
        Ok(id)
    })
    .await
}

#[tauri::command]
pub async fn authenticator_set_fill(auth: Auth<'_>, id: u32, on: bool) -> Result<()> {
    apart(auth, move |a| a.change(id, |x| x.fill = on)).await
}

#[tauri::command]
pub async fn authenticator_set_sites(auth: Auth<'_>, id: u32, sites: Vec<String>) -> Result<()> {
    apart(auth, move |a| {
        let (_, sites) = checked("-", &sites)?;
        a.change(id, |x| x.sites = sites)
    })
    .await
}

#[tauri::command]
pub async fn authenticator_remove(auth: Auth<'_>, id: u32) -> Result<()> {
    apart(auth, move |a| {
        lock(&a.vault).change(|accounts| {
            let before = accounts.len();
            accounts.retain(|x| x.id != id);
            if accounts.len() == before {
                Err(GONE.into())
            } else {
                Ok(())
            }
        })?;
        log::info!("authenticator: account removed");
        a.watch_if_needed();
        Ok(())
    })
    .await
}

/// Keep the file that can't be read under another name and start with an empty list.
#[tauri::command]
pub async fn authenticator_start_over(auth: Auth<'_>) -> Result<()> {
    apart(auth, |a| {
        lock(&a.vault).set_aside(now_ms())?;
        a.watch_if_needed();
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn authenticator_copy(auth: Auth<'_>, id: u32) -> Result<()> {
    apart(auth, move |a| a.copy(id)).await
}

/// A press in the sign-in window: type the code into the box that asked, or copy it if that box is
/// gone or has something in it. Answers once that's done, or says why it wasn't.
#[tauri::command]
pub async fn authenticator_use(auth: Auth<'_>, id: u32) -> Result<()> {
    apart(auth, move |a| {
        sign_in::hand_keyboard_back(&a.app);
        #[cfg(windows)]
        {
            use std::sync::mpsc::RecvTimeoutError;
            let answer = lock(&a.watch).as_ref().and_then(|w| w.press(id));
            match answer.map(|answer| answer.recv_timeout(PRESS_LIMIT)) {
                Some(Ok(done)) => return done,
                Some(Err(RecvTimeoutError::Timeout)) => {
                    return Err("That took too long. Copy the code from the Codes page in Pickup.".into())
                }
                // The watcher isn't there.
                Some(Err(RecvTimeoutError::Disconnected)) | None => {}
            }
        }
        a.copy(id)?;
        a.used(id, Used::Copied);
        Ok(())
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: Facts = Facts {
        same_box: true,
        empty: true,
        site_ok: true,
        near: true,
        done: false,
        left: 20,
        period: 30,
    };

    #[test]
    fn fills_only_when_everything_holds() {
        assert_eq!(fill_now(GOOD), Fill::Now);
        for never in [
            Facts {
                same_box: false,
                ..GOOD
            },
            Facts { empty: false, ..GOOD },
            Facts { site_ok: false, ..GOOD },
            Facts { done: true, ..GOOD },
            // Waiting never turns a no into a yes.
            Facts {
                site_ok: false,
                near: false,
                left: 1,
                ..GOOD
            },
        ] {
            assert_eq!(fill_now(never), Fill::Never, "{never:?}");
        }
        assert_eq!(fill_now(Facts { near: false, ..GOOD }), Fill::Later);
        assert_eq!(fill_now(Facts { left: 3, ..GOOD }), Fill::Later);
        assert_eq!(fill_now(Facts { left: 4, ..GOOD }), Fill::Now);
        // A code that only ever lasts 2 seconds would otherwise never be typed.
        assert_eq!(
            fill_now(Facts {
                left: 2,
                period: 2,
                ..GOOD
            }),
            Fill::Now
        );
    }

    #[test]
    fn a_code_about_to_change_is_waited_out() {
        let key = account(1, "Acme", &[]).key;
        assert_eq!(until_good(&key, 20_000), Duration::ZERO, "10 seconds left");
        assert_eq!(
            until_good(&key, 26_999),
            Duration::ZERO,
            "4 left, as when it types itself"
        );
        assert_eq!(until_good(&key, 27_250), Duration::from_millis(2_750));
        assert_eq!(until_good(&key, 29_999), Duration::from_millis(1));
        assert_eq!(until_good(&key, 30_000), Duration::ZERO, "the next one");
    }

    #[test]
    fn the_window_closes_without_the_watcher() {
        let up = |until| Up {
            ids: vec![1],
            until,
            ..Up::default()
        };
        let now = Instant::now();
        assert!(!up(None).over(now, 1), "until its box is left");
        assert!(up(None).over(now, 0), "its account was removed");
        assert!(!up(Some(now + TOOL_STAYS)).over(now, 1));
        assert!(up(Some(now)).over(now, 1));

        let window = Mutex::new(Some(up(Some(now + Duration::from_millis(30)))));
        let kept = AtomicBool::new(true);
        keep_up(&window, &kept, Duration::from_millis(5), || {
            let mut window = lock(&window);
            if window.as_ref().is_some_and(|up| up.over(Instant::now(), 1)) {
                *window = None;
            }
        });
        assert!(lock(&window).is_none() && !kept.load(Ordering::SeqCst));
    }

    #[test]
    fn a_page_that_keeps_asking_is_not_fed() {
        let mut past = Past::default();
        assert!(past.allows(1, 10, 300));
        past.typed(1, 10, 300);
        assert!(!past.allows(1, 10, 305), "never the same code twice");
        assert!(past.allows(2, 10, 305), "another account");
        past.typed(1, 11, 330);
        past.typed(1, 12, 360);
        assert!(!past.allows(1, 13, 390), "three times is enough");
        assert!(past.allows(1, 33, 990), "until a while later");
    }

    fn account(id: u32, name: &str, sites: &[&str]) -> Account {
        Account {
            id,
            name: name.into(),
            sites: sites.iter().map(|s| s.to_string()).collect(),
            fill: true,
            key: totp::read("GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ").ok().unwrap().key,
        }
    }

    #[test]
    fn a_tool_asks_by_site_or_name() {
        let all = [
            account(1, "Acme", &["acme.test"]),
            account(2, "Acme (work)", &["acme.test"]),
            account(3, "Other", &["login.other.test"]),
            account(4, "Shop.dev", &["login.shop.test"]),
        ];
        let ids = |wanted: &str| find(&all, wanted).iter().map(|a| a.id).collect::<Vec<_>>();
        assert_eq!(ids("acme"), [1], "an exact name wins");
        assert_eq!(ids("work"), [2]);
        assert_eq!(ids("acme.test"), [1, 2]);
        assert_eq!(ids("https://www.acme.test/login"), [1, 2]);
        assert_eq!(ids("other.test"), [3]);
        assert_eq!(ids("shop.dev"), [4], "a name that looks like a site");
        assert!(ids("acme.test.evil.test").is_empty() && ids("nope").is_empty());
    }

    #[test]
    fn no_code_without_the_phone() {
        let a = account(1, "Acme", &["acme.test"]);
        let far = live_code(&a, 59, false, None);
        assert_eq!((far.shown, far.ends_at), (None, 60_000));
        assert_eq!(live_code(&a, 59, true, None).shown.as_deref(), Some("287 082"));
    }

    #[test]
    fn a_name_and_a_site_are_needed() {
        let sites = |s: &[&str]| s.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            checked(" Acme ", &sites(&["https://Acme.test/x", "", "acme.test"])),
            Ok(("Acme".into(), sites(&["acme.test"])))
        );
        assert!(checked("", &sites(&["acme.test"])).is_err());
        assert!(checked("Acme", &[]).is_err());
        assert!(checked("Acme", &sites(&["acme.test", "com"])).is_err());
    }

    #[test]
    fn a_link_names_the_account_and_never_gives_the_key_back() {
        const KEY: &str = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ";
        let s = authenticator_read(format!("otpauth://totp/GitHub:sam?secret={KEY}&issuer=GitHub")).unwrap();
        assert_eq!(
            (s.name.as_str(), &s.sites[..]),
            ("GitHub (sam)", &["github.com".to_string()][..])
        );
        let s = authenticator_read(KEY.into()).unwrap();
        assert_eq!((s.name.as_str(), s.sites.len()), ("", 0));
    }
}
