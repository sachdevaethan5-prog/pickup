//! Calling somebody back on the phone's screen, the same way they called, after the owner pressed
//! Call back and the iPhone refused to do it from its notification. Never used by the AI tools' side.
//!
//! The phone's own Recents says how a call came in ("FaceTime Video", "Snapchat Audio"), which the
//! notification doesn't. A FaceTime call goes to the person's number, by a link of that same kind.
//! Every other call is that call's own row in Recents, which calls back through the same app. A wrong
//! tap calls a real person: without proof of the person, the call and the app, Recents stays open and
//! nothing is tapped. English only, like the rest.

use std::time::Duration;

use super::messages::{fold, same_name, tap};
use super::screen::{Item, Screen};
use super::{is_plain_number, Act, Phone, Step, Trouble};

pub const PHONE: &str = "com.apple.mobilephone";
pub const FACETIME: &str = "com.apple.facetime";

/// Looks for the call in Recents, and then for a sign that the phone is calling.
const LOOKS: u32 = 4;
#[cfg(not(test))]
const PAUSE: Duration = Duration::from_millis(400);
#[cfg(test)]
const PAUSE: Duration = Duration::ZERO;

/// The call to answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Missed {
    /// As the phone names them.
    pub who: String,
    /// Their number, only if it's certain.
    pub number: Option<String>,
    pub app_id: String,
    /// "Snapchat".
    pub app_name: Option<String>,
    /// The minute of the day it was, if that was today.
    pub at: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Placed {
    /// By a FaceTime link.
    Link { video: bool },
    /// By its row in Recents.
    Row,
    /// No call was tapped, Recents is open, and it's up to the owner.
    LeftOpen,
}

const ON_A_CALL: &str = "Your iPhone is already on a call, so Pickup left it alone.";
pub const IN_THE_WAY: &str = "Something is in the way on your iPhone, so Pickup stopped. Have a look, then try again.";

/// What a row or the like says, piece by piece: "Dana Miller, FaceTime Video, 9:02 PM".
fn pieces(i: &Item) -> impl Iterator<Item = String> + '_ {
    let said = [Some(i.label.as_str()), i.value.as_deref()];
    let all = said.into_iter().flatten().flat_map(|s| s.split([',', '\n']));
    all.map(|p| p.trim().to_string()).filter(|p| !p.is_empty())
}

/// "Dana Miller (2)" is Dana Miller, twice.
fn once(name: &str) -> &str {
    let inside = name.strip_suffix(')').and_then(|n| n.rsplit_once(" ("));
    match inside {
        Some((name, n)) if !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => name,
        _ => name,
    }
}

/// "9:02 PM" or "21:02", as the minute of the day.
fn clock(said: &str) -> Option<u32> {
    let said = fold(said).replace([' ', '\u{202f}', '\u{a0}'], "");
    let (time, half) = match (said.strip_suffix("am"), said.strip_suffix("pm")) {
        (Some(t), _) => (t, Some(0)),
        (_, Some(t)) => (t, Some(12)),
        _ => (said.as_str(), None),
    };
    let (h, m) = time.split_once(':')?;
    let (h, m): (u32, u32) = (h.parse().ok()?, m.parse().ok()?);
    let h = match half {
        Some(half) if (1..=12).contains(&h) => h % 12 + half,
        Some(_) => return None,
        None => h,
    };
    (h < 24 && m < 60).then_some(h * 60 + m)
}

/// One call in the list.
struct Row<'a> {
    item: &'a Item,
    /// What else it says.
    says: Vec<String>,
}

impl Row<'_> {
    /// Whether it was FaceTime, and with video.
    fn facetime(&self) -> Option<bool> {
        let mut said = self.says.iter().filter(|w| w.contains("facetime"));
        said.find_map(|w| match (w.contains("video"), w.contains("audio")) {
            (true, false) => Some(true),
            (false, true) => Some(false),
            _ => None,
        })
    }

    /// Whether it came through the same app as `call`.
    fn fits(&self, call: &Missed) -> bool {
        let says = |app: &str| self.says.iter().any(|w| w.contains(app));
        match call.app_id.as_str() {
            FACETIME => self.facetime().is_some(),
            // "FaceTime Video", "Snapchat Audio": only an app's call says that.
            PHONE => !["facetime", "audio", "video"].into_iter().any(says),
            _ => call
                .app_name
                .as_deref()
                .map(fold)
                .is_some_and(|a| !a.is_empty() && says(&a)),
        }
    }

    /// The phone's list has when it started to ring, and the notification when it stopped.
    fn then(&self, call: &Missed) -> bool {
        let times = || self.says.iter().filter_map(|w| clock(w));
        call.at
            .is_some_and(|at| times().any(|t| t == at || (t + 1) % (24 * 60) == at))
    }
}

/// Their calls on this screen. A row can be one item, or a name with the rest of it as items beside
/// and below.
fn rows<'a>(s: &'a Screen, call: &Missed) -> Vec<Row<'a>> {
    let mut found: Vec<Row> = Vec::new();
    for i in &s.items {
        let theirs = |p: &String| same_name(p, &call.who) || same_name(once(p), &call.who);
        if !pieces(i).any(|p| theirs(&p)) || i.is_field() {
            continue;
        }
        let twin = |r: &Row| r.item.frame.has(i.frame.center()) || i.frame.has(r.item.frame.center());
        if found.iter().any(twin) {
            continue;
        }
        let mut says: Vec<String> = pieces(i).filter(|p| !theirs(p)).map(|p| fold(&p)).collect();
        if says.is_empty() {
            let f = i.frame;
            let beside = |o: &&Item| (f.y - 4.0..=f.y + 2.4 * f.h).contains(&o.frame.center().1);
            let near = s.items.iter().filter(beside).flat_map(pieces);
            says = near.filter(|p| !theirs(p)).map(|p| fold(&p)).collect();
        }
        found.push(Row { item: i, says });
    }
    found
}

/// The phone is calling or being called.
fn in_a_call(s: &Screen) -> bool {
    let app = |id: &str| {
        let named = |a: &super::screen::App| {
            [a.id.clone(), a.name.clone()]
                .into_iter()
                .flatten()
                .any(|n| fold(&n).contains(id))
        };
        s.apps.iter().any(named)
    };
    let button = |says: &[&str]| {
        s.items
            .iter()
            .any(|i| i.is_button() && says.contains(&fold(&i.label).as_str()))
    };
    app("incall")
        || button(&["end call", "hang up"])
        || (app("facetime") && button(&["end", "leave"]))
        || (button(&["decline"]) && button(&["accept", "answer"]))
}

/// The Phone app is in front. Words on a picture don't say whose they are, so there it's enough that it
/// was `opened`.
fn in_phone_app(s: &Screen, opened: bool) -> bool {
    s.front().is_some_and(|a| a.id.as_deref() == Some(PHONE)) || (s.from_picture && opened)
}

/// What a look showed, for the log: which app, and how many calls, but not whose.
fn seen(s: &Screen, call: &Missed) -> String {
    let front = s.front().and_then(|a| a.id.as_deref()).unwrap_or("no app");
    let theirs = rows(s, call);
    let fit: Vec<&Row> = theirs.iter().filter(|r| r.fits(call)).collect();
    format!(
        "{front} in front{}, {} items, {} calls of theirs, {} through that app, {} of those at that time",
        if s.from_picture { " (read from a picture)" } else { "" },
        s.items.len(),
        theirs.len(),
        fit.len(),
        fit.iter().filter(|r| r.then(call)).count(),
    )
}

/// What to do next.
enum Next {
    Open,
    /// The tab with the recent calls: "Calls" when the Phone app shows everything in one list.
    Tab(Act),
    Call(Act, Placed),
    Look,
}

/// `settled`: Recents has had its time to show, so what's there is all there is.
fn next(s: &Screen, call: &Missed, opened: bool, tabbed: bool, settled: bool) -> Result<Next, Trouble> {
    if in_a_call(s) {
        return Err(Trouble::Says(ON_A_CALL.into()));
    }
    if !in_phone_app(s, opened) {
        return Ok(if opened { Next::Look } else { Next::Open });
    }
    let rows: Vec<Row> = rows(s, call).into_iter().filter(|r| r.fits(call)).collect();
    let at_that_time: Vec<&Row> = rows.iter().filter(|r| r.then(call)).collect();
    let one = |rows: &[&Row]| {
        let kind = rows.first()?.facetime()?;
        rows.iter().all(|r| r.facetime() == Some(kind)).then_some(kind)
    };
    let number = call.number.as_deref().filter(|n| is_plain_number(n) && n.len() > 6);
    if let (FACETIME, Some(number)) = (call.app_id.as_str(), number) {
        // The number is the person. What's left to know is the kind, from that very call, or from all
        // of theirs if it isn't listed by its own time (a day ago, or two in one row).
        let all: Vec<&Row> = rows.iter().collect();
        let kind = one(&at_that_time).or_else(|| one(&all).filter(|_| settled && at_that_time.is_empty()));
        if let Some(video) = kind {
            let act = Act::FaceTime {
                number: number.into(),
                video,
            };
            return Ok(Next::Call(act, Placed::Link { video }));
        }
    } else if let ([row], false) = (&at_that_time[..], s.from_picture) {
        let act = tap(row.item, s).map_err(|_| Trouble::Says(IN_THE_WAY.into()))?;
        return Ok(Next::Call(act, Placed::Row));
    }
    if !tabbed && !s.from_picture {
        let tab = |i: &&Item| {
            let first = pieces(i).next().map(|p| fold(&p)).unwrap_or_default();
            let low = i.frame.center().1 > 0.85 * s.height;
            low && (i.is_button() || i.kind.contains("tab")) && matches!(first.as_str(), "recents" | "calls")
        };
        if let Some(tab) = s.items.iter().find(tab) {
            let (x, y) = tab.frame.center();
            return Ok(Next::Tab(Act::Tap(x, y)));
        }
    }
    Ok(Next::Look)
}

/// Find the call and call back. That the phone was asked doesn't mean it's calling: see [`started`].
pub async fn call_back(phone: &impl Phone, call: &Missed) -> Result<Placed, Trouble> {
    let (mut opened, mut tabbed, mut looks) = (false, false, 0);
    // Whether the last look showed the Phone app. With its Recents tab pressed too, that's Recents.
    let mut there = false;
    loop {
        let mut placed = None;
        let settled = looks >= 2;
        let done = phone
            .step(|s| {
                there = in_phone_app(s, opened);
                let next = next(s, call, opened, tabbed, settled)?;
                let what = match &next {
                    Next::Open => "opening the Phone app",
                    Next::Tab(_) => "pressing the Recents tab",
                    Next::Call(_, Placed::Link { video: true }) => "asking for FaceTime with video",
                    Next::Call(_, Placed::Link { video: false }) => "asking for FaceTime audio",
                    Next::Call(..) => "pressing the call's row",
                    Next::Look => "not sure, nothing pressed",
                };
                log::info!("call back: {what}; {}", seen(s, call));
                let act = match next {
                    Next::Open => {
                        opened = true;
                        Some(Act::Open(PHONE.into()))
                    }
                    Next::Tab(act) => {
                        tabbed = true;
                        Some(act)
                    }
                    Next::Call(act, how) => {
                        placed = Some(how);
                        Some(act)
                    }
                    Next::Look => {
                        looks += 1;
                        None
                    }
                };
                let slow = act.is_some();
                Ok(Step {
                    picture: false,
                    act,
                    slow,
                })
            })
            .await;
        match (done, placed) {
            (Ok(_) | Err(Trouble::Unsure), Some(how)) => return Ok(how),
            // Opening it or its tab once more does no harm, and the next look tells.
            (Ok(_) | Err(Trouble::Unsure), None) => {}
            // One screen makes way for the next.
            (Err(Trouble::NoList), None) if looks < LOOKS => looks += 1,
            (Err(t), _) => return Err(t),
        }
        if looks >= LOOKS {
            return match there && tabbed {
                true => Ok(Placed::LeftOpen),
                false => Err(Trouble::Says(IN_THE_WAY.into())),
            };
        }
        tokio::time::sleep(PAUSE).await;
    }
}

/// iOS asking whether to call, about this person: the button that does. The owner's click was the yes.
fn asks(s: &Screen, call: &Missed) -> Option<Act> {
    let button = |says: &'static [&'static str]| {
        let all = s.items.iter().filter(|i| i.is_button() && i.enabled);
        all.filter(|i| says.contains(&fold(&i.label).as_str()))
            .collect::<Vec<_>>()
    };
    let digits = |s: &str| s.chars().filter(char::is_ascii_digit).collect::<String>();
    let number = call.number.as_deref().map(digits).filter(|n| n.len() > 6);
    let about = |i: &Item| {
        let l = fold(&i.label);
        l.contains(&fold(&call.who)) || number.as_ref().is_some_and(|n| digits(&l).contains(n))
    };
    let yes = button(&["call", "facetime", "facetime audio", "facetime video"]);
    match yes[..] {
        [yes] if !s.from_picture && !button(&["cancel"]).is_empty() && s.items.iter().any(about) => tap(yes, s).ok(),
        _ => None,
    }
}

/// Whether the phone shows that it's calling. If it asks first, that's answered once.
pub async fn started(phone: &impl Phone, call: &Missed) -> bool {
    let mut answered = false;
    for _ in 0..=LOOKS {
        tokio::time::sleep(PAUSE).await;
        let mut calling = false;
        let look = phone.step(|s| {
            calling = in_a_call(s);
            let act = asks(s, call).filter(|_| !calling && !answered);
            answered |= act.is_some();
            let what = match (calling, act.is_some()) {
                (true, _) => "it's calling",
                (_, true) => "it asks whether to call them, pressing yes",
                _ => "no call to be seen yet",
            };
            log::info!("call back: {what}; {}", seen(s, call));
            Ok(Step { act, ..Step::default() })
        });
        // A call can be all the phone shows, with no list of what's on it.
        if let Err(t) = look.await {
            log::info!("call back: no look at the phone: {t:?}");
        }
        if calling {
            return true;
        }
    }
    false
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::phone_link::screen::tests::{screen, words};
    use crate::phone_link::tests::MadeUpPhone;

    const NUMBER: &str = "+15550100199";
    const SNAPCHAT: &str = "com.toyopagroup.picaboo";

    fn dana(app: &str) -> Missed {
        Missed {
            who: "Dana Miller".into(),
            number: Some(NUMBER.into()),
            app_id: app.into(),
            app_name: (app == SNAPCHAT).then(|| "Snapchat".into()),
            at: Some(21 * 60 + 2),
        }
    }

    fn home() -> Screen {
        screen("com.apple.springboard", &[("button", "Phone", 700.0)])
    }

    /// The Phone app with these calls, from the top.
    fn recents(calls: &[&str]) -> Screen {
        let mut rows = vec![("button", "Edit", 50.0), ("text", "Recents", 100.0)];
        rows.extend(
            calls
                .iter()
                .zip(0u8..)
                .map(|(c, n)| ("button", *c, 160.0 + 60.0 * f64::from(n))),
        );
        rows.extend([("button", "Recents", 790.0)]);
        screen(PHONE, &rows)
    }

    fn calling() -> Screen {
        screen("com.apple.InCallService", &[("button", "End", 700.0)])
    }

    fn facetime(video: bool) -> Act {
        Act::FaceTime {
            number: NUMBER.into(),
            video,
        }
    }

    fn open() -> Act {
        Act::Open(PHONE.into())
    }

    const TAB: Act = Act::Tap(195.0, 810.0);

    async fn go(call: &Missed, screens: Vec<Screen>) -> (Result<Placed, Trouble>, Vec<Act>) {
        let phone = MadeUpPhone::showing(screens);
        let how = call_back(&phone, call).await;
        (how, phone.done())
    }

    #[tokio::test]
    async fn a_facetime_call_goes_back_as_the_kind_it_was() {
        for (said, video) in [("FaceTime Video", true), ("FaceTime Audio", false)] {
            let row = format!("Dana Miller, {said}, 9:02 PM");
            let other = if video {
                "Dana Miller, FaceTime Audio, 6:10 PM"
            } else {
                "Dana Miller, FaceTime Video, 6:10 PM"
            };
            let (how, done) = go(&dana(FACETIME), vec![home(), recents(&[&row, other])]).await;
            assert_eq!(how, Ok(Placed::Link { video }));
            assert_eq!(done, [open(), facetime(video)], "straight there, without another tap");
        }
        // The name and the rest as items of their own, on the list and on a picture of it.
        let apart = [
            ("Recents", 100.0),
            ("Dana Miller", 160.0),
            ("FaceTime Audio", 200.0),
            ("9:02 PM", 200.0),
        ];
        let mut list = words(&apart);
        for s in [list.clone(), {
            list.from_picture = false;
            list.apps = recents(&[]).apps;
            list
        }] {
            let (how, _) = go(&dana(FACETIME), vec![home(), s]).await;
            assert_eq!(how, Ok(Placed::Link { video: false }));
        }
    }

    #[tokio::test]
    async fn an_app_call_goes_back_by_its_own_row_and_never_as_a_dial() {
        let calls = [
            "Dana Miller, mobile, 9:03 PM",
            "Dana Miller, Snapchat Audio, 9:02 PM",
            "Dana Miller, FaceTime Audio, 9:02 PM",
        ];
        let (how, done) = go(&dana(SNAPCHAT), vec![home(), recents(&calls)]).await;
        assert_eq!((how, done), (Ok(Placed::Row), vec![open(), Act::Tap(195.0, 240.0)]));
        // A normal call by its row too, and not by the FaceTime one beside it.
        let calls = [
            "Dana Miller, FaceTime Audio, 9:02 PM",
            "Dana Miller (2), mobile, 9:02 PM",
        ];
        let (how, done) = go(&dana(PHONE), vec![recents(&calls)]).await;
        assert_eq!((how, done), (Ok(Placed::Row), vec![Act::Tap(195.0, 240.0)]));
        // Another app's call isn't a normal one, whichever app it is.
        let (how, done) = go(&dana(PHONE), vec![recents(&["Dana Miller, WhatsApp Audio, 9:02 PM"])]).await;
        assert_eq!((how, done), (Ok(Placed::LeftOpen), vec![TAB]));
        // Only normal calls there: nothing is tapped or dialed for an app's call.
        for app in [SNAPCHAT, FACETIME] {
            let (how, done) = go(&dana(app), vec![home(), recents(&["Dana Miller, mobile, 9:02 PM"])]).await;
            assert_eq!((how, done), (Ok(Placed::LeftOpen), vec![open(), TAB]), "{app}");
        }
    }

    #[tokio::test]
    async fn in_doubt_recents_is_left_open_and_nobody_is_called() {
        let unsure = |call: Missed, calls: &'static [&'static str]| async move {
            let (how, done) = go(&call, vec![home(), recents(calls)]).await;
            assert_eq!((how, done), (Ok(Placed::LeftOpen), vec![open(), TAB]), "{calls:?}");
        };
        // Somebody else with the same first name, and somebody whose name only starts like it.
        unsure(dana(FACETIME), &["Dana Reed, FaceTime Video, 9:02 PM"]).await;
        unsure(
            dana(SNAPCHAT),
            &[
                "Dana, Snapchat Audio, 9:02 PM",
                "Dana Miller Jr, Snapchat Audio, 9:02 PM",
            ],
        )
        .await;
        // Two people with the very same name, and no number to tell them apart.
        let nobody = Missed {
            number: None,
            ..dana(FACETIME)
        };
        let two: &[&str] = &[
            "Dana Miller, FaceTime Video, 9:02 PM",
            "Dana Miller, FaceTime Video, 9:01 PM",
        ];
        unsure(nobody.clone(), two).await;
        // Another time of hers, when there's no number to be sure with.
        unsure(nobody, &["Dana Miller, FaceTime Video, 6:10 PM"]).await;
        // Both kinds, and neither at that time.
        unsure(
            dana(FACETIME),
            &[
                "Dana Miller, FaceTime Video, 6:10 PM",
                "Dana Miller, FaceTime Audio, 5:00 PM",
            ],
        )
        .await;
        unsure(dana(FACETIME), &["Dana Miller, FaceTime, 9:02 PM"]).await;
    }

    #[tokio::test]
    async fn an_older_call_goes_back_by_its_number_if_theres_one_kind() {
        let old = Missed {
            at: None,
            ..dana(FACETIME)
        };
        let (how, _) = go(&old, vec![home(), recents(&["Dana Miller, FaceTime Audio, Yesterday"])]).await;
        assert_eq!(how, Ok(Placed::Link { video: false }));
        // A number that isn't one never gets into a link.
        for bad in ["911", "dana@example.com", "+1555;ext=1"] {
            let call = Missed {
                number: Some(bad.into()),
                ..old.clone()
            };
            let (how, _) = go(
                &call,
                vec![home(), recents(&["Dana Miller, FaceTime Audio, Yesterday"])],
            )
            .await;
            assert_eq!(how, Ok(Placed::LeftOpen), "{bad}");
        }
    }

    #[tokio::test]
    async fn a_phone_on_a_call_or_locked_is_left_alone() {
        let ringing = screen(
            "com.apple.springboard",
            &[("button", "Decline", 60.0), ("button", "Accept", 60.0)],
        );
        for s in [calling(), ringing] {
            let (how, done) = go(&dana(FACETIME), vec![s]).await;
            assert_eq!((how, done), (Err(Trouble::Says(ON_A_CALL.into())), vec![]));
        }
        // The Phone app never comes: that isn't said to be Recents, and nothing is touched there.
        let (how, done) = go(&dana(FACETIME), vec![home()]).await;
        assert_eq!((how, done), (Err(Trouble::Says(IN_THE_WAY.into())), vec![open()]));
        // Nor is a Phone app without a Recents tab to be found.
        let odd = screen(PHONE, &[("button", "Dana Miller, mobile, 9:02 PM", 160.0)]);
        let (how, done) = go(&dana(FACETIME), vec![odd]).await;
        assert_eq!((how, done), (Err(Trouble::Says(IN_THE_WAY.into())), vec![]));
        let phone = MadeUpPhone::locked();
        assert_eq!(call_back(&phone, &dana(FACETIME)).await, Err(Trouble::Locked));
        assert!(phone.done().is_empty());
    }

    #[tokio::test]
    async fn the_phone_asking_first_is_answered_only_about_that_person() {
        let ask = |who: &str| {
            screen(
                "com.apple.springboard",
                &[
                    ("text", who, 300.0),
                    ("button", "Cancel", 400.0),
                    ("button", "FaceTime", 460.0),
                ],
            )
        };
        for (who, answers) in [("Dana Miller", true), ("+1 (555) 010-0199", true), ("Dana Reed", false)] {
            let phone = MadeUpPhone::showing([ask(who), ask(who), calling()]);
            assert!(started(&phone, &dana(FACETIME)).await);
            let want = if answers { vec![Act::Tap(195.0, 480.0)] } else { vec![] };
            assert_eq!(phone.done(), want, "{who}, and once");
        }
        // Nothing says it's calling.
        assert!(!started(&MadeUpPhone::showing([recents(&[])]), &dana(FACETIME)).await);
    }

    /// Where things are on the screen, without anybody's name or number: only the words the Phone app
    /// itself uses are kept.
    fn without_names(s: &Screen, call: &Missed) -> String {
        const KNOWN: &str = "facetime video audio snapchat whatsapp missed incoming outgoing call calls back recents \
            favorites contacts keypad voicemail search edit filter all mobile home work phone other iphone info more \
            details button today yesterday monday tuesday wednesday thursday friday saturday sunday ago minutes hours";
        let mask = |p: String| match (same_name(once(&p), &call.who), clock(&p)) {
            (true, _) => "[them]".to_string(),
            (_, Some(at)) if call.at == Some(at) => "[that time]".into(),
            (_, Some(_)) => "[another time]".into(),
            _ => fold(&p)
                .split_whitespace()
                .map(|w| {
                    if KNOWN.split_whitespace().any(|k| k == w) {
                        w
                    } else {
                        "…"
                    }
                })
                .collect::<Vec<_>>()
                .join(" "),
        };
        let line = |i: &Item| {
            let ((x, y), said) = (i.frame.center(), pieces(i).map(mask).collect::<Vec<_>>());
            format!("  {x:4.0},{y:4.0}  {:<12} {}\n", i.kind, said.join(", "))
        };
        s.items.iter().map(line).collect()
    }

    /// Go the way [`call_back`] goes, on the owner's own phone, and say what it would press. It has no
    /// way to press anything: the engine is started without control, so it refuses every touch, and
    /// nothing here asks it for one. The owner opens the Phone app. Run by `return_call`'s `look_only`.
    pub async fn rehearse(launch: &crate::phone_link::engine::Launch, call: &Missed) {
        let mut e = crate::phone_link::engine::Engine::start(launch, false).await.unwrap();
        assert!(!e.control);
        if launch.mock {
            // The engine's own made-up phone shows that it refuses a touch.
            let home = Act::Home.call(&recents(&[]));
            assert!(e.call("phone_act", home, Duration::from_secs(20)).await.is_err());
            println!("Without control the engine refused a touch.");
        }
        let (mut tabbed, mut looks, mut said) = (false, 0, String::new());
        let mut last = None;
        for _ in 0..if launch.mock { 3 } else { 120 } {
            tokio::time::sleep(Duration::from_secs(1)).await;
            let s = match crate::phone_link::look_with(&mut e, None, false).await {
                Ok((s, _)) => s,
                Err(t) => {
                    println!("No look at the phone: {t}");
                    continue;
                }
            };
            let now = match next(&s, call, false, tabbed, looks >= 2) {
                Err(t) => format!("It would STOP and say: {t}"),
                Ok(Next::Open) => "It would open the Phone app. This check can't: open it by hand, on Recents.".into(),
                Ok(Next::Tab(Act::Tap(x, y))) => {
                    tabbed = true;
                    format!("It would press the Recents tab at {x:.0},{y:.0}. Press it by hand if Recents isn't open.")
                }
                Ok(Next::Call(_, Placed::Link { video })) => {
                    format!("It would ask iOS for FaceTime, video: {video}, with the number the call came from.")
                }
                Ok(Next::Call(Act::Tap(x, y), _)) => format!("It would press the row at {x:.0},{y:.0}."),
                Ok(_) => "Not sure yet, so it would press nothing.".into(),
            };
            if now != said {
                println!("{now}\n  ({})", seen(&s, call));
            }
            let sure = now.starts_with("It would ask") || now.starts_with("It would press the row");
            looks += u32::from(tabbed && !sure);
            said = now;
            last = Some(s);
            if sure || looks > 20 {
                break;
            }
        }
        e.stop().await;
        let Some(s) = last else { return };
        for r in rows(&s, call) {
            let ((x, y), video) = (r.item.frame.center(), r.facetime());
            println!(
                "A call of theirs at {x:.0},{y:.0}: that app: {}, that time: {}, FaceTime with video: {video:?}",
                r.fits(call),
                r.then(call)
            );
        }
        println!("What was on the screen:\n{}", without_names(&s, call));
    }

    #[test]
    fn the_look_only_check_names_nobody() {
        let said = without_names(
            &recents(&[
                "Dana Miller (2), FaceTime Video, 9:02 PM",
                "Zoe Park, mobile, 8:00 PM",
                "+1 (555) 010-0142",
            ]),
            &dana(FACETIME),
        );
        assert!(said.contains("[them], facetime video, [that time]"), "{said}");
        assert!(said.contains("… …, mobile, [another time]"), "{said}");
        for name in ["Dana", "dana", "Zoe", "zoe", "0142"] {
            assert!(!said.contains(name), "{said}");
        }
    }

    #[test]
    fn times_are_read_both_ways() {
        let read = [
            ("9:02 PM", Some(1262)),
            ("9:02\u{202f}pm", Some(1262)),
            ("21:02", Some(1262)),
            ("12:05 AM", Some(5)),
            ("Yesterday", None),
            ("13:02 PM", None),
        ];
        for (said, want) in read {
            assert_eq!(clock(said), want, "{said}");
        }
    }
}
