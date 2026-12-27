//! Answering a sign-in request on the phone for the owner, who pressed Approve or Deny in the
//! sign-in window. Never used by the AI tools' side.
//!
//! Which button is which, and which screen it is, are pure functions over the screen's list. They
//! read labels loosely, press nothing unless exactly one button fits, and only in the app the
//! request came from. Duo Mobile doesn't say what's on its screen, so there it's the words on a
//! picture, and only once Pickup has opened the app itself. English only, like the apps' own buttons on an English iPhone.

use std::time::Duration;

use super::screen::{Item, Screen, WORDS};
use super::{Act, Phone, Trouble};

/// How many looks the app gets to show the request, and the request to go once it's answered. Over
/// Wi-Fi each takes 2 to 3 seconds, and Duo gives up on a request after a minute.
const APPEARS: u32 = 8;
const GOES: u32 = 8;
#[cfg(not(test))]
const PAUSE: Duration = Duration::from_millis(500);
#[cfg(test)]
const PAUSE: Duration = Duration::ZERO;

/// A button's label is a few words. Anything longer is a paragraph that happens to be tappable.
const LONGEST: usize = 40;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    Approve,
    Deny,
}

/// What the request's app is showing.
#[derive(Debug, PartialEq)]
enum View<'a> {
    /// Its two buttons.
    Ask {
        approve: &'a Item,
        deny: &'a Item,
    },
    /// It wants the number the browser shows. `submit` is missing when it takes it by itself.
    Number {
        field: &'a Item,
        submit: Option<&'a Item>,
        deny: Option<&'a Item>,
    },
    /// Face ID, Touch ID or the passcode.
    Person,
    /// Two buttons fit, so there's no telling which is meant.
    Unsure,
    Other,
}

/// How it ended, as far as the phone shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Answered {
    Approved,
    Denied,
    /// Nothing was approved: the phone wants the number first.
    NeedsNumber,
}

/// What's being done on the phone, for the window to say meanwhile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Doing {
    Opening,
    Pressing,
    Checking,
}

/// Lower case, plain apostrophes, words only.
fn plain(label: &str) -> Vec<String> {
    label
        .to_lowercase()
        .replace(['\u{2019}', '\u{2018}'], "'")
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

/// What a button's label answers. "No, it's not me" has "me" in it too, so no is read first.
fn side(label: &str) -> Option<Side> {
    if label.chars().count() > LONGEST {
        return None;
    }
    let words = plain(label);
    let any = |list: &[&str]| words.iter().any(|w| list.contains(&w.as_str()));
    if any(&["deny", "decline", "reject", "no", "not", "wasn't", "isn't", "don't"]) {
        Some(Side::Deny)
    } else if any(&["approve", "accept"]) || (any(&["yes", "it's"]) && any(&["me", "yes"])) {
        Some(Side::Approve)
    } else {
        None
    }
}

/// Whether a side's label can only be about a sign-in. Any app can have a Yes and a No, or Accept and
/// Decline for a call, and a picture doesn't say which app it's of.
fn clear(label: &str) -> bool {
    let sure = ["approve", "deny", "me", "logging", "signing"];
    plain(label).iter().any(|w| sure.contains(&w.as_str()))
}

/// Whether the words on a picture say it's `app` or a sign-in being asked about.
fn about_a_sign_in(s: &Screen, app: &str) -> bool {
    let name = match app {
        "com.duosecurity.DuoMobile" => "duo",
        "com.microsoft.azureauthenticator" => "authenticator",
        "com.okta.mobile" => "okta",
        "com.authy" => "authy",
        "com.lastpass.authenticator" => "lastpass",
        _ => return false,
    };
    // All of it as one line: a sentence may go on in the next.
    let labels: Vec<&str> = s.items.iter().map(|i| i.label.as_str()).collect();
    let said = format!(" {} ", plain(&labels.join(" ")).join(" "));
    [
        name,
        "logging in",
        "log in",
        "login",
        "signing in",
        "sign in",
        "verify it's you",
        "your browser",
        "on your screen",
    ]
    .iter()
    .any(|p| said.contains(&format!(" {p} ")))
}

/// Whether an item can be pressed as a button. Of words on a picture, only ones that read like one:
/// a few of them, and not a sentence.
fn pressable(i: &Item) -> bool {
    i.is_button() || (i.kind == WORDS && plain(&i.label).len() <= 4 && !i.label.ends_with(['.', '?', ':']))
}

/// The buttons for one side. The same button listed twice (a label inside its button) is one.
fn buttons(s: &Screen, which: Side) -> Vec<&Item> {
    let mut found: Vec<&Item> = Vec::new();
    for i in s.items.iter().filter(|i| pressable(i) && side(&i.label) == Some(which)) {
        let twin = |f: &&Item| f.label == i.label && (f.frame.has(i.frame.center()) || i.frame.has(f.frame.center()));
        if !found.iter().any(twin) {
            found.push(i);
        }
    }
    found
}

/// Both a way to approve and a way to deny in so many words, on any app's screen.
pub fn has_both_answers(s: &Screen) -> bool {
    !buttons(s, Side::Deny).is_empty()
        && buttons(s, Side::Approve)
            .iter()
            .any(|b| plain(&b.label).iter().any(|w| w == "approve" || w == "me"))
}

/// The field for the number. On a picture it's the line that asks for it: the app has the cursor in
/// the field by itself. Some apps draw a box per digit: the first one takes them all.
fn number_field(s: &Screen) -> Option<&Item> {
    if s.from_picture {
        return s.items.iter().find(|i| {
            let said = plain(&i.label);
            let any = |list: &[&str]| said.iter().any(|w| list.contains(&w.as_str()));
            any(&["enter", "type"]) && any(&["number", "code", "digits"])
        });
    }
    let fields: Vec<&Item> = s.items.iter().filter(|i| i.is_field() && i.enabled).collect();
    let first = *fields.first()?;
    let one_row = fields.iter().all(|f| (f.frame.y - first.frame.y).abs() < 10.0);
    let asks = s.items.iter().any(|i| {
        let said = plain(&format!("{} {}", i.label, i.value.as_deref().unwrap_or_default()));
        said.iter().any(|w| matches!(w.as_str(), "number" | "code" | "digits"))
    });
    if !one_row || !asks {
        return None;
    }
    let focused = fields.iter().copied().find(|f| f.focused);
    focused.or_else(|| fields.into_iter().min_by(|a, b| a.frame.x.total_cmp(&b.frame.x)))
}

/// Whether a picture still asks for the number, even if its other words were read wrong this time.
fn still_asks(s: &Screen) -> bool {
    s.from_picture && number_field(s).is_some()
}

fn view<'a>(s: &'a Screen, app: &str) -> View<'a> {
    let says = |phrases: &[&str]| {
        s.items.iter().any(|i| {
            let l = i.label.to_lowercase();
            phrases.iter().any(|p| l.contains(p))
        })
    };
    let system = s.apps.iter().any(|a| {
        let id = a.id.as_deref().unwrap_or_default();
        id == "com.apple.CoreAuthUI" || id == "com.apple.PassbookUIService"
    });
    if system || says(&["face id", "touch id", "enter passcode", "enter iphone passcode"]) {
        return View::Person;
    }
    if !s.from_picture && s.front().and_then(|a| a.id.as_deref()) != Some(app) {
        return View::Other;
    }
    if s.from_picture && !about_a_sign_in(s, app) {
        return View::Other;
    }
    let (mut approve, mut deny) = (buttons(s, Side::Approve), buttons(s, Side::Deny));
    if approve.len() > 1 || deny.len() > 1 {
        return View::Unsure;
    }
    if s.from_picture {
        approve.retain(|b| clear(&b.label));
        deny.retain(|b| clear(&b.label));
    }
    if let Some(field) = number_field(s) {
        let mut submits = s.items.iter().filter(|i| {
            // "Verify it's you" is a heading.
            pressable(i)
                && (i.is_button() || plain(&i.label).len() == 1)
                && matches!(
                    plain(&i.label).first().map(String::as_str),
                    Some("verify" | "submit" | "continue" | "done")
                )
        });
        let submit = approve.first().copied().or_else(|| submits.next());
        return View::Number {
            field,
            submit,
            deny: deny.first().copied(),
        };
    }
    match (approve.first(), deny.first()) {
        (Some(approve), Some(deny)) if approve.enabled && deny.enabled => View::Ask { approve, deny },
        _ => View::Other,
    }
}

/// The app saying it didn't take the answer.
fn turned_down(s: &Screen) -> bool {
    s.items.iter().any(|i| {
        let l = i.label.to_lowercase();
        [
            "incorrect",
            "expired",
            "try again",
            "didn't match",
            "doesn't match",
            "wrong number",
            "went wrong",
            "timed out",
        ]
        .iter()
        .any(|p| l.replace('\u{2019}', "'").contains(p))
    })
}

fn stop<T>(why: &str) -> Result<T, Trouble> {
    Err(Trouble::Says(why.into()))
}

const PERSON: &str = "Your iPhone wants Face ID or its passcode. Finish it there.";
const UNSURE: &str = "Pickup can't tell which button is the right one. Answer it on your iPhone.";
const GONE: &str = "The request isn't on your iPhone any more. Send a new one and try again.";
const NOT_THERE: &str = "Pickup can't find the request on your iPhone. Answer it there, or send a new one.";
const TURNED_DOWN: &str = "Your iPhone says that didn't work. Send a new request and try again.";
const STILL: &str = "The request is still on your iPhone, so this may not have gone through. Check your iPhone.";

/// Whether only a new request can still work: this one is gone from the phone, or was turned down.
pub fn is_over(t: &Trouble) -> bool {
    matches!(t, Trouble::Says(s) if [GONE, NOT_THERE, TURNED_DOWN].contains(&s.as_str()))
}

fn tap(i: &Item) -> Act {
    let (x, y) = i.frame.center();
    Act::Tap(x, y)
}

/// Answer the request `app` is showing. `number` is what the owner typed in the sign-in window.
/// `say` is told each part as it starts.
pub async fn answer(
    phone: &impl Phone,
    app: &str,
    approve: bool,
    number: Option<&str>,
    say: impl Fn(Doing) + Send + Sync,
) -> Result<Answered, Trouble> {
    // Open the request, unless it's up already. A picture doesn't say whose request it shows.
    let (now, _) = phone.look(false).await?;
    if now.from_picture || matches!(view(&now, app), View::Other) {
        say(Doing::Opening);
        let open = Act::Open(app.to_string());
        phone.act(|_| Ok(open)).await?;
    }
    let mut waited = 0;
    let wants_number = loop {
        let now = match phone.look(false).await {
            // Nothing to see for a moment while one screen makes way for the next.
            Err(Trouble::Locked | Trouble::NoList) if waited < APPEARS => {
                waited += 1;
                tokio::time::sleep(PAUSE).await;
                continue;
            }
            seen => seen?.0,
        };
        match view(&now, app) {
            View::Ask { .. } => break false,
            View::Number { .. } => break true,
            View::Person => return stop(PERSON),
            View::Unsure => return stop(UNSURE),
            View::Other if waited == APPEARS => return stop(NOT_THERE),
            View::Other => waited += 1,
        }
        tokio::time::sleep(PAUSE).await;
    };
    if wants_number && approve && number.is_none() {
        return Ok(Answered::NeedsNumber);
    }
    say(Doing::Pressing);
    let pressed = match (wants_number && approve, number) {
        (true, Some(number)) => enter(phone, app, number).await?,
        _ => Some(press(phone, app, approve).await?),
    };
    say(Doing::Checking);
    // Said to be done only once the phone shows it's gone.
    for n in 0..=GOES {
        tokio::time::sleep(PAUSE).await;
        let now = match phone.look(false).await {
            Err(Trouble::Locked | Trouble::NoList) if n < GOES => continue,
            Err(_) => return stop("Pressed, but Pickup couldn't see if it went through. Check your iPhone."),
            Ok((now, _)) => now,
        };
        if turned_down(&now) {
            return stop(TURNED_DOWN);
        }
        let v = view(&now, app);
        if v == View::Person {
            return stop(PERSON);
        }
        let waiting = match &pressed {
            Some(button) => now.items.iter().any(|i| i.label == button.label && pressable(i)),
            None => matches!(v, View::Number { .. }) || still_asks(&now),
        };
        if !waiting {
            break;
        }
        if n == GOES {
            return stop(STILL);
        }
    }
    Ok(if approve { Answered::Approved } else { Answered::Denied })
}

/// Press one side's button, found again on a fresh look at the phone.
async fn press(phone: &impl Phone, app: &str, approve: bool) -> Result<Item, Trouble> {
    let mut pressed = None;
    phone
        .act(|now| {
            let button = match (view(now, app), approve) {
                (View::Ask { approve, .. }, true) => approve,
                (View::Ask { deny, .. }, false) => deny,
                (View::Number { deny: Some(deny), .. }, false) if deny.enabled => deny,
                (View::Unsure, _) => return stop(UNSURE),
                _ => return stop(GONE),
            };
            pressed = Some(button.clone());
            Ok(tap(button))
        })
        .await?;
    pressed.ok_or(Trouble::Engine)
}

/// Type the number, then press the button that sends it if there is one. The button pressed.
async fn enter(phone: &impl Phone, app: &str, number: &str) -> Result<Option<Item>, Trouble> {
    let field = |now: &Screen| match view(now, app) {
        View::Number { field, .. } => Ok(field.clone()),
        View::Unsure => stop(UNSURE),
        _ => stop(GONE),
    };
    let typed = |f: &Item| -> String {
        let digits = f.value.as_deref().unwrap_or_default();
        digits.chars().filter(char::is_ascii_digit).collect()
    };
    let (now, _) = phone.look(false).await?;
    let before = field(&now)?;
    if typed(&before) != number {
        if !typed(&before).is_empty() {
            return stop("There's already a number typed on your iPhone. Finish it there.");
        }
        if before.is_field() && !before.focused {
            phone.act(|now| Ok(tap(&field(now)?))).await?;
        }
        phone
            .act(|now| field(now).map(|_| Act::Type(number.to_string())))
            .await?;
    }
    // Its button wakes up once the number is in. Some apps send the last digit off by themselves.
    for _ in 0..=APPEARS {
        tokio::time::sleep(PAUSE).await;
        let now = match phone.look(false).await {
            Err(Trouble::Locked | Trouble::NoList) => continue,
            seen => seen?.0,
        };
        match view(&now, app) {
            View::Number { submit: Some(b), .. } if b.enabled => {
                let wanted = b.clone();
                phone
                    .act(|now| match view(now, app) {
                        View::Number { submit: Some(b), .. } if b.enabled && b.label == wanted.label => Ok(tap(b)),
                        _ => stop(GONE),
                    })
                    .await?;
                return Ok(Some(wanted));
            }
            View::Number { .. } => {}
            View::Unsure => return stop(UNSURE),
            _ if still_asks(&now) => {}
            _ => return Ok(None),
        }
    }
    stop("The number is typed, but your iPhone isn't offering a button to send it. Finish it there.")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::phone_link::screen::tests::{screen, words};
    use crate::phone_link::tests::MadeUpPhone;

    const DUO: &str = "com.duosecurity.DuoMobile";

    fn asking() -> Screen {
        screen(
            DUO,
            &[
                ("header", "Are you logging in to Acme?", 100.0),
                ("button", "Deny", 600.0),
                ("button", "Approve", 700.0),
            ],
        )
    }

    fn home() -> Screen {
        screen("com.apple.springboard", &[("button", "Duo Mobile", 200.0)])
    }

    fn accounts() -> Screen {
        screen(DUO, &[("button", "Add", 60.0), ("text", "Acme", 200.0)])
    }

    fn number(value: Option<&str>, ready: bool) -> Screen {
        let mut s = screen(
            DUO,
            &[
                ("text", "Enter the code shown in your browser", 100.0),
                ("text_field", "Verification code", 200.0),
                ("button", "Verify", 600.0),
                ("button", "I\u{2019}m not logging in", 700.0),
            ],
        );
        s.items[1].value = value.map(str::to_string);
        s.items[1].focused = true;
        s.items[2].enabled = ready;
        s
    }

    #[test]
    fn labels_are_read_loosely_and_no_wins() {
        for yes in [
            "Approve",
            "APPROVE",
            "Approve request",
            "Yes",
            "Yes, it's me",
            "Yes, It\u{2019}s Me",
            "Accept",
        ] {
            assert_eq!(side(yes), Some(Side::Approve), "{yes}");
        }
        for no in [
            "Deny",
            "Decline",
            "No",
            "No, it's not me",
            "No, it\u{2019}s not me",
            "I'm not logging in",
            "This wasn't me",
            "Don't approve",
            "Reject",
        ] {
            assert_eq!(side(no), Some(Side::Deny), "{no}");
        }
        for neither in [
            "Allow",
            "Settings",
            "Approved",
            "Close",
            "",
            "Approve this only if you started it yourself on your own computer",
        ] {
            assert_eq!(side(neither), None, "{neither}");
        }
    }

    #[test]
    fn it_knows_which_screen_it_is() {
        let s = asking();
        assert_eq!(
            view(&s, DUO),
            View::Ask {
                approve: &s.items[2],
                deny: &s.items[1]
            }
        );
        let s = number(None, false);
        assert_eq!(
            view(&s, DUO),
            View::Number {
                field: &s.items[1],
                submit: Some(&s.items[2]),
                deny: Some(&s.items[3])
            }
        );
        assert_eq!(view(&accounts(), DUO), View::Other);
        // Another app's screen, whatever it says.
        assert_eq!(view(&asking(), "com.okta.mobile"), View::Other);
        assert_eq!(
            view(&screen(DUO, &[("text", "Use Face ID to continue", 300.0)]), DUO),
            View::Person
        );
        // One button alone isn't a request, and a greyed-out pair can't be pressed.
        assert_eq!(view(&screen(DUO, &[("button", "Approve", 700.0)]), DUO), View::Other);
        let mut grey = asking();
        grey.items[2].enabled = false;
        assert_eq!(view(&grey, DUO), View::Other);
        // The phone's own question about notifications isn't one either.
        let permission = screen(
            DUO,
            &[("button", "Don\u{2019}t Allow", 400.0), ("button", "Allow", 460.0)],
        );
        assert_eq!(view(&permission, DUO), View::Other);
    }

    #[test]
    fn two_that_fit_is_a_refusal_but_one_listed_twice_is_one() {
        let mut s = asking();
        s.items.extend(screen(DUO, &[("button", "Approve all", 500.0)]).items);
        assert_eq!(view(&s, DUO), View::Unsure);
        let mut s = asking();
        let mut inner = s.items[2].clone();
        inner.frame.x += 100.0;
        inner.frame.w = 100.0;
        s.items.push(inner);
        assert!(matches!(view(&s, DUO), View::Ask { .. }));
    }

    #[test]
    fn a_box_for_each_digit_is_one_field() {
        let mut s = number(None, false);
        s.items[1].focused = false;
        s.items[1].frame.x = 80.0;
        let mut first = s.items[1].clone();
        first.frame.x = 20.0;
        s.items.push(first);
        match view(&s, DUO) {
            View::Number { field, .. } => assert_eq!(field.frame.x, 20.0),
            v => panic!("{v:?}"),
        }
    }

    #[tokio::test]
    async fn approve_opens_the_request_presses_it_and_sees_it_go() {
        let phone = MadeUpPhone::showing([home(), home(), accounts(), asking(), asking(), asking(), accounts()]);
        assert_eq!(answer(&phone, DUO, true, None, |_| {}).await, Ok(Answered::Approved));
        assert_eq!(phone.done(), [Act::Open(DUO.into()), Act::Tap(195.0, 720.0)]);
        let phone = MadeUpPhone::showing([asking(), asking(), asking(), accounts()]);
        assert_eq!(answer(&phone, DUO, false, None, |_| {}).await, Ok(Answered::Denied));
        assert_eq!(
            phone.done(),
            [Act::Tap(195.0, 620.0)],
            "it was up already, so nothing is opened"
        );
    }

    #[tokio::test]
    async fn a_blank_moment_between_two_screens_is_waited_out() {
        let blank = || screen(DUO, &[]);
        let said = std::sync::Mutex::new(Vec::new());
        let phone = MadeUpPhone::showing([
            home(),
            home(),
            blank(),
            asking(),
            asking(),
            blank(),
            asking(),
            accounts(),
        ]);
        let how = answer(&phone, DUO, true, None, |d| said.lock().unwrap().push(d)).await;
        assert_eq!(how, Ok(Answered::Approved));
        assert_eq!(phone.done(), [Act::Open(DUO.into()), Act::Tap(195.0, 720.0)]);
        assert_eq!(
            *said.lock().unwrap(),
            [Doing::Opening, Doing::Pressing, Doing::Checking]
        );
        // One that stays blank after the press isn't called done.
        let phone = MadeUpPhone::showing([asking(), asking(), asking(), blank()]);
        let how = answer(&phone, DUO, true, None, |_| {}).await;
        assert!(how.unwrap_err().to_string().contains("couldn't see"));
    }

    #[tokio::test]
    async fn a_number_is_asked_for_then_typed_and_sent() {
        let phone = MadeUpPhone::showing([number(None, false)]);
        assert_eq!(answer(&phone, DUO, true, None, |_| {}).await, Ok(Answered::NeedsNumber));
        assert_eq!(phone.done(), [], "nothing is touched until there's a number");
        let phone = MadeUpPhone::showing([
            number(None, false),
            number(None, false),
            number(None, false),
            number(None, false),
            number(Some("314"), true),
            number(Some("314"), true),
            accounts(),
        ]);
        assert_eq!(
            answer(&phone, DUO, true, Some("314"), |_| {}).await,
            Ok(Answered::Approved)
        );
        assert_eq!(phone.done(), [Act::Type("314".into()), Act::Tap(195.0, 620.0)]);
        // Denying doesn't need it.
        let phone = MadeUpPhone::showing([
            number(None, false),
            number(None, false),
            number(None, false),
            accounts(),
        ]);
        assert_eq!(answer(&phone, DUO, false, None, |_| {}).await, Ok(Answered::Denied));
        assert_eq!(phone.done(), [Act::Tap(195.0, 720.0)]);
    }

    #[tokio::test]
    async fn an_app_that_wont_say_whats_on_it_is_read_from_a_picture() {
        let asks = || {
            words(&[
                ("Are you logging in to Acme?", 100.0),
                ("Didn't ask for this? Tap Deny.", 500.0),
                ("Deny", 600.0),
                ("Approve", 700.0),
            ])
        };
        let list = || words(&[("Acme", 100.0), ("Add account", 300.0)]);
        // It may be any app's, so Duo is opened first even when a request seems to be up.
        let phone = MadeUpPhone::showing([asks(), asks(), asks(), asks(), list()]);
        assert_eq!(answer(&phone, DUO, true, None, |_| {}).await, Ok(Answered::Approved));
        assert_eq!(phone.done(), [Act::Open(DUO.into()), Act::Tap(195.0, 720.0)]);

        let wants = || {
            words(&[
                ("Verify it's you", 60.0),
                ("Enter the code from your browser", 100.0),
                ("Verify", 600.0),
            ])
        };
        let phone = MadeUpPhone::showing([wants()]);
        assert_eq!(answer(&phone, DUO, true, None, |_| {}).await, Ok(Answered::NeedsNumber));
        let mut screens = vec![wants(); 7];
        screens.push(list());
        let phone = MadeUpPhone::showing(screens);
        assert_eq!(
            answer(&phone, DUO, true, Some("314"), |_| {}).await,
            Ok(Answered::Approved)
        );
        let done = [Act::Open(DUO.into()), Act::Type("314".into()), Act::Tap(195.0, 620.0)];
        assert_eq!(phone.done(), done);
    }

    #[tokio::test]
    async fn a_picture_that_isnt_clearly_a_sign_in_is_never_pressed() {
        let other_apps = [
            // Duo's own question after Deny, and anybody else's.
            words(&[("Was this a suspicious login?", 100.0), ("Yes", 600.0), ("No", 700.0)]),
            words(&[
                ("Duo Mobile", 60.0),
                ("Delete this account?", 100.0),
                ("Yes", 600.0),
                ("No", 700.0),
            ]),
            // A call over the list of accounts.
            words(&[
                ("Dana Miller", 60.0),
                ("Decline", 90.0),
                ("Accept", 95.0),
                ("Duo Mobile", 200.0),
            ]),
            // Somebody's approval in another app.
            words(&[("Expense report from Dana", 100.0), ("Deny", 600.0), ("Approve", 700.0)]),
            words(&[("Enter the code on the gift card", 100.0), ("Submit", 600.0)]),
        ];
        for s in other_apps {
            assert_eq!(view(&s, DUO), View::Other, "{s:?}");
            for (approve, number) in [(true, None), (true, Some("314")), (false, None)] {
                let phone = MadeUpPhone::showing([s.clone()]);
                let how = answer(&phone, DUO, approve, number, |_| {}).await;
                assert!(how.unwrap_err().to_string().contains("Answer it there"));
                assert_eq!(phone.done(), [Act::Open(DUO.into())], "opened, and nothing pressed");
            }
        }
        // It turned into something else right before the press.
        let ask = || {
            words(&[
                ("Are you logging in", 80.0),
                ("to Acme?", 100.0),
                ("Deny", 600.0),
                ("Approve", 700.0),
            ])
        };
        assert!(matches!(view(&ask(), DUO), View::Ask { .. }));
        let expense = words(&[("Expense report", 100.0), ("Deny", 600.0), ("Approve", 700.0)]);
        let phone = MadeUpPhone::showing([ask(), ask(), ask(), expense]);
        assert!(answer(&phone, DUO, true, None, |_| {}).await.is_err());
        assert_eq!(phone.done(), [Act::Open(DUO.into())]);
    }

    #[tokio::test]
    async fn a_picture_read_wrong_after_typing_isnt_an_approval() {
        let asks = words(&[("Enter the code shown on your screen", 100.0), ("Verify", 600.0)]);
        let misread = words(&[("Enter the code shown on yaur scr", 100.0), ("Verify", 600.0)]);
        assert_eq!(view(&misread, DUO), View::Other);
        // Read right until the number is in, then only wrong.
        let mut screens = vec![asks; 5];
        screens.push(misread);
        let phone = MadeUpPhone::showing(screens);
        let how = answer(&phone, DUO, true, Some("314"), |_| {}).await;
        assert!(how.unwrap_err().to_string().contains("The number is typed"));
        assert_eq!(phone.done(), [Act::Open(DUO.into()), Act::Type("314".into())]);
    }

    #[tokio::test]
    async fn only_a_request_thats_really_over_makes_room_for_a_new_one() {
        let how = async |screens: Vec<Screen>| {
            let phone = MadeUpPhone::showing(screens);
            answer(&phone, DUO, true, None, |_| {}).await.unwrap_err()
        };
        assert!(is_over(&how(vec![accounts()]).await), "it isn't there");
        let refused = screen(DUO, &[("text", "This request has expired", 100.0)]);
        assert!(is_over(&how(vec![asking(), asking(), asking(), refused]).await));
        assert!(!is_over(&how(vec![asking()]).await), "still there");
        assert!(!is_over(&Trouble::Locked) && !is_over(&Trouble::Unreachable));
    }

    #[test]
    fn duos_own_screens_pass_as_a_picture() {
        // The wording its guide gives (guide.duo.com, 2026-12-24).
        let s = words(&[
            ("Enter the code shown on", 80.0),
            ("your screen", 100.0),
            ("Verify", 600.0),
            ("I'm not logging in", 700.0),
        ]);
        assert!(matches!(
            view(&s, DUO),
            View::Number {
                submit: Some(_),
                deny: Some(_),
                ..
            }
        ));
        let s = words(&[
            ("Duo Mobile", 60.0),
            ("Acme", 100.0),
            ("Approve", 600.0),
            ("Deny", 700.0),
        ]);
        assert!(matches!(view(&s, DUO), View::Ask { .. }));
        // The AI tools' gate still reads a bare Yes and No the careful way.
        assert!(has_both_answers(&words(&[("It's me", 600.0), ("No", 700.0)])));
    }

    #[tokio::test]
    async fn it_only_says_done_when_the_phone_shows_it() {
        let says = |r: Result<Answered, Trouble>| r.unwrap_err().to_string();
        // Still there after the press.
        let phone = MadeUpPhone::showing([asking()]);
        assert!(says(answer(&phone, DUO, true, None, |_| {}).await).contains("still on your iPhone"));
        // The app says no.
        let expired = screen(DUO, &[("text", "This request has expired", 300.0)]);
        let phone = MadeUpPhone::showing([asking(), asking(), asking(), expired]);
        assert!(says(answer(&phone, DUO, true, None, |_| {}).await).contains("didn't work"));
        // Face ID after the press.
        let face = screen("com.apple.CoreAuthUI", &[("text", "Face ID", 300.0)]);
        let phone = MadeUpPhone::showing([asking(), asking(), asking(), face]);
        assert!(says(answer(&phone, DUO, true, None, |_| {}).await).contains("Face ID"));
    }

    #[tokio::test]
    async fn nothing_is_pressed_when_its_not_clear() {
        let mut two = asking();
        two.items.extend(screen(DUO, &[("button", "Approve all", 500.0)]).items);
        for unclear in [two, accounts()] {
            let phone = MadeUpPhone::showing([unclear]);
            assert!(answer(&phone, DUO, true, None, |_| {}).await.is_err());
            assert!(!phone.done().iter().any(|a| matches!(a, Act::Tap(..))));
        }
        let phone = MadeUpPhone::locked();
        assert_eq!(answer(&phone, DUO, true, None, |_| {}).await, Err(Trouble::Locked));
        assert_eq!(phone.done(), []);
        // It changed between finding the button and pressing it.
        let phone = MadeUpPhone::showing([asking(), asking(), accounts()]);
        assert!(answer(&phone, DUO, true, None, |_| {}).await.is_err());
        assert_eq!(phone.done(), []);
    }
}
