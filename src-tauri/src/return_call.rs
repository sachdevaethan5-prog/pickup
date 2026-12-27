//! Call back: the person who called, in the app they called with. First the iPhone's own "Dial" on
//! the missed call's notification. When iOS refuses (seen for a missed FaceTime call, with the phone
//! unlocked), on the phone's screen ([`phone_link::calls`]). Never quietly a normal call instead.
//!
//! Only the owner's click gets here: the window's own command and a pop-up's button. The AI tools'
//! side has no way to.

use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Manager};

use crate::backup::import::parse_iso_ms;
use crate::ble::{self, Command};
use crate::commands::AppState;
use crate::map::address::normalize;
use crate::map::calls::{number_of, CallNote, CallRecord};
use crate::messages::Contact;
use crate::phone_link::calls::{self, Missed, Placed};
use crate::phone_link::waiting::{self, Patient};
use crate::phone_link::{is_plain_number, Phone, PhoneLink, Trouble};
use crate::state::now_ms;
use crate::store::{clean_name, name_key};

/// The most it may take on the phone's screen, without the time to unlock it.
const MOST: Duration = Duration::from_secs(45);
const DAY: i64 = 24 * 60 * 60_000;

const BUSY: &str = "Pickup is already calling back. Give it a moment.";
pub const GONE: &str = "That missed call isn't in Pickup any more. Call back on your iPhone.";
const NO_SCREEN: &str =
    "Your iPhone didn't let Pickup call back from here. Pickup can do it on the phone's screen once you set that up in Settings › AI tools.";
const LOCKED: &str = "Your iPhone is locked. Unlock it, then try again.";

/// How it went, in a sentence for the owner.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Done {
    /// The phone is calling them. Not if it's up to the owner now.
    pub calling: bool,
    pub say: String,
    /// Over that in a pop-up, when "Couldn't call Dana back" isn't true.
    #[serde(skip)]
    pub title: Option<String>,
}

/// What came of the notification's "Dial".
#[derive(Debug, Clone, PartialEq, Eq)]
enum Dialed {
    Yes,
    /// For certain not done.
    No,
    /// It may have been: calling once more could call twice.
    Unsure(String),
}

/// Press "Dial" on the missed call as it's on the phone `now`, and once more if iOS replaced it
/// meanwhile. Not again on the same one: it said no.
async fn dial<F: Future<Output = Result<(), String>>>(
    pressed: i64,
    now: impl Fn() -> Option<i64>,
    press: impl Fn(i64) -> F,
) -> Dialed {
    let mut row = now().unwrap_or(pressed);
    for again in [true, false] {
        let answer = press(row).await;
        log::info!(
            "call back: Dial on row {row}: {}",
            answer.as_ref().err().map_or("taken", String::as_str)
        );
        match answer {
            Ok(()) => return Dialed::Yes,
            Err(e) if !ble::not_done(&e) => return Dialed::Unsure(e),
            Err(_) => {}
        }
        match now().filter(|now| *now != row) {
            Some(new) if again => {
                log::info!("call back: iOS replaced notification row {row} with {new}; trying that one");
                row = new;
            }
            _ => break,
        }
    }
    Dialed::No
}

/// "Dana back", or "Dana back with FaceTime".
fn whom(call: &Missed) -> String {
    let who = &call.who;
    match call.app_id.as_str() {
        calls::PHONE => format!("{who} back"),
        calls::FACETIME => format!("{who} back with FaceTime"),
        _ => format!("{who} back with {}", call.app_name.as_deref().unwrap_or("the same app")),
    }
}

fn calling(call: &Missed) -> Done {
    Done {
        calling: true,
        say: format!("Your iPhone is calling {}.", whom(call)),
        title: None,
    }
}

/// It was asked, and nobody can tell whether it's calling.
fn may_be(call: &Missed, say: String) -> Done {
    Done {
        calling: false,
        say,
        title: Some(format!("May be calling {} back", call.who)),
    }
}

/// Call back on the phone's screen. `phone` waits for the owner to unlock it, `raw` doesn't.
async fn on_the_screen(phone: &impl Phone, raw: &impl Phone, call: &Missed) -> Result<Done, String> {
    let began = Instant::now();
    let how = calls::call_back(phone, call).await;
    let took = began.elapsed().saturating_sub(phone.waited()).as_secs_f32();
    let done = match how {
        Ok(Placed::LeftOpen) => Ok(Done {
            calling: false,
            say: format!(
                "Pickup couldn't tell which call to tap, so it opened Recents on your iPhone. Tap {} there.",
                call.who
            ),
            title: Some("One tap left".into()),
        }),
        Ok(_) if calls::started(raw, call).await => Ok(calling(call)),
        Ok(_) => Ok(may_be(
            call,
            format!(
                "Pickup asked your iPhone to call {} back, but can't see the call. Check your iPhone.",
                call.who
            ),
        )),
        Err(Trouble::Locked) => Err(LOCKED.into()),
        Err(Trouble::OwnerActive) => Err(calls::IN_THE_WAY.into()),
        Err(ref t) => Err(t.to_string()),
    };
    let seen = done.as_ref().is_ok_and(|d| d.calling);
    match &how {
        Ok(how) => log::info!("call back: on the phone's screen in {took:.1} s: {how:?}, seen calling: {seen}"),
        Err(Trouble::Says(why)) => log::info!("call back: on the phone's screen: stopped after {took:.1} s: {why}"),
        Err(t) => log::info!("call back: on the phone's screen: stopped after {took:.1} s: {t:?}"),
    }
    done
}

/// One way after the other. `screen` is missing when that isn't set up.
async fn run(
    call: &Missed,
    dialed: impl Future<Output = Dialed>,
    screen: Option<impl Future<Output = Result<Done, String>>>,
) -> Result<Done, String> {
    match (dialed.await, screen) {
        (Dialed::Yes, _) => Ok(calling(call)),
        (Dialed::Unsure(why), _) => Err(why),
        (Dialed::No, Some(screen)) => screen.await,
        (Dialed::No, None) => {
            log::info!("call back: not done, and the phone's screen isn't set up");
            Err(NO_SCREEN.into())
        }
    }
}

/// Their number, if it's certain: the one this very call came from, or the only one that name has.
fn their_number(note: &CallNote, calls: &[CallRecord], contacts: &[Contact]) -> Option<String> {
    let only = |mut all: Vec<String>| {
        all.sort();
        all.dedup();
        <[String; 1]>::try_from(all).ok().map(|[n]| n)
    };
    let from = number_of(calls, note);
    if !from.is_empty() {
        return only(from);
    }
    let title = normalize(&note.title);
    if is_plain_number(&title) {
        return Some(title);
    }
    let named = contacts.iter().filter(|c| name_key(&c.name) == name_key(&note.title));
    only(named.map(|c| c.address.clone()).collect())
}

/// The number of a missed call that came to the phone number, and what to say once that's being called.
#[cfg(windows)]
pub fn by_number(app: &AppHandle, row: i64) -> Option<(String, Done)> {
    let state = app.state::<AppState>();
    let (shared, store) = (&state.shared, &state.shared.store);
    let n = store.get(row, None).ok().flatten()?;
    if n.category != "missedCall" || n.app_id != calls::PHONE {
        return None;
    }
    let ended = n.posted_at.as_deref().and_then(parse_iso_ms).map(|(ms, _)| ms);
    let note = CallNote {
        app_id: n.app_id.clone(),
        title: n.title.clone(),
        ended: ended.unwrap_or(i64::MIN),
    };
    let number = their_number(&note, &shared.calls(), &store.contacts().unwrap_or_default())?;
    let say = calling(&Missed {
        who: clean_name(&n.title),
        number: Some(number.clone()),
        app_id: n.app_id,
        app_name: n.app_name,
        at: None,
    });
    Some((number, say))
}

/// The minute of the day of a time on the phone's clock, if that's the same day as `now` there.
fn minute_today(at: i64, now: i64) -> Option<u32> {
    (at.div_euclid(DAY) == now.div_euclid(DAY)).then(|| (at.rem_euclid(DAY) / 60_000) as u32)
}

static CALLING: AtomicBool = AtomicBool::new(false);

/// One at a time, whichever window or pop-up it was pressed in.
struct Turn;

impl Turn {
    fn take() -> Result<Turn, String> {
        match CALLING.swap(true, Ordering::SeqCst) {
            true => Err(BUSY.into()),
            false => Ok(Turn),
        }
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        CALLING.store(false, Ordering::SeqCst);
    }
}

/// The whole of the phone's screen way, as a future that does nothing until it's its turn.
fn screen<'a>(
    app: &'a AppHandle,
    link: &'a Arc<PhoneLink>,
    call: &'a Missed,
    say: impl Fn(&str) + Send + Sync + 'a,
) -> Option<impl Future<Output = Result<Done, String>> + 'a> {
    link.ready().then_some(async move {
        say(&format!("Calling {} on your iPhone's screen…", whom(call)));
        let _hold = link.hold();
        link.clicked().await;
        let phone = Patient::new(link, || Ok(()), waiting::owner(app, &["main"]));
        tokio::time::timeout(MOST + waiting::MOST, on_the_screen(&phone, link, call))
            .await
            .unwrap_or_else(|_| {
                log::info!("call back: on the phone's screen: out of time");
                let say = format!(
                    "That took too long, so Pickup can't tell if your iPhone is calling {}. Check your iPhone.",
                    call.who
                );
                Ok(may_be(call, say))
            })
    })
}

/// Back from a missed call's notification. `say` is told when it goes on on the phone's screen.
pub async fn from_notification(app: &AppHandle, row: i64, say: impl Fn(&str) + Send + Sync) -> Result<Done, String> {
    let _turn = Turn::take()?;
    let state = app.state::<AppState>();
    let (shared, store) = (&state.shared, &state.shared.store);
    let n = store.get(row, None).ok().flatten().ok_or(GONE)?;
    // Only a missed call's positive action is "Dial": on a ringing call it would answer.
    if n.category != "missedCall" {
        log::warn!("call back pressed on row {row}, which isn't a missed call; ignored");
        return Err(GONE.into());
    }
    let ended = n.posted_at.as_deref().and_then(parse_iso_ms).map(|(ms, _)| ms);
    let note = CallNote {
        app_id: n.app_id.clone(),
        title: n.title.clone(),
        ended: ended.unwrap_or(i64::MIN),
    };
    let call = Missed {
        who: clean_name(&n.title),
        number: their_number(&note, &shared.calls(), &store.contacts().unwrap_or_default()),
        app_id: n.app_id.clone(),
        app_name: n.app_name.clone(),
        at: ended.and_then(|at| minute_today(at, phone_now(&state))),
    };
    log::info!(
        "call back: row {row}, {}, number known: {}",
        call.app_id,
        call.number.is_some()
    );
    let now = || store.same_missed_call(&n, &shared.live_session()?).ok().flatten();
    let press = |id| {
        state.ble.request(move |reply| Command::PerformAction {
            id,
            positive: true,
            reply,
        })
    };
    run(&call, dial(row, now, press), screen(app, &state.phone, &call, say)).await
}

/// Back from a call in the list that came through an app, with no notification left of it. There's
/// only the phone's screen for that.
pub async fn from_call(app: &AppHandle, c: CallRecord, say: impl Fn(&str) + Send + Sync) -> Result<Done, String> {
    let _turn = Turn::take()?;
    let state = app.state::<AppState>();
    let app_id = c.app_id.ok_or(GONE)?;
    let names = state.shared.store.app_names().unwrap_or_default();
    let who = c.name.as_deref().map(clean_name).filter(|n| !n.is_empty());
    let at = c.at.as_deref().and_then(parse_iso_ms).filter(|(_, zoned)| !zoned);
    let call = Missed {
        who: who.or(c.number.clone()).ok_or(GONE)?,
        number: c.number,
        app_name: names.into_iter().find(|(id, _)| *id == app_id).map(|(_, name)| name),
        app_id,
        at: at.and_then(|(at, _)| minute_today(at, phone_now(&state))),
    };
    log::info!("call back: from the list, {}", call.app_id);
    run(&call, async { Dialed::No }, screen(app, &state.phone, &call, say)).await
}

/// The time on the phone's clock.
fn phone_now(state: &AppState) -> i64 {
    crate::phone_link::messages::local(now_ms(), state.shared.store.local_zone().resolver())
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;
    use crate::map::calls::CallDirection;
    use crate::phone_link::screen::tests::screen;
    use crate::phone_link::screen::Screen;
    use crate::phone_link::tests::MadeUpPhone;
    use crate::phone_link::Act;

    const REFUSED: &str = ble::REFUSED;

    fn dana(app: &str) -> Missed {
        Missed {
            who: "Dana Miller".into(),
            number: Some("+15550100199".into()),
            app_id: app.into(),
            app_name: None,
            at: Some(21 * 60 + 2),
        }
    }

    fn recents(row: &str) -> Screen {
        screen(calls::PHONE, &[("button", row, 160.0), ("button", "Recents", 790.0)])
    }

    fn in_call() -> Screen {
        screen("com.apple.InCallService", &[("button", "End", 700.0)])
    }

    /// Press Call back with these answers to "Dial", and a phone with these screens.
    async fn go(call: &Missed, dialed: Dialed, screens: Option<Vec<Screen>>) -> (Result<Done, String>, Vec<Act>) {
        let phone = MadeUpPhone::showing(screens.clone().unwrap_or_default());
        let screen = screens.map(|_| on_the_screen(&phone, &phone, call));
        let done = run(call, async { dialed }, screen).await;
        (done, phone.done())
    }

    #[tokio::test]
    async fn refused_on_the_notification_it_is_done_on_the_screen_the_same_way() {
        let call = dana(calls::FACETIME);
        let list = recents("Dana Miller, FaceTime Video, 9:02 PM");
        let (done, acts) = go(&call, Dialed::No, Some(vec![list.clone(), in_call()])).await;
        let calling = Done {
            calling: true,
            say: "Your iPhone is calling Dana Miller back with FaceTime.".into(),
            title: None,
        };
        assert_eq!(done, Ok(calling.clone()));
        let video = Act::FaceTime {
            number: "+15550100199".into(),
            video: true,
        };
        assert_eq!(acts, [video], "FaceTime with video, and no other call");
        // Taken there: the screen isn't touched.
        let (done, acts) = go(&call, Dialed::Yes, Some(vec![list.clone()])).await;
        assert_eq!((done, acts), (Ok(calling), vec![]));
        // It may have been taken: neither.
        let (done, acts) = go(&call, Dialed::Unsure("Hm".into()), Some(vec![list.clone()])).await;
        assert_eq!((done, acts), (Err("Hm".into()), vec![]));
        // Asked, and nothing says it's calling: then it isn't said to be.
        let (done, _) = go(&call, Dialed::No, Some(vec![list.clone(), list])).await;
        let done = done.unwrap();
        assert!(!done.calling && done.title.as_deref() == Some("May be calling Dana Miller back"));
    }

    #[tokio::test]
    async fn what_cant_be_done_is_said_and_never_turns_into_a_normal_call() {
        let call = dana(calls::FACETIME);
        assert_eq!(go(&call, Dialed::No, None).await, (Err(NO_SCREEN.into()), vec![]));
        assert_eq!(
            go(&call, Dialed::No, Some(vec![])).await,
            (Err(LOCKED.into()), vec![]),
            "locked"
        );
        // Only a normal call of hers is there: Recents stays open for the owner.
        let (done, acts) = go(&call, Dialed::No, Some(vec![recents("Dana Miller, mobile, 9:02 PM")])).await;
        let done = done.unwrap();
        assert!(
            !done.calling
                && done.title.as_deref() == Some("One tap left")
                && done.say.ends_with("Tap Dana Miller there."),
            "{done:?}"
        );
        assert_eq!(acts, [Act::Tap(195.0, 810.0)], "only the Recents tab");
    }

    #[tokio::test]
    async fn dial_goes_once_more_only_to_a_notification_ios_replaced() {
        let go = |on_phone: Vec<Option<i64>>, answers: Vec<Result<(), &'static str>>| async move {
            let (on_phone, answers) = (RefCell::new(on_phone.into_iter()), RefCell::new(answers.into_iter()));
            let pressed = RefCell::new(Vec::new());
            let press = |row| {
                pressed.borrow_mut().push(row);
                let answer = answers.borrow_mut().next().unwrap().map_err(str::to_string);
                async { answer }
            };
            let how = dial(41, || on_phone.borrow_mut().next().unwrap(), press).await;
            (how, pressed.into_inner())
        };
        let same = Some(41);
        assert_eq!(go(vec![same], vec![Ok(())]).await, (Dialed::Yes, vec![41]));
        assert_eq!(
            go(vec![same, same], vec![Err(REFUSED)]).await,
            (Dialed::No, vec![41]),
            "no waiting"
        );
        // Replaced while it was asked.
        let replaced = go(vec![same, Some(42)], vec![Err(ble::GONE), Ok(())]).await;
        assert_eq!(replaced, (Dialed::Yes, vec![41, 42]));
        let twice = vec![Err(REFUSED), Err(REFUSED)];
        let both = go(vec![same, Some(42), Some(43)], twice).await;
        assert_eq!(both, (Dialed::No, vec![41, 42]), "and that's it");
        // Replaced before: an old pop-up's button goes to the new one.
        assert_eq!(go(vec![Some(42)], vec![Ok(())]).await, (Dialed::Yes, vec![42]));
        // Gone, with nothing in its place.
        assert_eq!(go(vec![None, None], vec![Err(ble::GONE)]).await, (Dialed::No, vec![41]));
        // No answer: it may be calling already.
        let unsure = go(vec![same], vec![Err("took too long")]).await;
        assert_eq!(unsure, (Dialed::Unsure("took too long".into()), vec![41]));
    }

    #[test]
    fn a_number_is_only_theirs_when_its_certain() {
        let ended = parse_iso_ms("2026-10-05T21:02:08").unwrap().0;
        let note = |title: &str| CallNote {
            app_id: calls::FACETIME.into(),
            title: title.into(),
            ended,
        };
        let contact = |name: &str, address: &str| Contact {
            name: name.into(),
            address: address.into(),
        };
        let call = |number: &str, at: &str| CallRecord {
            direction: CallDirection::Missed,
            name: Some("Dana Miller".into()),
            number: Some(number.into()),
            at: Some(at.into()),
            app_id: None,
        };
        let (one, other) = ("+15550100199", "+15550100142");
        let two = [
            contact("Dana Miller", one),
            contact("Dana Miller", other),
            contact("Dana Reed", "+15550100177"),
        ];
        let of = |title: &str, calls: &[CallRecord], people: &[Contact]| their_number(&note(title), calls, people);
        // Two people with that name: only the call itself tells whose it was.
        assert_eq!(of("Dana Miller", &[], &two), None);
        assert_eq!(of("Dana Miller", &[call(other, "2026-10-05T20:02:08")], &two), None);
        let hers = call(other, "2026-10-05T21:02:08");
        assert_eq!(
            of("Dana Miller", std::slice::from_ref(&hers), &two).as_deref(),
            Some(other)
        );
        assert_eq!(
            of("Dana Miller", &[hers, call(one, "2026-10-05T21:02:09")], &two[..1]),
            None
        );
        // One with that name, and one with the same first name.
        assert_eq!(of("Dana Miller", &[], &two[1..]).as_deref(), Some(other));
        assert_eq!(of("Dana", &[], &two), None);
        // Nobody Pickup knows, titled with the number itself.
        assert_eq!(of("+1 (555) 010-0123", &[], &[]).as_deref(), Some("+15550100123"));
        assert_eq!(minute_today(ended, ended + 60_000), Some(21 * 60 + 2));
        assert_eq!(minute_today(ended, ended + DAY), None);
    }

    /// What Call back would press on the owner's own phone for the newest missed call through an app, and
    /// nothing is pressed ([`calls::tests::rehearse`]). Prints no name or number. Pickup's own data is
    /// only read. `PICKUP_LOOK_APP` picks another app than FaceTime. Run by hand, with the phone unlocked:
    /// `cargo test -p tug --lib -- --ignored --nocapture look_only`
    /// With `PICKUP_PHONE_MOCK=1` it goes to the engine's made-up phone.
    #[tokio::test]
    #[ignore = "looks at the owner's own phone"]
    async fn look_only() {
        use rusqlite::{Connection, OpenFlags};
        let app = std::env::var("PICKUP_LOOK_APP").unwrap_or(calls::FACETIME.into());
        let data = std::env::var("APPDATA").unwrap() + "/io.github.sachdevaethan5-prog.pickup/pickup.db";
        let db = Connection::open_with_flags(data, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        let setting = |key: &str| {
            let ask = "SELECT value FROM settings WHERE key = ?1";
            db.query_row(ask, [key], |r| r.get::<_, String>(0))
        };
        let (title, app_name, posted): (String, Option<String>, String) = db
            .query_row(
                "SELECT title, (SELECT a.display_name FROM apps a WHERE a.app_id = ?1), posted_at FROM notifications
                 WHERE category = 'missedCall' AND app_id = ?1 AND posted_at IS NOT NULL ORDER BY id DESC LIMIT 1",
                [&app],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .expect("a missed call through that app");
        let now = crate::phone_link::messages::local(now_ms(), crate::backup::clock::LocalZone::System.resolver());
        let at = parse_iso_ms(&posted).unwrap().0;
        let call = Missed {
            who: clean_name(&title),
            // Never used: with one it says which kind of FaceTime, and without which row.
            number: (app == calls::FACETIME).then(|| "+15550100199".into()),
            app_id: app,
            app_name,
            at: minute_today(at, now),
        };
        println!(
            "The missed call was at {}, today: {}",
            &posted[11..16],
            call.at.is_some()
        );
        let dir = std::env::temp_dir().join("pickup-look-only");
        let launch = crate::phone_link::engine::Launch {
            exe: setting("phone_link.engine").unwrap().into(),
            host: setting("phone_link.host").unwrap().parse().ok(),
            mock: std::env::var("PICKUP_PHONE_MOCK").is_ok_and(|v| v == "1"),
            dir: dir.clone(),
        };
        calls::tests::rehearse(&launch, &call).await;
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The AI tools' side has no door to any of this.
    #[test]
    fn no_ai_tool_can_call_back() {
        for source in [
            include_str!("devtools/tools.rs"),
            include_str!("devtools/mod.rs"),
            include_str!("phone_link/gate.rs"),
            include_str!("phone_link/steps.rs"),
        ] {
            for word in ["return_call", "PerformAction", "FaceTime {", "calls::call_back"] {
                assert!(!source.contains(word), "{word}");
            }
        }
    }
}
