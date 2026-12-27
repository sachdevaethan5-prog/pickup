//! What's on the phone's screen, as Pickup understands it. Pure: the engine's answer in, a tidy
//! list out, and the test for whether something is still where it was.
//!
//! Every word in here was written by whoever made the app on screen, or by whoever wrote what it's
//! showing. It's only ever compared, shown and passed on.

use serde_json::Value;
use tug_bridge::protocol::printable;

use super::Trouble;
use crate::codes;

/// The longest label kept. A text is one label however long it is, and someone can paste the
/// transcript of a whole meeting: 30,000 characters.
const MAX_LABEL: usize = 200_000;
/// More than any real screen has.
const MAX_ITEMS: usize = 400;
/// How far something may shift and still be the same thing in the same place.
const STILL: f64 = 6.0;
/// The kind of an item that's words on a picture. It may be a button or not.
pub const WORDS: &str = "words";

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Screen {
    pub width: f64,
    pub height: f64,
    /// The app in front first. Others can share the screen (a banner, a call).
    pub apps: Vec<App>,
    pub items: Vec<Item>,
    /// Only the words on a picture (`words.rs`): no app, no buttons, and any size of its own.
    pub from_picture: bool,
    /// How far a page of scrolling just moved the texts, if that's what brought this screen and the phone
    /// knows. More than zero is the way that was asked for.
    pub moved: Option<f64>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct App {
    /// "com.apple.Preferences". The phone only gives it for the app in front.
    pub id: Option<String>,
    pub name: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Item {
    /// "button", "text_field", "switch", "text", ...
    pub kind: String,
    pub label: String,
    pub value: Option<String>,
    pub frame: Frame,
    pub enabled: bool,
    /// It has the phone's cursor.
    pub focused: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Frame {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Frame {
    pub fn center(&self) -> (f64, f64) {
        (self.x + self.w / 2.0, self.y + self.h / 2.0)
    }

    pub fn has(&self, (x, y): (f64, f64)) -> bool {
        (self.x..=self.x + self.w).contains(&x) && (self.y..=self.y + self.h).contains(&y)
    }

    /// Whether all of `o` is on it, give or take a little.
    pub fn holds(&self, o: &Frame) -> bool {
        self.x <= o.x + 2.0
            && self.y <= o.y + 2.0
            && self.x + self.w >= o.x + o.w - 2.0
            && self.y + self.h >= o.y + o.h - 2.0
    }

    /// As shares of a screen's width and height.
    fn share(&self, width: f64, height: f64) -> Frame {
        Frame {
            x: self.x / width,
            y: self.y / height,
            w: self.w / width,
            h: self.h / height,
        }
    }

    fn near(&self, o: &Frame) -> bool {
        [self.x - o.x, self.y - o.y, self.w - o.w, self.h - o.h]
            .iter()
            .all(|d| d.abs() <= STILL)
    }
}

impl Item {
    pub fn is_field(&self) -> bool {
        matches!(self.kind.as_str(), "text_field" | "search_field" | "secure_text_field")
    }

    pub fn is_button(&self) -> bool {
        matches!(self.kind.as_str(), "button" | "link")
    }

    /// The same thing, saying the same, in the same place.
    pub fn same(&self, o: &Item) -> bool {
        self.kind == o.kind
            && self.label == o.label
            && self.value == o.value
            && self.enabled == o.enabled
            && self.frame.near(&o.frame)
    }
}

impl Screen {
    pub fn front(&self) -> Option<&App> {
        self.apps.first()
    }

    /// The words on it without their numbers, to tell what a number there is about.
    fn around(&self) -> String {
        let said = self.items.iter().flat_map(|i| [Some(&i.label), i.value.as_ref()]);
        let said: Vec<&str> = said.flatten().map(String::as_str).collect();
        said.join(" ").chars().filter(|c| !c.is_ascii_digit()).collect()
    }

    /// Whether it may be about a sign-in or a code, whatever app it is.
    pub fn about_codes(&self) -> bool {
        codes::is_cued(&self.around()) || !self.clone().hide_codes().is_empty()
    }

    /// Take the one-time codes out of what it says. Gives back where they are, as shares of its width
    /// and height.
    pub fn hide_codes(&mut self) -> Vec<Frame> {
        let around = self.around();
        let (width, height) = (self.width, self.height);
        let mut places = Vec::new();
        for n in self.spread_codes() {
            let i = &mut self.items[n];
            i.label = codes::HIDDEN.into();
            i.value = None;
            places.push(i.frame.share(width, height));
        }
        for i in &mut self.items {
            let label = codes::hide_codes(&i.label, &around);
            let value = i.value.as_deref().and_then(|v| codes::hide_codes(v, &around));
            if label.is_none() && value.is_none() {
                continue;
            }
            places.push(i.frame.share(width, height));
            i.label = label.unwrap_or(std::mem::take(&mut i.label));
            i.value = value.or(i.value.take());
        }
        places
    }

    /// The items of codes written wide apart or one digit to a box: pieces of 1 to 3 digits next to
    /// each other on one line, 4 to 8 digits together.
    fn spread_codes(&self) -> Vec<usize> {
        let digits = |s: &str| -> Option<Vec<usize>> {
            let groups = s.split([' ', '-']).filter(|g| !g.is_empty());
            let long = groups.map(|g| (g.len() <= 3 && g.bytes().all(|b| b.is_ascii_digit())).then_some(g.len()));
            long.collect::<Option<Vec<_>>>().filter(|g| !g.is_empty())
        };
        let mut left: Vec<usize> = (0..self.items.len())
            // Dashes and frames say nothing.
            .filter(|&n| {
                let i = &self.items[n];
                [Some(&i.label), i.value.as_ref()]
                    .into_iter()
                    .flatten()
                    .any(|s| s.contains(char::is_alphanumeric))
            })
            .collect();
        left.sort_by(|&a, &b| self.items[a].frame.x.total_cmp(&self.items[b].frame.x));
        let mut found = Vec::new();
        while let Some(&first) = left.first() {
            let line = self.items[first].frame;
            let on_line = |f: &Frame| (f.center().1 - line.center().1).abs() < f.h.max(line.h) / 2.0;
            let (row, rest): (Vec<usize>, Vec<usize>) = left.iter().partition(|&&n| on_line(&self.items[n].frame));
            left = rest;
            // The last piece, to count one that's there twice, like a box and the digit in it, once.
            let mut last: Option<usize> = None;
            let (mut run, mut groups, mut count) = (Vec::new(), 0, 0);
            for n in row.into_iter().map(Some).chain([None]) {
                let piece = n.and_then(|n| {
                    let i = &self.items[n];
                    i.value.as_deref().and_then(digits).or_else(|| digits(&i.label))
                });
                if let (Some(n), Some(piece)) = (n, piece) {
                    let twice = last.is_some_and(|l| self.items[l].frame.has(self.items[n].frame.center()));
                    if !twice {
                        groups += piece.len();
                        count += piece.iter().sum::<usize>();
                        last = Some(n);
                    }
                    run.push(n);
                    continue;
                }
                if groups > 1 && (4..=8).contains(&count) {
                    found.append(&mut run);
                }
                (run, groups, count, last) = (Vec::new(), 0, 0, None);
            }
        }
        found
    }

    /// `item` as it is on this screen. `None` if it moved, changed or went, or if there are two.
    pub fn still_there(&self, item: &Item) -> Option<&Item> {
        let mut same = self.items.iter().filter(|i| i.same(item));
        same.next().filter(|_| same.next().is_none())
    }

    /// Everything a finger at `point` is on, so something new on top of a button is noticed.
    pub fn under(&self, point: (f64, f64)) -> Vec<(&str, &str)> {
        self.items
            .iter()
            .filter(|i| i.frame.has(point))
            .map(|i| (i.kind.as_str(), i.label.as_str()))
            .collect()
    }

    /// The engine's `phone_read`.
    pub fn read(v: &Value) -> Result<Screen, Trouble> {
        let number = |v: &Value, key: &str| v.get(key).and_then(Value::as_f64).filter(|n| n.is_finite());
        let (Some(width), Some(height)) = (number(v, "width"), number(v, "height")) else {
            return Err(Trouble::NoList);
        };
        let list = |key: &str| v.get(key).and_then(Value::as_array).into_iter().flatten();
        let apps = list("apps")
            .map(|a| App {
                id: words(a, "bundle_id"),
                name: words(a, "name"),
            })
            .collect();
        let items = list("elements")
            .filter(|e| e.get("on_screen").and_then(Value::as_bool) != Some(false))
            .filter_map(|e| {
                let f = e.get("frame")?;
                let traits = |t: &str| {
                    let all = e.get("traits").and_then(Value::as_array);
                    all.is_some_and(|all| all.iter().any(|x| x.as_str() == Some(t)))
                };
                let is = |key: &str| e.get(key).and_then(Value::as_bool);
                let role = words(e, "role").unwrap_or_default();
                // The app itself is an element too: it's what everything else is in.
                (role != "application").then(|| Item {
                    kind: if role != "link" && traits("button") && !role.ends_with("field") && role != "switch" {
                        "button".into()
                    } else {
                        role
                    },
                    label: words(e, "label").unwrap_or_default(),
                    value: words(e, "value"),
                    frame: Frame {
                        x: number(f, "x").unwrap_or(-1.0),
                        y: number(f, "y").unwrap_or(-1.0),
                        w: number(f, "w").unwrap_or(0.0),
                        h: number(f, "h").unwrap_or(0.0),
                    },
                    enabled: is("enabled") != Some(false) && !traits("not_enabled"),
                    focused: is("focused") == Some(true) || traits("editing"),
                })
            })
            .filter(|i| i.frame.w > 0.0 && i.frame.h > 0.0)
            .take(MAX_ITEMS)
            .collect();
        Ok(Screen {
            width,
            height,
            apps,
            items,
            from_picture: false,
            moved: number(v, "moved"),
        })
    }
}

/// A string from the phone on one line, with nothing invisible in it and not too long.
pub fn words(v: &Value, key: &str) -> Option<String> {
    let s = v.get(key)?.as_str()?.replace(['\n', '\r', '\t'], " ");
    let s: String = printable(&s).chars().take(MAX_LABEL).collect();
    let s = s.trim();
    (!s.is_empty()).then(|| s.to_string())
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use serde_json::json;

    /// A made-up screen 390 by 844: `(kind, label, y)`, each a full-width row 40 high.
    pub fn screen(app: &str, rows: &[(&str, &str, f64)]) -> Screen {
        Screen {
            width: 390.0,
            height: 844.0,
            apps: vec![App {
                id: Some(app.into()),
                name: None,
            }],
            items: rows
                .iter()
                .map(|&(kind, label, y)| Item {
                    kind: kind.into(),
                    label: label.into(),
                    frame: Frame {
                        x: 20.0,
                        y,
                        w: 350.0,
                        h: 40.0,
                    },
                    enabled: true,
                    ..Item::default()
                })
                .collect(),
            from_picture: false,
            moved: None,
        }
    }

    /// The same, read from a picture.
    pub fn words(rows: &[(&str, f64)]) -> Screen {
        let rows: Vec<_> = rows.iter().map(|&(label, y)| (WORDS, label, y)).collect();
        Screen {
            apps: Vec::new(),
            from_picture: true,
            moved: None,
            ..screen("", &rows)
        }
    }

    #[test]
    fn a_code_in_pieces_on_one_line_is_hidden() {
        // What, how far across, and on which line.
        let hidden = |pieces: &[(&str, f64, f64)]| {
            let rows: Vec<_> = pieces.iter().map(|p| (p.0, p.2)).collect();
            let mut s = words(&rows);
            for (i, p) in s.items.iter_mut().zip(pieces) {
                (i.frame.x, i.frame.w) = (p.1, 20.0);
            }
            let places = s.hide_codes().len();
            let left = s.items.into_iter().map(|i| i.label).filter(|l| l != codes::HIDDEN);
            (places, left.collect::<Vec<_>>().join(" "))
        };
        // Wide apart, one to a box, two boxes read as one, and with a dash in the middle.
        assert_eq!(hidden(&[("482", 40.0, 200.0), ("193", 200.0, 203.0)]), (2, "".into()));
        let boxes = ["4", "8", "2", "1", "9", "3"];
        let boxes: Vec<_> = (0..6).map(|n| (boxes[n], 40.0 + 50.0 * n as f64, 200.0)).collect();
        assert_eq!(hidden(&boxes), (6, "".into()));
        assert_eq!(
            hidden(&[("4 8", 40.0, 200.0), ("2", 140.0, 200.0), ("1", 200.0, 200.0)]),
            (3, "".into())
        );
        assert_eq!(hidden(&[("4 8 2 1", 40.0, 200.0)]), (1, "".into()));
        let dash = [("482", 40.0, 200.0), ("-", 90.0, 200.0), ("193", 120.0, 200.0)];
        assert_eq!(hidden(&dash), (2, "-".into()));
        // Not on one line, with a word between them, too few or too many.
        for apart in [
            &[("482", 40.0, 200.0), ("193", 200.0, 300.0)][..],
            &[("482", 40.0, 200.0), ("km", 100.0, 200.0), ("193", 200.0, 200.0)],
            &[("1", 40.0, 200.0), ("2", 140.0, 200.0), ("3", 240.0, 200.0)],
            &[("482", 40.0, 200.0), ("193", 140.0, 200.0), ("555", 240.0, 200.0)],
        ] {
            assert_eq!(hidden(apart).0, 0, "{apart:?}");
        }
        // The phone's own list can have the box and the digit in it.
        let mut s = screen("a.b", &[("cell", "", 200.0); 8]);
        for (n, i) in s.items.iter_mut().enumerate() {
            i.frame.x = 40.0 + 50.0 * (n / 2) as f64;
            i.frame.w = 30.0;
            i.value = Some((n / 2).to_string());
        }
        assert_eq!(s.hide_codes().len(), 8);
        assert!(s.items.iter().all(|i| i.value.is_none()));
    }

    #[test]
    fn codes_come_off_a_list_and_a_picture_alike() {
        let mut s = words(&[("Acme", 0.0), ("482 193", 211.0), ("10:42", 422.0)]);
        assert!(s.about_codes());
        let places = s.hide_codes();
        assert_eq!((places.len(), places[0].y), (1, 0.25));
        assert_eq!(s.items[1].label, codes::HIDDEN);
        let mut s = screen(
            "a.b",
            &[
                ("text", "Your code", 0.0),
                ("other", "", 100.0),
                ("cell", "Code: 482 193", 200.0),
            ],
        );
        s.items[1].value = Some("4821".into());
        assert_eq!(s.hide_codes().len(), 2);
        assert_eq!(s.items[1].value.as_deref(), Some(codes::HIDDEN));
        assert_eq!(s.items[2].label, "Code: [code hidden]");
        let mut s = words(&[("10:42", 20.0), ("2026", 60.0), ("Level 12", 200.0)]);
        assert!(!s.about_codes() && s.hide_codes().is_empty());
    }

    #[test]
    fn reads_the_engines_list() {
        let frame = json!({"x": 16.0, "y": 200.0, "w": 361.0, "h": 44.0});
        let s = Screen::read(&json!({
            "width": 393.0, "height": 852.0,
            "apps": [{"bundle_id": "com.example.notes", "name": "Notes"}, {"bundle_id": null, "name": "SpringBoard"}],
            "elements": [
                {"role": "application", "label": "Notes", "frame": frame, "enabled": true},
                {"role": "other", "traits": ["button"], "label": "New\n\u{202e}note", "frame": frame, "enabled": true},
                {"role": "text_field", "traits": ["editing"], "value": "milk", "frame": frame, "enabled": true},
                {"role": "button", "traits": ["not_enabled"], "label": "Done", "frame": frame, "enabled": true},
                {"role": "button", "label": "Below the fold", "frame": frame, "on_screen": false},
                {"role": "button", "label": "No size", "frame": {"x": 1.0, "y": 1.0, "w": 0.0, "h": 0.0}}
            ]
        }))
        .unwrap();
        assert_eq!(s.front().unwrap().id.as_deref(), Some("com.example.notes"));
        assert_eq!(s.apps[1].id, None);
        assert_eq!(s.items.len(), 3, "{:?}", s.items);
        assert_eq!(
            (s.items[0].kind.as_str(), s.items[0].label.as_str()),
            ("button", "New note")
        );
        assert!(s.items[1].is_field() && s.items[1].focused);
        assert!(!s.items[2].enabled);
        assert_eq!(Screen::read(&json!({"ok": true})), Err(Trouble::NoList));
        let long = "word ".repeat(6_000);
        let s = json!({"width": 393.0, "height": 852.0, "elements": [{"role": "text", "label": long, "frame": frame}]});
        assert_eq!(
            Screen::read(&s).unwrap().items[0].label,
            long.trim(),
            "a long text is whole"
        );
    }

    #[test]
    fn a_thing_is_still_there_only_if_nothing_about_it_changed() {
        let before = screen("a.b", &[("button", "Send", 100.0), ("button", "Cancel", 200.0)]);
        let send = &before.items[0];
        assert!(before.still_there(send).is_some());
        let nudged = screen("a.b", &[("button", "Send", 103.0)]);
        assert!(nudged.still_there(send).is_some(), "a hair's breadth is still there");
        for after in [
            screen("a.b", &[("button", "Send", 160.0)]),
            screen("a.b", &[("button", "Send all", 100.0)]),
            screen("a.b", &[("text", "Send", 100.0)]),
            screen("a.b", &[("button", "Send", 100.0), ("button", "Send", 102.0)]),
            screen("a.b", &[]),
        ] {
            assert!(after.still_there(send).is_none(), "{:?}", after.items);
        }
        let mut off = before.clone();
        off.items[0].enabled = false;
        assert!(off.still_there(send).is_none());
    }
}
