//! Debug builds only: `PRETEND_BAR` shows the bar for a made-up iPhone, 3 seconds after the start.
//!
//! - `well`, `one` (one line), `weak` (and a Focus), `lte`, `low`, `charging`, `near` (not on this Wi-Fi),
//!   `gone`, `long` (its name), `waiting` (texts and missed calls), `shared` (no name)
//!   and hold the mouse still on it for the card
//! - `all`: each of them for 4 seconds, over and over.

use std::time::Duration;

use super::card::More;
use super::strip::{Bars, Battery, Strip};
use super::window::{show, Want};

pub const EACH: [&str; 12] = [
    "well", "one", "weak", "lte", "low", "charging", "near", "gone", "long", "waiting", "fewer", "shared",
];

pub fn strip(what: &str) -> Option<Strip> {
    let bars = |first, letters, second| Some(Bars { first, letters, second });
    let battery = |percent, charging| {
        Some(Battery {
            percent,
            charging: Some(charging),
        })
    };
    let well = Strip {
        name: "Robin's iPhone 15 Pro Max".into(),
        connected: true,
        focus: Some(String::new()),
        signal: bars(3, "5G", Some(4)),
        wifi: Some(3),
        battery: battery(82, false),
        texts: 0,
        missed: 0,
        hides: Vec::new(),
    };
    Some(match what {
        "well" => well,
        "one" => Strip {
            name: "Robin's iPhone".into(),
            signal: bars(3, "5G", None),
            ..well
        },
        "weak" => Strip {
            focus: Some("Do Not Disturb".into()),
            signal: bars(2, "5G", Some(1)),
            wifi: Some(1),
            battery: battery(25, false),
            ..well
        },
        "lte" => Strip {
            signal: bars(3, "LTE", Some(0)),
            wifi: Some(2),
            ..well
        },
        "low" => Strip {
            battery: battery(12, false),
            ..well
        },
        "charging" => Strip {
            battery: battery(100, true),
            ..well
        },
        "near" => Strip {
            signal: None,
            wifi: None,
            ..well
        },
        "gone" => Strip {
            connected: false,
            ..well
        },
        "long" => Strip {
            name: "Bartholomew's iPhone 15 Pro Max".into(),
            ..well
        },
        "waiting" => Strip {
            texts: 3,
            missed: 1,
            ..well
        },
        "fewer" => Strip {
            texts: 3,
            missed: 1,
            hides: vec!["name".into(), "texts".into()],
            ..well
        },
        "shared" => Strip {
            name: String::new(),
            focus: Some("Do Not Disturb".into()),
            ..well
        },
        _ => return None,
    })
}

pub fn more(strip: &Strip) -> Option<More> {
    let live = strip.signal.is_some();
    let note = match strip.connected {
        true if live => "Live from your iPhone. Last change at 2:11 PM.",
        true => "Near, over Bluetooth only, so the battery is live. Signal and Wi-Fi show when your iPhone is on this PC's Wi-Fi.",
        false => "Not connected. Last seen at 1:52 PM, with 82% battery.",
    };
    (!strip.name.is_empty()).then(|| More {
        carriers: [Some("Northwind".into()), Some("Calder Mobile".into())],
        letters: "5G",
        network: strip.signal.is_some_and(|s| s.first > 0),
        note: note.into(),
    })
}

pub fn strips() -> Option<Vec<Strip>> {
    let what = std::env::var("PRETEND_BAR").ok()?;
    Some(match what.as_str() {
        "all" => EACH.iter().filter_map(|w| strip(w)).collect(),
        one => strip(one).into_iter().collect(),
    })
}

pub fn start(strips: Vec<Strip>) {
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(3));
        for strip in strips.iter().cycle() {
            show(Want {
                strip: Some(strip.clone()),
                more: more(strip),
                ..Want::default()
            });
            if strips.len() == 1 {
                return;
            }
            std::thread::sleep(Duration::from_secs(4));
        }
    });
}
