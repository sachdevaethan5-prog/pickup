//! The live phone: the owner sees their iPhone in Pickup and uses it with the mouse and keyboard. The
//! engine sends the picture to the page and takes touches and keys from it, straight, through a door on
//! this PC that's opened for this one page ([`Door`]).
//!
//! It's on the iPhone page of the main window, and can be taken out into a window of its own. Only one of
//! them has it: opening that window takes it from the page, and closing it gives it back.
//!
//! It's only the owner's. The commands here answer Pickup's own windows, and nothing an AI tool or the
//! browser extension can ask for leads here. While the owner is at it, the engine makes AI tools wait.
//!
//! Pickup says when the phone may be on this screen at all ([`May`]), and looks after that itself: the
//! page is told, and the phone let go of, whether or not the page does its part.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::json;
use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, Runtime, State, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
    Window, WindowEvent,
};

use super::screen::Screen;
use super::{waiting, PhoneLink, Trouble, LIST};
use crate::store::Store;

/// The window of its own.
pub const LABEL: &str = "live";
const MAIN: &str = "main";
const PAGE: &str = "live.html";
/// Tells the page when the phone may be shown and when not ([`May`]).
const EVENT: &str = "live-phone";
/// Where the window was, as "x,y" in the screen's own pixels.
const PLACE: &str = "ui.livePhonePlace";
/// An iPhone's shape and size in points, as much of it as the screen has room for. The page makes it
/// this phone's, and as big as last time.
const SIZE: (f64, f64) = (440.0, 956.0);
const ROOM: f64 = 0.9;
/// The page's own smallest (`MIN_SHORT` in liveLook.ts), whichever way the phone is held.
const SMALLEST: f64 = 260.0;
const NOT_YOURS: &str = "Only Pickup's own window can do that.";
/// How often Pickup looks whether the window can still be seen, and every how many of those whether
/// the screen is being shared.
const LOOK: Duration = Duration::from_millis(500);
const SHARING: u32 = 4;

/// Where the page gets the picture. The key is for one page, once.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct Door {
    port: u16,
    token: String,
}

/// Whether the phone may be on this screen now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
enum May {
    Go,
    /// The screen is being shared, and the owner didn't say that the phone may be on it.
    Hidden,
    /// Nobody sees the window ([`seen`]).
    Away,
    /// Only for the page: it's in the window of its own.
    Elsewhere,
}

/// What the page calls it (`LiveState` in livePhone.ts).
fn word(t: &Trouble) -> &'static str {
    match t {
        Trouble::NotSetUp | Trouble::NoEngine | Trouble::Refused => "notPaired",
        Trouble::Unreachable => "unreachable",
        Trouble::Locked => "locked",
        Trouble::AppLocked(_) => "faceId",
        Trouble::NoTools => "noTools",
        _ => "lost",
    }
}

impl PhoneLink {
    /// Open the door for the page from `origin`. `after` is what the engine said was wrong the last time
    /// (`why` in its live.rs), and what doesn't need the owner is put right first.
    async fn start_live(self: &Arc<Self>, origin: &str, after: Option<&str>) -> Result<Door, Trouble> {
        if !self.ready() {
            return Err(Trouble::NotSetUp);
        }
        let mut slot = self.engine.lock().await;
        match after {
            Some("UNREACHABLE") if !self.moved(&mut slot).await => return Err(Trouble::Unreachable),
            Some("NO_TOOLS") => self.load_tools(&mut slot).await?,
            _ => {}
        }
        let door = self.engine(&mut slot, true).await?.open_door(origin).await?;
        // The phone stays ours until the window is done with it, whatever else uses it meanwhile.
        *self.live() = Some(self.hold());
        Ok(door)
    }

    /// Every finger is up and the phone's screen is let go of when this returns.
    async fn stop_live(self: &Arc<Self>) {
        let mut slot = self.engine.lock().await;
        let Some(_hold) = self.live().take() else { return };
        if let Some(e) = slot.as_mut() {
            if e.close_door().await.is_err() {
                Self::end(&mut slot).await;
            }
        }
    }

    /// What the owner has to unlock on the phone, when its picture has stopped. `Ok` when that isn't it.
    async fn waits_for_owner(&self) -> Result<(), Trouble> {
        let mut slot = self.engine.lock().await;
        let e = slot.as_mut().ok_or(Trouble::Engine)?;
        let on = Screen::read(&e.call("phone_read", json!({}), LIST).await?.json)?;
        // By the same rule as for AI tools. It was in use, so whatever wants a face now is an app.
        match waiting::locked(&on, true) {
            Some(true) => Err(Trouble::AppLocked(String::new())),
            Some(false) => Err(Trouble::Locked),
            None => Ok(()),
        }
    }
}

pub struct LivePhone {
    phone: Arc<PhoneLink>,
    store: Arc<Store>,
    now: Mutex<Now>,
}

#[derive(Default)]
struct Now {
    /// The window that has the phone, or waits for it.
    viewer: Option<&'static str>,
    /// The window of its own is open.
    out: bool,
    /// [`LivePhone::watch`] is running.
    watched: bool,
    /// The owner said that it may be on a shared screen. Until sharing stops.
    anyway: bool,
    shared: bool,
    may: Option<May>,
}

impl Now {
    /// What's allowed from now on, if that's something else than before.
    fn look(&mut self, seen: bool, shared: bool) -> Option<May> {
        self.shared = shared;
        self.anyway &= shared;
        let may = match (seen, shared && !self.anyway) {
            (false, _) => May::Away,
            (true, true) => May::Hidden,
            (true, false) => May::Go,
        };
        (self.may.replace(may) != Some(may)).then_some(may)
    }
}

impl LivePhone {
    pub fn new(phone: Arc<PhoneLink>, store: Arc<Store>) -> LivePhone {
        LivePhone {
            phone,
            store,
            now: Mutex::default(),
        }
    }

    fn now(&self) -> MutexGuard<'_, Now> {
        self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// As long as a window has the phone or waits for it. Its own thread, since looking at the screen can
    /// take a moment.
    fn watch<R: Runtime>(&self, app: &AppHandle<R>) {
        for round in 1.. {
            std::thread::sleep(LOOK);
            let (viewer, shared) = {
                let mut now = self.now();
                let Some(viewer) = now.viewer else {
                    now.watched = false;
                    return;
                };
                (viewer, now.shared)
            };
            let shared = if round % SHARING == 0 { hidden_now() } else { shared };
            let seen = app.get_webview_window(viewer).is_some_and(|w| seen(&w));
            let may = self.now().look(seen, shared);
            if let Some(may) = may {
                log::info!("live phone: {may:?}");
                let _ = app.emit_to(viewer, EVENT, may);
                if may != May::Go {
                    tauri::async_runtime::block_on(self.phone.stop_live());
                }
            }
        }
    }

    /// This window is done with it. The other one may have it already.
    async fn leave(&self, viewer: &str) {
        let left = self.now().viewer.take_if(|v| *v == viewer).is_some();
        if left {
            self.phone.stop_live().await;
        }
    }

    fn place(&self) -> Option<PhysicalPosition<i32>> {
        let kept = self.store.setting(PLACE).ok().flatten()?;
        let (x, y) = kept.split_once(',')?;
        Some(PhysicalPosition::new(x.parse().ok()?, y.parse().ok()?))
    }
}

/// Whether anybody can see the window: not minimised, not in the tray, and this PC isn't locked.
fn seen<R: Runtime>(window: &WebviewWindow<R>) -> bool {
    window.is_visible().unwrap_or(false) && !window.is_minimized().unwrap_or(true) && !pc_locked()
}

/// Whether a window there could be taken by its top, where its bar is, on one of the `screens` (left,
/// top, width, height).
fn on_a_screen(at: PhysicalPosition<i32>, screens: &[(i32, i32, u32, u32)]) -> bool {
    let (x, y) = (at.x + SMALLEST as i32 / 2, at.y + 8);
    screens
        .iter()
        .any(|&(left, top, w, h)| (left..left + w as i32).contains(&x) && (top..top + h as i32).contains(&y))
}

#[cfg(windows)]
use crate::share_privacy::{pc_locked, previews_hidden_now as hidden_now};
#[cfg(not(windows))]
fn hidden_now() -> bool {
    false
}
#[cfg(not(windows))]
fn pc_locked() -> bool {
    false
}

/// Take it out into a window of its own, or bring that to the front. Not on the main thread, which has to
/// be free to make it.
fn open<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<()> {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(window) = app.get_webview_window(LABEL) {
        return forward(&window);
    }
    let live = app.state::<LivePhone>();
    let high = app.primary_monitor()?.map_or(SIZE.1, |m| {
        let room = f64::from(m.work_area().size.height) / m.scale_factor();
        SIZE.1.min(room * ROOM)
    });
    let window = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App(PAGE.into()))
        .title("iPhone")
        .inner_size(high * SIZE.0 / SIZE.1, high)
        .min_inner_size(SMALLEST, SMALLEST)
        .maximizable(false)
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .center()
        .visible(false)
        .build()?;
    live.now().out = true;
    let _ = app.emit_to(MAIN, EVENT, May::Elsewhere);
    tauri::async_runtime::block_on(live.leave(MAIN));
    let screens: Vec<_> = window
        .available_monitors()?
        .iter()
        .map(|m| (m.position().x, m.position().y, m.size().width, m.size().height))
        .collect();
    if let Some(at) = live.place().filter(|at| on_a_screen(*at, &screens)) {
        window.set_position(at)?;
    }
    forward(&window)
}

fn forward<R: Runtime>(window: &WebviewWindow<R>) -> tauri::Result<()> {
    window.unminimize()?;
    window.show()?;
    window.set_focus()
}

/// Something happened to the window of its own.
pub fn window_event<R: Runtime>(window: &Window<R>, event: &WindowEvent) {
    let app = window.app_handle().clone();
    let live = app.state::<LivePhone>();
    match event {
        WindowEvent::CloseRequested { .. } if !window.is_minimized().unwrap_or(true) => {
            if let Ok(PhysicalPosition { x, y }) = window.outer_position() {
                let _ = live.store.set_setting(PLACE, &format!("{x},{y}"));
            }
        }
        WindowEvent::Destroyed => {
            live.now().out = false;
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                app.state::<LivePhone>().leave(LABEL).await;
                // Back to the page, if that's shown.
                let _ = app.emit_to(MAIN, EVENT, May::Go);
            });
        }
        _ => {}
    }
}

/// "Open my iPhone" in the tray: wherever it is.
pub fn show<R: Runtime>(app: &AppHandle<R>) {
    if let Some(window) = app.get_webview_window(LABEL) {
        let _ = forward(&window);
        return;
    }
    crate::tray::show(app);
    let _ = app.emit_to(MAIN, crate::state::events::OPEN_IPHONE, ());
}

/// Which of the two windows that can have the phone this is.
fn viewer(label: &str) -> Result<&'static str, String> {
    [MAIN, LABEL]
        .into_iter()
        .find(|v| *v == label)
        .ok_or_else(|| NOT_YOURS.into())
}

fn only(label: &str, window: &WebviewWindow) -> Result<(), String> {
    match window.label() == label {
        true => Ok(()),
        false => Err(NOT_YOURS.into()),
    }
}

/// Take it out of the page into a window of its own, or bring that to the front.
#[tauri::command]
pub async fn open_live_phone(app: AppHandle, window: WebviewWindow) -> Result<(), String> {
    only(MAIN, &window)?;
    let opened = tauri::async_runtime::spawn_blocking(move || open(&app)).await;
    opened
        .map_err(|e| e.to_string())
        .and_then(|o| o.map_err(|e| e.to_string()))
        .map_err(|e| {
            log::error!("live phone: {e}");
            "Pickup couldn't open the window for your iPhone. Try again.".into()
        })
}

/// The page is ready for the phone's picture. `after` is what was wrong before this, if anything, and
/// `anyway` the owner's click to have it on a shared screen. An error is the page's word for it.
#[tauri::command]
pub async fn live_phone_start(
    app: AppHandle,
    window: WebviewWindow,
    live: State<'_, LivePhone>,
    after: Option<String>,
    anyway: bool,
) -> Result<Door, String> {
    let viewer = viewer(window.label())?;
    // Not what the last look said: sharing may have started since.
    let shared = tauri::async_runtime::spawn_blocking(hidden_now);
    let shared = shared.await.unwrap_or(true);
    let seen = seen(&window);
    let (may, watched) = {
        let mut now = live.now();
        if viewer == MAIN && now.out {
            return Err("elsewhere".into());
        }
        now.viewer = Some(viewer);
        now.anyway |= anyway;
        now.look(seen, shared);
        (now.may, std::mem::replace(&mut now.watched, true))
    };
    if !watched {
        std::thread::spawn(move || app.state::<LivePhone>().watch(&app));
    }
    match may {
        Some(May::Go) => {}
        Some(May::Hidden) => return Err("hidden".into()),
        _ => return Err("off".into()),
    }
    let origin = window.url().map_err(|e| e.to_string())?.origin().ascii_serialization();
    live.phone.start_live(&origin, after.as_deref()).await.map_err(|t| {
        log::info!("live phone: {t:?}");
        word(&t).to_string()
    })
}

#[tauri::command]
pub async fn live_phone_stop(window: WebviewWindow, live: State<'_, LivePhone>) -> Result<(), String> {
    live.leave(viewer(window.label())?).await;
    Ok(())
}

/// The picture stopped. The page's word for what the owner has to do on the phone, or none.
#[tauri::command]
pub async fn live_phone_why(window: WebviewWindow, live: State<'_, LivePhone>) -> Result<Option<String>, String> {
    viewer(window.label())?;
    Ok(live.phone.waits_for_owner().await.err().map(|t| word(&t).to_string()))
}

/// "Open Settings" in the window: Pickup's main one, at AI tools.
#[tauri::command]
pub fn live_phone_settings(app: AppHandle, window: WebviewWindow) -> Result<(), String> {
    only(LABEL, &window)?;
    crate::tray::show(&app);
    let _ = app.emit_to(MAIN, crate::state::events::OPEN_SETTINGS, "developer");
    Ok(())
}

#[cfg(test)]
pub(super) mod tests {
    use std::io::Write;
    use std::path::{Path, PathBuf};

    use serde_json::Value;
    use tokio::sync::mpsc::{unbounded_channel, UnboundedSender};

    use super::super::engine::Engine;
    use super::super::Act;
    use super::*;

    /// An engine that gives these answers to whatever it's asked, one after another, and keeps the
    /// questions.
    struct Answers {
        left: Vec<Value>,
        asked: Arc<Mutex<Vec<Value>>>,
        to: UnboundedSender<Value>,
    }

    impl Write for Answers {
        fn write(&mut self, line: &[u8]) -> std::io::Result<usize> {
            if let Ok(q) = serde_json::from_slice::<Value>(line) {
                let mut a = self.left.remove(0);
                a["id"] = q["id"].clone();
                let _ = self.to.send(a);
                self.asked.lock().unwrap().push(q);
            }
            Ok(line.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    pub fn engine(left: Vec<Value>) -> (Engine, Arc<Mutex<Vec<Value>>>) {
        let (to, lines) = unbounded_channel();
        let asked = Arc::new(Mutex::default());
        let answers = Answers {
            left,
            asked: asked.clone(),
            to,
        };
        // Whole lines, as a pipe gets them.
        let whole = std::io::LineWriter::new(answers);
        (Engine::made_up(Some(Box::new(whole)), lines), asked)
    }

    fn link() -> Arc<PhoneLink> {
        let nowhere = std::env::temp_dir().join(format!("pickup-live-{}", std::process::id()));
        PhoneLink::with(Arc::new(Store::in_memory().unwrap()), &nowhere, true)
    }

    fn tool(answer: Value) -> Value {
        json!({"result": {"content": [{"type": "text", "text": answer.to_string()}], "isError": answer["error"].is_string()}})
    }

    #[tokio::test]
    async fn a_door_is_opened_and_closed_and_an_older_engine_says_it_has_none() {
        let old = json!({"error": {"code": -32601, "message": "Method not found"}});
        let open = json!({"result": {"port": 5123, "token": "abc"}});
        let (mut e, asked) = engine(vec![old, open, json!({"result": {}})]);
        assert_eq!(e.open_door("http://tauri.localhost").await, Err(Trouble::NoEngine));
        let door = e.open_door("http://tauri.localhost").await.unwrap();
        assert_eq!((door.port, door.token.as_str()), (5123, "abc"));
        e.close_door().await.unwrap();
        let asked = asked.lock().unwrap();
        assert_eq!(asked[1]["method"], "live/start");
        assert_eq!(asked[1]["params"], json!({"origin": "http://tauri.localhost"}));
        assert_eq!(asked[2]["method"], "live/stop");
    }

    #[tokio::test]
    async fn an_ai_tool_does_not_get_in_the_owners_way() {
        let screen = json!({
            "width": 390, "height": 844, "apps": [{"bundle_id": "com.example.notes"}],
            "elements": [{"role": "button", "label": "Milk", "frame": {"x": 20, "y": 100, "w": 350, "h": 40}}]
        });
        let busy = tool(json!({"error": "OWNER_ACTIVE", "message": "words"}));
        let (mut e, _) = engine(vec![busy]);
        let refused = e
            .call("phone_act", Act::Home.call(&Screen::read(&screen).unwrap()), LIST)
            .await;
        // Not "it may have happened": it's sure that it didn't.
        assert_eq!(refused.err(), Some(Trouble::OwnerActive));
        assert!(Trouble::OwnerActive.to_string().contains("Nothing was done"));

        // Something of an AI tool's goes wrong: the engine stays while the owner has the phone.
        let link = link();
        let mut slot = Some(engine(vec![]).0);
        *link.live() = Some(link.hold());
        link.used(&mut slot, Some(&Trouble::Unreachable)).await;
        assert!(slot.is_some());
        *link.live() = None;
        link.used(&mut slot, Some(&Trouble::Unreachable)).await;
        assert!(slot.is_none());
    }

    #[tokio::test]
    async fn stopping_lets_go_of_the_phone_and_does_nothing_twice() {
        let link = link();
        let (e, asked) = engine(vec![json!({"result": {}})]);
        *link.engine.lock().await = Some(e);
        link.stop_live().await;
        assert!(asked.lock().unwrap().is_empty(), "it wasn't on");
        *link.live() = Some(link.hold());
        link.stop_live().await;
        link.stop_live().await;
        assert_eq!(asked.lock().unwrap().len(), 1);
        assert!(!link.held());
    }

    #[tokio::test]
    async fn what_stopped_the_picture_is_told_apart() {
        let on = |app: &str, label: &str| {
            tool(json!({
                "width": 390, "height": 844, "apps": [{"bundle_id": app}],
                "elements": [{"role": "button", "label": label, "frame": {"x": 20, "y": 100, "w": 350, "h": 40}}]
            }))
        };
        let link = link();
        for (answer, want) in [
            (on("com.apple.springboard", "Try Face ID Again"), Some("faceId")),
            (tool(json!({"error": "DEVICE_LOCKED"})), Some("locked")),
            (tool(json!({"error": "DEVICE_NOT_FOUND"})), Some("unreachable")),
            // It answers, and nothing on it waits for anybody: this app gives no picture.
            (on("com.apple.camera", "Shutter"), None),
        ] {
            *link.engine.lock().await = Some(engine(vec![answer]).0);
            assert_eq!(link.waits_for_owner().await.err().map(|t| word(&t)), want);
        }
    }

    #[test]
    fn it_shows_only_while_its_seen_and_nobody_else_looks() {
        let mut now = Now::default();
        assert_eq!(now.look(true, false), Some(May::Go));
        assert_eq!(now.look(true, false), None);
        assert_eq!(now.look(true, true), Some(May::Hidden));
        now.anyway = true;
        assert_eq!(now.look(true, true), Some(May::Go));
        assert_eq!(now.look(false, true), Some(May::Away));
        assert_eq!(now.look(true, true), Some(May::Go));
        // The next share asks again.
        assert_eq!(now.look(true, false), None);
        assert_eq!(now.look(true, true), Some(May::Hidden));
    }

    #[tokio::test]
    async fn only_pickups_two_windows_can_have_it_and_one_at_a_time() {
        assert_eq!([viewer("main"), viewer("live")], [Ok("main"), Ok("live")]);
        for other in ["signin", "quick", "", "Main"] {
            assert!(viewer(other).is_err(), "{other}");
        }
        let link = link();
        let (e, asked) = engine(vec![json!({"result": {}})]);
        *link.engine.lock().await = Some(e);
        *link.live() = Some(link.hold());
        let live = LivePhone::new(link.clone(), Arc::new(Store::in_memory().unwrap()));
        // It moved to the window. The page saying that it's done doesn't take it away there.
        live.now().viewer = Some(LABEL);
        live.leave(MAIN).await;
        assert!(link.held() && asked.lock().unwrap().is_empty());
        live.leave(LABEL).await;
        assert!(!link.held() && live.now().viewer.is_none());
    }

    #[test]
    fn a_place_on_a_screen_that_is_gone_is_not_used() {
        let two = [(0, 0, 1920, 1080), (-1280, 0, 1280, 1024)];
        let at = PhysicalPosition::new;
        assert!(on_a_screen(at(100, 100), &two));
        assert!(on_a_screen(at(-900, 40), &two));
        assert!(!on_a_screen(at(-900, 40), &two[..1]));
        assert!(!on_a_screen(at(1900, 40), &two), "nothing of it to take");
        assert!(
            !on_a_screen(at(-32000, -32000), &two),
            "where Windows keeps minimised ones"
        );
    }

    #[test]
    fn its_page_reaches_this_pc_and_nothing_else_and_only_its_own_window_can_move() {
        let of = |file: &str| serde_json::from_str::<Value>(file).unwrap();
        let security = &of(include_str!("../../tauri.conf.json"))["app"]["security"];
        let csp = security["csp"].as_str().unwrap();
        let reach = csp.split(';').find_map(|part| part.trim().strip_prefix("connect-src "));
        assert_eq!(reach, Some("'self' ipc: http://ipc.localhost ws://127.0.0.1:*"));

        let main = of(include_str!("../../capabilities/default.json"));
        let own = of(include_str!("../../capabilities/live.json"));
        assert_eq!([&main["windows"], &own["windows"]], [&json!([MAIN]), &json!([LABEL])]);
        let window = |c: &Value| {
            let all = c["permissions"].as_array().unwrap().iter();
            all.filter(|p| p.as_str().unwrap().starts_with("core:window:")).count()
        };
        assert_eq!(
            (window(&main), window(&own)),
            (2, 8),
            "the theme and whether it's in the tray, and what the bar needs"
        );
    }

    #[test]
    fn no_ai_tool_command_or_extension_knows_about_it() {
        fn read(from: &Path, all: &mut Vec<(PathBuf, String)>) {
            for entry in std::fs::read_dir(from).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    read(&path, all);
                } else if let Ok(text) = std::fs::read_to_string(&path) {
                    all.push((path, text));
                }
            }
        }
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut all = Vec::new();
        for part in ["src/devtools", "crates", "../extension"] {
            // The public copy has no extension/.
            let from = root.join(part);
            if from.is_dir() {
                read(&from, &mut all);
            }
        }
        assert!(all.len() > 20);
        for (path, text) in all {
            let text = text.to_lowercase();
            let names = [
                "live_phone",
                "livephone",
                "live-phone",
                "phone_link::live",
                "live/start",
                "start_live",
            ];
            let named = names.iter().find(|n| text.contains(**n));
            assert_eq!(named, None, "{}", path.display());
        }
        // The engine's own list of tools, which is all it does for anybody but this window.
        let engine = include_str!("engine.rs");
        let tools = engine.lines().find(|l| l.starts_with("const TOOLS")).unwrap();
        assert!(!tools.contains("live"));
    }
}
