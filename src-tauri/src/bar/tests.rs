use super::*;
use crate::phone_link::status::{Bluetooth, Focus, Line, Read, When};
use crate::state::PairedDevice;

fn read<T>(value: T) -> Option<Read<T>> {
    Some(Read { value, when: When::Now })
}

fn line(slot: u8, bars: u8, radio: Radio) -> Line {
    Line {
        slot,
        carrier: None,
        signal: read(Signal { bars, radio }),
    }
}

fn phone(connection: ConnectionState) -> DeviceStatus {
    DeviceStatus {
        connection,
        device: Some(PairedDevice {
            id: "1".into(),
            name: "Robin's iPhone".into(),
            model: None,
        }),
        ..DeviceStatus::default()
    }
}

fn all() -> StatusBar {
    StatusBar {
        lines: vec![line(1, 3, Radio::FiveG), line(2, 1, Radio::Lte)],
        bluetooth: None,
        here: Some(true),
        wifi: read(2),
        battery: read(82),
        charging: read(true),
        focus: read(Some(Focus {
            id: "x".into(),
            name: "Sleep".into(),
        })),
    }
}

#[test]
fn it_says_what_is_true_now_and_nothing_old() {
    let near = phone(ConnectionState::Connected);
    let s = says(&near, &all(), signal(&all()), false, (2, 1));
    let bars = Bars {
        first: 3,
        letters: "5G",
        second: Some(1),
    };
    assert_eq!((s.signal, s.wifi, s.texts, s.missed), (Some(bars), Some(2), 2, 1));
    assert_eq!(s.focus.as_deref(), Some("Sleep"));
    let battery = |charging| Some(Battery { percent: 82, charging });
    assert_eq!(s.battery, battery(Some(true)));
    // On another Wi-Fi: only Bluetooth tells of it.
    let away = StatusBar {
        here: Some(false),
        ..all()
    };
    let s = says(&near, &away, signal(&away), false, (0, 0));
    assert_eq!(
        (s.signal, s.wifi, s.focus, s.battery),
        (None, None, None, battery(None))
    );
    assert!(s.connected);
    // No Focus is on: known, and so is one without a name.
    let focus = |on| {
        let bar = StatusBar {
            focus: read(on),
            ..all()
        };
        says(&near, &bar, None, false, (0, 0)).focus
    };
    assert_eq!(focus(None).as_deref(), Some(""));
    let (id, name) = (String::new(), String::new());
    assert_eq!(focus(Some(Focus { id, name })).as_deref(), Some("Focus"));
    // Not there at all.
    let s = says(
        &phone(ConnectionState::Disconnected),
        &away,
        signal(&away),
        false,
        (0, 0),
    );
    assert!(!s.connected && s.battery.is_none());
    // Bluetooth is off, and it's on this Wi-Fi.
    assert!(says(&phone(ConnectionState::Disconnected), &all(), None, false, (0, 0)).connected);
    // Others can see the screen.
    assert_eq!(says(&near, &all(), None, true, (0, 0)).name, "");
    // With its model, where the name is the one iOS gave it.
    let name = |name, model| called(name, Some(model));
    assert_eq!(name("Robin's iPhone", "iPhone16,2"), "Robin's iPhone 15 Pro Max");
    assert_eq!(name("Robin's iPhone", "iPhone99,9"), "Robin's iPhone");
    assert_eq!(name("Pocket", "iPhone16,2"), "Pocket");
    assert_eq!(called("iPhone", None), "iPhone");
    // One line, and one whose bars aren't known.
    let one = StatusBar {
        lines: vec![line(1, 0, Radio::None)],
        ..all()
    };
    assert_eq!(
        signal(&one),
        Some(Bars {
            first: 0,
            letters: "",
            second: None
        })
    );
    let unknown = StatusBar {
        lines: vec![Line::default()],
        ..all()
    };
    assert_eq!(signal(&unknown), None);
}

#[test]
fn it_is_on_unless_switched_off() {
    assert!(is_on(None) && is_on(Some("true")) && !is_on(Some("false")));
}

#[test]
fn a_signal_that_flickers_does_not_flicker_here() {
    let bars = |first| {
        Some(Bars {
            first,
            letters: "5G",
            second: None,
        })
    };
    let start = Instant::now();
    let at = |ms| start + Duration::from_millis(ms);
    let mut s = Steady::default();
    assert_eq!(s.signal(bars(3), at(0)), bars(3), "the first one at once");
    assert!(!s.waits());
    assert_eq!(s.signal(bars(2), at(1000)), bars(3));
    assert!(s.waits());
    assert_eq!(s.signal(bars(3), at(2000)), bars(3));
    assert!(!s.waits(), "and nothing is left to wait for");
    assert_eq!(s.signal(bars(1), at(3000)), bars(3));
    assert_eq!(s.signal(bars(1), at(4900)), bars(3));
    assert_eq!(s.signal(bars(1), at(5000)), bars(1), "it stayed");
    assert_eq!(s.signal(bars(2), at(8000)), bars(1));
    assert_eq!(s.signal(None, at(8100)), None, "not known any more: at once");
}

#[test]
fn the_card_says_how_fresh_it_is() {
    let near = phone(ConnectionState::Connected);
    let of = |phone: &DeviceStatus, bar: &StatusBar| {
        let strip = says(phone, bar, signal(bar), false, (0, 0));
        note(&strip, bar, now_ms())
    };
    assert!(of(&near, &all()).starts_with("Live from your iPhone. Last change at "));
    let new = StatusBar { lines: vec![], ..all() };
    assert!(of(&near, &new).starts_with("Just connected."));
    let away = |here| StatusBar { here, ..all() };
    assert!(of(&near, &away(Some(false))).contains("on this PC's Wi-Fi"));
    assert!(of(&near, &away(None)).ends_with(" once the screen link is paired in Settings."));
    // Bluetooth has the bars of one line.
    let bluetooth = |here| {
        let mut bar = away(here);
        bar.bluetooth = Some(Bluetooth {
            signal: Signal {
                bars: 2,
                radio: Radio::Unknown,
            },
            since: 0,
            counts: true,
        });
        bar
    };
    let bars = |first, letters, second| Some(Bars { first, letters, second });
    assert_eq!(signal(&bluetooth(Some(false))), bars(2, "", None));
    assert_eq!(signal(&bluetooth(Some(true))), bars(2, "5G", Some(1)));
    for here in [Some(false), None] {
        assert!(of(&near, &bluetooth(here)).contains("the battery and the signal bars are live. The rest "));
    }
    let gone = phone(ConnectionState::Disconnected);
    let nothing = StatusBar {
        battery: None,
        ..away(None)
    };
    assert_eq!(
        of(&gone, &nothing),
        "Not connected. Nothing is known about your iPhone yet."
    );
    assert!(of(&gone, &away(None)).starts_with("Not connected. Last seen at "));
    let seen = |t| StatusBar {
        battery: Some(Read {
            value: 82,
            when: When::At(t),
        }),
        ..away(None)
    };
    let said = of(&gone, &seen(now_ms()));
    assert!(said.starts_with("Not connected. Last seen at ") && said.ends_with(", with 82% battery."));
    let said = of(&gone, &seen(now_ms() - 5 * 86_400_000));
    assert!(said.contains("Last seen on ") && said.contains(" at "), "{said}");
}

#[test]
fn a_line_is_called_what_you_call_it() {
    let mut bar = all();
    bar.lines[0].carrier = Some("Northwind".into());
    let named = |names| more(&Strip::default(), &bar, names, 0).carriers;
    let found = [Some("Northwind".to_string()), None];
    assert_eq!(named(None), found);
    assert_eq!(named(Some("not a list")), found);
    assert_eq!(
        named(Some(r#"["", "Calder Mobile"]"#)),
        [found[0].clone(), Some("Calder Mobile".into())]
    );
}

#[test]
fn what_waits_in_pickup_is_no_change_of_the_iphone() {
    let near = phone(ConnectionState::Connected);
    let strip = |bar: &StatusBar, waits| says(&near, bar, signal(bar), false, waits);
    let mut changed = Changed::default();
    assert_eq!(changed.at(&strip(&all(), (0, 0)), 10), 10);
    assert_eq!(changed.at(&strip(&all(), (3, 1)), 20), 10);
    let other = StatusBar {
        battery: read(81),
        ..all()
    };
    assert_eq!(changed.at(&strip(&other, (3, 1)), 30), 30);
}
