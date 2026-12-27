//! What a pop-up says and offers ([`ToastSpec`], from the window that decides whether it shows), and what a
//! press on it does ([`ToastAction`]). Whatever comes from the phone was written by other people, so an
//! address, a code or a suggested reply is only offered if it could be one.

use serde::{Deserialize, Serialize};

/// Longest title / body / name on a pop-up (characters). tug has the full text.
pub const TITLE_MAX: usize = 120;
pub const BODY_MAX: usize = 600;
pub const NAME_MAX: usize = 40;
/// A reply address is a phone number or an email; anything longer isn't one.
const ADDRESS_MAX: usize = 64;
/// One-time codes are a handful of letters and digits.
const CODE_MAX: usize = 16;
/// At most this many suggested-reply buttons. Mirrors `MAX_REPLIES` in `src/lib/smartReplies.ts`.
const REPLIES_MAX: usize = 3;
/// Longest suggested reply (characters). Mirrors `REPLY_MAX_CHARS` in `src/lib/smartReplies.ts`.
const REPLY_TEXT_MAX: usize = 40;

/// What the frontend asks a pop-up to show and offer. It decides *whether* to toast
/// (toasts on/off, do-not-disturb, muted apps, the rate limit) and what applies to this
/// notification; this side only builds it. Mirrored in `src/types/protocol.ts`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToastSpec {
    /// The notification's row id: what every button acts on.
    pub id: i64,
    pub title: String,
    pub body: String,
    /// Who it's from, for the reply box and the "Sent to …" confirmation.
    #[serde(default)]
    pub name: String,
    /// A text from a person tug can reply to over MAP: the reply box and Send.
    #[serde(default)]
    pub reply_to: Option<String>,
    /// A text whose sender's name has several numbers: no reply box (it can't show which number
    /// it would send to) but "Open in tug", where the number is shown and can be picked.
    #[serde(default)]
    pub open: bool,
    /// A conversation: "Mark read" (read in tug, read and cleared on the phone).
    #[serde(default)]
    pub mark_read: bool,
    /// A one-time code in the notification: "Copy code".
    #[serde(default)]
    pub code: Option<String>,
    /// A missed call still on the phone with its "Dial" action: "Call back".
    #[serde(default)]
    pub call_back: bool,
    /// Clearable on the phone (never a ringing call): "Clear".
    #[serde(default)]
    pub clear: bool,
    /// Suggested replies (`src/lib/smartReplies.ts`): one button each, sent to `reply_to` exactly
    /// like a typed reply. Only shown with a reply box.
    #[serde(default)]
    pub replies: Vec<String>,
    /// The app it's from ("Messages", "WhatsApp"): all a pop-up says while previews are hidden
    /// (`share_privacy`).
    #[serde(default)]
    pub app: String,
    /// What it is, for the wording while previews are hidden. Missing means a notification, so
    /// a spec that doesn't say is hidden like one rather than shown.
    #[serde(default)]
    pub kind: ToastKind,
    /// The person asked to be told about it again.
    #[serde(default)]
    pub reminder: bool,
    /// Its code is on the clipboard already: a plain line says so.
    #[serde(default)]
    pub copied: bool,
    /// For the app's icon.
    #[serde(default)]
    pub app_id: String,
    /// It was written in a group, whose name `name` is then.
    #[serde(default)]
    pub group: Option<InGroup>,
}

/// The group a text was written in. A reply goes to all of it, on the phone's screen (`groups::send`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InGroup {
    pub id: i64,
    /// The two people on its picture.
    pub faces: Vec<String>,
    /// Who wrote this one, by first name.
    pub by: String,
    /// Pickup can find it on the phone.
    pub can: bool,
}

/// What a pop-up is about, so it can say "New message" or "Incoming call" and nothing more while
/// previews are hidden. Mirrored in `src/types/protocol.ts`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ToastKind {
    /// Anything from an app on the phone.
    #[default]
    Notification,
    /// A text or chat message from a person.
    Message,
    /// The phone is ringing.
    Call,
    /// A call that was missed.
    MissedCall,
    /// tug's own words: nothing from the phone to hide.
    Info,
    /// The iPhone's battery is low. Its own words too, like the next.
    Battery,
    /// How many there were: "While you were focused", "3 more notifications".
    Summary,
}

/// What a press does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToastAction {
    /// The body: bring tug forward at this notification.
    Open { id: i64 },
    /// The typed text goes to `to` over MAP.
    Reply { id: i64, to: String, text: String },
    /// A suggested reply goes the same way.
    Suggested { id: i64, to: String, text: String },
    /// The typed text goes to everyone in the group.
    ReplyAll { id: i64, group: i64, text: String },
    /// A text to a group that waits for the phone isn't to be sent after all.
    DontSend { message: i64 },
    /// Mark the conversation read.
    Read { id: i64 },
    /// Put the code on the clipboard.
    Copy { id: i64, code: String },
    /// Missed call: the phone's "Dial" (ANCS positive action).
    CallBack { id: i64 },
    /// Clear it on the phone (ANCS negative action).
    Clear { id: i64 },
    /// A reply that didn't go: that stored text once more.
    Retry { id: i64, message: i64 },
    /// Closed with words in its reply box: they wait in the conversation.
    Keep { id: i64, text: String },
}

impl ToastAction {
    pub fn id(&self) -> i64 {
        match self {
            Self::Open { id }
            | Self::Reply { id, .. }
            | Self::Suggested { id, .. }
            | Self::ReplyAll { id, .. }
            | Self::Read { id }
            | Self::Copy { id, .. }
            | Self::CallBack { id }
            | Self::Clear { id }
            | Self::Keep { id, .. }
            | Self::Retry { id, .. } => *id,
            Self::DontSend { .. } => 0,
        }
    }
}

impl ToastSpec {
    /// Pickup's own words, with nothing of the phone's in them.
    pub fn is_ours(&self) -> bool {
        matches!(self.kind, ToastKind::Info | ToastKind::Battery | ToastKind::Summary)
    }

    /// Who a reply goes to, if one can.
    pub fn address(&self) -> Option<&str> {
        self.reply_to.as_deref().filter(|t| valid_address(t))
    }

    /// The group a reply goes to, if one can.
    pub fn answers(&self) -> Option<i64> {
        self.group.as_ref().filter(|g| g.can).map(|g| g.id)
    }

    pub fn can_reply(&self) -> bool {
        self.address().is_some() || self.answers().is_some()
    }

    pub fn copies(&self) -> Option<&str> {
        self.code.as_deref().filter(|c| valid_code(c))
    }

    /// The suggestions it can carry: valid ones (see [`valid_reply_text`]), no repeats, at most
    /// [`REPLIES_MAX`], and none without a reply box. The frontend already sends them that way.
    pub fn suggestions(&self) -> Vec<&str> {
        let mut out: Vec<&str> = Vec::new();
        if self.address().is_none() {
            return out;
        }
        for text in self.replies.iter().map(String::as_str).filter(|t| valid_reply_text(t)) {
            if out.len() < REPLIES_MAX && !out.iter().any(|t| t.to_lowercase() == text.to_lowercase()) {
                out.push(text);
            }
        }
        out
    }
}

fn valid_address(to: &str) -> bool {
    !to.trim().is_empty() && to.chars().count() <= ADDRESS_MAX && !to.chars().any(char::is_control)
}

/// A suggested reply as `src/lib/smartReplies.ts` `cleanReplies` makes them: trimmed, not blank,
/// no control characters, at most [`REPLY_TEXT_MAX`] characters.
fn valid_reply_text(text: &str) -> bool {
    !text.is_empty()
        && text.trim() == text
        && text.chars().count() <= REPLY_TEXT_MAX
        && !text.chars().any(char::is_control)
}

fn valid_code(code: &str) -> bool {
    !code.is_empty() && code.len() <= CODE_MAX && code.chars().all(|c| c.is_ascii_alphanumeric())
}

/// At most `max` characters, ending in "…" when cut. Counts characters, not bytes, so an
/// emoji is never split.
pub fn clip(text: &str, max: usize) -> String {
    let text = text.trim();
    if text.chars().count() <= max {
        return text.to_string();
    }
    let kept: String = text.chars().take(max.saturating_sub(1)).collect();
    format!("{}…", kept.trim_end())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clips_by_character_with_an_ellipsis() {
        assert_eq!(clip("  hi  ", 5), "hi");
        assert_eq!(clip("🚗🚗🚗🚗", 3), "🚗🚗…");
        assert_eq!(clip("hello there", 7), "hello…");
    }

    #[test]
    fn bad_addresses_and_codes_are_never_offered() {
        for to in ["", "   ", "+1555\u{1}", &"9".repeat(65)] {
            let s = ToastSpec {
                reply_to: Some(to.into()),
                replies: vec!["Ok".into()],
                ..Default::default()
            };
            assert_eq!(s.address(), None, "{to:?}");
            assert!(s.suggestions().is_empty(), "no reply box, no suggestions");
        }
        for code in ["", "12 34", "a&b", &"1".repeat(17)] {
            let s = ToastSpec {
                code: Some(code.into()),
                ..Default::default()
            };
            assert_eq!(s.copies(), None, "{code:?}");
        }
    }

    #[test]
    fn bad_repeated_and_extra_suggestions_are_left_out() {
        let s = ToastSpec {
            reply_to: Some("+15550100199".into()),
            replies: ["", " Ok", "Ok", "ok", "a\nb", &"x".repeat(41), "Yes", "👍", "No"]
                .map(Into::into)
                .to_vec(),
            ..Default::default()
        };
        assert_eq!(s.suggestions(), ["Ok", "Yes", "👍"]);
    }

    #[test]
    fn the_spec_reads_the_frontends_camel_case() {
        let s: ToastSpec = serde_json::from_str(
            r#"{"id":7,"title":"Messages","body":"hi","name":"Dana Miller","replyTo":"+15550100199","markRead":true,
                "code":null,"callBack":true,"clear":true,"replies":["Ok"],"app":"Messages","kind":"message","reminder":true,"appId":"com.apple.MobileSMS"}"#,
        )
        .unwrap();
        assert_eq!(s.address(), Some("+15550100199"));
        assert!(s.mark_read && s.call_back && s.clear && s.reminder && !s.open && !s.copied);
        assert_eq!((s.kind, s.suggestions()), (ToastKind::Message, vec!["Ok"]));
    }
}
