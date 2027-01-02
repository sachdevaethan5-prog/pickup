//! What each bridge call does, over tug's own history, phone link and Tugboat. Arguments have
//! already been checked (`Call::validate`), the switch and rate limit too (`mod.rs`).

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::Manager;
use tug_bridge::protocol::{
    BridgeError, ClientInfo, CodeResult, Conversation, ConversationInfo, ConversationPhoto, ConversationText,
    ErrorCode, HitKind, MediaAction, MessageHit, NowPlayingInfo, Permission, PhoneActResult, PhoneAction, PhoneItem,
    PhoneOutcome, PhoneScreenResult, PhoneStatus, PhoneStepState, Request, StatusResult, StdinFile, MAX_LABEL_CHARS,
};
use tug_bridge::server::ProgressSink;
use tug_bridge::time::iso_utc;

use super::recipient::{contact_names, resolve, Recipient};
use super::stretch::{stopped_at, stretch};
use super::{dev_apps, files, outgoing, phone_model, DevTools};
use crate::ams::{PlaybackState, RemoteCommand};
use crate::backup::clock::LocalZone;
use crate::backup::import::phone_time;
use crate::ble::Command;
use crate::codes;
use crate::map::address::normalize;
use crate::messages::{Contact, Direction, StoredMessage};
use crate::phone_link::engine::Picture;
use crate::phone_link::screen::Screen;
use crate::phone_link::waiting::{self, Patient};
use crate::phone_link::{is_plain_number, messages, steps, without_codes, Phone, Trouble};
use crate::state::{now_ms, ConnectionState};
use crate::store::{Store, StoredNotification};

/// Codes older than this aren't handed out (the Feed's Ctrl+Shift+C uses the same window).
const CODE_MAX_AGE_MS: i64 = crate::code_fill::MAX_AGE_MS;
/// How much recent history the code and developer-notification tools look through.
const SCAN: u32 = 500;
/// How many conversations the conversation tools look through.
const CONVERSATIONS: u32 = 2_000;
const NO_PICTURE: &str = "The picture is left out: \"Verification codes\" is switched off in Pickup, and this PC couldn't check the picture for codes (Windows' text recognition may be missing). The list is complete.";
const MEDIA_TIMEOUT: Duration = Duration::from_secs(10);

fn internal(e: impl std::fmt::Display) -> BridgeError {
    log::warn!("devtools: {e}");
    BridgeError::new(ErrorCode::Internal, "Something went wrong in Pickup. Try again.")
}

fn json<T: Serialize>(v: T) -> Result<serde_json::Value, BridgeError> {
    serde_json::to_value(v).map_err(internal)
}

fn notification_app(n: &StoredNotification) -> String {
    n.app_name.clone().unwrap_or_else(|| n.app_id.clone())
}

/// A notification's text the way the Feed reads it: subtitle and message.
fn notification_text(n: &StoredNotification) -> String {
    match (n.subtitle.trim(), n.message.trim()) {
        ("", m) => m.to_string(),
        (s, "") => s.to_string(),
        (s, m) => format!("{s} — {m}"),
    }
}

fn message_from(m: &StoredMessage) -> String {
    match m.direction {
        Direction::Out => "You".into(),
        Direction::In => m.contact_name.clone().unwrap_or_else(|| m.address.clone()),
    }
}

/// That, and the group it was in: "Robin in Bakery crew".
fn message_from_where(m: &StoredMessage) -> String {
    match &m.group_name {
        Some(group) => format!("{} in {group}", message_from(m)),
        None => message_from(m),
    }
}

/// What texts and notifications say on their way to an AI tool. Every tool that reads them on this PC
/// goes through here, which takes the one-time codes out while Verification codes is off.
#[derive(Clone, Copy)]
struct Words<'a> {
    store: &'a Store,
    codes: bool,
}

impl Words<'_> {
    fn text(&self, m: &StoredMessage) -> String {
        self.clean(&m.body, "", || self.store.texts_beside(m))
    }

    /// The title, and the text the way the Feed reads it.
    fn note(&self, n: &StoredNotification) -> (String, String) {
        let text = notification_text(n);
        // In Messages the title is who it's from, which can be a number as short as a code.
        let title = match n.app_id.as_str() {
            "com.apple.MobileSMS" => n.title.clone(),
            _ => self.clean(&n.title, &text, || Ok(String::new())),
        };
        let text = self.clean(&text, &n.title, || self.store.notes_beside(n));
        // The number can be far from its word: "Your code" in the subject, the number in the mail.
        match codes::code_in(&n.title, &n.subtitle, &n.message) {
            Some(c) if !self.codes => (
                title.replace(&c.shown, codes::HIDDEN),
                text.replace(&c.shown, codes::HIDDEN),
            ),
            _ => (title, text),
        }
    }

    fn clean(&self, said: &str, with: &str, beside: impl Fn() -> rusqlite::Result<String>) -> String {
        if self.codes {
            return said.into();
        }
        // Only a short one can be just the code, with "Your code is:" in the one before.
        let short = said.chars().count() <= 16 && said.contains(|c: char| c.is_ascii_digit());
        let beside = match short.then(beside) {
            Some(Err(_)) => return codes::HIDDEN.into(),
            Some(Ok(b)) => b,
            None => String::new(),
        };
        codes::hide_codes(said, &format!("{with} {beside}")).unwrap_or_else(|| said.into())
    }
}

/// Whether finding this gives a hidden code away: asking for "code 4", "code 48" and so on would
/// tell it digit by digit.
fn gives_away(query: &str, h: &MessageHit) -> bool {
    let shown = format!("{} {} {}", h.from, h.app, h.text).to_lowercase();
    let words = query.split(|c: char| !c.is_alphanumeric());
    let mut numbers = words.filter(|w| w.contains(char::is_numeric));
    shown.contains(codes::HIDDEN) && numbers.any(|w| !shown.contains(&w.to_lowercase()))
}

fn message_hit(m: &StoredMessage, words: Words) -> (i64, MessageHit) {
    (
        m.received_at,
        MessageHit {
            kind: HitKind::Text,
            from: message_from_where(m),
            app: "Messages".into(),
            time: iso_utc(m.received_at),
            text: words.text(m),
        },
    )
}

fn notification_hit(n: &StoredNotification, words: Words) -> (i64, MessageHit) {
    let (from, text) = words.note(n);
    (
        n.received_at,
        MessageHit {
            kind: HitKind::Notification,
            from,
            app: notification_app(n),
            time: iso_utc(n.received_at),
            text,
        },
    )
}

pub(super) async fn run(
    dt: &DevTools,
    client: &ClientInfo,
    request: Request,
    progress: &ProgressSink,
) -> Result<serde_json::Value, BridgeError> {
    let codes = dt.permissions()[&Permission::Codes];
    match request {
        Request::LatestCode { copy } => latest_code(dt, copy).await,
        Request::AuthenticatorCode { account } => {
            let auth = dt.app.state::<std::sync::Arc<crate::authenticator::Authenticator>>();
            let (auth, asker) = (auth.inner().clone(), client.asker());
            let done = tokio::task::spawn_blocking(move || auth.for_tool(account.as_deref(), asker)).await;
            json(done.map_err(internal)??)
        }
        Request::Search { query, limit, since_ms } => {
            on_store(dt, move |store, live| {
                search(Words { store, codes }, live, &query, limit, since_ms)
            })
            .await
        }
        Request::Conversations { limit, since_ms } => {
            on_store(dt, move |store, _| {
                conversations(Words { store, codes }, limit as usize, since_ms)
            })
            .await
        }
        Request::Conversation { with, limit, since_ms } => {
            on_store(dt, move |store, _| {
                conversation(Words { store, codes }, &with, limit, since_ms)
            })
            .await
        }
        Request::ConversationOnPhone {
            with,
            limit,
            since_ms,
            photos,
        } => conversation_on_phone(dt, with, limit as usize, since_ms, photos).await,
        Request::DevNotifications { since_ms, limit } => {
            on_store(dt, move |store, live| {
                dev_notifications(Words { store, codes }, live, since_ms, limit)
            })
            .await
        }
        Request::ListFiles { limit, since_ms } => {
            let folder = tugboat_folder(dt)?;
            let list = tokio::task::spawn_blocking(move || files::list(&folder, limit as usize, since_ms))
                .await
                .map_err(internal)?;
            json(list)
        }
        Request::GetFile { name } => {
            let folder = tugboat_folder(dt)?;
            let got = tokio::task::spawn_blocking(move || files::read(&folder, &name))
                .await
                .map_err(internal)?;
            json(got.map_err(|e| BridgeError::new(ErrorCode::NotFound, e))?)
        }
        Request::PhoneStatus => json(phone_status(dt)),
        Request::PhoneScreen { picture } => phone_screen(dt, picture).await,
        Request::PhoneApps { query } => {
            // It would get in between the presses of an answer to a sign-in.
            dt.may_use_phone(Permission::PhoneScreen)?;
            json(dt.phone.apps(query.as_deref()).await?)
        }
        Request::PhoneAct { steps, picture } => phone_act(dt, client, &steps, picture, progress).await,
        Request::Contacts { limit } => on_store(dt, move |store, _| contacts(store, limit as usize)).await,
        Request::Media(action) => media(dt, action).await,
        Request::SendText {
            to,
            message,
            progress: _,
        } => send_text(dt, client, &to, message, progress).await,
        Request::OfferFiles {
            paths,
            stdin,
            hold_secs,
            no_wait,
            progress: _,
        } => offer_files(dt, client, paths, stdin, hold_secs, no_wait, progress).await,
        // The phone's state only with the Phone status switch on, as for `phone_status`.
        Request::Status => {
            let permissions = dt.permissions();
            let status = StatusResult::new(dt.app.package_info().version.to_string(), permissions, || {
                phone_status(dt)
            });
            json(status)
        }
    }
}

/// Where the time of one call went, for the log. Never what was asked for or seen. `owner` is how long
/// it waited for them.
async fn log_times(dt: &DevTools, what: &str, began: Instant, owner: Duration) {
    let spent = dt.phone.spent().await.of(began.elapsed(), owner);
    log::info!("phone screen: {what}: {spent}");
}

async fn phone_screen(dt: &DevTools, picture: bool) -> Result<serde_json::Value, BridgeError> {
    let _ = dt.phone.spent().await;
    let began = Instant::now();
    let seen = look_while_free(&dt.phone, picture, || dt.may_use_phone(Permission::PhoneScreen)).await;
    log_times(dt, "phone_screen", began, Duration::ZERO).await;
    let (seen, picture) = seen?;
    // What's remembered is the screen itself, to act on it.
    let screen = dt.phone.remember(seen.clone());
    json(screen_result(screen, seen, picture, dt.permissions()[&Permission::Codes]).await)
}

/// Not while the owner is answering a sign-in: it would show that request, and get in between its
/// presses. One can also come in while it's looking.
async fn look_while_free(
    phone: &impl Phone,
    picture: bool,
    may: impl Fn() -> Result<(), Trouble>,
) -> Result<(Screen, Option<Picture>), Trouble> {
    may()?;
    let seen = phone.look(picture).await?;
    may()?;
    Ok(seen)
}

/// What's handed over of a screen: with the one-time codes on it, or without.
async fn screen_result(screen: u64, mut shown: Screen, picture: Option<Picture>, codes: bool) -> PhoneScreenResult {
    let had = picture.is_some();
    let mime = picture.as_ref().map_or_else(|| "image/jpeg".into(), |p| p.mime.clone());
    let picture = match picture {
        Some(p) if !codes => without_codes(&mut shown, p).await,
        None if !codes => {
            shown.hide_codes();
            None
        }
        picture => picture,
    };
    let front = shown.front().and_then(|a| a.name.clone().or_else(|| a.id.clone()));
    let items = shown.items.iter().zip(1..).map(|(i, item)| PhoneItem {
        item,
        kind: i.kind.clone(),
        label: i.label.chars().take(MAX_LABEL_CHARS).collect(),
        value: i.value.as_ref().map(|v| v.chars().take(MAX_LABEL_CHARS).collect()),
    });
    PhoneScreenResult {
        screen,
        items: items.collect(),
        app: front,
        note: (had && picture.is_none()).then(|| NO_PICTURE.into()),
        image_base64: picture.map(|p| p.base64),
        mime,
    }
}

/// One thing on the phone, or several. What needs a click, and what's refused, is `phone_link::gate`'s
/// to say.
async fn phone_act(
    dt: &DevTools,
    client: &ClientInfo,
    asked: &[PhoneAction],
    picture: bool,
    progress: &ProgressSink,
) -> Result<serde_json::Value, BridgeError> {
    let on = dt.permissions();
    let reads = asked.iter().any(|a| matches!(a, PhoneAction::Read { .. }));
    if reads && !on[&Permission::PhoneScreen] {
        let why = "\"See your phone's screen\" is switched off in Pickup, and reading needs it.";
        return Err(BridgeError::new(ErrorCode::ToolOff, why));
    }
    let seen = match asked.first() {
        Some(PhoneAction::Tap { screen, .. }) => dt.phone.shown(*screen),
        _ => None,
    };
    let codes = on[&Permission::Codes];
    let free = on[&Permission::PhoneNoAsk];
    let may = || {
        dt.may_use_phone(Permission::PhoneUse)?;
        if free {
            dt.may_use_phone(Permission::PhoneNoAsk)?;
        }
        if reads {
            dt.may_use_phone(Permission::PhoneScreen)?;
        }
        Ok(())
    };
    // Milliseconds a card was up.
    let up = AtomicU64::new(0);
    let ask = |ask, shot| {
        let since = Instant::now();
        let up = &up;
        async move {
            let answer = dt.ask(client, ask, Some(shot), progress).await;
            up.fetch_add(since.elapsed().as_millis() as u64, Ordering::Relaxed);
            answer
        }
    };
    let _ = dt.phone.spent().await;
    let began = Instant::now();
    let phone = Patient::new(&dt.phone, may, waiting::owner(&dt.app, &["main"]));
    let ran = steps::run(&phone, asked, seen.as_deref(), !codes, free, may, ask).await;
    let answer = match ran {
        Ok(ran) => {
            let sees = on[&Permission::PhoneScreen].then_some(|| dt.may_use_phone(Permission::PhoneScreen));
            Ok(with_the_screen(&phone, ran, sees, picture, |s| dt.phone.remember(s), codes).await)
        }
        Err(e) => Err(e),
    };
    let owner = phone.waited() + Duration::from_millis(up.load(Ordering::Relaxed));
    log_times(dt, &format!("phone_act, {} steps", asked.len()), began, owner).await;
    dt.phone.done();
    json(answer?)
}

/// What was done, with the phone's screen as it is after it, by the same rules as `phone_screen`.
/// `sees` asks whether it may be shown, and is `None` when the switch for that is off. An app that was
/// opened last can still want its owner first.
async fn with_the_screen(
    phone: &impl Phone,
    ran: steps::Ran,
    sees: Option<impl Fn() -> Result<(), Trouble>>,
    picture: bool,
    remember: impl FnOnce(Screen) -> u64,
    codes: bool,
) -> PhoneActResult {
    let mut r = PhoneActResult {
        outcome: ran.outcome,
        detail: ran.detail,
        steps: ran.steps,
        read: ran.read,
        now: None,
    };
    let look = match (&sees, ran.look) {
        (Some(may), true) => Some(look_while_free(phone, picture, may).await),
        _ => None,
    };
    // Switched off, or somebody is signing in by now: then nothing it read leaves either.
    if !sees.is_some_and(|may| may().is_ok()) {
        r.read.clear();
    }
    let said = match look {
        Some(Ok((seen, picture))) => {
            let screen = remember(seen.clone());
            r.now = Some(screen_result(screen, seen, picture, codes).await);
            "This is the screen now.".to_string()
        }
        Some(Err(t @ Trouble::AppLocked(_))) => {
            // So it isn't open.
            if r.outcome == PhoneOutcome::Done {
                r.outcome = PhoneOutcome::Stopped;
                r.steps
                    .iter_mut()
                    .rev()
                    .take(1)
                    .for_each(|s| s.state = PhoneStepState::Stopped);
            }
            t.to_string()
        }
        Some(Err(t)) => format!("The screen after it couldn't be shown: {t}"),
        _ if r.outcome == PhoneOutcome::Done => "Look at the screen again to see what it did.".into(),
        _ => String::new(),
    };
    r.detail = format!("{} {said}", r.detail).trim().into();
    r
}

/// SQLite reads run off the async threads, so a slow disk never holds up tug's runtime.
async fn on_store<T: Send + 'static>(
    dt: &DevTools,
    f: impl FnOnce(&Store, Option<&str>) -> Result<T, BridgeError> + Send + 'static,
) -> Result<T, BridgeError> {
    let store = dt.shared.store.clone();
    let live = dt.shared.live_session();
    tokio::task::spawn_blocking(move || f(&store, live.as_deref()))
        .await
        .map_err(internal)?
}

/// Addresses with texts, newest first (as `resolve` and `contact_names` take them).
fn recent_addresses(store: &Store) -> Result<Vec<String>, BridgeError> {
    let mut recent: Vec<String> = Vec::new();
    for m in store.recent_messages(SCAN).map_err(internal)?.iter().rev() {
        if !recent.contains(&m.address) {
            recent.push(m.address.clone());
        }
    }
    Ok(recent)
}

/// `list_contacts`: the names to pick who to text from.
fn contacts(store: &Store, limit: usize) -> Result<serde_json::Value, BridgeError> {
    let contacts = store.contacts().map_err(internal)?;
    json(contact_names(&contacts, &recent_addresses(store)?, limit))
}

/// The newest code since since: (received at, code, from, app).
type Found = (i64, String, String, String);

fn newest_code(store: &Store, live: Option<&str>, since: i64) -> Result<Option<Found>, BridgeError> {
    let notifications = store.recent(SCAN, None, live).map_err(internal)?;
    let messages = store.recent_messages(SCAN).map_err(internal)?;
    // The same choice as the type-the-code shortcut (`code_fill::newest`): newest code wins.
    let items = notifications
        .iter()
        .map(|n| {
            let parts = [&*n.title, &n.subtitle, &n.message];
            (n.received_at, parts, (n.title.clone(), notification_app(n)))
        })
        .chain(messages.iter().filter(|m| m.direction == Direction::In).map(|m| {
            (
                m.received_at,
                ["", "", &*m.body],
                (message_from(m), "Messages".to_string()),
            )
        }));
    Ok(crate::code_fill::newest(items, since).map(|(at, code, (from, app))| (at, code, from, app)))
}

async fn latest_code(dt: &DevTools, copy: bool) -> Result<serde_json::Value, BridgeError> {
    let now = now_ms();
    let since = now - CODE_MAX_AGE_MS;
    let best = on_store(dt, move |store, live| newest_code(store, live, since)).await?;
    let Some((at, code, from, app)) = best else {
        return Err(BridgeError::new(
            ErrorCode::NotFound,
            "No verification code in the last 10 minutes.",
        ));
    };
    let copied = if copy {
        let (tx, rx) = tokio::sync::oneshot::channel();
        let c = code.clone();
        // The WinRT clipboard wants the main thread. Kept out of clipboard history and sync.
        dt.app
            .run_on_main_thread(move || {
                let _ = tx.send(crate::clipboard::set_text_private(&c));
            })
            .map_err(internal)?;
        matches!(tokio::time::timeout(Duration::from_secs(5), rx).await, Ok(Ok(Ok(()))))
    } else {
        false
    };
    json(CodeResult {
        code,
        from,
        app,
        received_at: iso_utc(at),
        age_seconds: ((now - at) / 1000).max(0),
        copied,
    })
}

fn search(
    words: Words,
    live: Option<&str>,
    query: &str,
    limit: u32,
    since_ms: Option<i64>,
) -> Result<serde_json::Value, BridgeError> {
    let since = since_ms.unwrap_or(i64::MIN);
    let mut hits: Vec<(i64, MessageHit)> = words
        .store
        .search_messages(query, limit)
        .map_err(internal)?
        .iter()
        .filter(|m| m.received_at >= since)
        .map(|m| message_hit(m, words))
        .collect();
    hits.extend(
        words
            .store
            .search(query, limit, live)
            .map_err(internal)?
            .iter()
            .filter(|n| n.received_at >= since)
            .map(|n| notification_hit(n, words)),
    );
    hits.retain(|(_, h)| !gives_away(query, h));
    hits.sort_by_key(|h| std::cmp::Reverse(h.0));
    hits.truncate(limit as usize);
    json(hits.into_iter().map(|(_, h)| h).collect::<Vec<_>>())
}

/// Who a conversation is with: one contact's numbers and emails are one conversation, and so is a
/// group, whoever wrote.
fn conversation_name(m: &StoredMessage) -> &str {
    let name = m.group_name.as_ref().or(m.contact_name.as_ref());
    name.unwrap_or(&m.address)
}

/// What tells conversations apart: a group can be called like a person.
fn conversation_key(m: &StoredMessage) -> (Option<i64>, &str) {
    (m.group_id, if m.group_id.is_some() { "" } else { conversation_name(m) })
}

/// What a text says, with its photos and files named: they stay in Pickup.
fn conversation_text(m: &StoredMessage, words: Words) -> String {
    if m.unsent {
        return "[unsent]".into();
    }
    let files = m.attachments.iter().map(|a| format!("[{}]", a.kind));
    std::iter::once(words.text(m).trim().to_string())
        .filter(|body| !body.is_empty())
        .chain(files)
        .collect::<Vec<_>>()
        .join(" ")
}

/// `list_conversations`: the latest text of each, latest first.
fn conversations(words: Words, limit: usize, since_ms: Option<i64>) -> Result<serde_json::Value, BridgeError> {
    let since = since_ms.unwrap_or(i64::MIN);
    let mut seen = HashSet::new();
    let heads = words.store.conversation_heads(CONVERSATIONS).map_err(internal)?;
    json(
        heads
            .iter()
            .filter(|m| m.received_at >= since && seen.insert(conversation_key(m)))
            .take(limit)
            .map(|m| ConversationInfo {
                with: conversation_name(m).to_string(),
                time: iso_utc(m.received_at),
                from: message_from(m),
                text: conversation_text(m, words),
            })
            .collect::<Vec<_>>(),
    )
}

/// `read_conversation`: the newest `limit` texts with one person, oldest first, as far back as
/// `stretch` says.
fn conversation(words: Words, with: &str, limit: u32, since_ms: Option<i64>) -> Result<serde_json::Value, BridgeError> {
    let heads = words.store.conversation_heads(CONVERSATIONS).map_err(internal)?;
    let none = || BridgeError::new(ErrorCode::NotFound, format!("Pickup has no texts with \"{with}\"."));
    let several = |names: Vec<String>| {
        let names = names.join(", ");
        BridgeError::new(
            ErrorCode::Invalid,
            format!("More than one conversation matches \"{with}\": {names}. Say which one."),
        )
    };
    // Whoever wrote last in a group has nothing to do with who it's found by.
    let person = heads
        .iter()
        .find(|m| m.group_id.is_none() && m.address.eq_ignore_ascii_case(with));
    let (name, address, group) = match person {
        Some(m) => (conversation_name(m).to_string(), m.address.clone(), None),
        None => {
            // Only people there are texts with, so a namesake without any is never in the way.
            let people: Vec<Contact> = heads
                .iter()
                .map(|m| Contact {
                    address: m.group_id.map_or_else(|| m.address.clone(), |_| String::new()),
                    name: conversation_name(m).to_string(),
                })
                .collect();
            let (name, address) = match resolve(with, &people, &[]) {
                Recipient::One { name, address, .. } => (name, address),
                Recipient::Several(names) => return Err(several(names)),
                Recipient::NoMatch => return Err(none()),
            };
            // The same name twice is a group and somebody else, or two groups.
            let alike = heads
                .iter()
                .filter(|m| conversation_name(m).eq_ignore_ascii_case(&name));
            let alike: HashSet<_> = alike.map(conversation_key).collect();
            if alike.len() > 1 {
                return Err(several(vec![name; alike.len()]));
            }
            let group = alike.into_iter().next().and_then(|(group, _)| group);
            (name, address, group)
        }
    };
    // One more than asked for, to tell whether older ones were left out.
    let texts = match group {
        Some(group) => words.store.group_messages(group, limit + 1),
        None => {
            let addresses: Vec<String> = heads
                .iter()
                .filter(|m| m.group_id.is_none() && (m.address == address || conversation_name(m) == name))
                .map(|m| m.address.clone())
                .collect();
            if addresses.is_empty() {
                return Err(none());
            }
            words.store.conversation_messages(&addresses, limit + 1)
        }
    }
    .map_err(internal)?;
    let times: Vec<_> = texts.iter().map(|m| Some(m.received_at)).collect();
    let (from, stop) = stretch(&times, since_ms, limit as usize);
    json(Conversation {
        with: name,
        stopped_at: stopped_at(stop),
        photos: Vec::new(),
        photos_left_out: None,
        texts: texts[from..]
            .iter()
            .map(|m| ConversationText {
                from: message_from(m),
                time: iso_utc(m.received_at),
                text: conversation_text(m, words),
                reply_to: None,
            })
            .collect(),
    })
}

/// The number to open the conversation with this person by: the one they wrote from last, or else one
/// from the contacts. A group and someone with only an email have none.
fn number_of(with: &str, heads: &[StoredMessage], contacts: &[Contact]) -> Option<String> {
    let number = |address: &str| Some(normalize(address)).filter(|n| is_plain_number(n));
    let written = heads.iter().map(|m| (conversation_name(m), m.address.as_str()));
    let saved = contacts.iter().map(|c| (c.name.as_str(), c.address.as_str()));
    let mut named = written
        .chain(saved)
        .filter(|(name, _)| name.trim().eq_ignore_ascii_case(with.trim()));
    number(with).or_else(|| named.find_map(|(_, address)| number(address)))
}

/// How many of the newest texts with someone help to tell the days on the phone's screen.
const KNOWN: u32 = 100;

/// `read_conversation_on_phone`: the same from Messages on the phone itself, with both sides.
async fn conversation_on_phone(
    dt: &DevTools,
    with: String,
    limit: usize,
    since: Option<i64>,
    photos: bool,
) -> Result<serde_json::Value, BridgeError> {
    let (contacts, heads) = on_store(dt, |store, _| {
        let heads = store.conversation_heads(CONVERSATIONS).map_err(internal)?;
        Ok((store.contacts().map_err(internal)?, heads))
    })
    .await?;
    // Whoever wrote last in a group is not who the group is with.
    let (groups, heads): (Vec<_>, Vec<_>) = heads.into_iter().partition(|m| m.group_id.is_some());
    let is = |m: &&StoredMessage| conversation_name(m).trim().eq_ignore_ascii_case(with.trim());
    let group = groups.iter().find(is).and_then(|m| m.group_id);
    let typed = Some(normalize(&with)).filter(|n| is_plain_number(n));
    // The name as the phone has it. A group isn't in the contacts, and Messages knows it by its own.
    let with = match resolve(&with, &contacts, &[]) {
        Recipient::One { name, loose: false, .. } => name,
        Recipient::Several(names) if group.is_none() => {
            let names = names.join(", ");
            let why = format!("More than one contact matches \"{with}\": {names}. Say which one.");
            return Err(BridgeError::new(ErrorCode::Invalid, why));
        }
        _ => with,
    };
    let now = now_ms();
    let zone = LocalZone::System.resolver();
    let theirs = |m: &&StoredMessage| {
        conversation_name(m).trim().eq_ignore_ascii_case(with.trim())
            || typed.as_ref().is_some_and(|n| normalize(&m.address) == *n)
    };
    let addresses: Vec<String> = heads.iter().filter(theirs).map(|m| m.address.clone()).collect();
    let known = on_store(dt, move |store, _| {
        match group {
            Some(group) => store.group_messages(group, KNOWN),
            None => store.conversation_messages(&addresses, KNOWN),
        }
        .map_err(internal)
    })
    .await?;
    let came = |m: &StoredMessage| phone_time(m.sent_at.as_deref(), zone).unwrap_or(m.received_at);
    let asked = messages::Asked {
        known: known
            .into_iter()
            .map(|m| (messages::local(came(&m), zone), m.body))
            .collect(),
        number: typed.or_else(|| number_of(&with, &heads, &contacts)),
        shared: has_more_numbers(&with, &heads, &contacts),
        with,
        since,
        limit,
        people: contacts.into_iter().map(|c| c.name).collect(),
        now,
        zone,
        photos,
    };
    let on = |p| dt.is_enabled() && dt.permissions()[&p];
    let may = |p| dt.may_use_phone(p);
    let hold = dt.phone.hold();
    let _ = dt.phone.spent().await;
    let began = Instant::now();
    let phone = Patient::new(
        &dt.phone,
        || READING.into_iter().try_for_each(may),
        waiting::owner(&dt.app, &["main"]),
    );
    let read = read_while_on(&phone, &asked, on, may).await;
    log_times(dt, "read_conversation_on_phone", began, phone.waited()).await;
    drop(hold);
    let read = read?;
    // Names above the texts are only in a group. Texts of its that were filed under one person move.
    if let Ok(c) = &read {
        let others = c.texts.iter().any(|t| {
            let known = asked
                .people
                .iter()
                .any(|p| crate::store::name_key(p) == crate::store::name_key(&t.from));
            known && !t.from.eq_ignore_ascii_case(&c.with)
        });
        let person = asked
            .people
            .iter()
            .any(|p| crate::store::name_key(p) == crate::store::name_key(&c.with));
        if others && !person && asked.number.is_none() {
            match crate::groups::from_screen(&dt.shared.store, group, c, zone) {
                Ok((_, moved)) => crate::groups::tell(&dt.shared, moved),
                Err(e) => log::warn!("groups: couldn't take in what the phone showed: {e}"),
            }
        }
    }
    let read = match read {
        Ok(c) if !dt.permissions()[&Permission::Codes] => Ok(hide_codes_in(c).await),
        read => read,
    };
    json(read.map_err(|t| {
        let mut e = BridgeError::from(t);
        e.message += " read_conversation still has the texts Pickup received, without the ones sent from the phone.";
        e
    })?)
}

/// The switches reading a conversation on the phone needs.
const READING: [Permission; 2] = [Permission::PhoneScreen, Permission::Search];

/// Reading stops at the next step once either switch it needs is off. Then nothing leaves, not even
/// what it had, which is the outer error.
async fn read_while_on(
    phone: &impl Phone,
    asked: &messages::Asked,
    on: impl Fn(Permission) -> bool,
    may: impl Fn(Permission) -> Result<(), Trouble> + Send + Sync,
) -> Result<Result<Conversation, Trouble>, Trouble> {
    let read = messages::read(phone, asked, || READING.into_iter().try_for_each(&may)).await;
    READING.into_iter().filter(|p| !on(*p)).try_for_each(&may)?;
    Ok(read)
}

/// Whether that very name has several numbers. They can be one person's or two people's.
fn has_more_numbers(with: &str, heads: &[StoredMessage], contacts: &[Contact]) -> bool {
    let key = crate::store::name_key;
    let written = heads.iter().map(|m| (conversation_name(m), m.address.as_str()));
    let saved = contacts.iter().map(|c| (c.name.as_str(), c.address.as_str()));
    let named = written.chain(saved).filter(|(name, _)| key(name) == key(with));
    // "+44 7700 900123" and "07700 900123" are one.
    let numbers: HashSet<String> = named
        .map(|(_, address)| normalize(address))
        .filter(|n| is_plain_number(n))
        .map(|n| crate::store::match_key(&n).unwrap_or(n))
        .collect();
    numbers.len() > 1
}

/// A conversation without the one-time codes in it, in words and on photos. A photo that can't be
/// checked is left out.
async fn hide_codes_in(mut c: Conversation) -> Conversation {
    let said: Vec<String> = c.texts.iter().map(|t| t.text.clone()).collect();
    let all = said.join(" ");
    for (i, t) in c.texts.iter_mut().enumerate() {
        // "Your code is:" can be the text before it, or the one after.
        let beside = [i.checked_sub(1), Some(i + 1)].map(|n| n.and_then(|n| said.get(n)).map_or("", |s| s));
        if let Some(hidden) = codes::hide_codes(&t.text, &beside.join(" ")) {
            t.text = hidden;
        }
        // There's no telling what a quoted one was beside.
        if let Some(hidden) = t.reply_to.as_ref().and_then(|q| codes::hide_codes(q, &all)) {
            t.reply_to = Some(hidden);
        }
    }
    let mut photos = Vec::new();
    for p in std::mem::take(&mut c.photos) {
        let picture = Picture {
            base64: p.image_base64,
            mime: p.mime,
        };
        match without_codes(&mut Screen::default(), picture).await {
            Some(picture) => photos.push(ConversationPhoto {
                name: p.name,
                image_base64: picture.base64,
                mime: picture.mime,
            }),
            None => {
                for t in &mut c.texts {
                    t.text = messages::without_photo(&t.text, &p.name).unwrap_or(std::mem::take(&mut t.text));
                }
                c.photos_left_out = Some(c.photos_left_out.unwrap_or(0) + 1);
            }
        }
    }
    c.photos = photos;
    c
}

fn dev_notifications(
    words: Words,
    live: Option<&str>,
    since_ms: i64,
    limit: u32,
) -> Result<serde_json::Value, BridgeError> {
    let hits: Vec<MessageHit> = words
        .store
        .recent(SCAN, None, live)
        .map_err(internal)?
        .iter()
        .filter(|n| n.received_at >= since_ms)
        .filter_map(|n| {
            let app = dev_apps::dev_app(&n.app_id, n.app_name.as_deref())?;
            let (_, mut hit) = notification_hit(n, words);
            hit.app = app.to_string();
            Some(hit)
        })
        .take(limit as usize)
        .collect();
    json(hits)
}

/// Where Tugboat saves (`Pictures\Tugboat`, or `Downloads\Tugboat` while an open Tugboat is
/// saving there because Windows Security refused Pictures).
fn tugboat_folder(dt: &DevTools) -> Result<PathBuf, BridgeError> {
    dt.tugboat
        .received_folder()
        .map_err(|e| BridgeError::new(ErrorCode::NotFound, e))
}

fn phone_status(dt: &DevTools) -> PhoneStatus {
    let s = dt.shared.status();
    let np = dt.shared.now_playing();
    let connection = match s.connection {
        ConnectionState::NoDevice => "no_phone",
        ConnectionState::Disconnected => "disconnected",
        ConnectionState::Connecting => "connecting",
        ConnectionState::Connected => "connected",
    };
    let connected = s.connection == ConnectionState::Connected;
    let state = match np.state {
        PlaybackState::Playing | PlaybackState::FastForwarding | PlaybackState::Rewinding => "playing",
        PlaybackState::Paused => "paused",
        PlaybackState::Unknown => "stopped",
    };
    let now_playing =
        (connected && s.services.media && np.title.as_deref().is_some_and(|t| !t.is_empty())).then(|| NowPlayingInfo {
            title: np.title.clone(),
            artist: np.artist.clone(),
            album: np.album.clone(),
            state: state.into(),
            app: np.player.clone(),
        });
    PhoneStatus {
        connected,
        connection: connection.into(),
        model: s
            .device
            .as_ref()
            .and_then(|d| d.model.as_deref())
            .and_then(phone_model::model_name)
            .map(str::to_string),
        battery_percent: if connected { s.battery } else { None },
        notifications: connected && s.services.notifications,
        texts: s.services.messages,
        now_playing,
    }
}

async fn media(dt: &DevTools, action: MediaAction) -> Result<serde_json::Value, BridgeError> {
    let s = dt.shared.status();
    if s.connection != ConnectionState::Connected || !s.services.media {
        return Err(BridgeError::new(
            ErrorCode::Unavailable,
            "Music controls need your iPhone connected to Pickup.",
        ));
    }
    let command = match action {
        MediaAction::Play => RemoteCommand::Play,
        MediaAction::Pause => RemoteCommand::Pause,
        MediaAction::Toggle => RemoteCommand::TogglePlayPause,
        MediaAction::Next => RemoteCommand::NextTrack,
        MediaAction::Previous => RemoteCommand::PreviousTrack,
    };
    let sent = tokio::time::timeout(
        MEDIA_TIMEOUT,
        dt.ble.request(|reply| Command::Media {
            command,
            requested_at: std::time::Instant::now(),
            report_repeat: true,
            reply,
        }),
    )
    .await;
    match sent {
        Ok(Ok(())) => json(serde_json::json!({ "done": command.as_str() })),
        // The same command went to the phone a moment ago, so this one wasn't sent again.
        Ok(Err(e)) if e == crate::ams::REPEAT_IGNORED => json(serde_json::json!({
            "ignored": command.as_str(),
            "detail": e,
        })),
        Ok(Err(e)) => Err(BridgeError::new(
            ErrorCode::Unavailable,
            format!("The phone didn't take it: {e}"),
        )),
        Err(_) => Err(BridgeError::new(
            ErrorCode::Unavailable,
            "The phone didn't answer in time.",
        )),
    }
}

/// `send_text` only ever sends to one person. A group's name must not find one of its members, or
/// somebody whose name is part of it.
fn not_a_group(store: &Store, to: &str) -> Result<(), BridgeError> {
    let heads = store.conversation_heads(CONVERSATIONS).map_err(internal)?;
    let key = crate::store::name_key(to);
    let group = heads.iter().any(|m| {
        m.group_name
            .as_deref()
            .is_some_and(|g| crate::store::name_key(g) == key)
    });
    if group || !store.groups_named(to).map_err(internal)?.is_empty() {
        return Err(BridgeError::new(
            ErrorCode::Invalid,
            format!("\"{to}\" is a group, and Pickup can only send to one person here. The owner can answer the group in Pickup's window."),
        ));
    }
    Ok(())
}

async fn send_text(
    dt: &DevTools,
    client: &ClientInfo,
    to: &str,
    message: String,
    progress: &ProgressSink,
) -> Result<serde_json::Value, BridgeError> {
    if !dt.shared.status().services.messages || dt.shared.map.get().is_none() {
        return Err(BridgeError::new(
            ErrorCode::Unavailable,
            "Texts aren't connected in Pickup right now, so nothing can be sent.",
        ));
    }
    let query = to.to_string();
    let resolved = on_store(dt, move |store, _| {
        not_a_group(store, &query)?;
        let contacts = store.contacts().map_err(internal)?;
        // Addresses with texts, newest first: between one person's numbers, the one last texted.
        let mut recent: Vec<String> = Vec::new();
        for m in store.recent_messages(SCAN).map_err(internal)?.iter().rev() {
            if !recent.contains(&m.address) {
                recent.push(m.address.clone());
            }
        }
        Ok(resolve(&query, &contacts, &recent))
    })
    .await?;
    let (name, address) = match resolved {
        Recipient::One { name, address, .. } => (name, address),
        Recipient::Several(names) => {
            return Err(BridgeError::new(
                ErrorCode::Invalid,
                format!(
                    "More than one contact matches \"{to}\": {}. Say which one.",
                    names.join(", ")
                ),
            ))
        }
        Recipient::NoMatch => {
            return Err(BridgeError::new(
                ErrorCode::NotFound,
                format!("No contact matches \"{to}\". Use their name as it's saved on the phone, or a phone number."),
            ))
        }
    };
    json(dt.confirm_and_send(client, name, address, message, progress).await?)
}

/// `pickup drop` / `send_file_to_phone`: check every file again here (whatever the caller said),
/// then the card, then Tugboat (`DevTools::confirm_and_offer`).
async fn offer_files(
    dt: &DevTools,
    client: &ClientInfo,
    paths: Vec<String>,
    stdin: Option<StdinFile>,
    hold_secs: u32,
    no_wait: bool,
    progress: &ProgressSink,
) -> Result<serde_json::Value, BridgeError> {
    let picked = tokio::task::spawn_blocking(move || outgoing::pick_all(&paths, stdin.as_ref()))
        .await
        .map_err(internal)??;
    json(
        dt.confirm_and_offer(client, picked, hold_secs, no_wait, progress)
            .await?,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::messages::{IncomingMessage, SOURCE_IPHONE_MAP};
    use crate::phone_link::screen::tests::screen;
    use crate::phone_link::tests::MadeUpPhone;

    /// Not a picture, so it can't be checked: the same as without Windows' text recognition.
    fn unreadable() -> Picture {
        Picture {
            base64: "AAAA".into(),
            mime: "image/jpeg".into(),
        }
    }

    #[tokio::test]
    async fn a_picture_that_cant_be_checked_for_codes_is_left_out_and_the_list_stays() {
        let seen = screen(
            "com.example.notes",
            &[("text", "Your code", 100.0), ("text", "4821", 200.0)],
        );
        let r = screen_result(7, seen.clone(), Some(unreadable()), false).await;
        assert_eq!((r.screen, r.image_base64), (7, None));
        assert!(r.note.unwrap().contains("left out"));
        let labels: Vec<_> = r.items.iter().map(|i| i.label.as_str()).collect();
        assert_eq!(labels, ["Your code", codes::HIDDEN]);
        // With the switch on there's nothing to check.
        let r = screen_result(7, seen.clone(), Some(unreadable()), true).await;
        assert_eq!((r.image_base64.as_deref(), r.note), (Some("AAAA"), None));
        assert_eq!(r.items[1].label, "4821");
        // Not asked for, so there's nothing to say about it, and the list is still without them.
        let r = screen_result(7, seen, None, false).await;
        assert_eq!(
            (r.items[1].label.as_str(), r.image_base64, r.note),
            (codes::HIDDEN, None, None)
        );
    }

    #[tokio::test]
    async fn the_screen_isnt_looked_at_while_a_sign_in_is_answered() {
        let phone = || {
            MadeUpPhone::showing([
                screen("com.example.notes", &[("text", "first", 100.0)]),
                screen("com.example.notes", &[("text", "second", 100.0)]),
            ])
        };
        let busy = || Err(Trouble::Says("Someone is signing in".into()));
        let asked = phone();
        assert!(look_while_free(&asked, false, busy).await.is_err());
        let next = asked.look(false).await.unwrap().0;
        assert_eq!(next.items[0].label, "first", "it never looked");
        // One that came in while it was looking.
        let times = std::cell::Cell::new(0);
        let late = || {
            times.set(times.get() + 1);
            if times.get() == 1 {
                Ok(())
            } else {
                busy()
            }
        };
        assert!(look_while_free(&phone(), false, late).await.is_err());
        assert!(look_while_free(&phone(), false, || Ok(())).await.unwrap().1.is_none());
        assert!(look_while_free(&phone(), true, || Ok(())).await.unwrap().1.is_some());
        // The words of an app without a list come from a picture, so that comes along.
        let words = MadeUpPhone::showing([crate::phone_link::screen::tests::words(&[("Acme", 100.0)])]);
        assert!(look_while_free(&words, false, || Ok(())).await.unwrap().1.is_some());
    }

    #[tokio::test]
    async fn what_was_done_comes_back_with_the_screen_after_it_by_the_same_rules() {
        use tug_bridge::protocol::{PhoneLine, PhoneRead};
        let ran = || steps::Ran {
            outcome: PhoneOutcome::Done,
            detail: String::new(),
            steps: Vec::new(),
            read: vec![PhoneRead {
                step: 1,
                lines: vec![PhoneLine {
                    kind: "text".into(),
                    label: "Milk".into(),
                    value: None,
                }],
                stopped_at: "end".into(),
            }],
            look: true,
        };
        let rows = [("text", "Your code", 100.0), ("text", "4821", 200.0)];
        let phone = MadeUpPhone::showing([screen("com.example.notes", &rows)]);
        let r = with_the_screen(&phone, ran(), Some(|| Ok(())), true, |_| 7, false).await;
        assert_eq!((r.detail.as_str(), r.read.len()), ("This is the screen now.", 1));
        let now = r.now.unwrap();
        assert_eq!((now.screen, now.image_base64), (7, None));
        assert_eq!(now.items[1].label, codes::HIDDEN);
        // The switch for the screen is off: as it always was, and nothing it read.
        let off = None::<fn() -> Result<(), Trouble>>;
        let r = with_the_screen(&phone, ran(), off, false, |_| 7, true).await;
        assert!(r.now.is_none() && r.read.is_empty());
        assert_eq!(r.detail, "Look at the screen again to see what it did.");
        // Somebody is signing in by now.
        let busy = Some(|| Err(Trouble::Says("Someone is signing in".into())));
        let r = with_the_screen(&phone, ran(), busy, false, |_| 7, true).await;
        assert!(r.now.is_none() && r.read.is_empty() && r.detail.contains("signing in"));
        // Nothing happened, so there's nothing new to see.
        let no = steps::Ran { look: false, ..ran() };
        let r = with_the_screen(&phone, no, Some(|| Ok(())), false, |_| 7, true).await;
        assert!(r.now.is_none());
        // It opened an app that wants its owner, and nobody was there.
        let shut = MadeUpPhone::stuck(Trouble::AppLocked("Messages".into()));
        let r = with_the_screen(&shut, ran(), Some(|| Ok(())), false, |_| 7, true).await;
        assert_eq!(r.outcome, PhoneOutcome::Stopped);
        assert!(r.detail.starts_with("Messages is locked with Face ID"), "{}", r.detail);
    }

    fn all(store: &Store) -> Words<'_> {
        Words { store, codes: true }
    }

    #[test]
    fn with_codes_off_no_tool_on_this_pc_gives_one() {
        let s = Store::in_memory().unwrap();
        let texts = [
            ("72345", "Your verification code is:"),
            ("72345", "4821"),
            ("+13025550100", "Acme code 482193, don't share it"),
            ("+13025550100", "see you at noon"),
            ("+13025550100", "rent is 1500"),
            ("+13025550100", "1500"),
        ];
        for (i, (address, body)) in texts.into_iter().enumerate() {
            s.insert_incoming(&IncomingMessage {
                source: SOURCE_IPHONE_MAP,
                handle: &format!("H{i}"),
                address,
                sender_name: None,
                body,
                sent_at: None,
                received_at: 1_000 * (i as i64 + 1),
                unread_on_phone: false,
                msg_type: None,
            })
            .unwrap();
        }
        let note = |uid: u32, app: &str, title: &str, message: &str| {
            s.upsert_notification(&crate::store::NewNotification {
                session: "s1",
                uid,
                category: crate::ancs::Category::Social,
                flags: Default::default(),
                attrs: &crate::ancs::NotificationAttributes {
                    app_id: app.into(),
                    title: title.into(),
                    message: message.into(),
                    ..Default::default()
                },
                received_at: 10_000 + i64::from(uid),
            })
            .unwrap();
        };
        note(1, "com.apple.MobileSMS", "72345", "Your verification code is:");
        note(2, "com.apple.MobileSMS", "72345", "4821");
        note(
            3,
            "com.github.stormbreaker.prod",
            "482 193 is your code",
            "Sign in to GitHub",
        );
        // The word is in the title only.
        note(
            4,
            "com.github.stormbreaker.prod",
            "Your GitHub code",
            "Hi Sam, 482193 works for the next ten minutes.",
        );

        let off = Words {
            store: &s,
            codes: false,
        };
        let every = |w: Words| {
            [
                search(w, None, "code", 50, None),
                search(w, None, "4821", 50, None),
                search(w, None, "1500", 50, None),
                conversations(w, 50, None),
                conversation(w, "72345", 50, None),
                conversation(w, "+13025550100", 50, None),
                dev_notifications(w, None, 0, 50),
            ]
            .map(|r| r.unwrap().to_string())
        };
        let [code, digits, plain, list, short, rent, dev] = every(off);
        for said in [&code, &digits, &plain, &list, &short, &rent, &dev] {
            for secret in ["4821", "482193", "482 193"] {
                assert!(!said.contains(secret), "{secret} in {said}");
            }
        }
        for said in [&code, &list, &short, &rent, &dev] {
            assert!(said.contains(codes::HIDDEN), "{said}");
        }
        // Who it's from stays, and so does a number that's no code.
        assert!(list.contains("72345") && plain.contains("1500") && rent.contains("rent is 1500"));
        // Finding something by its digits would tell them one by one.
        assert_eq!(digits, "[]");
        // Switched on, nothing changes.
        let [code, digits, .., short, rent, dev] = every(all(&s));
        assert!(!format!("{code}{digits}{short}{rent}{dev}").contains(codes::HIDDEN));
        assert!(code.contains("482193") && digits.contains("4821") && dev.contains("482 193"));
    }

    #[tokio::test]
    async fn codes_beside_their_words_go_and_so_does_a_photo_that_cant_be_checked() {
        let text = |text: &str, reply_to: Option<&str>| ConversationText {
            from: "Acme".into(),
            time: "unclear".into(),
            text: text.into(),
            reply_to: reply_to.map(Into::into),
        };
        let photo = |name: &str| ConversationPhoto {
            name: name.into(),
            image_base64: "AAAA".into(),
            mime: "image/jpeg".into(),
        };
        let c = hide_codes_in(Conversation {
            with: "Acme".into(),
            texts: vec![
                text("Table for 4 at 1930", None),
                text("[photo 1, one of 3 photos]", None),
                text("Your verification code is:", None),
                text("4821", None),
                text("[video 2, still picture]", None),
                text("5937", None),
                text("is your code for today", None),
                text("thanks", Some("4821")),
            ],
            stopped_at: "start".into(),
            photos: vec![photo("photo 1"), photo("video 2")],
            photos_left_out: Some(1),
        })
        .await;
        let said: Vec<_> = c.texts.iter().map(|t| t.text.as_str()).collect();
        assert_eq!(
            said,
            [
                "Table for 4 at 1930",
                "[3 photos]",
                "Your verification code is:",
                codes::HIDDEN,
                "[video]",
                codes::HIDDEN,
                "is your code for today",
                "thanks"
            ]
        );
        assert_eq!(c.texts[7].reply_to.as_deref(), Some(codes::HIDDEN));
        assert!(c.photos.is_empty() && c.photos_left_out == Some(3));
    }

    #[tokio::test]
    async fn switching_either_switch_off_stops_the_reading_at_the_next_step() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let asked = messages::Asked {
            with: "Sam".into(),
            number: None,
            shared: false,
            since: None,
            limit: 10,
            people: Vec::new(),
            now: 0,
            zone: crate::backup::clock::Resolver::Fixed(0),
            photos: false,
            known: Vec::new(),
        };
        for off in [Permission::PhoneScreen, Permission::Search] {
            let phone = MadeUpPhone::showing([screen("com.example.notes", &[("text", "Milk", 100.0)])]);
            // On for the first step, which opens Messages, and off from then on.
            let asks = AtomicUsize::new(0);
            let on = |p| p != off || asks.load(Ordering::SeqCst) <= 1;
            let may = |p| {
                if p == off {
                    asks.fetch_add(1, Ordering::SeqCst);
                }
                match on(p) {
                    true => Ok(()),
                    false => Err(Trouble::Says("switched off".into())),
                }
            };
            let read = read_while_on(&phone, &asked, on, may).await;
            assert_eq!(read.unwrap_err(), Trouble::Says("switched off".into()));
            assert_eq!(phone.done().len(), 1, "{off:?}");
            assert_eq!(
                asks.load(Ordering::SeqCst),
                3,
                "the second step, and then once more at the end"
            );
        }
    }

    #[test]
    fn a_name_with_two_numbers_is_noticed_and_one_written_two_ways_isnt() {
        let saved = |name: &str, address: &str| Contact {
            name: name.into(),
            address: address.into(),
        };
        let contacts = [
            saved("Robin Miller", "+447700900123"),
            saved("Robin Miller", "07700 900123"),
            saved("Robin Miller", "robin@example.com"),
            saved("Dana Cole", "+13025550100"),
            saved("dana  cole", "+13025550199"),
        ];
        assert!(!has_more_numbers("Robin Miller", &[], &contacts));
        assert!(has_more_numbers("Dana Cole", &[], &contacts));
        assert!(!has_more_numbers("Sam", &[], &contacts));
    }

    /// Maya writes from a number and an email, Mayor from another number, 98626 is a short code.
    fn store() -> Store {
        let s = Store::in_memory().unwrap();
        for (i, (address, body)) in [
            ("+13025550100", "are you coming"),
            ("+13025550199", "council at 9"),
            ("maya@example.com", "bring chips"),
            ("98626", "your parcel is here"),
            ("+13025550100", "ok leaving now"),
        ]
        .into_iter()
        .enumerate()
        {
            s.insert_incoming(&IncomingMessage {
                source: SOURCE_IPHONE_MAP,
                handle: &format!("H{i}"),
                address,
                sender_name: None,
                body,
                sent_at: None,
                received_at: 1_000 * (i as i64 + 1),
                unread_on_phone: false,
                msg_type: None,
            })
            .unwrap();
        }
        let book = [
            ("+13025550100", "Maya Chen"),
            ("maya@example.com", "Maya Chen"),
            ("+13025550199", "Mayor Quimby"),
        ];
        s.save_phonebook(&book.map(|(address, name)| (address.to_string(), name.to_string())))
            .unwrap();
        s
    }

    fn read(with: &str, limit: u32, since: Option<i64>) -> Result<Conversation, ErrorCode> {
        conversation(all(&store()), with, limit, since)
            .map(|v| serde_json::from_value(v).unwrap())
            .map_err(|e| e.code)
    }

    fn bodies(c: &Conversation) -> Vec<&str> {
        c.texts.iter().map(|t| t.text.as_str()).collect()
    }

    #[test]
    fn one_persons_numbers_and_emails_are_one_conversation() {
        let list: Vec<ConversationInfo> =
            serde_json::from_value(conversations(all(&store()), 20, None).unwrap()).unwrap();
        let with: Vec<&str> = list.iter().map(|c| c.with.as_str()).collect();
        assert_eq!(with, ["Maya Chen", "98626", "Mayor Quimby"]);
        assert_eq!(list[0].text, "ok leaving now");
        for name in ["maya chen", "Maya", "+1 (302) 555-0100", "maya@example.com"] {
            let c = read(name, 100, None).unwrap();
            assert_eq!(c.with, "Maya Chen", "{name}");
            assert_eq!(
                bodies(&c),
                ["are you coming", "bring chips", "ok leaving now"],
                "{name}"
            );
            assert_eq!(c.stopped_at, "start");
        }
        assert_eq!(bodies(&read("98626", 100, None).unwrap()), ["your parcel is here"]);
    }

    #[test]
    fn a_group_is_its_own_conversation_and_nobody_to_text() {
        let s = store();
        let shown = Conversation {
            with: "Bakery crew".into(),
            texts: vec![ConversationText {
                from: "Maya Chen".into(),
                time: iso_utc(5_000),
                text: "ok leaving now".into(),
                reply_to: None,
            }],
            stopped_at: "limit".into(),
            photos: Vec::new(),
            photos_left_out: None,
        };
        let zone = crate::backup::clock::Resolver::Fixed(0);
        crate::groups::from_screen(&s, None, &shown, zone).unwrap();
        let list: Vec<ConversationInfo> = serde_json::from_value(conversations(all(&s), 20, None).unwrap()).unwrap();
        let with: Vec<&str> = list.iter().map(|c| c.with.as_str()).collect();
        assert_eq!(with, ["Bakery crew", "98626", "Maya Chen", "Mayor Quimby"]);
        assert_eq!(list[0].from, "Maya Chen");
        let read = |with: &str| -> Conversation {
            serde_json::from_value(conversation(all(&s), with, 20, None).unwrap()).unwrap()
        };
        assert_eq!(bodies(&read("bakery crew")), ["ok leaving now"]);
        assert_eq!(read("Bakery").with, "Bakery crew");
        assert_eq!(bodies(&read("Maya Chen")), ["are you coming", "bring chips"]);
        let hits = search(all(&s), None, "leaving", 10, None).unwrap();
        assert_eq!(hits[0]["from"], "Maya Chen in Bakery crew");
        assert!(not_a_group(&s, "Bakery Crew").is_err());
        assert!(not_a_group(&s, "Maya Chen").is_ok());
        // A person with the group's name: which one is meant has to be said, and their number does.
        s.save_phonebook(&[("+15550100009".into(), "Bakery crew".into())])
            .unwrap();
        s.insert_incoming(&IncomingMessage {
            source: SOURCE_IPHONE_MAP,
            handle: "H10",
            address: "+15550100009",
            sender_name: None,
            body: "it's me",
            sent_at: None,
            received_at: 9_000,
            unread_on_phone: false,
            msg_type: None,
        })
        .unwrap();
        assert!(conversation(all(&s), "Bakery crew", 20, None).is_err());
        assert_eq!(bodies(&read("+15550100009")), ["it's me"]);
        // Whoever wrote last in it isn't who the group is with.
        let heads = s.conversation_heads(10).unwrap();
        let people: Vec<_> = heads.into_iter().filter(|m| m.group_id.is_none()).collect();
        assert!(people.iter().all(|m| m.group_name.is_none()));
    }

    #[test]
    fn a_long_conversation_says_what_it_left_out() {
        let c = read("Maya Chen", 2, None).unwrap();
        assert_eq!(bodies(&c), ["bring chips", "ok leaving now"]);
        assert_eq!(c.stopped_at, "limit");
        let c = read("Maya Chen", 2, Some(4_000)).unwrap();
        assert_eq!(bodies(&c), ["ok leaving now"]);
        assert_eq!(c.stopped_at, "since");
    }

    #[test]
    fn only_the_current_conversation_unless_asked_for_more() {
        let s = store();
        s.insert_incoming(&IncomingMessage {
            source: SOURCE_IPHONE_MAP,
            handle: "H9",
            address: "+13025550100",
            sender_name: None,
            body: "hey stranger",
            sent_at: None,
            received_at: 5_000 + 3 * 86_400_000,
            unread_on_phone: false,
            msg_type: None,
        })
        .unwrap();
        let read = |since| -> Conversation {
            serde_json::from_value(conversation(all(&s), "Maya", 100, since).unwrap()).unwrap()
        };
        let c = read(None);
        assert_eq!(bodies(&c), ["hey stranger"]);
        assert_eq!(c.stopped_at, "silence (3 days)");
        assert_eq!(
            bodies(&read(Some(3_000))),
            ["bring chips", "ok leaving now", "hey stranger"]
        );
    }

    /// From the phone's Bluetooth answer to the line that goes to the AI tool's side.
    #[test]
    fn a_text_as_long_as_a_transcript_is_never_cut() {
        let long = (0..900)
            .map(|i| format!("Sentence {i} is about n\u{f6}thing."))
            .collect::<Vec<_>>()
            .join("\r\n");
        assert!(long.len() > 25_000);
        let msg = format!("BEGIN:MSG\r\n{long}\r\nEND:MSG\r\n");
        let raw = format!(
            "BEGIN:BMSG\r\nVERSION:1.0\r\nSTATUS:UNREAD\r\nTYPE:SMS_GSM\r\nFOLDER:telecom/msg/inbox\r\nBEGIN:BENV\r\n\
             BEGIN:BBODY\r\nCHARSET:UTF-8\r\nLENGTH:{}\r\n{msg}END:BBODY\r\nEND:BENV\r\nEND:BMSG\r\n",
            msg.len()
        );
        let body = crate::map::bmessage::parse_bytes(raw.as_bytes()).body;
        let s = store();
        s.insert_incoming(&IncomingMessage {
            source: SOURCE_IPHONE_MAP,
            handle: "H9",
            address: "+13025550199",
            sender_name: None,
            body: &body,
            sent_at: None,
            received_at: 9_000,
            unread_on_phone: false,
            msg_type: None,
        })
        .unwrap();
        let answer = conversation(all(&s), "Mayor", 100, None).unwrap();
        assert!(tug_bridge::framing::encode(&answer).len() < tug_bridge::protocol::MAX_SERVER_LINE);
        let c: Conversation = serde_json::from_value(answer).unwrap();
        assert!(c.texts.last().unwrap().text == long.replace("\r\n", "\n"));
    }

    #[test]
    fn a_conversation_is_opened_by_the_number_they_last_wrote_from() {
        let s = store();
        let (heads, contacts) = (s.conversation_heads(CONVERSATIONS).unwrap(), s.contacts().unwrap());
        let number = |with: &str| number_of(with, &heads, &contacts);
        assert_eq!(
            number("maya chen").as_deref(),
            Some("+13025550100"),
            "and not the email"
        );
        assert_eq!(number("Mayor Quimby").as_deref(), Some("+13025550199"));
        assert_eq!(number("+1 (302) 555-0177").as_deref(), Some("+13025550177"));
        assert_eq!(number("98626").as_deref(), Some("98626"));
        assert_eq!(number("Ski trip"), None);
        let email = [Contact {
            address: "zoe@example.com".into(),
            name: "Zoe".into(),
        }];
        assert_eq!(number_of("Zoe", &[], &email), None);
    }

    #[test]
    fn it_never_guesses_who_was_meant() {
        assert_eq!(read("may", 100, None).unwrap_err(), ErrorCode::Invalid);
        assert_eq!(read("Zed", 100, None).unwrap_err(), ErrorCode::NotFound);
        assert_eq!(read("+13025550000", 100, None).unwrap_err(), ErrorCode::NotFound);
    }
}
