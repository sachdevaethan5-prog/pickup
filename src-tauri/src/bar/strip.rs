//! What's in the bar, where each sign of it goes, and how it gets from one state to the next. Nothing here
//! draws or asks Windows for anything.

use std::sync::Arc;
use std::time::Duration;

use super::card::Card;

/// Every size, color and time of the bar, before display scaling. The rest of `bar` has none of its own.
pub mod look {
    use std::time::Duration;

    /// 0xRRGGBB.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct Colors {
        pub ground: u32,
        pub edge: u32,
        pub text: u32,
        /// The name of an iPhone that isn't connected.
        pub dim: u32,
        /// A bar, a dot or an arc that isn't lit.
        pub off: u32,
        /// The part of the battery that's used up.
        pub rest: u32,
        pub charging: u32,
        pub low: u32,
        /// What waits for you. It's the accent picked in Windows, if that's known.
        pub accent: u32,
        /// In the card: words that say something, a hairline, and its buttons, also with the mouse on them.
        pub muted: u32,
        pub line: u32,
        pub button: u32,
        pub button_edge: u32,
        pub button_on: u32,
        pub icon_on: u32,
    }
    pub const DARK: Colors = Colors {
        ground: 0x202021,
        edge: 0x434343,
        text: 0xffffff,
        dim: 0x999999,
        off: 0x6e6e6e,
        rest: 0x909090,
        charging: 0x6ccb5f,
        low: 0xff6b5e,
        accent: 0x63cadb,
        muted: 0xcfcfcf,
        line: 0x333333,
        button: 0x2d2d2d,
        button_edge: 0x3c3c3c,
        button_on: 0x343434,
        icon_on: 0x313131,
    };
    pub const LIGHT: Colors = Colors {
        ground: 0xf3f3f3,
        edge: 0xbdbdbd,
        text: 0x1a1a1a,
        dim: 0x5e5e5e,
        off: 0x929292,
        rest: 0x6b6b6b,
        charging: 0x0f7b0f,
        low: 0xc42b1c,
        accent: 0x157588,
        muted: 0x5e5e5e,
        line: 0xe0e0e0,
        button: 0xfbfbfb,
        button_edge: 0xd6d6d6,
        button_on: 0xf6f6f6,
        icon_on: 0xe5e5e5,
    };

    /// With its edge, which it has left, right and below.
    pub const HEIGHT: f32 = 24.0;
    pub const EDGE: f32 = 1.0;
    pub const CORNER: f32 = 8.0;
    pub const PADDING: f32 = 12.0;
    /// Between the name, a word and the signs, between two signs, and between a sign and its number.
    pub const GROUPS_APART: f32 = 12.0;
    pub const APART: f32 = 7.0;
    pub const CLOSE: f32 = 4.0;

    pub const NAME_AT_MOST: f32 = 160.0;
    pub const FONT: f32 = 12.0;
    /// In the card.
    pub const ROW_FONT: f32 = 14.0;

    pub const BARS_WIDE: f32 = 18.0;
    pub const BARS: [f32; 4] = [3.0, 5.0, 7.0, 9.0];
    /// With one line only.
    pub const BARS_ALONE: [f32; 4] = [3.0, 6.0, 9.0, 12.0];
    pub const BAR: f32 = 3.0;
    pub const BAR_STEP: f32 = 5.0;
    pub const BAR_CORNER: f32 = 1.2;
    pub const DOT: f32 = 3.0;
    pub const DOTS_BELOW: f32 = 2.0;
    pub const FAN: (f32, f32) = (16.0, 12.0);
    pub const SMALL: f32 = 12.0;
    /// The pill, and the nub beside it.
    pub const PILL: (f32, f32) = (30.0, 14.0);
    pub const PILL_CORNER: f32 = 4.0;
    pub const NUB: (f32, f32) = (2.0, 6.0);
    pub const BOLT: (f32, f32) = (6.0, 10.0);

    /// The battery is low from here on down.
    pub const LOW: u8 = 20;

    /// The bar hangs this far from the right edge with that place in Settings.
    pub const RIGHT_BY: f32 = 152.0;
    /// While the mouse is on it.
    pub const GLASS: f32 = 0.14;
    pub const GLASS_WITHIN: f32 = 4.0;
    pub const GLASS_TAKES: Duration = Duration::from_millis(120);

    /// The mouse held still on it for this long, and moved less than this, opens the card.
    pub const RESTS: Duration = Duration::from_millis(500);
    pub const RESTS_WITHIN: f32 = 4.0;
    /// It closes this long after the mouse is further from it than this.
    pub const CLOSES_AFTER: Duration = Duration::from_millis(300);
    pub const CLOSES_BEYOND: f32 = 8.0;

    /// A change moves on a spring: how fast it settles, and how fast it swings meanwhile. Stopped after
    /// [`MOVES`], when nobody can see the rest of it.
    pub const SETTLES: f32 = 13.5;
    pub const SWINGS: f32 = 11.74;
    pub const MOVES: Duration = Duration::from_millis(450);
    /// From the screen's bare edge down to its place, and up over the edge again.
    pub const SLIDES_IN: Duration = Duration::from_millis(300);
    pub const SLIDES_OUT: Duration = Duration::from_millis(200);
    /// What joins comes in on the way.
    pub const JOINS: (Duration, Duration) = (Duration::from_millis(100), Duration::from_millis(240));
    /// The same for all of it, when something that hung there goes back into the bar.
    pub const RETURNS: (Duration, Duration) = (Duration::from_millis(140), Duration::from_millis(280));
    /// What's in the card comes in on the way, and is gone after this when it closes.
    pub const OPENS: (Duration, Duration) = (Duration::from_millis(100), Duration::from_millis(260));
    pub const CLOSES: Duration = Duration::from_millis(80);
    /// A short word about a change stays this long, and then goes in this time.
    pub const WORD_STAYS: Duration = Duration::from_millis(2000);
    pub const WORD_GOES: Duration = Duration::from_millis(100);
}

/// What the bar says. A value that isn't known isn't in it, and then there's no sign for it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Strip {
    /// Empty: nobody may read it now.
    pub name: String,
    pub connected: bool,
    /// The name of the one that's on. Empty: none is.
    pub focus: Option<String>,
    pub signal: Option<Bars>,
    pub wifi: Option<u8>,
    pub battery: Option<Battery>,
    pub texts: u32,
    pub missed: u32,
    /// What's switched off in Settings, as the page calls it (`NotchPart`). The card still has it.
    pub hides: Vec<String>,
}

/// The line that has the data, and the other one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bars {
    pub first: u8,
    /// For the card.
    pub letters: &'static str,
    pub second: Option<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Battery {
    pub percent: u8,
    pub charging: Option<bool>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Sign {
    Name {
        text: String,
        off: bool,
    },
    Moon,
    NoPhone,
    Bars {
        first: u8,
        second: Option<u8>,
    },
    Fan(u8),
    Battery(Battery),
    Texts(String),
    Missed(String),
    /// For a moment, about a change.
    Word(String),
}

impl Sign {
    fn same_kind(&self, other: &Sign) -> bool {
        std::mem::discriminant(self) == std::mem::discriminant(other)
    }
}

/// How wide a text is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Font {
    Name,
    Strong,
    /// In the card: a row, the whole of a name that's cut in the bar, and small words. The last two may
    /// take more than one line.
    Row,
    Whole,
    Note,
}

impl Strip {
    /// What to say for a moment when it was `before`: what you changed yourself, or have to know about.
    /// Nothing while others see the screen, when the name isn't there either.
    pub fn word(&self, before: &Strip) -> Option<String> {
        if self.name.is_empty() || !self.shows("words") {
            return None;
        }
        if self.connected != before.connected {
            return Some(if self.connected { "Connected" } else { "Not connected" }.into());
        }
        let charging = |s: &Strip| s.battery.and_then(|b| b.charging);
        if charging(self) == Some(true) && charging(before) == Some(false) {
            return Some("Charging".into());
        }
        match (&self.focus, &before.focus) {
            (Some(now), Some(was)) if now != was && now.is_empty() => Some("Focus off".into()),
            (Some(now), Some(was)) if now != was => Some(now.clone()),
            _ => None,
        }
    }

    pub fn shows(&self, part: &str) -> bool {
        !self.hides.iter().any(|h| h == part)
    }

    /// Nothing in it now. Then there's no bar either.
    pub fn is_blank(&self) -> bool {
        self.signs(None).is_empty()
    }

    /// The signs, each with the room before it.
    fn signs(&self, word: Option<&str>) -> Vec<(f32, Sign)> {
        let mut signs = Vec::new();
        let who = [
            (!self.name.is_empty() && self.shows("name")).then(|| Sign::Name {
                text: self.name.clone(),
                off: !self.connected,
            }),
            (self.connected && self.shows("focus") && self.focus.as_ref().is_some_and(|f| !f.is_empty()))
                .then_some(Sign::Moon),
            (!self.connected).then_some(Sign::NoPhone),
        ];
        for sign in who.into_iter().flatten() {
            signs.push((if signs.is_empty() { 0.0 } else { look::APART }, sign));
        }
        if let Some(word) = word {
            signs.push((look::GROUPS_APART, Sign::Word(word.into())));
        }
        if !self.connected {
            return signs;
        }
        let mut before = if signs.is_empty() { 0.0 } else { look::GROUPS_APART };
        let mut push = |sign| signs.push((std::mem::replace(&mut before, look::APART), sign));
        // 5G or LTE is only in the card. It's known just while the phone is on this Wi-Fi, and then the
        // iPhone leaves it out too: its internet doesn't go over that.
        if let Some(Bars { first, second, .. }) = self.signal.filter(|_| self.shows("signal")) {
            push(Sign::Bars { first, second });
        }
        if let Some(wifi) = self.wifi.filter(|_| self.shows("wifi")) {
            push(Sign::Fan(wifi));
        }
        if let Some(battery) = self.battery.filter(|_| self.shows("battery")) {
            push(Sign::Battery(battery));
        }
        let count = |n: u32| if n > 99 { "99+".into() } else { n.to_string() };
        if self.texts > 0 && self.shows("texts") {
            push(Sign::Texts(count(self.texts)));
        }
        if self.missed > 0 && self.shows("calls") {
            push(Sign::Missed(count(self.missed)));
        }
        signs
    }

    /// Where everything goes, on whole pixels at this scale.
    pub fn laid_out(&self, word: Option<&str>, scale: f32, wide: impl Fn(&str, Font) -> f32) -> Frame {
        let whole = |v: f32| (v * scale).ceil() / scale;
        let mut x = look::EDGE + look::PADDING;
        let mut cells = Vec::new();
        for (room, sign) in self.signs(word) {
            x = whole(x + room);
            let width = match &sign {
                Sign::Name { text, .. } => wide(text, Font::Name).min(look::NAME_AT_MOST),
                Sign::Moon | Sign::NoPhone => look::SMALL,
                Sign::Bars { .. } => look::BARS_WIDE,
                Sign::Word(text) => wide(text, Font::Strong),
                Sign::Fan(_) => look::FAN.0,
                Sign::Battery(_) => look::PILL.0 + 1.0 + look::NUB.0,
                Sign::Texts(text) | Sign::Missed(text) => look::SMALL + look::CLOSE + wide(text, Font::Strong),
            };
            cells.push(Cell {
                sign,
                x,
                width,
                shown: 1.0,
            });
            x += width;
        }
        Frame {
            width: whole(whole(x) + look::PADDING + look::EDGE),
            height: look::HEIGHT,
            cells,
            body: None,
        }
    }
}

/// One picture of the bar.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Frame {
    pub width: f32,
    pub height: f32,
    pub cells: Vec<Cell>,
    pub body: Option<Body>,
}

/// What's in the card, under the bar's own line.
#[derive(Debug, Clone, PartialEq)]
pub struct Body {
    pub card: Arc<Card>,
    /// How much of it there is to see.
    pub shown: f32,
    /// Where it begins, from the frame's left edge. It's laid out for the open card, and the frame shows
    /// the middle of it, or the right side, while it grows.
    pub x: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Cell {
    pub sign: Sign,
    /// From the bar's left edge.
    pub x: f32,
    pub width: f32,
    /// 0 is not there yet, 1 is there.
    pub shown: f32,
}

/// On its way from one picture to the next: the shape first, and what's in it follows.
#[derive(Debug, Clone)]
pub struct Motion {
    pub from: Frame,
    pub to: Frame,
}

impl Motion {
    /// Before it moves, a word that leaves fades. Every other sign that leaves is just gone.
    fn waits(&self) -> Duration {
        let word = |f: &Frame| f.cells.iter().any(|c| matches!(c.sign, Sign::Word(_)));
        if word(&self.from) && !word(&self.to) {
            look::WORD_GOES
        } else {
            Duration::ZERO
        }
    }

    /// The picture after this long, and whether there's more to come.
    pub fn at(&self, passed: Duration) -> (Frame, bool) {
        let waits = self.waits();
        let Some(passed) = passed.checked_sub(waits) else {
            let mut frame = self.from.clone();
            for cell in &mut frame.cells {
                if matches!(cell.sign, Sign::Word(_)) {
                    cell.shown *= 1.0 - passed.as_secs_f32() / waits.as_secs_f32();
                }
            }
            return (frame, true);
        };
        // What only changes in its place is there at once.
        let same_box = (self.from.width, self.from.height) == (self.to.width, self.to.height);
        if passed >= look::MOVES || same_box {
            return (self.to.clone(), false);
        }
        let moved = spring(passed.as_secs_f32());
        let mix = |a: f32, b: f32| a + (b - a) * moved;
        let (from, to) = if self.from.height == self.to.height {
            look::JOINS
        } else {
            look::RETURNS
        };
        let joined = (passed.saturating_sub(from).as_secs_f32() / (to - from).as_secs_f32()).min(1.0);
        let cells = self.to.cells.iter().map(|new| {
            let old = self.from.cells.iter().find(|c| c.sign.same_kind(&new.sign));
            let was = old.map_or(0.0, |o| o.shown);
            Cell {
                x: old.map_or(new.x, |o| mix(o.x, new.x)),
                shown: was + (1.0 - was) * joined,
                ..new.clone()
            }
        });
        let frame = Frame {
            width: mix(self.from.width, self.to.width),
            // Never less than the bar's own.
            height: mix(self.from.height, self.to.height).max(look::HEIGHT),
            cells: cells.collect(),
            body: self.body(passed, moved),
        };
        (frame, true)
    }

    fn body(&self, passed: Duration, moved: f32) -> Option<Body> {
        let mix = |a: f32, b: f32| a + (b - a) * moved;
        match (&self.from.body, &self.to.body) {
            (from, Some(to)) => {
                let (was, x) = from.as_ref().map_or((0.0, -to.card.aside), |b| (b.shown, b.x));
                let (start, end) = look::OPENS;
                let come = passed.saturating_sub(start).as_secs_f32() / (end - start).as_secs_f32();
                Some(Body {
                    card: to.card.clone(),
                    shown: was + (1.0 - was) * come.min(1.0),
                    x: mix(x, 0.0),
                })
            }
            (Some(from), None) => {
                let left = 1.0 - passed.as_secs_f32() / look::CLOSES.as_secs_f32();
                (left > 0.0).then(|| Body {
                    card: from.card.clone(),
                    shown: from.shown * left,
                    x: mix(from.x, -from.card.aside),
                })
            }
            (None, None) => None,
        }
    }

    /// No picture on the way is bigger: the spring goes a little too far first.
    pub fn biggest(&self) -> (f32, f32) {
        let most = |from: f32, to: f32| from.max(to) + (to - from).abs() * 0.03;
        (
            most(self.from.width, self.to.width),
            most(self.from.height, self.to.height),
        )
    }
}

/// How much of it is over the screen's edge after this long, from 0 to 1. No spring: a gap would open above it.
pub fn over_the_edge(out: bool, passed: Duration) -> f32 {
    let takes = if out { look::SLIDES_OUT } else { look::SLIDES_IN };
    let t = (passed.as_secs_f32() / takes.as_secs_f32()).min(1.0);
    if out {
        return t * t;
    }
    // cubic-bezier(0.2, 0.8, 0.2, 1), as the page has it: look for the point on the curve that's at `t`.
    let on = |s: f32, a: f32, b: f32| 3.0 * (1.0 - s) * s * ((1.0 - s) * a + s * b) + s * s * s;
    let (mut low, mut high) = (0.0, 1.0);
    for _ in 0..16 {
        let middle = (low + high) / 2.0;
        if on(middle, 0.2, 0.2) < t {
            low = middle;
        } else {
            high = middle;
        }
    }
    1.0 - on(high, 0.8, 1.0)
}

/// How far something on a spring has come, from 0 to 1 and a little over.
fn spring(seconds: f32) -> f32 {
    let at = look::SWINGS * seconds;
    1.0 - (-look::SETTLES * seconds).exp() * (at.cos() + look::SETTLES / look::SWINGS * at.sin())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wide(text: &str, _: Font) -> f32 {
        text.chars().count() as f32 * 6.0
    }

    #[test]
    fn it_slides_over_the_edge_and_back() {
        let at = |out, ms| (over_the_edge(out, Duration::from_millis(ms)) * 1000.0).round() / 1000.0;
        // (t / 200)², slow first.
        assert_eq!(
            [0, 50, 100, 200, 900].map(|ms| at(true, ms)),
            [0.0, 0.063, 0.25, 1.0, 1.0]
        );
        // The curve the page comes down on, as a browser has it.
        assert_eq!([0, 300, 900].map(|ms| at(false, ms)), [1.0, 0.0, 0.0]);
        assert!(
            (at(false, 60) - 0.32).abs() < 0.01 && (at(false, 150) - 0.054).abs() < 0.01,
            "{} {}",
            at(false, 60),
            at(false, 150)
        );
    }

    pub fn well() -> Strip {
        Strip {
            name: "Robin's iPhone".into(),
            connected: true,
            signal: Some(Bars {
                first: 3,
                letters: "5G",
                second: Some(4),
            }),
            wifi: Some(3),
            battery: Some(Battery {
                percent: 82,
                charging: Some(false),
            }),
            ..Strip::default()
        }
    }

    fn kinds(s: &Strip) -> Vec<Sign> {
        s.laid_out(None, 1.0, wide).cells.into_iter().map(|c| c.sign).collect()
    }

    #[test]
    fn what_isnt_known_has_no_sign() {
        assert_eq!(kinds(&well()).len(), 4);
        let near = Strip {
            signal: None,
            wifi: None,
            ..well()
        };
        assert!(matches!(
            kinds(&near)[..],
            [Sign::Name { off: false, .. }, Sign::Battery(_)]
        ));
        // Not connected: nothing old, whatever is still in it.
        let gone = Strip {
            connected: false,
            focus: Some("Sleep".into()),
            texts: 3,
            ..well()
        };
        assert!(matches!(
            kinds(&gone)[..],
            [Sign::Name { off: true, .. }, Sign::NoPhone]
        ));
        // Shared with others: no name.
        let hidden = Strip {
            name: String::new(),
            ..well()
        };
        assert_eq!(hidden.laid_out(None, 1.0, wide).cells[0].x, 13.0);
    }

    #[test]
    fn what_is_switched_off_is_only_in_the_card() {
        let all = Strip {
            focus: Some("Work".into()),
            texts: 2,
            missed: 1,
            ..well()
        };
        let without = |parts: &[&str]| Strip {
            hides: parts.iter().map(|p| p.to_string()).collect(),
            ..all.clone()
        };
        let each = ["name", "focus", "signal", "wifi", "battery", "texts", "calls"];
        for (n, part) in each.iter().enumerate() {
            let mut left = kinds(&all);
            left.remove(n);
            assert_eq!(kinds(&without(&[part])), left, "{part}");
        }
        assert_eq!(kinds(&without(&["words", "a part from a newer Pickup"])), kinds(&all));
        // The words about a change.
        let quiet = without(&["words"]);
        let was = Strip {
            focus: Some(String::new()),
            ..quiet.clone()
        };
        assert_eq!(quiet.word(&was), None);
        assert_eq!(without(&["name"]).word(&was).as_deref(), Some("Work"));
        // Nothing left: no bar. An iPhone that isn't there is still told.
        assert!(without(&each).is_blank() && !all.is_blank());
        let gone = Strip {
            connected: false,
            ..without(&each)
        };
        assert!(matches!(kinds(&gone)[..], [Sign::NoPhone]));
    }

    #[test]
    fn it_is_as_wide_as_what_it_says_and_a_long_name_is_cut() {
        let f = well().laid_out(None, 1.0, wide);
        let name = "Robin's iPhone".len() as f32 * 6.0;
        assert_eq!(f.width, 13.0 + name + 12.0 + 18.0 + 7.0 + 16.0 + 7.0 + 33.0 + 13.0);
        let long = Strip {
            name: "x".repeat(60),
            ..well()
        };
        assert_eq!(long.laid_out(None, 1.0, wide).cells[0].width, look::NAME_AT_MOST);
        // Whole pixels at any scale.
        for scale in [1.25, 1.5, 2.0] {
            let f = well().laid_out(None, scale, |t, _| t.len() as f32 * 6.13);
            for v in f.cells.iter().map(|c| c.x).chain([f.width]) {
                assert!((v * scale - (v * scale).round()).abs() < 0.01, "{v} at {scale}");
            }
        }
    }

    #[test]
    fn a_change_moves_once_and_ends_exactly_there() {
        let ms = Duration::from_millis;
        let (from, to) = (well(), Strip { texts: 2, ..well() });
        let (from, to) = (from.laid_out(None, 1.0, wide), to.laid_out(None, 1.0, wide));
        let m = Motion {
            from: from.clone(),
            to: to.clone(),
        };
        assert_eq!(m.at(ms(0)).0.width, from.width);
        let mut widest: f32 = 0.0;
        for t in 0..450 {
            let (f, more) = m.at(ms(t));
            assert!(more);
            widest = widest.max(f.width);
        }
        assert!(
            widest > to.width && widest <= m.biggest().0,
            "it swings, inside its window"
        );
        let count = |t| m.at(ms(t)).0.cells.last().unwrap().shown;
        assert_eq!(
            (count(100), count(240)),
            (0.0, 1.0),
            "the shape first, then what's in it"
        );
        let nearly = m.at(ms(449)).0.width;
        assert!((nearly - to.width).abs() < 0.2, "no jump at the end: {nearly}");
        assert_eq!(m.at(look::MOVES), (to.clone(), false));
        // A new number in the same place moves nothing.
        let mut other = well();
        other.battery.as_mut().unwrap().percent = 81;
        let m = Motion {
            from: from.clone(),
            to: other.laid_out(None, 1.0, wide),
        };
        assert_eq!(m.at(ms(0)), (m.to.clone(), false));
        // Another change on the way goes on from the picture that's there.
        let m = Motion { from: from.clone(), to };
        let (now, _) = m.at(ms(90));
        let back = Motion {
            from: now.clone(),
            to: from,
        };
        assert_eq!(back.at(ms(0)).0.width, now.width);
    }

    #[test]
    fn what_hung_there_goes_back_into_the_bar() {
        let to = well().laid_out(None, 1.0, wide);
        let from = Frame {
            width: 400.0,
            height: 120.0,
            ..Frame::default()
        };
        let m = Motion { from, to: to.clone() };
        let at = |ms| m.at(Duration::from_millis(ms)).0;
        assert_eq!((at(0).width, at(0).height), (400.0, 120.0), "as big as it was");
        assert!(at(140).cells.iter().all(|c| c.shown == 0.0) && at(280).cells.iter().all(|c| c.shown == 1.0));
        assert!((0..450).all(|ms| at(ms).height >= look::HEIGHT));
        assert_eq!(m.at(look::MOVES), (to, false));
    }

    #[test]
    fn the_card_grows_out_of_the_bar_and_back() {
        let bar = well().laid_out(None, 1.0, wide);
        let size = |t: &str, f, _| (wide(t, f), 20.0);
        let card = crate::bar::card::under(bar.clone(), &well(), &Default::default(), (1.0, false), size);
        let aside = card.body.as_ref().unwrap().card.aside;
        assert!(aside > 0.0);
        let ms = Duration::from_millis;
        let line = |f: &Frame| f.cells.iter().map(|c| c.x - f.width / 2.0).collect::<Vec<_>>();
        let opens = Motion {
            from: bar.clone(),
            to: card.clone(),
        };
        let closes = Motion {
            from: card.clone(),
            to: bar.clone(),
        };
        for (motion, at) in (0..450).step_by(10).flat_map(|t| [(&opens, ms(t)), (&closes, ms(t))]) {
            let f = motion.at(at).0;
            for (x, was) in line(&f).iter().zip(line(&bar)) {
                assert!((x - was).abs() < 0.6, "the bar's own line doesn't move");
            }
            assert!(f.cells.iter().all(|c| c.shown == 1.0));
        }
        let shown = |m: &Motion, t| m.at(ms(t)).0.body.map(|b| b.shown);
        assert_eq!(shown(&opens, 100), Some(0.0));
        assert_eq!(shown(&opens, 260), Some(1.0));
        assert_eq!(shown(&closes, 80), None);
        // Closed on the way: on from what's there.
        let half = opens.at(ms(180)).0;
        let was = half.body.as_ref().unwrap().shown;
        let back = Motion {
            from: half,
            to: bar.clone(),
        };
        assert_eq!(shown(&back, 0), Some(was));
        assert_eq!(back.at(look::MOVES), (bar, false));
    }

    #[test]
    fn a_word_is_between_the_name_and_the_signs_and_fades_before_it_goes() {
        let (plain, said) = (
            well().laid_out(None, 1.0, wide),
            well().laid_out(Some("Charging"), 1.0, wide),
        );
        assert_eq!(said.width, plain.width + 12.0 + 48.0);
        assert!(matches!(said.cells[1].sign, Sign::Word(_)));
        // The signs ride with the right edge.
        assert_eq!(said.width - said.cells[2].x, plain.width - plain.cells[1].x);
        let m = Motion {
            from: said.clone(),
            to: plain.clone(),
        };
        let (half, _) = m.at(Duration::from_millis(50));
        assert_eq!((half.width, half.cells[1].shown), (said.width, 0.5));
        let (after, _) = m.at(Duration::from_millis(150));
        assert!(after.width < said.width && after.cells.len() == plain.cells.len());
        assert_eq!(m.at(look::WORD_GOES + look::MOVES), (plain, false));
    }

    #[test]
    fn only_what_you_changed_yourself_or_have_to_know_gets_a_word() {
        let word = |now: &Strip, before: &Strip| now.word(before);
        let some = |text: &str| Some(text.to_string());
        let focus = |name: &str| Strip {
            focus: some(name),
            ..well()
        };
        let mut plugged = well();
        plugged.battery.as_mut().unwrap().charging = Some(true);
        assert_eq!(word(&plugged, &well()), some("Charging"));
        assert_eq!(word(&well(), &plugged), None, "you unplugged it");
        assert_eq!(word(&focus("Work"), &focus("")), some("Work"));
        assert_eq!(word(&focus("Sleep"), &focus("Work")), some("Sleep"));
        assert_eq!(word(&focus(""), &focus("Work")), some("Focus off"));
        let gone = Strip {
            connected: false,
            ..well()
        };
        assert_eq!(word(&gone, &well()), some("Not connected"));
        assert_eq!(word(&focus("Work"), &gone), some("Connected"));
        // What only becomes known didn't change.
        assert_eq!(word(&focus("Work"), &well()), None);
        let mut unknown = well();
        unknown.battery.as_mut().unwrap().charging = None;
        assert_eq!(word(&plugged, &unknown), None);
        let texts = Strip { texts: 1, ..well() };
        assert_eq!(word(&texts, &well()), None);
        // Others see the screen.
        let hidden = |s: Strip| Strip {
            name: String::new(),
            ..s
        };
        assert_eq!(word(&hidden(focus("Work")), &hidden(focus(""))), None);
    }
}
