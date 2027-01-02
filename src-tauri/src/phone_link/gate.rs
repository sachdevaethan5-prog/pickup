//! What an AI tool may do on the phone, and what waits for the owner's click first.
//!
//! - Going home, scrolling up or down and opening an app need no click, except in or into the apps
//!   where that could show or spend something (Settings, Wallet, Mail, a bank, and so on).
//! - Everything else, and anything Pickup isn't sure about, shows the card.
//! - A list of steps ([`super::steps`]) with any of those in it shows one card for all of it first. What
//!   sends, pays, deletes or changes something, and what's in one of those apps, still has its own when
//!   it's reached ([`asks_again`]).
//! - With "without asking" switched on there's no card for the list, and being in one of those apps is no
//!   reason for one. What sends, pays, deletes or changes something still has its own.
//! - While a sign-in request is on the phone nothing is allowed, with or without a click: the owner
//!   answers those in the sign-in window.
//! - Right before acting the phone is looked at again, and nothing is pressed if what the owner
//!   was shown has moved or changed.
//!
//! What's written on the screen can only ever make this stricter. The rules are pure functions.

use tug_bridge::protocol::{Direction, PhoneAction, MAX_LABEL_CHARS};

use super::duo;
use super::screen::{App, Item, Screen};
use super::{Act, Trouble};
use crate::allowed;
use crate::devtools::confirm::Mark;

/// Apps where even opening one or scrolling waits for a click.
const GUARDED: [&str; 12] = [
    "com.apple.Preferences",
    "com.apple.Passwords",
    "com.apple.AppStore",
    "com.apple.Passbook",
    "com.apple.mobilemail",
    "com.google.Gmail",
    "com.microsoft.Office.Outlook",
    "com.apple.MobileSMS",
    "com.apple.mobilephone",
    "com.apple.InCallService",
    "com.apple.facetime",
    "com.squareup.cash",
];

/// Words in the name or id of an app that is one of those, or that handles money.
const GUARDED_WORDS: [&str; 53] = [
    // Where passwords are: Apple Passwords, 1Password and the rest.
    "password",
    "bitwarden",
    "proton pass",
    "proton.pass",
    "dashlane",
    "lastpass",
    "keeper",
    "settings",
    "app store",
    "wallet",
    "mail",
    "messages",
    "phone",
    "bank",
    "credit",
    "paypal",
    "venmo",
    "cash app",
    "zelle",
    "chase",
    "wells fargo",
    "wellsfargo",
    "capital one",
    "capitalone",
    "amex",
    "american express",
    "americanexpress",
    "citi",
    "discover",
    "usaa",
    "navy federal",
    "pnc",
    "schwab",
    "fidelity",
    "vanguard",
    "robinhood",
    "etrade",
    "e*trade",
    "webull",
    "coinbase",
    "crypto",
    "binance",
    "kraken",
    "invest",
    "broker",
    "trading",
    "finance",
    "revolut",
    "monzo",
    "transferwise",
    "klarna",
    "affirm",
    "money",
];

/// Words that send, pay, delete, call, confirm or change something, wherever they are in a label.
const DOES_SOMETHING: [&str; 74] = [
    "send",
    "post",
    "publish",
    "tweet",
    "share",
    "submit",
    "reply",
    "comment",
    "pay",
    "buy",
    "purchase",
    "order",
    "checkout",
    "subscribe",
    "unsubscribe",
    "donate",
    "transfer",
    "withdraw",
    "deposit",
    "sell",
    "bid",
    "redeem",
    "delete",
    "remove",
    "erase",
    "discard",
    "trash",
    "archive",
    "block",
    "unblock",
    "report",
    "follow",
    "unfollow",
    "call",
    "dial",
    "facetime",
    "confirm",
    "allow",
    "agree",
    "accept",
    "approve",
    "deny",
    "decline",
    "reject",
    "authorize",
    "verify",
    "enable",
    "disable",
    "reset",
    "restore",
    "install",
    "uninstall",
    "download",
    "update",
    "upgrade",
    "cancel",
    "login",
    "logout",
    "join",
    "leave",
    "invite",
    "upload",
    "save",
    "apply",
    "forward",
    "rename",
    "unlock",
    "activate",
    "deactivate",
    "renew",
    "arrow",
    "paperplane",
    "clear",
    "empty",
];
/// The same in something short, like a button. In a longer label they mostly mean something else.
const DOES_SOMETHING_SHORT: [&str; 46] = [
    "ok",
    "okay",
    "yes",
    "no",
    "done",
    "continue",
    "next",
    "go",
    "get",
    "finish",
    "start",
    "stop",
    "end",
    "on",
    "off",
    "turn",
    "sign",
    "log",
    "add",
    "create",
    "make",
    "set",
    "change",
    "edit",
    "move",
    "copy",
    "book",
    "reserve",
    "rsvp",
    "request",
    "claim",
    "connect",
    "disconnect",
    "pair",
    "forget",
    "like",
    "mute",
    "mark",
    "pin",
    "print",
    "import",
    "export",
    "record",
    "check",
    "out",
    "skip",
];

const SIGN_IN: &str = "There's a sign-in request on the iPhone. Only its owner can answer that, so this wasn't done. \
                       Ask them to answer it in Pickup's sign-in window or on the iPhone.";
const UNSEEN: &str =
    "The app on the iPhone doesn't say what's on its screen, so Pickup can't be sure what it would press. \
                      This wasn't done. Only its owner can use this one.";
const CHANGED: &str = "The iPhone's screen changed, so this wasn't done.";

pub(super) fn guarded(app: &App) -> bool {
    let known = app.id.as_deref().is_some_and(|id| {
        GUARDED.iter().any(|g| g.eq_ignore_ascii_case(id))
            || GUARDED_WORDS
                .iter()
                .any(|w| *w != "phone" && id.to_lowercase().contains(w))
    });
    let named = app.name.as_deref().is_some_and(|n| {
        let n = n.to_lowercase();
        GUARDED_WORDS.iter().any(|w| n.contains(w))
    });
    known || named || (app.id.is_none() && app.name.is_none())
}

/// Whether anything on this screen is off limits without a click. Not knowing which app it is
/// counts.
fn in_guarded(s: &Screen) -> bool {
    s.front().is_none_or(|a| a.id.is_none()) || s.apps.iter().any(guarded)
}

/// Where a finger goes, for a swipe: the engine's own path, as points to look under.
fn path(d: Direction, s: &Screen) -> [(f64, f64); 3] {
    let at = |x: f64, y: f64| (x * s.width, y * s.height);
    match d {
        Direction::Up | Direction::Down => [at(0.5, 0.25), at(0.5, 0.5), at(0.5, 0.72)],
        Direction::Left | Direction::Right => [at(0.18, 0.5), at(0.5, 0.5), at(0.82, 0.5)],
    }
}

/// `opening` is the app an `open_app` names.
pub fn needs_click(action: &PhoneAction, opening: Option<&App>, s: &Screen) -> bool {
    match action {
        PhoneAction::Tap { .. } | PhoneAction::TapCalled { .. } | PhoneAction::Type { .. } => true,
        PhoneAction::Swipe(Direction::Left | Direction::Right) => true,
        // A finger on a slider or a picker changes it.
        PhoneAction::Swipe(_) | PhoneAction::ScrollTo { .. } | PhoneAction::Read { .. } => {
            in_guarded(s) || on_a_slider(s)
        }
        PhoneAction::Home => in_guarded(s),
        PhoneAction::OpenApp { .. } => in_guarded(s) || opening.is_none_or(guarded),
    }
}

fn on_a_slider(s: &Screen) -> bool {
    path(Direction::Up, s)
        .iter()
        .any(|p| s.under(*p).iter().any(|(kind, _)| *kind == "adjustable"))
}

/// Whether this step of a list the owner said yes to still needs a yes of its own, with the screen as
/// it is when it's reached. Only what's surely harmless doesn't. `free`: the owner switched the asking
/// off, so it isn't the app that decides, unless nobody knows which one it is.
pub(super) fn asks_again(action: &PhoneAction, target: Option<&Item>, s: &Screen, free: bool) -> bool {
    let careful = match free {
        true => s.front().is_none_or(|a| a.id.is_none()),
        false => in_guarded(s),
    };
    match action {
        // The card for the list named the app, and nothing in one is touched.
        PhoneAction::Home | PhoneAction::OpenApp { .. } => false,
        PhoneAction::Tap { .. } | PhoneAction::TapCalled { .. } => {
            careful || !target.is_some_and(|t| is_harmless(t, s))
        }
        PhoneAction::Type { .. } => careful || !target.is_some_and(|t| t.kind != "secure_text_field"),
        // Sideways can also be how something in a list is deleted.
        PhoneAction::Swipe(Direction::Left | Direction::Right) => true,
        PhoneAction::Swipe(_) | PhoneAction::ScrollTo { .. } | PhoneAction::Read { .. } => careful || on_a_slider(s),
    }
}

/// Whether tapping it can only go somewhere: a field, or something with words that don't say it does
/// anything, and nothing else there that the tap could land on.
fn is_harmless(t: &Item, s: &Screen) -> bool {
    let point = t.frame.center();
    let mut under = s.items.iter().filter(|i| i.frame.has(point));
    if !under
        .clone()
        .all(|i| i.frame.holds(&t.frame) || t.frame.holds(&i.frame))
    {
        return false;
    }
    match t.kind.as_str() {
        "text_field" | "search_field" => return true,
        "button" | "link" | "tab" | "text" | "header" | "cell" => {}
        // The key that starts a search. Another one can send what was typed.
        "key" => return t.label.eq_ignore_ascii_case("search"),
        _ => return false,
    }
    // An icon's own name ("trash.fill") and other alphabets don't say enough.
    let clear = |l: &str| l.contains(|c: char| c.is_ascii_alphabetic()) && (l.contains(' ') || !l.contains(['.', '_']));
    let does_nothing = |said: &str| {
        let said = said.to_lowercase();
        let words: Vec<&str> = said
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .collect();
        !said.contains(['$', '€', '£'])
            && !words.iter().any(|w| DOES_SOMETHING.contains(w))
            && (words.len() > 3 || !words.iter().any(|w| DOES_SOMETHING_SHORT.contains(w)))
    };
    let name = if t.label.is_empty() {
        t.value.as_deref()
    } else {
        Some(t.label.as_str())
    };
    name.is_some_and(clear)
        && under.all(|i| {
            let said = [Some(i.label.as_str()), i.value.as_deref()];
            said.into_iter().flatten().all(does_nothing)
        })
}

/// An app whose whole job is approving sign-ins.
pub(super) fn is_authenticator(app: &App) -> bool {
    app.id.as_deref().is_some_and(allowed::is_sign_in_app)
        || app.name.as_deref().is_some_and(|n| {
            let n = n.to_lowercase();
            ["authenticator", "duo mobile", "okta verify", "authy"]
                .iter()
                .any(|w| n.contains(w))
        })
}

/// Whether the phone is asking somebody to approve a sign-in, in an app for that, on a web page or
/// in a banner over something else.
pub fn is_sign_in_request(s: &Screen) -> bool {
    let asks = |text: &str| {
        let t = text.to_lowercase();
        allowed::asks_to_sign_in(text) || t.contains("are you logging in") || t.contains("are you signing in")
    };
    s.apps.iter().any(is_authenticator)
        || s.items.iter().any(|i| {
            let said = [Some(i.label.as_str()), i.value.as_deref()];
            said.into_iter().flatten().any(asks)
        })
        || duo::has_both_answers(s)
}

/// An action worked out against one screen: what to send, and what it depends on staying put.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Aim {
    pub act: Act,
    /// The thing it's about, as the screen has it.
    pub target: Option<Item>,
    /// Where the finger goes.
    points: Vec<(f64, f64)>,
}

pub(super) fn stop<T>(why: impl Into<String>) -> Result<T, Trouble> {
    Err(Trouble::Says(why.into()))
}

/// Everything on the screen that's called exactly this, as `phone_screen` gives it.
pub(super) fn called<'a>(label: &str, s: &'a Screen) -> Vec<&'a Item> {
    let says = |i: &&Item| {
        let said = if i.label.is_empty() {
            i.value.as_deref().unwrap_or_default()
        } else {
            &i.label
        };
        said == label || said.chars().take(MAX_LABEL_CHARS).collect::<String>().trim() == label
    };
    s.items.iter().filter(says).collect()
}

/// The one thing that's called this. A row and the words in it are one.
fn only_one<'a>(label: &str, s: &'a Screen) -> Result<&'a Item, Trouble> {
    let all = called(label, s);
    let size = |i: &Item| i.frame.w * i.frame.h;
    let Some(inner) = all.iter().min_by(|a, b| size(a).total_cmp(&size(b))) else {
        return stop(format!("Nothing on the iPhone's screen is called \"{label}\"."));
    };
    match all.iter().all(|i| i.frame.holds(&inner.frame)) {
        true => Ok(inner),
        false => stop(format!(
            "More than one thing on the iPhone's screen is called \"{label}\", and Pickup doesn't guess which. \
             Tap it by its screen and item number."
        )),
    }
}

pub(super) fn aim(action: &PhoneAction, seen: Option<&Screen>, s: &Screen) -> Result<Aim, Trouble> {
    let aim = |act, target: Option<&Item>, points: &[(f64, f64)]| {
        Ok(Aim {
            act,
            target: target.cloned(),
            points: points.to_vec(),
        })
    };
    let tap = |i: &Item| {
        if !i.enabled {
            return stop("That's greyed out on the iPhone, so it can't be tapped.");
        }
        let (x, y) = i.frame.center();
        if !(0.0..s.width).contains(&x) || !(0.0..s.height).contains(&y) {
            return stop("That's off the edge of the iPhone's screen. Scroll to it first.");
        }
        aim(Act::Tap(x, y), Some(i), &[(x, y)])
    };
    match action {
        PhoneAction::TapCalled { label } => tap(only_one(label, s)?),
        PhoneAction::Tap { item, .. } => {
            let Some(seen) = seen else {
                return stop("That screen number is old. Look at the iPhone again with phone_screen, then tap.");
            };
            let Some(wanted) = (*item as usize).checked_sub(1).and_then(|n| seen.items.get(n)) else {
                return stop("There's no item with that number on that screen.");
            };
            let point = wanted.frame.center();
            let same_place = seen.front() == s.front() && seen.under(point) == s.under(point);
            let Some(now) = s.still_there(wanted).filter(|_| same_place) else {
                return stop(CHANGED);
            };
            tap(now)
        }
        PhoneAction::Type { text } => {
            let mut fields = s.items.iter().filter(|i| i.is_field() && i.focused);
            match (fields.next(), fields.next()) {
                (Some(f), None) => aim(Act::Type(text.clone()), Some(f), &[f.frame.center()]),
                _ => stop("No text field on the iPhone has the cursor. Tap the field first."),
            }
        }
        PhoneAction::Swipe(d) => aim(Act::Swipe(*d), None, &path(*d, s)),
        PhoneAction::Home => aim(Act::Home, None, &[]),
        PhoneAction::OpenApp { app } => aim(Act::Open(app.clone()), None, &[]),
        PhoneAction::ScrollTo { .. } | PhoneAction::Read { .. } => {
            let path = path(Direction::Up, s);
            aim(Act::Drag(path[2].1, path[0].1), None, &path)
        }
    }
}

/// What the phone may be showing for anything at all to be done.
pub(super) fn usable(s: &Screen) -> Result<(), Trouble> {
    if is_sign_in_request(s) {
        return stop(SIGN_IN);
    }
    // It could be a sign-in request that doesn't look like one, and there's no telling whose app.
    if s.from_picture {
        return stop(UNSEEN);
    }
    Ok(())
}

/// What to send now that the phone has been looked at once more: `planned` on `before`, checked
/// against `now`. `asked` is whether the owner clicked for it.
pub(super) fn last_check(
    action: &PhoneAction,
    opening: Option<&App>,
    planned: &Aim,
    before: &Screen,
    now: &Screen,
    asked: bool,
) -> Result<Act, Trouble> {
    usable(now)?;
    // Nobody was asked because none of this needed it a moment ago.
    if !asked && needs_click(action, opening, now) {
        return stop(CHANGED);
    }
    let touches = !matches!(action, PhoneAction::Home | PhoneAction::OpenApp { .. });
    if touches && before.front() != now.front() {
        return stop(CHANGED);
    }
    if let Some(t) = &planned.target {
        if now.still_there(t).is_none() {
            return stop(CHANGED);
        }
    }
    // It's typed wherever the cursor is by now.
    if matches!(action, PhoneAction::Type { .. }) {
        let mut cursors = now.items.iter().filter(|i| i.is_field() && i.focused);
        let same = |f: &Item| planned.target.as_ref().is_some_and(|t| f.same(t));
        if !cursors.next().is_some_and(same) || cursors.next().is_some() {
            return stop(CHANGED);
        }
    }
    // What a scroll passes over doesn't matter. What a tap or a sideways swipe lands on does.
    let lands = !matches!(planned.act, Act::Swipe(Direction::Up | Direction::Down) | Act::Drag(..));
    if lands && planned.points.iter().any(|p| before.under(*p) != now.under(*p)) {
        return stop(CHANGED);
    }
    Ok(planned.act.clone())
}

fn short(s: &str) -> String {
    let mut out: String = s.chars().take(80).collect();
    if out.len() < s.len() {
        out.push('…');
    }
    out
}

/// One plain sentence of what the click will do. Without a target it's in the words that were asked for.
pub(super) fn sentence(action: &PhoneAction, target: Option<&Item>, opening: Option<&App>, s: &Screen) -> String {
    let called = |a: &App| a.name.clone().or_else(|| a.id.clone()).map(|n| short(&n));
    let place = s
        .front()
        .and_then(called)
        .map(|n| format!(" in {n}"))
        .unwrap_or_default();
    let kind = |i: &Item| match i.kind.as_str() {
        "switch" => "the switch ",
        "link" => "the link ",
        "secure_text_field" => "the password field ",
        k if k.ends_with("field") => "the field ",
        _ => "",
    };
    let thing = |i: &Item| match i.label.as_str() {
        "" => "something with no name".to_string(),
        l => format!("{}\"{}\"", kind(i), short(l)),
    };
    match (action, target) {
        (PhoneAction::Tap { .. } | PhoneAction::TapCalled { .. }, Some(t)) => format!("Tap {}{place}.", thing(t)),
        (PhoneAction::Tap { item, .. }, None) => format!("Tap item {item}."),
        (PhoneAction::TapCalled { label }, None) => format!("Tap \"{label}\"."),
        (PhoneAction::Type { .. }, None) => "Type this:".into(),
        (PhoneAction::ScrollTo { label }, _) => format!("Scroll down{place} until \"{label}\" shows."),
        (PhoneAction::Read { screens: 1 }, _) => format!("Read what's on the screen{place}."),
        (PhoneAction::Read { screens }, _) => format!("Scroll down{place} and read up to {screens} screens."),
        (PhoneAction::Type { .. }, Some(t)) => format!("Type this into {}{place}.", thing(t)),
        (PhoneAction::Swipe(d), _) => format!("Swipe {}{place}.", d.word()),
        (PhoneAction::OpenApp { app }, _) => {
            format!("Open {}.", opening.and_then(called).unwrap_or_else(|| short(app)))
        }
        _ => format!("Go to the Home Screen{}.", place.replacen(" in ", " from ", 1)),
    }
}

/// The part of the picture the card marks, in thousandths of its width and height.
pub(super) fn mark(action: &PhoneAction, target: Option<&Item>, s: &Screen) -> Option<Mark> {
    let share = |part: f64, whole: f64| (part / whole * 1000.0).round().clamp(0.0, 1000.0) as u32;
    let (x, y, w, h) = match (action, target) {
        (_, Some(t)) => (t.frame.x, t.frame.y, t.frame.w, t.frame.h),
        (PhoneAction::Swipe(Direction::Left | Direction::Right), _) => {
            (0.18 * s.width, 0.47 * s.height, 0.64 * s.width, 0.06 * s.height)
        }
        _ => return None,
    };
    Some(Mark {
        x: share(x, s.width),
        y: share(y, s.height),
        w: share(w, s.width),
        h: share(h, s.height),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::devtools::confirm::Resolution;
    use crate::phone_link::screen::tests::{screen, words};
    use crate::phone_link::tests::MadeUpPhone;
    use tug_bridge::protocol::{BridgeError, ErrorCode, PhoneOutcome};

    const NOTES: &str = "com.example.notes";

    fn tap(item: u32) -> PhoneAction {
        PhoneAction::Tap { screen: 1, item }
    }

    fn open(id: &str) -> PhoneAction {
        PhoneAction::OpenApp { app: id.into() }
    }

    fn app(id: &str, name: &str) -> App {
        App {
            id: Some(id.into()),
            name: Some(name.into()),
        }
    }

    fn notes() -> Screen {
        screen(NOTES, &[("button", "Share", 100.0), ("text", "Milk, eggs", 200.0)])
    }

    #[test]
    fn only_home_scrolling_and_opening_an_app_go_without_a_click() {
        let s = notes();
        let up = PhoneAction::Swipe(Direction::Up);
        let calculator = app("com.apple.calculator", "Calculator");
        assert!(!needs_click(&PhoneAction::Home, None, &s));
        assert!(!needs_click(&up, None, &s));
        assert!(!needs_click(&PhoneAction::Swipe(Direction::Down), None, &s));
        assert!(!needs_click(&open("com.apple.calculator"), Some(&calculator), &s));
        for asks in [
            tap(1),
            PhoneAction::Type { text: "x".into() },
            PhoneAction::Swipe(Direction::Left),
            PhoneAction::Swipe(Direction::Right),
        ] {
            assert!(needs_click(&asks, None, &s), "{asks:?}");
        }
        // Dragging over a slider changes it.
        let slider = screen(NOTES, &[("adjustable", "Volume", 410.0)]);
        assert!(needs_click(&up, None, &slider));
    }

    #[test]
    fn guarded_apps_ask_even_for_those() {
        for id in [
            "com.apple.Preferences",
            "com.apple.AppStore",
            "com.apple.Passbook",
            "com.apple.mobilemail",
            "com.apple.MobileSMS",
            "com.apple.mobilephone",
            "com.examplebank.ios",
            "com.apple.Passwords",
            "com.agilebits.onepassword-ios",
            "com.8bit.bitwarden",
            "me.proton.pass.ios",
            "com.dashlane.dashlanephonefinal",
            "com.lastpass.ilastpass",
            "com.callpod.keeper",
        ] {
            let s = screen(id, &[]);
            assert!(needs_click(&PhoneAction::Home, None, &s), "{id}");
            assert!(needs_click(&PhoneAction::Swipe(Direction::Up), None, &s), "{id}");
            let into = App {
                id: Some(id.into()),
                name: None,
            };
            assert!(needs_click(&open(id), Some(&into), &notes()), "{id}");
        }
        // Known by its name when its id says nothing.
        assert!(needs_click(
            &open("com.acme.x"),
            Some(&app("com.acme.x", "First Example Bank")),
            &notes()
        ));
        // A banner or a call from one of them over an ordinary app.
        let mut under_a_call = notes();
        under_a_call.apps.push(App {
            id: None,
            name: Some("Phone".into()),
        });
        assert!(needs_click(&PhoneAction::Home, None, &under_a_call));
        // Not knowing which app it is, or whether it's on the phone at all, counts as guarded.
        let mut unknown = notes();
        unknown.apps[0].id = None;
        assert!(needs_click(&PhoneAction::Home, None, &unknown));
        unknown.apps.clear();
        assert!(needs_click(&PhoneAction::Home, None, &unknown));
        assert!(needs_click(&open(NOTES), None, &notes()));
    }

    #[test]
    fn a_sign_in_request_is_noticed_wherever_it_shows() {
        assert!(is_sign_in_request(&screen("com.duosecurity.DuoMobile", &[])));
        assert!(is_sign_in_request(&screen("com.microsoft.azureauthenticator", &[])));
        for rows in [
            vec![("text", "Are you trying to sign in?", 100.0)],
            vec![("text", "Are you logging in to Acme?", 100.0)],
            vec![("button", "Duo Mobile, now, Login request", 10.0)],
            vec![("button", "Approve", 600.0), ("button", "Deny", 700.0)],
            vec![("button", "Yes, it’s me", 600.0), ("button", "No, it’s not me", 700.0)],
        ] {
            assert!(is_sign_in_request(&screen(NOTES, &rows)), "{rows:?}");
        }
        assert!(!is_sign_in_request(&notes()));
        // An ordinary page with a sign-in button isn't a request to approve one.
        assert!(!is_sign_in_request(&screen(NOTES, &[("button", "Sign in", 100.0)])));
    }

    #[test]
    fn the_card_says_and_marks_what_will_happen() {
        let mut s = notes();
        s.apps[0].name = Some("Notes".into());
        let say = |a: &PhoneAction, s: &Screen| {
            let aimed = aim(a, Some(s), s).unwrap();
            sentence(a, aimed.target.as_ref(), None, s)
        };
        assert_eq!(say(&tap(1), &s), "Tap \"Share\" in Notes.");
        assert_eq!(say(&PhoneAction::Swipe(Direction::Left), &s), "Swipe left in Notes.");
        assert_eq!(say(&PhoneAction::Home, &s), "Go to the Home Screen from Notes.");
        s.items[0].label.clear();
        assert_eq!(say(&tap(1), &s), "Tap something with no name in Notes.");
        s.items[1].kind = "text_field".into();
        s.items[1].label = "Search".into();
        s.items[1].focused = true;
        let typing = PhoneAction::Type { text: "milk".into() };
        assert_eq!(say(&typing, &s), "Type this into the field \"Search\" in Notes.");
        let m = mark(&tap(1), Some(&s.items[0]), &s).unwrap();
        assert_eq!((m.x, m.y, m.w, m.h), (51, 118, 897, 47));
        assert_eq!(mark(&PhoneAction::Home, None, &s), None);
    }

    /// One action through [`steps::run`]: how it ended, with a stop as the error it is.
    async fn run<F: std::future::Future<Output = Result<Resolution, BridgeError>>>(
        phone: &MadeUpPhone,
        action: &PhoneAction,
        seen: Option<&Screen>,
        go_on: impl Fn() -> Result<(), Trouble> + Send + Sync,
        mut ask: impl FnMut(crate::devtools::confirm::Ask) -> F,
    ) -> Result<PhoneOutcome, BridgeError> {
        let action = std::slice::from_ref(action);
        let ran = crate::phone_link::steps::run(phone, action, seen, false, false, go_on, |a, _| ask(a)).await?;
        match ran.outcome {
            PhoneOutcome::Stopped => Err(BridgeError::new(ErrorCode::Invalid, ran.detail)),
            outcome => Ok(outcome),
        }
    }

    /// Runs `action` with a click answered by `answer`. Whether it asked, and how it ended.
    async fn try_it(
        phone: &MadeUpPhone,
        action: PhoneAction,
        seen: Option<&Screen>,
        answer: Resolution,
    ) -> (bool, Result<PhoneOutcome, BridgeError>) {
        let asked = std::sync::atomic::AtomicBool::new(false);
        let r = run(
            phone,
            &action,
            seen,
            || Ok(()),
            |_| {
                asked.store(true, std::sync::atomic::Ordering::SeqCst);
                async { Ok(answer) }
            },
        )
        .await;
        (asked.into_inner(), r)
    }

    #[tokio::test]
    async fn nothing_is_sent_without_a_yes() {
        for (answer, outcome) in [
            (Resolution::Declined, PhoneOutcome::Declined),
            (Resolution::TimedOut, PhoneOutcome::TimedOut),
            (Resolution::Cancelled, PhoneOutcome::Cancelled),
        ] {
            let phone = MadeUpPhone::showing([notes()]);
            let (asked, r) = try_it(&phone, tap(1), Some(&notes()), answer).await;
            assert!(asked);
            assert_eq!(r.unwrap(), outcome);
            assert_eq!(phone.done(), []);
        }
        let phone = MadeUpPhone::showing([notes()]);
        let (_, r) = try_it(&phone, tap(1), Some(&notes()), Resolution::Approved).await;
        assert_eq!(r.unwrap(), PhoneOutcome::Done);
        assert_eq!(phone.done(), [Act::Tap(195.0, 120.0)]);
    }

    #[tokio::test]
    async fn a_screen_only_seen_as_a_picture_is_never_touched() {
        let yes = |_| async { Ok(Resolution::Approved) };
        let picture = || words(&[("Account settings", 100.0), ("Delete", 700.0)]);
        let phone = MadeUpPhone::showing([picture()]);
        assert!(run(&phone, &PhoneAction::Home, None, || Ok(()), yes).await.is_err());
        // It turned into one while the card was up.
        let phone = MadeUpPhone::showing([notes(), picture()]);
        let left = PhoneAction::Swipe(Direction::Left);
        assert!(run(&phone, &left, None, || Ok(()), yes).await.is_err());
        assert_eq!(phone.done(), []);
    }

    #[tokio::test]
    async fn a_target_that_moved_or_changed_is_never_pressed() {
        let moved = screen(NOTES, &[("button", "Share", 300.0), ("text", "Milk, eggs", 200.0)]);
        let renamed = screen(NOTES, &[("button", "Delete", 100.0), ("text", "Milk, eggs", 200.0)]);
        let covered = screen(
            NOTES,
            &[
                ("button", "Share", 100.0),
                ("button", "Buy now", 110.0),
                ("text", "Milk, eggs", 200.0),
            ],
        );
        let elsewhere = screen(
            "com.example.shop",
            &[("button", "Share", 100.0), ("text", "Milk, eggs", 200.0)],
        );
        for after in [moved, renamed, covered, elsewhere] {
            // While the card was up.
            let phone = MadeUpPhone::showing([notes(), after.clone()]);
            let (asked, r) = try_it(&phone, tap(1), Some(&notes()), Resolution::Approved).await;
            assert!(asked);
            assert!(r.unwrap_err().message.contains("changed"));
            assert_eq!(phone.done(), []);
        }
        // Since the AI tool looked: no card either.
        let phone = MadeUpPhone::showing([screen(NOTES, &[("button", "Share", 300.0)])]);
        let (asked, r) = try_it(&phone, tap(1), Some(&notes()), Resolution::Approved).await;
        assert!(!asked && r.is_err() && phone.done().is_empty());
        // A number from an old look, and one that was never there.
        for (item, seen) in [(1, None), (0, Some(&notes())), (9, Some(&notes()))] {
            let phone = MadeUpPhone::showing([notes()]);
            assert!(try_it(&phone, tap(item), seen, Resolution::Approved).await.1.is_err());
            assert_eq!(phone.done(), []);
        }
    }

    #[tokio::test]
    async fn nothing_is_done_while_a_sign_in_request_is_showing() {
        let duo = screen(
            "com.duosecurity.DuoMobile",
            &[("button", "Approve", 600.0), ("button", "Deny", 700.0)],
        );
        for action in [tap(1), PhoneAction::Home, PhoneAction::Swipe(Direction::Up)] {
            // There from the start: refused, without even a card.
            let phone = MadeUpPhone::showing([duo.clone()]);
            let (asked, r) = try_it(&phone, action.clone(), Some(&duo), Resolution::Approved).await;
            assert!(!asked);
            assert!(r.unwrap_err().message.contains("Only its owner"), "{action:?}");
            assert_eq!(phone.done(), []);
        }
        // It came up while the card was waiting.
        let mut banner = notes();
        banner
            .items
            .extend(screen(NOTES, &[("button", "Duo Mobile, now, Login request", 700.0)]).items);
        let phone = MadeUpPhone::showing([notes(), banner]);
        let (asked, r) = try_it(&phone, tap(1), Some(&notes()), Resolution::Approved).await;
        assert!(asked && r.is_err());
        assert_eq!(phone.done(), []);
        // Nor can the app that answers them be opened.
        let phone = MadeUpPhone::showing([notes()]);
        let (asked, r) = try_it(&phone, open("com.duosecurity.DuoMobile"), None, Resolution::Approved).await;
        assert!(!asked && r.is_err() && phone.done().is_empty());
    }

    #[tokio::test]
    async fn a_free_action_asks_once_the_screen_isnt_free() {
        let wallet = screen("com.apple.Passbook", &[("text", "Cards", 100.0)]);
        // It's decided on the very look it's done on.
        let phone = MadeUpPhone::showing([wallet]);
        let (asked, r) = try_it(&phone, PhoneAction::Swipe(Direction::Up), None, Resolution::Declined).await;
        assert!(asked && r.unwrap() == PhoneOutcome::Declined);
        assert_eq!(phone.done(), []);
        let phone = MadeUpPhone::showing([notes()]);
        let (asked, r) = try_it(&phone, open("com.apple.calculator"), None, Resolution::Declined).await;
        assert!(!asked && r.is_ok());
        assert_eq!(phone.done(), [Act::Open("com.apple.calculator".into())]);
    }

    #[tokio::test]
    async fn switching_it_off_while_the_card_is_up_stops_it() {
        let phone = MadeUpPhone::showing([notes()]);
        let asked = std::sync::atomic::AtomicBool::new(false);
        let on = || match asked.load(std::sync::atomic::Ordering::SeqCst) {
            false => Ok(()),
            true => Err(Trouble::Says("switched off".into())),
        };
        let r = run(&phone, &tap(1), Some(&notes()), on, |_| {
            asked.store(true, std::sync::atomic::Ordering::SeqCst);
            async { Ok(Resolution::Approved) }
        })
        .await;
        assert_eq!(r.unwrap_err().message, "switched off");
        assert_eq!(phone.done(), []);
    }

    #[tokio::test]
    async fn typing_needs_a_field_with_the_cursor() {
        let typing = PhoneAction::Type { text: "milk".into() };
        let phone = MadeUpPhone::showing([notes()]);
        let (asked, r) = try_it(&phone, typing.clone(), None, Resolution::Approved).await;
        assert!(!asked && r.is_err());
        let mut s = screen(NOTES, &[("text_field", "Search", 100.0)]);
        s.items[0].focused = true;
        let phone = MadeUpPhone::showing([s]);
        let (asked, r) = try_it(&phone, typing.clone(), None, Resolution::Approved).await;
        assert!(asked && r.is_ok());
        assert_eq!(phone.done(), [Act::Type("milk".into())]);
        // The cursor went to another field, or to none that's sure, while the card was up.
        let fields = |cursors: [bool; 2]| {
            let mut s = screen(
                NOTES,
                &[("text_field", "Search", 100.0), ("text_field", "Title", 300.0)],
            );
            (s.items[0].focused, s.items[1].focused) = (cursors[0], cursors[1]);
            s
        };
        for after in [[false, true], [false, false], [true, true]] {
            let phone = MadeUpPhone::showing([fields([true, false]), fields(after)]);
            let (asked, r) = try_it(&phone, typing.clone(), None, Resolution::Approved).await;
            assert!(asked && r.unwrap_err().message.contains("changed"), "{after:?}");
            assert_eq!(phone.done(), []);
        }
    }
}
