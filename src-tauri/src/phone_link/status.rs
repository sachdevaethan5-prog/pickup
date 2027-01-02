//! What the iPhone's own status bar shows, for the bar on this PC: both cellular lines, the Wi-Fi, the
//! battery and the Focus, each with when it was so. This is the one place that has it.
//!
//! The engine hears it from the phone over Wi-Fi and says when something changed. Bluetooth has the
//! battery, and says that by itself, and the first line's bars, which Windows is asked for every [`BARS`].
//! Every [`LOOK`] the engine is asked for the Wi-Fi's strength, and for as long as it's asked it listens to
//! how strong the lines are, so those are there as soon as the phone knows them. Neither while nobody is at
//! this PC or something fills the screen, and not without the bar.
//!
//! It always listens to the one process on the phone that knows the Focus. That also says of each text what
//! conversation it's from, only while it comes, so it's listened to without the bar too: whatever it says
//! goes on to `groups`. When that ends it begins again by itself, whoever is there. Nothing at all happens
//! unless the phone is set up for the live page.
//!
//! No AI tool is given any of it.

use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;
use tokio::sync::mpsc::UnboundedReceiver;
use tokio::sync::watch;
use tokio::time::Instant;

use super::{PhoneLink, Trouble};
use crate::state::now_ms;

const LOOK: Duration = Duration::from_secs(60);
/// How often Windows is asked for the bars the hands-free link has. That's no question to the phone.
const BARS: Duration = Duration::from_secs(2);
/// And while there's no such link.
const NO_BARS: Duration = Duration::from_secs(10);
/// How long what was heard over Wi-Fi counts before those. It's exact, and the link's bars are on a scale of
/// their own.
const FRESH: i64 = 60_000;
/// When a look is due and nobody is there, how soon Pickup sees that they're back. Three questions to
/// Windows that take no time.
const BACK: Duration = Duration::from_secs(5);
/// After it stopped working, the wait before the next try. Twice as long each time, up to [`LOOK`].
const AGAIN: Duration = Duration::from_secs(5);
/// Why the engine stopped listening when the phone only said nothing, as one that sleeps does. It's still
/// connected then.
const QUIET: &str = "the log says nothing";
/// Every how many of those the phone is searched for at another address, which takes two more programs.
const SEARCH: u32 = 6;

/// Everything that's known. `None` is always "not known", never "off" or "none".
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StatusBar {
    /// By their number. The first is the top row on the phone, and taken for the one that has the data.
    pub lines: Vec<Line>,
    /// What Bluetooth has of the first one.
    pub bluetooth: Option<Bluetooth>,
    /// The phone answers on this PC's Wi-Fi. `false`: it's on another one, on none, or asleep.
    pub here: Option<bool>,
    /// Of the Wi-Fi's 3 bars.
    pub wifi: Option<Read<u8>>,
    /// Percent.
    pub battery: Option<Read<u8>>,
    pub charging: Option<Read<bool>>,
    /// The one that's on, or that none is.
    pub focus: Option<Read<Option<Focus>>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Read<T> {
    pub value: T,
    pub when: When,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum When {
    /// It's so now: Pickup would have heard of a change.
    Now,
    /// It was so then (Unix ms).
    At(i64),
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Line {
    pub slot: u8,
    /// Whose it is.
    pub carrier: Option<String>,
    pub signal: Option<Read<Signal>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Signal {
    /// Of 4.
    pub bars: u8,
    pub radio: Radio,
}

/// What the hands-free link says. It's the first line's signal: iOS's own bars of the second changed while
/// this stayed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bluetooth {
    pub signal: Signal,
    pub since: i64,
    /// Nothing newer or more exact is known from Wi-Fi.
    pub counts: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Radio {
    FiveG,
    Lte,
    /// No letters: no network, or an older one, or a satellite.
    None,
    /// There is a network. Bluetooth doesn't say of what kind.
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Focus {
    /// iOS's own, like `com.apple.donotdisturb.mode.default`: what its symbol goes by.
    pub id: String,
    /// As the owner named it, or iOS in the phone's language.
    pub name: String,
}

/// How much newer than iOS's own bars the modem's numbers have to be to count instead. iOS says its own
/// only now and then.
const MISSED: i64 = 450_000;

/// One line's bars and letters. iOS says its own bars, and by which model, but not often. In between the
/// last ones stay a while, with their age.
fn signal(line: &Value, now: i64) -> Option<Read<Signal>> {
    let (own, modem) = (&line["bars"], &line["signal"]);
    let (lte, nr) = (modem["lte"]["rsrp"].as_i64(), modem["nr"]["rsrp"].as_i64());
    let age = |v: &Value| v["age_ms"].as_i64();
    if let (Some(bars), Some(old)) = (own["bars"].as_u64(), age(own)) {
        if age(modem).is_none_or(|new| old - new < MISSED) {
            let model = own["model"].as_str().unwrap_or_default();
            let radio = if model.contains("NewRadio") || (lte.is_some() && nr.is_some()) {
                // Both at once: 5G that LTE keeps up, and then the bars are LTE's.
                Radio::FiveG
            } else if model.contains("LTE") {
                Radio::Lte
            } else {
                Radio::None
            };
            let bars = bars.min(4) as u8;
            return Some(Read {
                value: Signal { bars, radio },
                when: When::At(now - old),
            });
        }
    }
    // Without numbers it may be resting, or on an older network. That isn't "no service".
    let radio = if nr.is_some() { Radio::FiveG } else { Radio::Lte };
    let bars = bars(lte.or(nr)?);
    Some(Read {
        value: Signal { bars, radio },
        when: When::At(now - age(modem)?),
    })
}

/// How many of the 4 bars when iOS doesn't say. A guess that fits one phone: at -106 dBm of 5G it showed
/// 3, at -112 of LTE 1 or 2. Never none: something is heard, however weak, so there is a network.
fn bars(rsrp: i64) -> u8 {
    1 + [-113, -107, -95].iter().filter(|least| rsrp >= **least).count() as u8
}

/// How many of the Wi-Fi's 3. Not Apple's own either: -30 to -38 dBm showed all of them.
fn fan(rssi: i64) -> u8 {
    1 + [-75, -65].iter().filter(|least| rssi >= **least).count() as u8
}

/// Brands on AT&T's network, by how the group code on their SIM starts. From Android's public list
/// (`carrier_list.textpb` in its TelephonyProvider). H2O is there as its company, Locus Telecom.
const ON_ATT: [(&str, &str); 7] = [
    ("2ac9", "Consumer Cellular"),
    ("4201", "Red Pocket"),
    ("44ff", "AirVoice"),
    ("49ff", "H2O"),
    ("62ff", "Pure Talk"),
    ("ddff", "TracFone"),
    ("deff", "TracFone"),
];

/// The phone says "ATT_US" where its status bar has the network's own name. "ATT_MVNO_US" is a brand that
/// only uses AT&T's network, and which one only the code on its SIM says.
fn carrier(bundle: &str, brand: Option<&str>) -> Option<String> {
    let mut parts = bundle.split('_');
    let name = parts.next()?;
    if parts.any(|p| p == "MVNO") {
        let brand = brand.filter(|_| name == "ATT")?.to_lowercase();
        let (_, called) = ON_ATT.iter().find(|(code, _)| brand.starts_with(code))?;
        return Some((*called).into());
    }
    Some(match name {
        "ATT" => "AT&T".into(),
        "TMobile" => "T-Mobile".into(),
        other => other.into(),
    })
}

/// The same thing said again is no news, though its age is counted a little differently each time.
fn put<T: PartialEq>(slot: &mut Option<Read<T>>, value: T, when: When) {
    let same = |old: &Read<T>| {
        old.value == value
            && match (old.when, when) {
                (When::Now, When::Now) => true,
                (When::At(a), When::At(b)) => (a - b).abs() < 1000,
                _ => false,
            }
    };
    if !slot.as_ref().is_some_and(same) {
        *slot = Some(Read { value, when });
    }
}

/// Nobody would tell us of a change any more.
fn past<T>(slot: &mut Option<Read<T>>, now: i64) {
    if let Some(Read {
        when: when @ When::Now, ..
    }) = slot
    {
        *when = When::At(now);
    }
}

impl StatusBar {
    /// What the engine has heard, as of `now`. What it doesn't know stays as it was: another one may have
    /// started since, which begins with nothing.
    fn hear(&mut self, said: &Value, now: i64) {
        let when = |v: &Value| match v["age_ms"].as_i64() {
            Some(age) => When::At(now - age),
            None => When::Now,
        };
        for line in said["lines"].as_array().into_iter().flatten() {
            let Some(slot) = line["slot"].as_u64().and_then(|n| u8::try_from(n).ok()) else {
                continue;
            };
            let at = self.lines.binary_search_by_key(&slot, |l| l.slot);
            let at = at.unwrap_or_else(|at| {
                self.lines.insert(
                    at,
                    Line {
                        slot,
                        ..Line::default()
                    },
                );
                at
            });
            let ours = &mut self.lines[at];
            if let Some(name) = line["carrier"].as_str() {
                ours.carrier = carrier(name, line["brand"].as_str());
            }
            if let Some(Read { value, when }) = signal(line, now) {
                put(&mut ours.signal, value, when);
            }
        }
        let wifi = &said["wifi"];
        if let Some(rssi) = wifi["rssi"].as_i64() {
            put(&mut self.wifi, fan(rssi), when(wifi));
        }
        let battery = &said["battery"];
        if let Some(charging) = battery["charging"].as_bool() {
            put(&mut self.charging, charging, when(battery));
        }
        let percent = battery["percent"].as_u64().and_then(|p| u8::try_from(p).ok());
        // Bluetooth says it as it changes.
        let live = self.battery.as_ref().is_some_and(|b| b.when == When::Now);
        if let (Some(percent), false) = (percent, live) {
            put(&mut self.battery, percent, when(battery));
        }
        let focus = &said["focus"];
        if focus.is_object() {
            let on = focus["id"].as_str().map(|id| Focus {
                id: id.into(),
                name: focus["name"].as_str().unwrap_or_default().into(),
            });
            put(&mut self.focus, on, when(focus));
        }
        self.weigh(now);
    }

    /// The battery as Bluetooth has it, or that it's gone.
    fn bluetooth(&mut self, percent: Option<u8>, now: i64) {
        match percent {
            Some(p) => put(&mut self.battery, p, When::Now),
            None => past(&mut self.battery, now),
        }
    }

    /// The signal the hands-free link has, or that it isn't known any more.
    fn bluetooth_signal(&mut self, signal: Option<Signal>, now: i64) {
        if self.bluetooth.map(|b| b.signal) != signal {
            self.bluetooth = signal.map(|signal| Bluetooth {
                signal,
                since: now,
                counts: true,
            });
        }
        self.weigh(now);
    }

    fn weigh(&mut self, now: i64) {
        let heard = self.heard().map(|s| match s.when {
            When::At(t) => t,
            When::Now => now,
        });
        if let Some(b) = &mut self.bluetooth {
            // That there's no network is so until bars are heard after it.
            let known = |at| now - at <= FRESH && (b.signal.radio != Radio::None || at > b.since);
            b.counts = !heard.is_some_and(known);
        }
    }

    /// What was last heard of the first line over Wi-Fi, while the phone is there.
    fn heard(&self) -> Option<&Read<Signal>> {
        self.lines.first()?.signal.as_ref().filter(|_| self.here == Some(true))
    }

    /// The first line's signal now: iOS's own from Wi-Fi while it's new, and else the hands-free link's.
    pub fn first(&self) -> Option<Signal> {
        let heard = self.heard().map(|s| s.value);
        let Some(Bluetooth { signal, .. }) = self.bluetooth.filter(|b| b.counts) else {
            return heard;
        };
        // Only over Wi-Fi somebody says of what kind the network is.
        let radio = match (signal.radio, heard.map(|h| h.radio)) {
            (Radio::Unknown, Some(kind)) if kind != Radio::None => kind,
            (ours, _) => ours,
        };
        Some(Signal { radio, ..signal })
    }
}

/// When the next look is due.
struct Next {
    at: Instant,
    /// So often in a row it stopped working.
    failed: u32,
}

impl Next {
    fn failed(&mut self) {
        self.at = Instant::now() + (AGAIN * 2u32.pow(self.failed.min(8))).min(LOOK);
        self.failed += 1;
    }

    /// It's due, and somebody is there to see it. While nothing is heard of the phone it's due without them:
    /// a text that comes meanwhile would never be known as a group's.
    async fn due(&self, listening: bool) {
        tokio::time::sleep_until(self.at).await;
        while listening && nobody_looks() {
            tokio::time::sleep(BACK).await;
        }
    }
}

#[cfg(all(windows, not(test)))]
fn nobody_looks() -> bool {
    crate::desktop::held().is_some()
}
#[cfg(any(not(windows), test))]
fn nobody_looks() -> bool {
    false
}

type News = UnboundedReceiver<Value>;

impl PhoneLink {
    /// What's known so far, and where the rest comes, the first time an engine is asked. `search`: the
    /// phone may have another address, if it doesn't answer. `lost`: the engine said it doesn't hear the
    /// phone any more. It would go on with the connection that's gone, and answer all the same.
    async fn look_at_status_bar(&self, search: bool, lost: bool) -> Result<(Value, Option<News>), Trouble> {
        let mut slot = self.engine.lock().await;
        if lost && self.live().is_none() && !self.held() {
            Self::end(&mut slot).await;
        }
        let said = async {
            let e = self.engine(&mut slot, false).await?;
            Ok((e.status_bar().await?, e.news.take()))
        }
        .await;
        // The live phone connects again by itself, and this mustn't take the engine from it.
        let gone = matches!(said, Err(Trouble::Engine | Trouble::Unreachable));
        if gone && search && self.live().is_none() {
            self.moved(&mut slot).await;
        }
        said
    }
}

/// A line of the phone's log about a text that just came, and when the phone wrote it (Unix ms).
fn a_text(said: &Value) -> Option<(i64, &str)> {
    let text = &said["text"];
    Some((text["at"].as_i64()?, text["line"].as_str()?))
}

pub struct PhoneStatusBar {
    bar: watch::Sender<StatusBar>,
    shown: watch::Sender<bool>,
}

impl PhoneStatusBar {
    /// `texts` gets what the phone says of each text that comes ([`a_text`]).
    pub fn start(phone: Arc<PhoneLink>, texts: impl Fn(i64, &str) + Send + Sync + 'static) -> Arc<PhoneStatusBar> {
        let bar = Arc::new(PhoneStatusBar::new());
        let ours = bar.clone();
        tauri::async_runtime::spawn(async move { ours.run(&phone, texts).await });
        #[cfg(windows)]
        {
            let ours = bar.clone();
            tauri::async_runtime::spawn(async move { ours.hands_free().await });
        }
        bar
    }

    fn new() -> PhoneStatusBar {
        PhoneStatusBar {
            bar: watch::Sender::default(),
            shown: watch::Sender::new(false),
        }
    }

    /// The bar is on this PC's screen, or isn't any more.
    pub fn show(&self, on: bool) {
        self.shown.send_if_modified(|was| std::mem::replace(was, on) != on);
    }

    /// What's known now, and every change of it.
    pub fn follow(&self) -> watch::Receiver<StatusBar> {
        self.bar.subscribe()
    }

    /// The battery as Bluetooth has it now, `None` while it isn't connected.
    pub fn bluetooth(&self, percent: Option<u8>) {
        self.change(|bar| bar.bluetooth(percent, now_ms()));
    }

    #[cfg(windows)]
    async fn hands_free(&self) {
        let Ok(mut link) = crate::hfp::indicators::HandsFree::start() else {
            return;
        };
        let mut shown = self.shown.subscribe();
        while shown.wait_for(|on| *on).await.is_ok() {
            if nobody_looks() {
                tokio::time::sleep(BACK).await;
                continue;
            }
            let signal = link.signal().await;
            self.change(|bar| bar.bluetooth_signal(signal, now_ms()));
            tokio::time::sleep(if signal.is_some() { BARS } else { NO_BARS }).await;
        }
    }

    fn change(&self, how: impl FnOnce(&mut StatusBar)) {
        self.bar.send_if_modified(|bar| {
            let old = bar.clone();
            how(bar);
            *bar != old
        });
    }

    async fn run(&self, phone: &Arc<PhoneLink>, texts: impl Fn(i64, &str)) {
        let mut shown = self.shown.subscribe();
        // The engine listens. Without the bar that's all it takes.
        let mut listening = false;
        // Since when, as the engine says it.
        let mut heard: Option<Instant> = None;
        // It stopped, and its connection with it.
        let mut lost = false;
        let mut news: Option<News> = None;
        let mut next = Next {
            at: Instant::now(),
            failed: 0,
        };
        loop {
            let on = *shown.borrow_and_update();
            tokio::select! {
                said = async { news.as_mut()?.recv().await }, if news.is_some() => {
                    if let Some((at, line)) = said.as_ref().and_then(a_text) {
                        texts(at, line);
                        continue;
                    }
                    listening = said.as_ref().is_some_and(|s| s["listening"] == true);
                    let why = said.as_ref().and_then(|s| s["ended"].as_str()).unwrap_or_default();
                    let quiet = why.contains(QUIET);
                    lost = said.is_some() && !listening && !quiet;
                    if listening != heard.is_some() {
                        // One that ends right away each time is asked less and less often.
                        if heard.is_some_and(|since| since.elapsed() >= LOOK) {
                            next.failed = 0;
                        }
                        heard = listening.then(Instant::now);
                        log::info!("phone's log: {}", match (listening, quiet) {
                            (true, _) => "listening",
                            (false, true) => "silent, listening again soon",
                            (false, false) => "not heard any more",
                        });
                    }
                    self.change(|bar| match &said {
                        Some(said) => bar.hear(said, now_ms()),
                        // The engine stopped, for one that may act or with its connection.
                        None => past(&mut bar.focus, now_ms()),
                    });
                    match (listening, said) {
                        (true, _) => {}
                        (false, Some(_)) => next.failed(),
                        (false, None) => {
                            news = None;
                            next.failed();
                        }
                    }
                }
                () = next.due(listening), if on || !listening => {
                    next.at = Instant::now() + LOOK;
                    if !phone.ready() {
                        continue;
                    }
                    match phone.look_at_status_bar(next.failed.is_multiple_of(SEARCH), lost).await {
                        Ok((said, new)) => {
                            news = new.or(news);
                            listening = true;
                            self.change(|bar| {
                                bar.here = Some(true);
                                bar.hear(&said, now_ms());
                            });
                        }
                        Err(_) => {
                            next.failed();
                            self.change(|bar| bar.here = Some(false));
                        }
                    }
                }
                changed = shown.changed() => {
                    if changed.is_err() {
                        return;
                    }
                    if *shown.borrow() {
                        next.at = Instant::now();
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::live::tests::engine;
    use super::*;
    use tokio::sync::mpsc::UnboundedSender;

    const NOW: i64 = 1_800_000_000_000;

    fn said() -> Value {
        json!({
            "listening": true,
            "focus": {"id": "com.apple.donotdisturb.mode.default", "name": "Do Not Disturb", "age_ms": null},
            "lines": [
                {"slot": 1, "carrier": "ATT_NR_US",
                    "bars": {"bars": 3, "model": "NewRadioSignalStrengthModel", "age_ms": 9000},
                    "signal": {"lte": null, "nr": {"rsrp": -106, "snr": 0.3}, "age_ms": 9400}},
                {"slot": 2, "carrier": "ATT_MVNO_US",
                    "bars": {"bars": 1, "model": "Mav5LTE", "age_ms": 10},
                    "signal": {"lte": {"rsrp": -112, "rsrq": -11, "snr": 9.2}, "nr": null, "age_ms": 400}}
            ],
            "wifi": {"rssi": -52, "age_ms": 0},
            "battery": {"percent": 64, "charging": true, "plugged": true, "age_ms": 500}
        })
    }

    fn read<T>(value: T, when: When) -> Option<Read<T>> {
        Some(Read { value, when })
    }

    #[test]
    fn every_value_has_when_it_was_so() {
        let mut bar = StatusBar::default();
        bar.hear(&said(), NOW);
        let line = |slot, carrier: Option<&str>, bars, radio, at| Line {
            slot,
            carrier: carrier.map(str::to_string),
            signal: read(Signal { bars, radio }, When::At(at)),
        };
        let want = StatusBar {
            lines: vec![
                line(1, Some("AT&T"), 3, Radio::FiveG, NOW - 9000),
                line(2, None, 1, Radio::Lte, NOW - 10),
            ],
            bluetooth: None,
            here: None,
            wifi: read(3, When::At(NOW)),
            battery: read(64, When::At(NOW - 500)),
            charging: read(true, When::At(NOW - 500)),
            focus: read(
                Some(Focus {
                    id: "com.apple.donotdisturb.mode.default".into(),
                    name: "Do Not Disturb".into(),
                }),
                When::Now,
            ),
        };
        assert_eq!(bar, want);
    }

    #[test]
    fn a_brand_on_atts_network_is_named_by_its_sim() {
        let on_att = |brand| carrier("ATT_MVNO_US", brand);
        assert_eq!(on_att(Some("62FFFFFF")).as_deref(), Some("Pure Talk"));
        assert_eq!(on_att(Some("ffffffff")), None, "one that isn't in the list");
        assert_eq!(on_att(None), None);
        assert_eq!(
            carrier("Example_MVNO_CA", Some("62ff")),
            None,
            "that code means something else there"
        );
        assert_eq!(carrier("ATT_US", Some("62ff")).as_deref(), Some("AT&T"));
    }

    #[test]
    fn what_a_new_engine_doesnt_know_yet_stays_as_old_as_it_is() {
        let mut bar = StatusBar::default();
        bar.hear(&said(), NOW);
        let before = bar.clone();
        let nothing = json!({"listening": true, "focus": null, "lines": [], "wifi": null, "battery": null});
        bar.hear(&nothing, NOW + 600_000);
        assert_eq!(bar, before);
        // So far it only knows whose line it is.
        let named = json!({"lines": [{"slot": 1, "carrier": "Example_CA", "signal": null}]});
        bar.hear(&named, NOW + 600_000);
        assert_eq!(bar.lines[0].carrier.as_deref(), Some("Example"));
        assert_eq!(bar.lines[0].signal, before.lines[0].signal);
    }

    #[test]
    fn no_service_is_only_what_ios_says_and_no_focus_is_known_too() {
        let mut bar = StatusBar::default();
        let nothing = json!({"lte": null, "nr": null, "age_ms": 0});
        let none = json!({
            "focus": {"id": null, "name": null, "age_ms": 0},
            "lines": [
                {"slot": 1, "signal": nothing, "bars": {"bars": 0, "model": "", "age_ms": 0}},
                {"slot": 2, "signal": nothing},
                {"slot": 3, "signal": {"lte": {"rsrp": -124, "rsrq": -18, "snr": -3.0}, "nr": null, "age_ms": 0}}
            ]
        });
        bar.hear(&none, NOW);
        assert_eq!(bar.focus, read(None, When::At(NOW)));
        let says = |bars, radio| read(Signal { bars, radio }, When::At(NOW));
        let lines: Vec<_> = bar.lines.into_iter().map(|l| l.signal).collect();
        assert_eq!(lines, [says(0, Radio::None), None, says(1, Radio::Lte)]);
    }

    #[test]
    fn bluetooth_has_the_battery_while_its_connected() {
        let mut bar = StatusBar::default();
        bar.bluetooth(Some(65), NOW);
        bar.hear(&said(), NOW);
        assert_eq!(bar.battery, read(65, When::Now));
        assert_eq!(bar.charging, read(true, When::At(NOW - 500)));
        bar.bluetooth(None, NOW + 60_000);
        assert_eq!(bar.battery, read(65, When::At(NOW + 60_000)));
        bar.bluetooth(None, NOW + 90_000);
        assert_eq!(bar.battery, read(65, When::At(NOW + 60_000)));
        bar.hear(&said(), NOW + 120_000);
        assert_eq!(bar.battery, read(64, When::At(NOW + 119_500)));
    }

    #[test]
    fn bluetooth_has_the_first_lines_bars_when_wifi_has_nothing_new() {
        let mut bar = StatusBar::default();
        bar.bluetooth_signal(None, NOW);
        assert_eq!(bar, StatusBar::default());
        let is = |bars, radio| Some(Signal { bars, radio });
        // Not on this Wi-Fi.
        bar.bluetooth_signal(is(2, Radio::Unknown), NOW);
        assert_eq!(bar.first(), is(2, Radio::Unknown));
        // Heard there 9 s ago: that counts for a minute, and then only its letters do.
        bar.here = Some(true);
        bar.hear(&said(), NOW);
        assert_eq!(bar.first(), is(3, Radio::FiveG));
        for (after, bars) in [(50_000, 3), (52_000, 2)] {
            bar.bluetooth_signal(is(2, Radio::Unknown), NOW + after);
            assert_eq!(bar.first(), is(bars, Radio::FiveG));
        }
        // No network, until bars are heard after it.
        let none = is(0, Radio::None);
        bar.hear(&said(), NOW + 60_000);
        bar.bluetooth_signal(none, NOW + 60_000);
        assert_eq!(bar.first(), none);
        bar.hear(&said(), NOW + 80_000);
        assert_eq!(bar.first(), is(3, Radio::FiveG));
        // The link goes, and then the phone from this Wi-Fi.
        bar.bluetooth_signal(None, NOW + 200_000);
        assert_eq!(bar.first(), is(3, Radio::FiveG));
        bar.here = Some(false);
        assert_eq!(bar.first(), None);
    }

    #[test]
    fn ios_own_bars_count_until_the_modems_numbers_are_much_newer() {
        let lte = json!({"rsrp": -98, "rsrq": -11, "snr": 12.0});
        let nr = json!({"rsrp": -101, "snr": 9.0});
        let of = |line: Value| {
            let Read { value, when } = signal(&line, NOW)?;
            Some((value.bars, value.radio, when))
        };
        let own = |model: &str, age: i64| json!({"bars": 1, "model": model, "age_ms": age});
        let modem = |lte: &Value, nr: &Value| json!({"lte": lte, "nr": nr, "age_ms": 5});
        let none = Value::Null;
        for (age, want) in [
            (300_000, (1, Radio::Lte, When::At(NOW - 300_000))),
            (600_000, (3, Radio::Lte, When::At(NOW - 5))),
        ] {
            let line = json!({"bars": own("Mav5LTE", age), "signal": modem(&lte, &none)});
            assert_eq!(of(line), Some(want));
        }
        for (model, lte, nr, radio) in [
            ("Mav5LTE", &lte, &nr, Radio::FiveG),
            ("SomethingElse", &none, &none, Radio::None),
            // The numbers are from before it went over to LTE.
            ("Mav5LTE", &none, &nr, Radio::Lte),
        ] {
            let line = json!({"bars": own(model, 0), "signal": modem(lte, nr)});
            assert_eq!(of(line), Some((1, radio, When::At(NOW))));
        }
        let alone = json!({"bars": own("Mav5LTE", 700_000), "signal": null});
        assert_eq!(of(alone), Some((1, Radio::Lte, When::At(NOW - 700_000))));
        // An engine that never heard them.
        let line = json!({"signal": modem(&lte, &nr)});
        assert_eq!(of(line), Some((3, Radio::FiveG, When::At(NOW - 5))));
        assert_eq!(of(json!({"slot": 1})), None);
    }

    #[test]
    fn stronger_is_never_fewer_bars() {
        for (f, most) in [(bars as fn(i64) -> u8, 4), (fan, 3)] {
            let all: Vec<u8> = (-140..-20).map(f).collect();
            assert!(all.is_sorted());
            assert_eq!(all.last(), Some(&most));
        }
        assert_eq!((bars(-140), fan(-90)), (1, 1));
    }

    #[test]
    fn the_same_again_is_no_news() {
        let bar = PhoneStatusBar::new();
        let mut follow = bar.follow();
        let mut told = |how: &dyn Fn(&mut StatusBar)| {
            bar.change(how);
            follow.has_changed().unwrap() && {
                follow.mark_unchanged();
                true
            }
        };
        assert!(told(&|b| b.hear(&said(), NOW)));
        // Counted a few ms later.
        assert!(!told(&|b| b.hear(&said(), NOW + 7)));
        assert!(told(&|b| b.hear(&said(), NOW + 300_000)));
        assert!(told(&|b| b.bluetooth(Some(64), NOW)));
        assert!(!told(&|b| b.bluetooth(Some(64), NOW + 60_000)));
    }

    #[tokio::test(start_paused = true)]
    async fn slower_tries_the_more_often_it_didnt_work() {
        let mut next = Next {
            at: Instant::now(),
            failed: 0,
        };
        let waits = [0, 5, 10, 20, 40, 60, 60];
        for want in waits {
            let began = Instant::now();
            next.due(false).await;
            assert_eq!(began.elapsed().as_secs(), want);
            next.failed();
        }
    }

    /// A phone link whose engine answers every time, also when it doesn't hear the phone any more. What it's
    /// asked, and where it says its news.
    async fn with_an_engine(name: &str) -> (Arc<PhoneLink>, Asked, UnboundedSender<Value>) {
        let data = std::env::temp_dir().join(format!("pickup-{name}-{}", std::process::id()));
        let link = PhoneLink::with(Arc::new(crate::store::Store::in_memory().unwrap()), &data, true);
        // It's there, but it isn't a program: no new engine starts here.
        let file = concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml");
        link.store.set_setting(super::super::ENGINE, file).unwrap();
        let (mut e, asked) = engine(vec![json!({"result": said()}); 99]);
        let (tell, news) = tokio::sync::mpsc::unbounded_channel();
        (e.launch, e.news) = (link.launch().unwrap(), Some(news));
        *link.engine.lock().await = Some(e);
        (link, asked, tell)
    }
    type Asked = Arc<std::sync::Mutex<Vec<Value>>>;

    fn ended(why: &str) -> Value {
        let mut said = said();
        (said["listening"], said["ended"]) = (json!(false), json!(why));
        said
    }

    #[tokio::test(start_paused = true)]
    async fn an_engine_that_lost_the_phone_makes_way_for_a_new_one() {
        let (link, asked, tell) = with_an_engine("lost").await;
        tell.send(said()).unwrap();
        tell.send(ended("device socket io failed")).unwrap();
        let bar = PhoneStatusBar::new();
        tokio::select! {
            () = bar.run(&link, |_, _| ()) => {}
            () = tokio::time::sleep(Duration::from_secs(30)) => {}
        }
        assert_eq!(asked.lock().unwrap().len(), 1, "it isn't asked again");
        assert!(link.engine.lock().await.is_none());
    }

    #[tokio::test(start_paused = true)]
    async fn a_phone_that_sleeps_keeps_its_connection_and_is_asked_less_often() {
        let (link, asked, tell) = with_an_engine("quiet").await;
        let sleeps = async {
            for n in 1..=99 {
                while asked.lock().unwrap().len() < n {
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
                tell.send(said()).unwrap();
                tokio::time::sleep(Duration::from_secs(12)).await;
                tell.send(ended("unexpected response: the log says nothing")).unwrap();
            }
        };
        let bar = PhoneStatusBar::new();
        tokio::select! {
            () = bar.run(&link, |_, _| ()) => {}
            () = sleeps => {}
            () = tokio::time::sleep(Duration::from_secs(600)) => {}
        }
        assert!(link.engine.lock().await.is_some());
        let times = asked.lock().unwrap().len();
        assert!((8..=13).contains(&times), "{times} times in 10 minutes");
    }

    #[test]
    fn a_text_goes_to_the_groups_and_not_to_the_bar() {
        let line = "eventDetails: <DNDClientEventDetails: 0x1; identifier: 'A1'; bundleIdentifier: com.apple.MobileSMS; \
                    platform: unknown; type: Group-Message; urgency: Default; sender: <DNDContactHandle: 0x2; \
                    contactIdentifier: B2; type: phone; value: 00000000000000da;>; threadIdentifier: 00000000000c4e3a;>";
        let said = json!({"text": {"at": NOW, "line": line}});
        let (at, line) = a_text(&said).unwrap();
        // It's all the groups need.
        let seen = crate::groups::log::parse(at, line, NOW + 5).unwrap();
        assert_eq!((seen.at, seen.sender.as_str()), (NOW, "00000000000000da"));
        assert_eq!(seen.kind, crate::groups::log::Kind::Group("00000000000c4e3a".into()));
        assert_eq!(a_text(&self::said()), None);
    }

    #[tokio::test]
    async fn an_older_engine_has_no_status_bar() {
        let old = json!({"error": {"code": -32601, "message": "Method not found"}});
        let (mut e, asked) = engine(vec![old, json!({"result": said()})]);
        assert_eq!(e.status_bar().await, Err(Trouble::NoEngine));
        assert_eq!(e.status_bar().await, Ok(said()));
        let asked = asked.lock().unwrap();
        assert_eq!(
            (&asked[1]["method"], &asked[1]["params"]),
            (&json!("live/status"), &json!({"on": true}))
        );
    }
}
