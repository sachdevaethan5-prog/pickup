//! Your own CRM on this PC, as docs/CRM.md has it: who is calling, how a call is going, and the finished
//! call with its recording. Only ever an address on this PC. What the CRM hasn't confirmed waits on
//! disk, also over a restart.

use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::time::Duration;

use reqwest::{Client, Method, StatusCode, Url};
use serde::Serialize;
use serde_json::{json, Value};

use super::engine::{part_of, sound_path, Found, Record, View};
use super::link::{asked_for, Asked};
use crate::backup::import::iso_utc;

pub const NOT_LOCAL: &str = "Your CRM has to be on this PC, at an address like http://127.0.0.1:8765.";
/// Asking and live updates: the CRM is on this PC and answers at once, or not at all.
const QUICK: Duration = Duration::from_secs(3);
/// A long call's recording.
const LONG: Duration = Duration::from_secs(120);

/// `text` as an address of a program on this PC, `http://127.0.0.1:8765`, or `None` if it's anything else.
/// Calls, names and recordings go there, so this is what keeps them on this PC.
pub fn local_address(text: &str) -> Option<String> {
    let text = text.trim();
    let url = if text.contains("://") {
        Url::parse(text).ok()?
    } else {
        Url::parse(&format!("http://{text}")).ok()?
    };
    let host = url.host_str()?;
    let bare = url.path() == "/" && url.query().is_none() && url.fragment().is_none();
    let open = url.username().is_empty() && url.password().is_none();
    (url.scheme() == "http" && bare && open && ["127.0.0.1", "localhost", "[::1]"].contains(&host))
        .then(|| url.origin().ascii_serialization())
}

/// Why `Crm::at` won't have it: an address somewhere else, or not an address at all.
pub fn not_one_here(text: &str) -> Reached {
    let text = text.trim();
    let url = match text.contains("://") {
        true => Url::parse(text),
        false => Url::parse(&format!("http://{text}")),
    };
    match url {
        Ok(url) if url.has_host() => Reached::NotLocal,
        _ => Reached::NoAnswer,
    }
}

/// What a try to reach the CRM found, for Settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", tag = "is")]
pub enum Reached {
    Connected {
        name: String,
    },
    /// Not an address on this PC, so nothing was asked.
    NotLocal,
    /// Nothing answers there.
    NoAnswer,
    /// Something does, and it isn't a CRM.
    NotACrm,
}

#[derive(Clone)]
pub struct Crm {
    http: Client,
    pub(super) address: String,
}

/// Why a finished call is still here.
#[derive(Debug, PartialEq, Eq)]
pub enum Waits {
    /// The CRM isn't there, or didn't take it.
    Crm,
    /// The recorder hasn't closed the recording yet.
    Sound,
    /// This PC's disk.
    Disk,
}

impl Crm {
    /// `None` for an address that isn't on this PC.
    pub fn at(address: &str) -> Option<Self> {
        let address = local_address(address)?;
        // The name can't lead anywhere else either, whatever the PC's hosts file says.
        let here = [
            SocketAddr::from((Ipv4Addr::LOCALHOST, 0)),
            SocketAddr::from((Ipv6Addr::LOCALHOST, 0)),
        ];
        let http = Client::builder()
            .resolve_to_addrs("localhost", &here)
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(1))
            .build()
            .map_err(|_| log::warn!("calls: no web client for the CRM"))
            .ok()?;
        Some(Self { http, address })
    }

    async fn ask(
        &self,
        method: Method,
        url: Url,
        body: Option<Vec<u8>>,
        limit: Duration,
    ) -> Option<(StatusCode, Value)> {
        let mut request = self.http.request(method, url).header("X-Pickup", "1").timeout(limit);
        if let Some(body) = body {
            request = request.body(body);
        }
        let answer = request.send().await.ok()?;
        let status = answer.status();
        let body = answer.bytes().await.ok()?;
        Some((status, serde_json::from_slice(&body).unwrap_or(Value::Null)))
    }

    fn url(&self, path: &str) -> Url {
        Url::parse(&format!("{}{path}", self.address)).expect("a checked address and a uuid")
    }

    pub async fn ping(&self) -> Reached {
        let Some((status, body)) = self.ask(Method::GET, self.url("/api/ping"), None, QUICK).await else {
            return Reached::NoAnswer;
        };
        let name = body.get("name").and_then(Value::as_str).map(str::trim);
        match name.filter(|n| status.is_success() && !n.is_empty()) {
            Some(name) => Reached::Connected {
                name: name.chars().take(60).collect(),
            },
            None => Reached::NotACrm,
        }
    }

    pub async fn is_there(&self) -> bool {
        matches!(self.ping().await, Reached::Connected { .. })
    }

    /// Have it show this person. Whether it did.
    pub async fn open(&self, number: Option<&str>) -> bool {
        let body = json!({ "number": number }).to_string();
        let answer = self
            .ask(Method::POST, self.url("/api/open"), Some(body.into()), QUICK)
            .await;
        answer.is_some_and(|(status, _)| status.is_success())
    }

    /// Who the CRM has for a number; `Ok(None)` when it doesn't know it.
    pub async fn look_up(&self, number: &str) -> Result<Option<Found>, ()> {
        let mut url = self.url("/api/lookup");
        url.query_pairs_mut().append_pair("number", number);
        match self.ask(Method::GET, url, None, QUICK).await {
            Some((StatusCode::OK, body)) => match body.get("match") {
                Some(Value::Null) => Ok(None),
                Some(Value::Object(found)) => {
                    let text = |key| found.get(key).and_then(Value::as_str).map(str::to_string);
                    Ok(Some(Found {
                        name: text("name").unwrap_or_default(),
                        place: text("company").filter(|c| !c.trim().is_empty()),
                        person: text("kind").is_some_and(|k| k == "contact"),
                    }))
                }
                // An answer that isn't one says nothing about the number.
                _ => Err(()),
            },
            _ => Err(()),
        }
    }

    /// The call it has for the id in a link. It says so once.
    pub async fn wanted(&self, id: &str) -> Option<Asked> {
        let url = self.url(&format!("/api/calls/wanted/{id}"));
        let (status, body) = self.ask(Method::GET, url, None, QUICK).await?;
        (status == StatusCode::OK).then(|| asked_for(&body))?
    }

    /// Tell it how a call is going. What it wants, if anything; `Err` when it didn't answer.
    pub async fn live(&self, uuid: &str, body: &Value) -> Result<Option<String>, ()> {
        let url = self.url(&format!("/api/calls/{uuid}/live"));
        match self.ask(Method::PUT, url, Some(body.to_string().into()), QUICK).await {
            Some((status, body)) if status.is_success() => {
                Ok(body.get("want").and_then(Value::as_str).map(str::to_string))
            }
            _ => Err(()),
        }
    }

    /// Hand over a finished call. Only a 200 on the call itself, after its sound, means it has it.
    async fn hand_over(&self, record: &Record, sound: Option<&Path>) -> Result<(), Waits> {
        // ponytail: the whole file in memory, about 100 MB for an hour on two channels. Stream it if
        // calls get longer than that.
        let send_sound = async || {
            let Some(path) = sound else { return Ok(()) };
            let bytes = std::fs::read(path).map_err(|_| Waits::Disk)?;
            let url = self.url(&format!("/api/calls/{}/sound", record.uuid));
            match self.ask(Method::PUT, url, Some(bytes), LONG).await {
                Some((status, _)) if status.is_success() => Ok(()),
                _ => Err(Waits::Crm),
            }
        };
        send_sound().await?;
        let body = finished(record, sound.is_some()).to_string();
        for again in [true, false] {
            let url = self.url(&format!("/api/calls/{}", record.uuid));
            match self.ask(Method::PUT, url, Some(body.clone().into()), QUICK).await {
                Some((StatusCode::OK, _)) => return Ok(()),
                // It has no sound for a call that says it was recorded.
                Some((StatusCode::CONFLICT, _)) if again && sound.is_some() => send_sound().await?,
                _ => return Err(Waits::Crm),
            }
        }
        Err(Waits::Crm)
    }
}

fn way(outgoing: bool) -> &'static str {
    if outgoing {
        "out"
    } else {
        "in"
    }
}

/// The name, unless it's what the iPhone writes for a hidden caller.
fn known<'a>(name: Option<&'a str>, number: Option<&str>) -> Option<&'a str> {
    const NOBODY: [&str; 7] = [
        "no caller id",
        "unknown",
        "unknown caller",
        "unknown number",
        "private",
        "private number",
        "blocked",
    ];
    name.filter(|n| number.is_some() || !NOBODY.contains(&&*n.trim().to_lowercase()))
}

/// How a call is going, for the CRM. `None` when there's nothing true to say (Bluetooth dropped).
pub fn live_body(v: &View) -> Option<Value> {
    if v.other_app.is_some() || v.state == "unknown" || v.after.as_ref().is_some_and(|a| a.handed_over) {
        return None;
    }
    // Only while something is being recorded.
    let level = |x: Option<f64>| x.filter(|_| v.recording);
    Some(json!({
        "state": match v.state {
            // The CRM knows no "on hold": it's the same call.
            "held" => "talking",
            "over" => "ended",
            state => state,
        },
        "direction": way(v.outgoing),
        "number": v.number,
        "name": known(v.name.as_deref(), v.number.as_deref()),
        "connected_at": v.connected_at.map(iso_utc),
        "recording": v.recording,
        "asks_to_record": v.asks,
        "muted": v.muted,
        "sound_on": if v.here == Some(true) { "laptop" } else { "phone" },
        "me_seconds": level(v.levels.me_seconds),
        "them_seconds": level(v.levels.them_seconds),
        "level_me": level(Some(v.levels.me)),
        "level_them": level(v.levels.them),
        "sound_so_far": v.sound_so_far,
        "reason": v.reason,
    }))
}

const CUT: &str = "Pickup lost sight of this call, so the time it ended is a guess.";

fn finished(r: &Record, recorded: bool) -> Value {
    let mut note: Vec<&str> = vec![r.note.trim()];
    note.extend(r.cut.then_some(CUT));
    note.retain(|n| !n.is_empty());
    json!({
        "direction": way(r.outgoing),
        "number": r.number,
        "name": known(r.name.as_deref(), r.number.as_deref()),
        "started_at": iso_utc(r.started_at),
        "ended_at": iso_utc(r.ended_at.unwrap_or(r.seen)),
        "answered": r.talked,
        "recorded": recorded,
        "note": note.join("\n"),
    })
}

/// The calls on disk: a folder each, with `call.json` and the recording, until the CRM has it.
#[derive(Clone)]
pub struct Outbox(PathBuf);

impl Outbox {
    pub fn new(dir: PathBuf) -> Self {
        Self(dir)
    }

    fn file(&self, uuid: &str) -> PathBuf {
        self.0.join(uuid).join("call.json")
    }

    fn read(&self, uuid: &str) -> Option<Record> {
        serde_json::from_slice(&std::fs::read(self.file(uuid)).ok()?).ok()
    }

    /// Save a call as it is.
    pub fn save(&self, r: &Record) -> bool {
        let file = self.file(&r.uuid);
        let new = file.with_extension("new");
        let write = || {
            std::fs::create_dir_all(file.parent().expect("in a folder"))?;
            let f = std::fs::File::create(&new)?;
            serde_json::to_writer(&f, r)?;
            // On the disk itself: it has to be there before the first sound is.
            f.sync_all()?;
            drop(f);
            std::fs::rename(&new, &file)
        };
        write()
            .map_err(|e: std::io::Error| log::warn!("calls: couldn't save a call: {}", e.kind()))
            .is_ok()
    }

    fn all(&self) -> Vec<Record> {
        let Ok(folders) = std::fs::read_dir(&self.0) else {
            return Vec::new();
        };
        let mut all: Vec<Record> = folders
            .flatten()
            .filter_map(|f| self.read(f.file_name().to_str()?))
            .collect();
        all.sort_by_key(|r| r.started_at);
        all
    }

    /// Calls the last run of Pickup left in the middle: they ended when they were last seen.
    pub fn recover(&self) {
        for mut r in self.all().into_iter().filter(|r| r.ended_at.is_none()) {
            log::info!("calls: closing a call the last run left open");
            r.ended_at = Some(r.seen);
            r.cut = r.talked;
            self.save(&r);
        }
    }

    /// How many finished calls are still here, but for those that aren't `ready`.
    pub fn waiting(&self, ready: impl Fn(&str) -> bool) -> usize {
        self.all()
            .iter()
            .filter(|r| r.ended_at.is_some() && ready(&r.uuid))
            .count()
    }

    /// Finished calls whose recording the recorder still has to close.
    pub fn unclosed(&self) -> Vec<(i64, PathBuf)> {
        let finished = self.all().into_iter().filter(|r| r.ended_at.is_some());
        finished
            .map(|r| (r.id, sound_path(&self.0, &r.uuid)))
            .filter(|(_, sound)| part_of(sound).exists())
            .collect()
    }

    /// Hand over every finished call that's `ready`, oldest first. What became of each: `Ok` with
    /// whether a recording went along.
    pub async fn deliver(&self, crm: &Crm, ready: impl Fn(&str) -> bool) -> Vec<(String, Result<bool, Waits>)> {
        let mut tried = Vec::new();
        for r in self
            .all()
            .into_iter()
            .filter(|r| r.ended_at.is_some() && ready(&r.uuid))
        {
            let done = self.deliver_one(crm, &r).await;
            match &done {
                Ok(_) => log::info!("calls: the CRM has the call"),
                Err(why) => log::info!("calls: a finished call waits ({why:?})"),
            }
            tried.push((r.uuid, done));
        }
        tried
    }

    async fn deliver_one(&self, crm: &Crm, r: &Record) -> Result<bool, Waits> {
        let sound = sound_path(&self.0, &r.uuid);
        if r.sound && part_of(&sound).exists() {
            return Err(Waits::Sound);
        }
        let has_sound = r.sound && std::fs::metadata(&sound).is_ok_and(|m| m.len() > 0);
        crm.hand_over(r, has_sound.then_some(&*sound)).await?;
        std::fs::remove_dir_all(self.0.join(&r.uuid)).map_err(|_| Waits::Disk)?;
        Ok(has_sound)
    }
}

#[cfg(test)]
pub mod tests {
    use std::sync::{Arc, Mutex};

    use axum::body::Bytes;
    use axum::extract::State;
    use axum::http::{HeaderMap, Uri};

    use super::*;

    /// A made-up CRM: what it was sent, and what it answers.
    #[derive(Default)]
    pub struct Fake {
        pub got: Vec<(String, Bytes)>,
        /// Answers for the next requests on a path that ends like this, before the usual one.
        pub next: Vec<(&'static str, u16, &'static str)>,
        sounds: Vec<String>,
        /// Sends every request on to here.
        pub redirect: Option<String>,
    }

    type Shared = Arc<Mutex<Fake>>;

    async fn answer(
        State(fake): State<Shared>,
        method: axum::http::Method,
        uri: Uri,
        headers: HeaderMap,
        body: Bytes,
    ) -> (axum::http::StatusCode, String) {
        let ok = |s: &str| (axum::http::StatusCode::OK, s.to_string());
        if headers.get("X-Pickup").is_none_or(|v| v != "1") {
            return (axum::http::StatusCode::FORBIDDEN, String::new());
        }
        let mut fake = fake.lock().unwrap();
        fake.got.push((format!("{method} {uri}"), body.clone()));
        let path = uri.path().to_string();
        if let Some(i) = fake.next.iter().position(|(end, ..)| path.ends_with(end)) {
            let (_, status, body) = fake.next.remove(i);
            return (axum::http::StatusCode::from_u16(status).unwrap(), body.into());
        }
        if path == "/api/ping" {
            return ok(r#"{"name":"Made-up CRM"}"#);
        }
        if path == "/api/lookup" {
            let known = uri.query().unwrap_or("").contains("2015550142");
            let person = r#"{"match":{"kind":"contact","name":"Dana Miller","company":"Cedar Room"}}"#;
            return ok(if known { person } else { r#"{"match":null}"# });
        }
        if let Some(call) = path.strip_suffix("/sound") {
            fake.sounds.push(call.into());
        } else if !path.ends_with("/live") && path.starts_with("/api/calls/") {
            let recorded = serde_json::from_slice::<Value>(&body).unwrap()["recorded"] == true;
            if recorded && !fake.sounds.contains(&path) {
                return (axum::http::StatusCode::CONFLICT, String::new());
            }
        }
        ok("{}")
    }

    async fn answer_or_send_on(
        fake: State<Shared>,
        method: axum::http::Method,
        uri: Uri,
        headers: HeaderMap,
        body: Bytes,
    ) -> axum::response::Response {
        use axum::response::{IntoResponse, Redirect};
        let to = fake.lock().unwrap().redirect.clone();
        match to {
            Some(to) => Redirect::temporary(&to).into_response(),
            None => answer(fake, method, uri, headers, body).await.into_response(),
        }
    }

    pub async fn fake() -> (Crm, Shared) {
        let shared = Shared::default();
        let app = axum::Router::new()
            .fallback(answer_or_send_on)
            .with_state(shared.clone());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let crm = Crm::at(&format!("http://{}", listener.local_addr().unwrap())).unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await });
        (crm, shared)
    }

    pub fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("pickup-calls-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Hand over all of them, and count what's left.
    async fn waiting(out: &Outbox, crm: &Crm) -> usize {
        let tried = out.deliver(crm, |_| true).await;
        tried.iter().filter(|(_, done)| done.is_err()).count()
    }

    fn record(uuid: &str) -> Record {
        Record {
            uuid: uuid.into(),
            id: 1,
            outgoing: false,
            number: Some("+12015550142".into()),
            name: Some("Dana Miller".into()),
            started_at: 1_766_692_800_000,
            talked: true,
            connected_at: Some(1_766_692_805_000),
            ended_at: Some(1_766_692_865_000),
            seen: 1_766_692_860_000,
            sound: true,
            cut: false,
            note: "Wants a table for six".into(),
        }
    }

    fn paths(fake: &Shared) -> Vec<String> {
        fake.lock().unwrap().got.iter().map(|(p, _)| p.clone()).collect()
    }

    fn last(fake: &Shared) -> Value {
        serde_json::from_slice(&fake.lock().unwrap().got.last().unwrap().1).unwrap()
    }

    #[tokio::test]
    async fn looks_a_number_up() {
        let (crm, fake) = fake().await;
        assert!(crm.is_there().await);
        let dana = Found {
            name: "Dana Miller".into(),
            place: Some("Cedar Room".into()),
            person: true,
        };
        assert_eq!(crm.look_up("+12015550142").await, Ok(Some(dana)));
        // A business without a person.
        fake.lock().unwrap().next = vec![("lookup", 200, r#"{"match":{"kind":"company","name":"Cedar Room"}}"#)];
        let bar = crm.look_up("+12015550142").await.unwrap().unwrap();
        assert_eq!((bar.name.as_str(), bar.place, bar.person), ("Cedar Room", None, false));
        assert_eq!(crm.look_up("+12125550142").await, Ok(None));
        assert!(paths(&fake).contains(&"GET /api/lookup?number=%2B12015550142".to_string()));
        // No answer, a wrong one and a refusal are "couldn't ask", never "not in the CRM".
        fake.lock().unwrap().next = vec![("lookup", 500, ""), ("lookup", 200, "<html>"), ("lookup", 200, "{}")];
        for _ in 0..3 {
            assert_eq!(crm.look_up("+12015550142").await, Err(()));
        }
        assert_eq!(
            Crm::at("http://127.0.0.1:9").unwrap().look_up("+12015550142").await,
            Err(())
        );
    }

    #[test]
    fn takes_only_an_address_on_this_pc() {
        for (text, address) in [
            ("http://127.0.0.1:8765", "http://127.0.0.1:8765"),
            (" http://localhost:8765/ ", "http://localhost:8765"),
            ("http://[::1]:8765", "http://[::1]:8765"),
            ("127.0.0.1:8765", "http://127.0.0.1:8765"),
            ("localhost:8765", "http://localhost:8765"),
            ("HTTP://LOCALHOST", "http://localhost"),
        ] {
            assert_eq!(local_address(text).as_deref(), Some(address), "{text}");
        }
        for text in [
            "",
            "http://",
            "https://127.0.0.1:8765",
            "ftp://127.0.0.1",
            "file:///C:/crm",
            "http://192.168.1.20:8765",
            "http://0.0.0.0:8765",
            "http://127.0.0.2:8765",
            "http://example.com",
            "http://localhost.example.com:8765",
            "http://127.0.0.1.example.com",
            "http://localhost.:8765",
            "http://127.0.0.1:8765@example.com",
            "http://me:pass@127.0.0.1:8765",
            "http://[::ffff:192.168.1.20]:8765",
            "http://127.0.0.1:8765/api",
            "http://127.0.0.1:8765/?x=http://example.com",
            "http://127.0.0.1:99999",
            "//example.com",
            "127.0.0.1:8765#x",
        ] {
            assert_eq!(local_address(text), None, "{text}");
            assert!(Crm::at(text).is_none(), "{text}");
        }
        for text in [
            "http://192.0.2.40:8765",
            "https://127.0.0.1",
            "example.com",
            "localhost.example.com:80",
        ] {
            assert_eq!(not_one_here(text), Reached::NotLocal, "{text}");
        }
        for text in ["", "my crm", "http://"] {
            assert_eq!(not_one_here(text), Reached::NoAnswer, "{text}");
        }
    }

    #[tokio::test]
    async fn says_which_crm_answers_and_never_follows_it_elsewhere() {
        let (crm, fake) = fake().await;
        let there = Reached::Connected {
            name: "Made-up CRM".into(),
        };
        assert_eq!(crm.ping().await, there);
        // By name it's the same one.
        let port = crm.address.rsplit_once(':').unwrap().1;
        assert_eq!(Crm::at(&format!("localhost:{port}")).unwrap().ping().await, there);
        fake.lock().unwrap().next = vec![
            ("ping", 200, "<html>"),
            ("ping", 200, r#"{"name":" "}"#),
            ("ping", 500, r#"{"name":"x"}"#),
        ];
        for _ in 0..3 {
            assert_eq!(crm.ping().await, Reached::NotACrm);
        }
        assert_eq!(Crm::at("http://127.0.0.1:9").unwrap().ping().await, Reached::NoAnswer);
        // One that sends Pickup on isn't followed.
        fake.lock().unwrap().redirect = Some(format!("http://127.0.0.1:{port}/api/ping"));
        assert_eq!(crm.ping().await, Reached::NotACrm);
        assert_eq!(
            serde_json::to_value(there).unwrap(),
            json!({"is": "connected", "name": "Made-up CRM"})
        );
        assert_eq!(
            serde_json::to_value(Reached::NotLocal).unwrap(),
            json!({"is": "notLocal"})
        );
    }

    #[tokio::test]
    async fn opens_a_person() {
        let (crm, fake) = fake().await;
        assert!(crm.open(Some("+12015550142")).await);
        assert_eq!(paths(&fake), ["POST /api/open"]);
        assert_eq!(last(&fake), json!({"number": "+12015550142"}));
        fake.lock().unwrap().next = vec![("open", 500, "")];
        assert!(!crm.open(None).await);
        assert_eq!(last(&fake), json!({"number": null}));
    }

    /// The program docs/CRM.md points to, as it is, started with Python if this PC has it.
    #[tokio::test]
    async fn the_example_crm_takes_a_call() {
        use std::process::{Command, Stdio};
        let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("../examples/local_crm.py");
        let dir = temp("example");
        std::fs::copy(example, dir.join("local_crm.py")).unwrap();
        std::fs::write(dir.join("people.csv"), "(201) 555-0142,Dana Miller,Cedar Room\n").unwrap();
        // On a port of its own, so a CRM that runs on this PC isn't in the way.
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let run = format!("import local_crm as c; c.ThreadingHTTPServer(('127.0.0.1', {port}), c.CRM).serve_forever()");
        let python = Command::new("python")
            .args(["-X", "utf8", "-c", &run])
            .current_dir(&dir)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        struct Running(std::process::Child);
        impl Drop for Running {
            fn drop(&mut self) {
                let _ = self.0.kill();
                let _ = self.0.wait();
            }
        }
        let Ok(mut python) = python.map(Running) else {
            return println!("skipped: no Python here");
        };
        let crm = Crm::at(&format!("127.0.0.1:{port}")).unwrap();
        let mut there = false;
        for _ in 0..40 {
            there = crm.is_there().await;
            // Windows' own "python" that only opens the Store ends at once.
            if there || python.0.try_wait().unwrap().is_some() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(250)).await;
        }
        if !there {
            return println!("skipped: Python didn't start");
        }
        let dana = Found {
            name: "Dana Miller".into(),
            place: Some("Cedar Room".into()),
            person: true,
        };
        assert_eq!(crm.look_up("+12015550142").await, Ok(Some(dana)));
        assert_eq!(crm.look_up("+12125550142").await, Ok(None));
        assert!(crm.open(Some("+12015550142")).await && crm.open(None).await);
        let id = "7d3f1c52-8a5e-4a37-9d0c-2f6f4b1f9a10";
        let live = json!({"state": "talking", "name": null, "number": null, "recording": false});
        assert_eq!(crm.live(id, &live).await, Ok(None));
        let out = Outbox::new(dir.join("pickup"));
        assert!(out.save(&record(id)));
        std::fs::write(sound_path(&out.0, id), b"fLaC").unwrap();
        assert_eq!(waiting(&out, &crm).await, 0);
        assert_eq!(std::fs::read(dir.join(format!("calls/{id}.flac"))).unwrap(), b"fLaC");
        let kept: Value =
            serde_json::from_slice(&std::fs::read(dir.join(format!("calls/{id}.json"))).unwrap()).unwrap();
        assert_eq!(kept, finished(&record(id), true));
        drop(python);
        let _ = std::fs::remove_dir_all(&dir);
        println!("ran through the example");
    }

    #[tokio::test]
    async fn hands_over_the_sound_first_and_then_lets_go() {
        let (crm, fake) = fake().await;
        let out = Outbox::new(temp("hand-over"));
        let r = record("aaaa");
        assert!(out.save(&r));
        std::fs::write(sound_path(&out.0, "aaaa"), b"fLaC").unwrap();
        assert_eq!(waiting(&out, &crm).await, 0);
        assert_eq!(paths(&fake), ["PUT /api/calls/aaaa/sound", "PUT /api/calls/aaaa"]);
        assert_eq!(&fake.lock().unwrap().got[0].1[..], b"fLaC");
        assert_eq!(
            last(&fake),
            json!({
                "direction": "in", "number": "+12015550142", "name": "Dana Miller",
                "started_at": "2025-12-25T20:00:00Z", "ended_at": "2025-12-25T20:01:05Z",
                "answered": true, "recorded": true, "note": "Wants a table for six"
            })
        );
        assert!(!out.0.join("aaaa").exists(), "the CRM has it");
        let _ = std::fs::remove_dir_all(&out.0);
    }

    #[tokio::test]
    async fn keeps_it_until_a_200_on_the_call_itself() {
        let (crm, fake) = fake().await;
        let out = Outbox::new(temp("keeps"));
        out.save(&record("bbbb"));
        std::fs::write(sound_path(&out.0, "bbbb"), b"fLaC").unwrap();
        // Not there at all, refusing the sound, and taking the call with anything but a 200.
        assert_eq!(waiting(&out, &Crm::at("http://127.0.0.1:9").unwrap()).await, 1);
        for next in [("/sound", 500, ""), ("/bbbb", 500, ""), ("/bbbb", 202, "")] {
            fake.lock().unwrap().next = vec![next];
            assert_eq!(waiting(&out, &crm).await, 1, "{next:?}");
            assert!(sound_path(&out.0, "bbbb").exists(), "{next:?}");
        }
        // 409: the sound got lost over there, so it goes again.
        fake.lock().unwrap().next = vec![("/bbbb", 409, "")];
        fake.lock().unwrap().got.clear();
        // Another run of Pickup finds it on disk.
        assert_eq!(waiting(&Outbox::new(out.0.clone()), &crm).await, 0);
        let (sound, call) = ("PUT /api/calls/bbbb/sound", "PUT /api/calls/bbbb");
        assert_eq!(paths(&fake), [sound, call, sound, call]);
        let _ = std::fs::remove_dir_all(&out.0);
    }

    #[tokio::test]
    async fn a_call_without_a_recording_says_so() {
        let (crm, fake) = fake().await;
        let out = Outbox::new(temp("without"));
        // Told to record, but there never was a file; and never answered.
        out.save(&record("cccc"));
        assert_eq!(waiting(&out, &crm).await, 0);
        assert_eq!(last(&fake)["recorded"], json!(false));
        out.save(&Record {
            talked: false,
            connected_at: None,
            sound: false,
            note: String::new(),
            ..record("dddd")
        });
        assert_eq!(waiting(&out, &crm).await, 0);
        assert_eq!(
            (&last(&fake)["answered"], &last(&fake)["note"]),
            (&json!(false), &json!(""))
        );
        let _ = std::fs::remove_dir_all(&out.0);
    }

    #[tokio::test]
    async fn waits_for_the_recorder_to_close_the_file() {
        let (crm, fake) = fake().await;
        let out = Outbox::new(temp("unclosed"));
        out.save(&record("eeee"));
        let sound = sound_path(&out.0, "eeee");
        std::fs::write(part_of(&sound), b"samples").unwrap();
        assert_eq!(waiting(&out, &crm).await, 1);
        assert!(paths(&fake).is_empty());
        assert_eq!(out.unclosed(), [(1, sound.clone())]);
        std::fs::rename(part_of(&sound), &sound).unwrap();
        assert_eq!(waiting(&out, &crm).await, 0);
        assert!(out.unclosed().is_empty());
        let _ = std::fs::remove_dir_all(&out.0);
    }

    #[test]
    fn a_call_the_last_run_left_open_ends_when_it_was_last_seen() {
        let out = Outbox::new(temp("recover"));
        out.save(&Record {
            ended_at: None,
            ..record("hhhh")
        });
        out.save(&record("iiii"));
        out.recover();
        let r = out.read("hhhh").unwrap();
        assert_eq!((r.ended_at, r.cut), (Some(r.seen), true));
        assert!(finished(&r, false)["note"].as_str().unwrap().contains(CUT));
        assert_eq!(out.read("iiii"), Some(record("iiii")), "a finished one stays as it is");
        let _ = std::fs::remove_dir_all(&out.0);
    }
}
