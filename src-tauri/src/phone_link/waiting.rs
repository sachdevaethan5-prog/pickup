//! Waiting for the owner to unlock something. An app can want Face ID before it opens, and then only
//! they can go on, by looking at the phone. So can a phone that's locked as a whole. Pickup says so in
//! its notch, and in a pop-up unless its window is in front, looks again every moment, and carries on by
//! itself once it's open.
//!
//! Nothing on such a screen is ever touched or typed: while it shows, whoever is using the phone isn't
//! even asked what to do.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use tauri::{AppHandle, Emitter, Manager};
use tug_bridge::protocol::PhoneApp;

use super::engine::Picture;
use super::screen::{Item, Screen};
use super::{Act, Phone, Step, Trouble};

/// What to say to the owner in the notch and the sign-in window, or null.
const EVENT: &str = "phone-waiting";
/// How long the owner gets.
pub const MOST: Duration = Duration::from_secs(30);
/// After this long on the button that tries again, looking at the phone wasn't enough.
const TAP: Duration = Duration::from_secs(6);
/// More than that isn't taken off what a job may take, so one that keeps locking still ends.
const COUNTED: Duration = Duration::from_secs(60);
#[cfg(not(test))]
const PAUSE: Duration = Duration::from_millis(700);
#[cfg(test)]
const PAUSE: Duration = Duration::ZERO;
const HOME: &str = "com.apple.springboard";

/// Says it in Pickup's windows, and in a pop-up while none of `windows`, which show it, is in front. That
/// one comes in quiet mode too: whatever the owner asked for is waiting for them.
pub fn owner(app: &AppHandle, windows: &'static [&'static str]) -> impl Fn(Option<String>) + Send + Sync {
    let (notch, seen, pop) = (app.clone(), app.clone(), app.clone());
    say(
        move |text| {
            let _ = notch.emit(EVENT, text);
        },
        move || {
            // One behind other windows doesn't show anything, and Windows can call a hidden one the one in front.
            let shows = |w: tauri::WebviewWindow| w.is_visible().unwrap_or(false) && w.is_focused().unwrap_or(false);
            windows.iter().any(|w| seen.get_webview_window(w).is_some_and(shows))
        },
        move |text| crate::toast::waiting(&pop, text),
    )
}

/// `pop` gets what the pop-up says, and `None` to take it away.
fn say(
    notch: impl Fn(Option<&str>) + Send + Sync,
    seen: impl Fn() -> bool + Send + Sync,
    pop: impl Fn(Option<&str>) + Send + Sync,
) -> impl Fn(Option<String>) + Send + Sync {
    let up = AtomicBool::new(false);
    move |text| {
        let text = text.as_deref();
        notch(text);
        let popped = text.filter(|_| !seen());
        if up.swap(popped.is_some(), Ordering::Relaxed) || popped.is_some() {
            pop(popped);
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Locked {
    App {
        name: String,
        /// The button that tries again is up, for this ("Face ID").
        again: Option<&'static str>,
    },
    Phone,
}

impl Locked {
    /// For the owner. The phone has already tried once when it shows that button, so `long` after it came
    /// up it probably wants a tap.
    fn text(&self, long: bool) -> String {
        match self {
            Locked::App { again: Some(id), .. } if long => format!("Tap Try {id} on your iPhone"),
            Locked::App { name, .. } => format!("Look at your iPhone to open {name}"),
            Locked::Phone => "Unlock your iPhone".into(),
        }
    }

    /// Nobody did.
    fn trouble(self) -> Trouble {
        match self {
            Locked::App { name, .. } => Trouble::AppLocked(name),
            Locked::Phone => Trouble::Locked,
        }
    }
}

/// A phone whose owner is waited for. `may` is asked before every look meanwhile, and `tell` gets what
/// to say to the owner, and `None` once there's nothing to say any more.
pub struct Patient<'a, P> {
    phone: &'a P,
    may: Box<dyn Fn() -> Result<(), Trouble> + Send + Sync + 'a>,
    tell: Box<dyn Fn(Option<String>) + Send + Sync + 'a>,
    most: Duration,
    tap: Duration,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    /// The app that was opened last, by its id, until something else was done.
    opening: Option<String>,
    apps: Vec<PhoneApp>,
    waited: Duration,
}

impl<'a, P: Phone> Patient<'a, P> {
    pub fn new(
        phone: &'a P,
        may: impl Fn() -> Result<(), Trouble> + Send + Sync + 'a,
        tell: impl Fn(Option<String>) + Send + Sync + 'a,
    ) -> Patient<'a, P> {
        Patient {
            phone,
            may: Box::new(may),
            tell: Box::new(tell),
            most: MOST,
            tap: TAP,
            state: Mutex::default(),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What has to be unlocked before anything on this screen can be used.
    fn locked(&self, s: &Screen) -> Option<Locked> {
        let state = self.state();
        locked(s, state.opening.is_some()).map(|app| match (app, state.opening.as_deref()) {
            (false, _) => Locked::Phone,
            (true, id) => Locked::App {
                name: name(id, &state.apps),
                again: again(s),
            },
        })
    }

    fn did(&self, act: &Act) {
        let app = match act {
            Act::Open(app) => Some(app.clone()),
            Act::Chat(_) => Some(super::messages::MESSAGES.into()),
            // Still the same one.
            Act::Drag(..) | Act::Page(..) => return,
            _ => None,
        };
        self.state().opening = app;
    }

    /// Once more in a moment, unless that's long enough.
    async fn wait<'w>(&'w self, wait: &mut Option<Wait<'w, 'a, P>>, what: Locked) -> Result<(), Trouble> {
        let wait = wait.get_or_insert_with(|| Wait {
            of: self,
            since: Instant::now(),
            what: None,
            said: None,
        });
        if wait.since.elapsed() >= self.most {
            return Err(what.trouble());
        }
        let known = wait.what.take().filter(|(w, _)| *w == what);
        let (what, since) = wait.what.insert(known.unwrap_or_else(|| (what, Instant::now())));
        let text = what.text(since.elapsed() >= self.tap);
        if wait.said.as_ref() != Some(&text) {
            (self.tell)(Some(text.clone()));
            wait.said = Some(text);
        }
        tokio::time::sleep(PAUSE).await;
        (self.may)()
    }
}

/// While the owner is waited for. It's over however that ends, also when the whole job is dropped.
struct Wait<'w, 'a, P> {
    of: &'w Patient<'a, P>,
    since: Instant,
    /// What's in the way, and since when.
    what: Option<(Locked, Instant)>,
    said: Option<String>,
}

impl<P> Drop for Wait<'_, '_, P> {
    fn drop(&mut self) {
        if self.said.is_some() {
            (self.of.tell)(None);
        }
        let mut state = self.of.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.waited += self.since.elapsed();
    }
}

impl<P: Phone> Phone for Patient<'_, P> {
    async fn look(&self, picture: bool) -> Result<(Screen, Option<Picture>), Trouble> {
        let mut wait = None;
        loop {
            // Without a picture while it waits.
            let first = wait.is_none();
            let seen = self.phone.look(picture && first).await;
            let what = match &seen {
                Ok((s, _)) => self.locked(s),
                Err(Trouble::Locked) => Some(Locked::Phone),
                Err(_) => None,
            };
            match what {
                Some(what) => self.wait(&mut wait, what).await?,
                None if picture && !first && seen.is_ok() => return self.phone.look(true).await,
                None => return seen,
            }
        }
    }

    async fn step(
        &self,
        decide: impl FnOnce(&Screen) -> Result<Step, Trouble> + Send,
    ) -> Result<Option<Picture>, Trouble> {
        let mut wait = None;
        let mut decide = Some(decide);
        loop {
            let mut what = None;
            let done = self
                .phone
                .step(|s| {
                    what = self.locked(s);
                    let Some(decide) = decide.take_if(|_| what.is_none()) else {
                        return Ok(Step::default());
                    };
                    // It goes on.
                    wait = None;
                    let step = decide(s)?;
                    if let Some(act) = &step.act {
                        self.did(act);
                    }
                    Ok(step)
                })
                .await;
            // Too dark to be asked about.
            if decide.is_some() && done == Err(Trouble::Locked) {
                what = Some(Locked::Phone);
            }
            match what {
                Some(what) => self.wait(&mut wait, what).await?,
                None => return done,
            }
        }
    }

    async fn apps(&self, query: Option<&str>) -> Result<Vec<PhoneApp>, Trouble> {
        let apps = self.phone.apps(query).await?;
        self.state().apps.clone_from(&apps);
        Ok(apps)
    }

    async fn picture(&self) -> Result<Picture, Trouble> {
        self.phone.picture().await
    }

    fn waited(&self) -> Duration {
        self.state().waited.min(COUNTED)
    }
}

fn name(id: Option<&str>, apps: &[PhoneApp]) -> String {
    match id {
        Some(super::messages::MESSAGES) => "Messages".into(),
        Some("com.duosecurity.DuoMobile") => "Duo Mobile".into(),
        Some(super::calls::PHONE) => "Phone".into(),
        id => apps
            .iter()
            .find(|a| Some(a.id.as_str()) == id)
            .map_or_else(|| "the app".into(), |a| a.name.clone()),
    }
}

/// What it says, in small letters. Its buttons can have no-break spaces in them.
fn words(i: &Item) -> String {
    let said = i.label.to_lowercase();
    said.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What the button that tries again is for, if there's one.
fn again(s: &Screen) -> Option<&'static str> {
    let has = |starts: &str| s.items.iter().any(|i| words(i).starts_with(starts));
    match (has("try face id"), has("try touch id")) {
        (true, _) => Some("Face ID"),
        (_, true) => Some("Touch ID"),
        _ => None,
    }
}

/// Whether it's the screen an app shows until it has seen its owner (`true`), or the phone's own lock
/// screen (`false`). `opening` is whether an app was just opened. English only, like the rest.
pub(super) fn locked(s: &Screen, opening: bool) -> Option<bool> {
    let front = s.front();
    let is = |id: &str| front.is_some_and(|a| a.id.as_deref() == Some(id));
    let named = |name: &str| front.is_some_and(|a| a.name.as_deref() == Some(name));
    let labels: Vec<String> = s.items.iter().map(words).collect();
    let says = |starts: &[&str]| {
        // More than that is somebody's text.
        let short = labels.iter().filter(|l| l.chars().count() <= 60);
        short.into_iter().any(|l| starts.iter().any(|p| l.starts_with(p)))
    };
    let has = |name: &str| labels.iter().any(|l| l == name);
    if named("Lock Screen") || named("CoverSheet") || (is(HOME) && has("flashlight") && has("camera")) {
        return Some(false);
    }
    // Only words on a picture could be of anything, so they only count right after opening an app.
    if !(is(HOME) || (opening && (s.from_picture || is("com.apple.CoreAuthUI")))) {
        return None;
    }
    if says(&[
        "try face id",
        "try touch id",
        "face id is required",
        "touch id is required",
    ]) {
        return Some(true);
    }
    let code = says(&[
        "enter passcode",
        "enter iphone passcode",
        "use passcode",
        "use iphone passcode",
    ]);
    let finger = opening && says(&["touch id to open", "touch id for", "face id for", "unlock with face id"]);
    (code || finger).then_some(opening)
}

#[cfg(test)]
pub mod tests {
    use std::sync::atomic::AtomicUsize;

    use super::*;
    use crate::phone_link::messages::MESSAGES;
    use crate::phone_link::screen::tests::{screen, words};
    use crate::phone_link::tests::MadeUpPhone;

    const NOTES: &str = "com.example.notes";

    /// What an app that wants Face ID shows.
    pub fn face_id() -> Screen {
        let rows = [
            ("text", "10:42", 10.0),
            ("image", "Wi-Fi", 10.0),
            ("button", "Try\u{a0}Face\u{a0}ID\u{a0}Again", 420.0),
        ];
        screen(HOME, &rows)
    }

    fn lock_screen() -> Screen {
        let rows = [
            ("text", "10:42", 100.0),
            ("button", "Flashlight", 760.0),
            ("button", "Camera", 760.0),
        ];
        screen(HOME, &rows)
    }

    fn notes() -> Screen {
        screen(NOTES, &[("button", "Groceries", 200.0)])
    }

    fn home() -> Screen {
        screen(HOME, &[("button", "Camera", 200.0), ("button", "Messages", 300.0)])
    }

    #[test]
    fn a_lock_is_told_from_everything_else() {
        let on = |app: &str, label: &str| screen(app, &[("text", "10:42", 10.0), ("button", label, 420.0)]);
        for (s, opening, want) in [
            (face_id(), true, Some(true)),
            // Left there by the time before.
            (face_id(), false, Some(true)),
            (on(HOME, "Try Touch ID Again"), true, Some(true)),
            (on(HOME, "Enter Passcode"), true, Some(true)),
            (on(HOME, "Use iPhone Passcode"), true, Some(true)),
            (on(HOME, "Touch ID to Open \u{201c}Messages\u{201d}"), true, Some(true)),
            (on("com.apple.CoreAuthUI", "Enter iPhone Passcode"), true, Some(true)),
            (words(&[("Try Face ID Again", 420.0)]), true, Some(true)),
            (on(HOME, "Enter Passcode"), false, Some(false)),
            (lock_screen(), true, Some(false)),
            (lock_screen(), false, Some(false)),
            (home(), true, None),
            // Words an app or somebody's text has.
            (on(NOTES, "Try Face ID Again"), true, None),
            (words(&[("Try Face ID Again", 420.0)]), false, None),
            (on("com.apple.CoreAuthUI", "Enter iPhone Passcode"), false, None),
            (
                on(
                    HOME,
                    "Enter passcode 12 at the door, then go up the stairs and ring the bell twice",
                ),
                false,
                None,
            ),
        ] {
            assert_eq!(locked(&s, opening), want, "{:?} {opening}", s.items);
        }
    }

    /// Opens `app`, then looks for what to do next. What the owner was told comes back too.
    async fn go(
        phone: &MadeUpPhone,
        app: Act,
        most: Duration,
        may: impl Fn() -> Result<(), Trouble> + Send + Sync,
    ) -> (Vec<Option<String>>, Result<(), Trouble>, Duration) {
        let told = Mutex::new(Vec::new());
        let mut patient = Patient::new(phone, may, |t| told.lock().unwrap().push(t));
        patient.most = most;
        let open = patient.act(|_| Ok(app)).await;
        let next = match open {
            Ok(()) => {
                patient
                    .act(|s| {
                        assert_eq!(s.items[0].label, "Groceries", "only what's behind it is decided on");
                        Ok(Act::Home)
                    })
                    .await
            }
            no => no,
        };
        let waited = patient.waited();
        drop(patient);
        (told.into_inner().unwrap(), next, waited)
    }

    #[tokio::test]
    async fn it_waits_for_the_owner_and_goes_on_by_itself() {
        let ok = || Ok(());
        let open = |app: &str| Act::Open(app.into());
        for (app, says) in [
            (open(MESSAGES), "Look at your iPhone to open Messages"),
            (Act::Chat("+15550100199".into()), "Look at your iPhone to open Messages"),
            (
                open("com.duosecurity.DuoMobile"),
                "Look at your iPhone to open Duo Mobile",
            ),
            (open("com.example.other"), "Look at your iPhone to open the app"),
        ] {
            let phone = MadeUpPhone::showing([home(), face_id(), face_id(), face_id(), notes()]);
            let (told, next, _) = go(&phone, app.clone(), MOST, ok).await;
            assert_eq!(next, Ok(()));
            assert_eq!(told, [Some(says.to_string()), None], "said once, and gone after");
            assert_eq!(phone.done(), [app, Act::Home], "nothing on the lock was touched");
        }
        // Locked as a whole, whether it says so or shows nothing.
        for dark in [lock_screen(), screen(NOTES, &[])] {
            let phone = MadeUpPhone::showing([dark, home(), notes()]);
            let (told, next, _) = go(&phone, open(NOTES), MOST, ok).await;
            assert_eq!((next, told[0].as_deref()), (Ok(()), Some("Unlock your iPhone")));
            assert_eq!(phone.done(), [open(NOTES), Act::Home]);
        }
    }

    #[tokio::test]
    async fn after_a_while_on_the_same_button_it_asks_for_a_tap() {
        let touch = screen(HOME, &[("button", "Try Touch ID Again", 420.0)]);
        let code = screen(HOME, &[("button", "Enter Passcode", 420.0)]);
        let look = "Look at your iPhone to open Messages";
        for (s, tap, says) in [
            (
                face_id(),
                Duration::from_millis(20),
                vec![look, "Tap Try Face ID on your iPhone"],
            ),
            (
                touch,
                Duration::from_millis(20),
                vec![look, "Tap Try Touch ID on your iPhone"],
            ),
            // There's no such button, or it isn't time yet.
            (code, Duration::from_millis(20), vec![look]),
            (face_id(), TAP, vec![look]),
        ] {
            let phone = MadeUpPhone::showing([home(), s]);
            let told = Mutex::new(Vec::new());
            let mut patient = Patient::new(&phone, || Ok(()), |t| told.lock().unwrap().extend(t));
            (patient.most, patient.tap) = (Duration::from_millis(400), tap);
            patient.act(|_| Ok(Act::Open(MESSAGES.into()))).await.unwrap();
            let gave_up = patient.look(false).await.unwrap_err();
            assert_eq!(gave_up, Trouble::AppLocked("Messages".into()));
            drop(patient);
            assert_eq!(told.into_inner().unwrap(), says, "each said once");
            assert_eq!(phone.done().len(), 1, "and the button is left alone");
        }
        assert_eq!(TAP, Duration::from_secs(6));
    }

    #[tokio::test]
    async fn a_pop_up_says_it_while_the_window_cant_be_seen() {
        let open = || Act::Open(MESSAGES.into());
        let look = Some("Look at your iPhone to open Messages".to_string());
        let (short, soon) = (Duration::from_millis(400), Duration::from_millis(20));
        // How it ends: it opens, nobody comes, the switch goes off, the whole job is dropped.
        for (end, seen) in (0..4).flat_map(|end| [(end, false), (end, true)]) {
            let (notch, pops) = (Mutex::new(Vec::new()), Mutex::new(Vec::new()));
            let keep = |to: &Mutex<Vec<Option<String>>>, t: Option<&str>| to.lock().unwrap().push(t.map(String::from));
            let tell = say(|t| keep(&notch, t), || seen, |t| keep(&pops, t));
            let phone = match end {
                0 => MadeUpPhone::showing([home(), face_id(), face_id(), notes()]),
                _ => MadeUpPhone::showing([home(), face_id()]),
            };
            let asks = AtomicUsize::new(0);
            let may = || match end == 2 && asks.fetch_add(1, Ordering::SeqCst) > 2 {
                true => Err(Trouble::Says("switched off".into())),
                false => Ok(()),
            };
            let mut patient = Patient::new(&phone, may, tell);
            patient.most = if end == 1 { short } else { MOST };
            let limit = if end == 3 { short } else { MOST };
            patient.act(|_| Ok(open())).await.unwrap();
            let looked = tokio::time::timeout(limit, patient.look(false)).await;
            assert_eq!(matches!(looked, Ok(Ok(_))), end == 0, "{end}");
            assert_eq!(looked.is_err(), end == 3, "{end}");
            drop(patient);
            assert_eq!(*notch.lock().unwrap(), [look.clone(), None], "{end}");
            let want = if seen { vec![] } else { vec![look.clone(), None] };
            assert_eq!(*pops.lock().unwrap(), want, "{end} {seen}");
        }
        // The other words come in the pop-up too, unless the window is up by then.
        for opened in [false, true] {
            let pops = Mutex::new(Vec::new());
            let asks = AtomicUsize::new(0);
            let seen = || asks.fetch_add(1, Ordering::SeqCst) > 0 && opened;
            let tell = say(|_| (), seen, |t| pops.lock().unwrap().push(t.map(String::from)));
            let phone = MadeUpPhone::showing([home(), face_id()]);
            let mut patient = Patient::new(&phone, || Ok(()), tell);
            (patient.most, patient.tap) = (short, soon);
            patient.act(|_| Ok(open())).await.unwrap();
            patient.look(false).await.unwrap_err();
            drop(patient);
            let mut want = vec![look.clone(), Some("Tap Try Face ID on your iPhone".into()), None];
            if opened {
                want.remove(1);
            }
            assert_eq!(pops.into_inner().unwrap(), want, "{opened}");
        }
    }

    #[tokio::test]
    async fn nobody_there_is_a_clear_answer_and_touches_nothing() {
        let open = || Act::Open(MESSAGES.into());
        let phone = MadeUpPhone::showing([home(), face_id()]);
        let (told, next, waited) = go(&phone, open(), Duration::from_millis(20), || Ok(())).await;
        let says = next.unwrap_err().to_string();
        assert!(says.starts_with("Messages is locked with Face ID") && says.contains("Don't Require Face ID"));
        assert_eq!((told.len(), phone.done().len()), (2, 1));
        assert!(told[1].is_none() && waited >= Duration::from_millis(20));
        let phone = MadeUpPhone::showing([lock_screen()]);
        let (_, next, _) = go(&phone, open(), Duration::from_millis(20), || Ok(())).await;
        assert_eq!(next, Err(Trouble::Locked));
        assert!(phone.done().is_empty());
        // Switched off, or somebody is signing in, while it waits.
        let asks = AtomicUsize::new(0);
        let may = || match asks.fetch_add(1, Ordering::SeqCst) {
            0 | 1 => Ok(()),
            _ => Err(Trouble::Says("switched off".into())),
        };
        let phone = MadeUpPhone::showing([home(), face_id()]);
        let (told, next, _) = go(&phone, open(), MOST, may).await;
        assert_eq!(next, Err(Trouble::Says("switched off".into())));
        assert_eq!((told.last(), phone.done().len()), (Some(&None), 1));
    }

    #[tokio::test]
    async fn a_look_waits_too_and_takes_its_picture_at_the_end() {
        let phone = MadeUpPhone::showing([home(), face_id(), face_id(), face_id(), notes(), notes()]);
        let told = Mutex::new(Vec::new());
        let patient = Patient::new(&phone, || Ok(()), |t| told.lock().unwrap().push(t));
        patient.apps(None).await.unwrap();
        patient.act(|_| Ok(Act::Open(NOTES.into()))).await.unwrap();
        let (seen, picture) = patient.look(true).await.unwrap();
        assert!(seen == notes() && picture.is_some());
        // The one it began with, and the one that's handed over.
        assert_eq!(phone.pictures.load(Ordering::SeqCst), 2);
        assert_eq!(
            told.lock().unwrap()[0].as_deref(),
            Some("Look at your iPhone to open Notes")
        );
        // Dropped in the middle, like at a time limit: the notch doesn't go on saying it.
        let phone = MadeUpPhone::showing([face_id()]);
        let patient = Patient::new(&phone, || Ok(()), |t| told.lock().unwrap().push(t));
        let _ = tokio::time::timeout(Duration::from_millis(20), patient.look(false)).await;
        assert_eq!(told.lock().unwrap().last(), Some(&None));
    }
}
