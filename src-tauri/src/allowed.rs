//! Which of the iPhone's notifications come to this PC at all. Messages, calls and sign-in requests
//! do. Every other app stays on the phone unless it's switched on in Settings › Notifications.
//!
//! Decided once, as each notification arrives (`ble::actor::notifications`) and before anything is
//! stored, so pop-ups, the Feed, badges, search and the AI tools all follow the same rule. For an
//! app that stays on the phone, only its name is kept, so Settings can offer it.

use std::sync::LazyLock;

use fancy_regex::Regex;

use crate::ancs::{Category, NotificationAttributes};
use crate::codes;

/// The apps switched on in Settings: a JSON list of bundle ids.
pub const SETTING: &str = "ui.allowedApps";

/// Messages and calls. Calls in other apps (WhatsApp) are recognised by their category instead.
const EVERYDAY_APPS: [&str; 3] = ["com.apple.MobileSMS", "com.apple.mobilephone", "com.apple.facetime"];

/// Apps whose notifications are sign-in requests, whatever they say.
const SIGN_IN_APPS: [&str; 5] = [
    "com.duosecurity.DuoMobile",
    "com.microsoft.azureauthenticator",
    "com.okta.mobile",
    "com.authy",
    "com.lastpass.authenticator",
];

/// A request to approve a sign-in that carries no code ("Are you trying to sign in?"). A finished
/// sign-in ("New login from Chrome") isn't one: there's nothing to approve.
static SIGN_IN_REQUEST: LazyLock<Regex> = LazyLock::new(|| {
    let sign_in = r"(?:sign|log)(?:ging)?[ -]?in(?:to)?|two-factor|2fa";
    Regex::new(&format!(
        r"(?i)\b(?:approve|confirm|verify|authorize|trying to|attempting to|is it you|was it you|is this you)\b[^.!?]*\b(?:{sign_in})\b|\b(?:{sign_in})\b[^.!?]*\b(?:request|approval|attempt\?)"
    ))
    .expect("SIGN_IN_REQUEST compiles")
});

/// Whether an app's whole job is approving sign-ins.
pub fn is_sign_in_app(app_id: &str) -> bool {
    SIGN_IN_APPS.contains(&app_id)
}

/// Whether some words ask to approve a sign-in.
pub fn asks_to_sign_in(text: &str) -> bool {
    SIGN_IN_REQUEST.is_match(text).unwrap_or(false)
}

/// Why a notification comes through.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pass {
    /// A message, a call, or an app the person switched on.
    Everyday,
    /// A verification code or a request to approve a sign-in.
    SignIn,
}

/// Whether a notification comes through, and why; `None` leaves it on the phone. `chosen` is what's
/// switched on in Settings ([`chosen`]).
pub fn pass(n: &NotificationAttributes, category: Category, chosen: &[String]) -> Option<Pass> {
    if is_sign_in(n) {
        return Some(Pass::SignIn);
    }
    let call = matches!(
        category,
        Category::IncomingCall | Category::MissedCall | Category::Voicemail
    );
    (call || EVERYDAY_APPS.contains(&n.app_id.as_str()) || chosen.contains(&n.app_id)).then_some(Pass::Everyday)
}

fn is_sign_in(n: &NotificationAttributes) -> bool {
    let all = [&n.title, &n.subtitle, &n.message].map(String::as_str).join(" ");
    is_sign_in_app(&n.app_id)
        || codes::code_in(&n.title, &n.subtitle, &n.message).is_some()
        // Friends ask "are you trying to log in?" too: in Messages only a code counts.
        || (n.app_id != EVERYDAY_APPS[0] && asks_to_sign_in(&all))
}

/// Whether an app is a choice in Settings, or comes through whatever is chosen.
pub fn optional(app_id: &str) -> bool {
    !EVERYDAY_APPS.contains(&app_id) && !SIGN_IN_APPS.contains(&app_id)
}

/// The apps switched on in Settings. Unreadable means none, so a damaged setting never opens the gate.
pub fn chosen(stored: Option<&str>) -> Vec<String> {
    stored.and_then(|s| serde_json::from_str(s).ok()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(app_id: &str, title: &str, message: &str) -> NotificationAttributes {
        NotificationAttributes {
            app_id: app_id.into(),
            title: title.into(),
            message: message.into(),
            ..Default::default()
        }
    }

    fn passes(app_id: &str, title: &str, message: &str) -> Option<Pass> {
        pass(&note(app_id, title, message), Category::Other, &[])
    }

    #[test]
    fn settings_only_offers_apps_that_are_a_choice() {
        assert!(optional("com.google.Gmail"));
        assert!(!optional("com.apple.MobileSMS"));
        assert!(!optional("com.duosecurity.DuoMobile"));
    }

    #[test]
    fn messages_and_calls_come_through() {
        assert_eq!(passes("com.apple.MobileSMS", "Zoe", "omw"), Some(Pass::Everyday));
        assert_eq!(
            passes("com.apple.mobilephone", "Mum", "Missed Call"),
            Some(Pass::Everyday)
        );
        assert_eq!(
            passes("com.apple.facetime", "Mum", "FaceTime Video"),
            Some(Pass::Everyday)
        );
        for call in [Category::IncomingCall, Category::MissedCall, Category::Voicemail] {
            let n = note("net.whatsapp.WhatsApp", "Mum", "Voice call");
            assert_eq!(pass(&n, call, &[]), Some(Pass::Everyday), "{call:?} in another app");
        }
    }

    #[test]
    fn every_other_app_stays_on_the_phone() {
        for (app, title, message) in [
            ("com.burbn.instagram", "zoe", "liked your photo"),
            ("com.google.Gmail", "Netlify", "Deploy succeeded"),
            ("com.dominos.iphone", "Tonight only", "2 large pizzas for $14.99"),
            ("net.whatsapp.WhatsApp", "Zoe", "omw"),
            ("com.linkedin.LinkedIn", "Jobs", "New login options for recruiters"),
            (
                "com.github.stormbreaker.prod",
                "octo/repo",
                "Fix the login page (#4821)",
            ),
        ] {
            assert_eq!(passes(app, title, message), None, "{app}: {message}");
        }
    }

    #[test]
    fn an_app_switched_on_comes_through() {
        let on = chosen(Some(r#"["com.google.Gmail"]"#));
        let n = note("com.google.Gmail", "Netlify", "Deploy succeeded");
        assert_eq!(pass(&n, Category::Email, &on), Some(Pass::Everyday));
        let other = note("com.burbn.instagram", "zoe", "liked your photo");
        assert_eq!(pass(&other, Category::Social, &on), None);
    }

    #[test]
    fn sign_ins_come_through_from_any_app() {
        for (app, title, message) in [
            ("com.apple.MobileSMS", "72975", "Your Acme verification code is 731904."),
            (
                "com.google.Gmail",
                "Cloudflare",
                "Your Cloudflare login code is 482 913",
            ),
            ("com.example.bank", "Verification code", "482913"),
            ("com.duosecurity.DuoMobile", "Duo Mobile", "Verify your identity"),
            ("com.google.GoogleMobile", "Google", "Are you trying to sign in?"),
            (
                "com.github.stormbreaker.prod",
                "GitHub",
                "Two-factor authentication request",
            ),
            ("com.example.idp", "Acme", "Approve sign-in from Newark, NJ"),
        ] {
            assert_eq!(passes(app, title, message), Some(Pass::SignIn), "{app}: {message}");
        }
    }

    #[test]
    fn a_friend_talking_about_signing_in_is_just_a_text() {
        assert_eq!(
            passes("com.apple.MobileSMS", "Zoe", "are you trying to log in to netflix?"),
            Some(Pass::Everyday)
        );
    }

    #[test]
    fn a_missing_or_damaged_setting_allows_nothing_extra() {
        for stored in [None, Some(""), Some("{"), Some(r#"{"a":1}"#)] {
            assert!(chosen(stored).is_empty(), "{stored:?}");
        }
    }
}
