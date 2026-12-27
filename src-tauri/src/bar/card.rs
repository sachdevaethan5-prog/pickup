//! What opens out of the bar when the mouse is held still on it: everything in the bar in words, how fresh
//! it is, and two buttons. The bar itself is its first line and stays where it is. Nothing here draws.

use std::sync::Arc;

use super::strip::look;
use super::strip::{Battery, Body, Font, Frame, Strip};

/// Its sizes, before display scaling.
pub mod size {
    pub const LEAST: f32 = 320.0;
    /// The bar's line, up to the first hairline.
    pub const HEAD: f32 = 23.0;
    pub const SIDE: f32 = 16.0;
    pub const ROW: f32 = 32.0;
    pub const LINE: f32 = 20.0;
    pub const NOTE_LINE: f32 = 16.0;
    /// Above and below the rows, over a line of small words, and around the buttons.
    pub const ROWS_APART: f32 = 4.0;
    pub const APART: f32 = 8.0;
    pub const BELOW: f32 = 12.0;
    /// Between what a row is about and what it says.
    pub const GAP: f32 = 12.0;
    pub const SIGN: (f32, f32) = (18.0, 9.0);
    pub const BUTTON: f32 = 32.0;
    pub const BUTTON_CORNER: f32 = 4.0;
    pub const ICON_BUTTON: f32 = 28.0;
    pub const ICON: f32 = 15.0;
}

/// What only the card says. The rest is in the [`Strip`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct More {
    /// Of both lines, while they're known.
    pub carriers: [Option<String>; 2],
    /// The second line's kind of network. The first one's is in the bar.
    pub letters: &'static str,
    /// The first line has a network, though its kind may not be known.
    pub network: bool,
    pub note: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    Settings,
    Open,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Area {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Area {
    fn has(&self, x: f32, y: f32) -> bool {
        (self.x..self.x + self.width).contains(&x) && (self.y..self.y + self.height).contains(&y)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Part {
    /// From edge to edge.
    Hairline(f32),
    Text {
        text: String,
        font: Font,
        muted: bool,
        at: Area,
    },
    /// The first line's bars, and the second one's dots.
    Bars(u8, f32),
    Dots(u8, f32),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Card {
    pub width: f32,
    pub height: f32,
    /// How far in from its left edge the bar begins.
    pub aside: f32,
    pub parts: Vec<Part>,
    pub buttons: [(Button, Area); 2],
}

/// The words on the button.
pub const OPEN: &str = "Open Pickup";

fn line_says(bars: u8, letters: &str) -> String {
    match (bars, letters) {
        (0, "") => "No service".into(),
        (n, "") => format!("{n} of 4 bars"),
        (n, letters) => format!("{letters}, {n} of 4 bars"),
    }
}

fn battery_says(b: Battery) -> String {
    let charging = if b.charging == Some(true) { ", charging" } else { "" };
    format!("{}%{charging}", b.percent)
}

fn waiting(texts: u32, missed: u32) -> String {
    let some = |n: u32, what: &str| (n > 0).then(|| format!("{n} {what}{}", if n == 1 { "" } else { "s" }));
    let all: Vec<String> = [some(texts, "text"), some(missed, "missed call")]
        .into_iter()
        .flatten()
        .collect();
    all.join(", ")
}

/// The bar with the card under it. `measure`: how big a text is when it has this much room.
pub fn under(
    bar: Frame,
    strip: &Strip,
    more: &More,
    (scale, right): (f32, bool),
    measure: impl Fn(&str, Font, f32) -> (f32, f32),
) -> Frame {
    let wide = |text: &str, font| measure(text, font, f32::from(u16::MAX)).0;
    let whole = |v: f32| (v * scale).ceil() / scale;
    let width = whole(bar.width.max(size::LEAST));
    let room = width - 2.0 * (look::EDGE + size::SIDE);
    let left = look::EDGE + size::SIDE;
    // To the pixel where the bar is without the card (`Place::left`).
    let from_middle = |w: f32| (0.5 - w * scale / 2.0).floor() / scale;
    let aside = if right {
        width - bar.width
    } else {
        from_middle(bar.width) - from_middle(width)
    };

    let mut parts = Vec::new();
    let mut y = size::HEAD;
    let mut rows: Vec<(Option<Sign>, String, String)> = Vec::new();
    type Sign = Box<dyn Fn(f32) -> Part>;
    let named = |n: usize| more.carriers[n].clone().unwrap_or_else(|| format!("Line {}", n + 1));
    if strip.connected {
        if let Some(bars) = strip.signal {
            let says = match (bars.first, bars.letters) {
                (0, "") if more.network => "0 of 4 bars".into(),
                (first, letters) => line_says(first, letters),
            };
            rows.push((Some(Box::new(move |y| Part::Bars(bars.first, y))), named(0), says));
            if let Some(second) = bars.second {
                let says = line_says(second, more.letters);
                rows.push((Some(Box::new(move |y| Part::Dots(second, y))), named(1), says));
            }
        }
        if let Some(bars) = strip.wifi {
            rows.push((None, "Wi-Fi".into(), format!("This PC's network, {bars} of 3")));
        }
        if let Some(focus) = &strip.focus {
            let says = if focus.is_empty() { "Off" } else { focus.as_str() };
            rows.push((None, "Focus".into(), says.into()));
        }
        if let Some(battery) = strip.battery {
            rows.push((None, "Battery".into(), battery_says(battery)));
        }
        if strip.texts + strip.missed > 0 {
            let says = waiting(strip.texts, strip.missed);
            rows.push((None, "Waiting in Pickup".into(), says));
        }
    }
    // The bar has the name, unless it's too long for it or switched off there.
    let cut = wide(&strip.name, Font::Name) > look::NAME_AT_MOST || (!strip.name.is_empty() && !strip.shows("name"));
    if cut || !rows.is_empty() {
        parts.push(Part::Hairline(y));
        y += look::EDGE + size::ROWS_APART;
        if cut {
            y += 6.0;
            let height = measure(&strip.name, Font::Whole, room).1;
            parts.push(Part::Text {
                text: strip.name.clone(),
                font: Font::Whole,
                muted: false,
                at: Area {
                    x: left,
                    y,
                    width: room,
                    height,
                },
            });
            y += height + 2.0;
        }
        for (sign, about, says) in rows {
            let mut x = left;
            let of_a_line = sign.is_some();
            if let Some(sign) = sign {
                parts.push(sign(y + (size::ROW - size::SIGN.1) / 2.0));
                x += size::SIGN.0 + size::APART;
            }
            let at = |x, width| Area {
                x,
                y: y + (size::ROW - size::LINE) / 2.0,
                width,
                height: size::LINE,
            };
            let end = left + room;
            let (mut about_wide, mut says_wide) = (wide(&about, Font::Row), wide(&says, Font::Row));
            // The name of a line can be anything, and is what's cut.
            let (gives, stays) = if of_a_line {
                (&mut about_wide, says_wide)
            } else {
                (&mut says_wide, about_wide)
            };
            *gives = gives.min((end - x - stays - size::GAP).max(0.0));
            for (text, muted, at) in [
                (about, false, at(x, about_wide)),
                (says, true, at(end - says_wide, says_wide)),
            ] {
                let font = Font::Row;
                parts.push(Part::Text { text, font, muted, at });
            }
            y += size::ROW;
        }
        y += size::ROWS_APART;
    }
    parts.push(Part::Hairline(y));
    y += look::EDGE + size::APART;
    let height = measure(&more.note, Font::Note, room).1;
    parts.push(Part::Text {
        text: more.note.clone(),
        font: Font::Note,
        muted: true,
        at: Area {
            x: left,
            y,
            width: room,
            height,
        },
    });
    y += height + size::APART;
    let open = whole(wide(OPEN, Font::Row) + 2.0 * size::BELOW);
    let buttons = [
        (
            Button::Settings,
            Area {
                x: look::EDGE + 10.0,
                y: y + (size::BUTTON - size::ICON_BUTTON) / 2.0,
                width: size::ICON_BUTTON,
                height: size::ICON_BUTTON,
            },
        ),
        (
            Button::Open,
            Area {
                x: width - look::EDGE - size::BELOW - open,
                y,
                width: open,
                height: size::BUTTON,
            },
        ),
    ];
    y += size::BUTTON + size::BELOW + look::EDGE;

    let height = whole(y);
    let mut cells = bar.cells;
    cells.iter_mut().for_each(|c| c.x += aside);
    let card = Card {
        width,
        height,
        aside,
        parts,
        buttons,
    };
    Frame {
        width,
        height,
        cells,
        body: Some(Body {
            card: Arc::new(card),
            shown: 1.0,
            x: 0.0,
        }),
    }
}

impl Card {
    pub fn button(&self, x: f32, y: f32) -> Option<Button> {
        self.buttons.iter().find(|(_, at)| at.has(x, y)).map(|(b, _)| *b)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bar::strip::Bars;

    /// Every letter 6 wide, and lines that break where they're full.
    fn measure(text: &str, font: Font, room: f32) -> (f32, f32) {
        let wide = text.chars().count() as f32 * 6.0;
        let high = if font == Font::Note {
            size::NOTE_LINE
        } else {
            size::LINE
        };
        (wide.min(room), (wide / room).ceil() * high)
    }

    fn strip() -> Strip {
        Strip {
            name: "Robin's iPhone".into(),
            connected: true,
            focus: Some(String::new()),
            signal: Some(Bars {
                first: 3,
                letters: "5G",
                second: Some(0),
            }),
            wifi: Some(2),
            battery: Some(Battery {
                percent: 82,
                charging: Some(true),
            }),
            texts: 1,
            missed: 2,
            ..Strip::default()
        }
    }

    fn card(strip: &Strip, right: bool) -> (Frame, Arc<Card>) {
        let more = More {
            carriers: [Some("Northwind".into()), None],
            letters: "LTE",
            network: true,
            note: "Live".into(),
        };
        let bar = strip.laid_out(None, 1.0, |t, f| measure(t, f, 9999.0).0);
        let frame = under(bar, strip, &more, (1.0, right), measure);
        let card = frame.body.clone().unwrap().card;
        (frame, card)
    }

    fn words<'a>(card: &'a Card) -> Vec<&'a str> {
        let text = |p: &'a Part| match p {
            Part::Text { text, .. } => Some(text.as_str()),
            _ => None,
        };
        card.parts.iter().filter_map(text).collect()
    }

    #[test]
    fn it_has_the_bar_in_words_and_nothing_that_is_not_known() {
        let (_, all) = card(&strip(), false);
        let said = [
            ("Northwind", "5G, 3 of 4 bars"),
            ("Line 2", "LTE, 0 of 4 bars"),
            ("Wi-Fi", "This PC's network, 2 of 3"),
            ("Focus", "Off"),
            ("Battery", "82%, charging"),
            ("Waiting in Pickup", "1 text, 2 missed calls"),
        ];
        let mut expected: Vec<&str> = said.iter().flat_map(|(a, b)| [*a, *b]).collect();
        expected.push("Live");
        assert_eq!(words(&all), expected);
        // It has a network until iOS says there's none.
        assert_eq!(line_says(0, ""), "No service");
        let weak = Strip {
            signal: strip().signal.map(|s| Bars {
                first: 0,
                letters: "",
                ..s
            }),
            ..strip()
        };
        assert_eq!(words(&card(&weak, false).1)[1], "0 of 4 bars");
        // The rows are 32 high, and then it's as the design has it.
        assert_eq!(all.height, 23.0 + 9.0 + 6.0 * 32.0 + 25.0 + 52.0 + 1.0);

        let gone = Strip {
            connected: false,
            ..strip()
        };
        assert_eq!(words(&card(&gone, false).1), ["Live"]);
        // A long name of a line gives way to its strength.
        let more = More {
            carriers: [Some("W".repeat(20)), None],
            letters: "LTE",
            network: true,
            note: "Live".into(),
        };
        let bar = strip().laid_out(None, 1.0, |t, f| measure(t, f, 9999.0).0);
        let named = under(bar, &strip(), &more, (1.0, false), measure).body.unwrap().card;
        let text = |says: &str| {
            let at = named.parts.iter().find_map(|p| match p {
                Part::Text { text, at, .. } if text == says => Some(at),
                _ => None,
            });
            at.unwrap()
        };
        let (name, strength) = (text(&"W".repeat(20)), text("5G, 3 of 4 bars"));
        assert_eq!(strength.width, measure("5G, 3 of 4 bars", Font::Row, 9999.0).0);
        assert!(name.x + name.width + size::GAP <= strength.x + 0.01);

        let long = Strip {
            name: "A name that is longer than the bar has room for".into(),
            ..gone
        };
        assert_eq!(words(&card(&long, false).1), [long.name.as_str(), "Live"]);
        // Switched off in the bar: the card has it. Not while others see the screen.
        let mut off = strip();
        off.hides = vec!["name".into(), "texts".into()];
        assert_eq!(words(&card(&off, false).1)[0], off.name);
        off.name.clear();
        assert_eq!(words(&card(&off, false).1)[0], "Northwind");
    }

    #[test]
    fn the_bar_stays_where_it_is() {
        for right in [false, true] {
            let strip = Strip {
                signal: None,
                ..strip()
            };
            let bar = strip.laid_out(None, 1.0, |t, f| measure(t, f, 9999.0).0);
            let (frame, card) = card(&strip, right);
            assert!(card.width == 320.0 && bar.width < 320.0);
            // From the middle or the right edge, as the window is placed.
            let left = |w: f32| if right { -w } else { (0.5 - w / 2.0).floor() };
            for (was, now) in bar.cells.iter().zip(&frame.cells) {
                assert_eq!(left(bar.width) + was.x, left(frame.width) + now.x);
            }
        }
    }

    #[test]
    fn only_its_buttons_can_be_pressed() {
        let (_, card) = card(&strip(), false);
        let middle = |k: usize| {
            let a = card.buttons[k].1;
            card.button(a.x + a.width / 2.0, a.y + a.height / 2.0)
        };
        assert_eq!((middle(0), middle(1)), (Some(Button::Settings), Some(Button::Open)));
        assert_eq!(card.button(card.width / 2.0, 10.0), None);
        assert_eq!(card.button(card.width / 2.0, card.height - 28.0), None);
    }
}
