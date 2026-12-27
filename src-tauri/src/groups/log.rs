//! What the phone's log says about a text that just came: `donotdisturbd` writes one line for each, to
//! work out whether it may make a sound. Pure functions of the lines and the texts.

use std::collections::HashMap;

/// A text and its line are this far apart at most, on the phone's clock.
const APART: i64 = 10_000;
/// Nothing else came this long before or after, so a line can only be about the one text.
const ALONE: i64 = 30_000;
/// How long to wait for what else may come before calling a text the only one.
pub(super) const SETTLED: i64 = 15_000;

/// What sort of conversation a line is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    Direct,
    /// What the phone calls the group for now.
    Group(String),
    /// It says two things that don't go together, or something new.
    Unclear,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sighting {
    pub at: i64,
    pub kind: Kind,
    /// What the phone calls the sender for now.
    pub sender: String,
    /// When Pickup got the line.
    pub seen: i64,
}

impl Sighting {
    /// One line, handed in twice.
    pub(super) fn same(&self, o: &Sighting) -> bool {
        (self.at, &self.kind, &self.sender) == (o.at, &o.kind, &o.sender)
    }
}

/// A key as the phone makes them up: 16 hexadecimal digits.
fn key(s: &str) -> Option<String> {
    let s = s.trim().trim_matches(['"', '\'']);
    (s.len() == 16 && s.bytes().all(|b| b.is_ascii_hexdigit())).then(|| s.to_ascii_lowercase())
}

/// The value of `name: value` in a list like "<Thing: 0x1; a: 1; b: 2>".
fn field<'a>(s: &'a str, name: &str) -> Option<&'a str> {
    s.split([';', '<', '>']).find_map(|part| {
        let (n, value) = part.trim().split_once(':')?;
        (n.trim() == name).then(|| value.trim())
    })
}

/// The line if it's about a text: "... bundleIdentifier: com.apple.MobileSMS; type: Direct-Message;
/// sender: <DNDMutableContactHandle: 0x1; type: phone; value: 00aa...>; threadIdentifier: 00aa...".
pub fn parse(at: i64, line: &str, seen: i64) -> Option<Sighting> {
    let line = &line[line.find("ClientEventDetails")?..];
    // The sender has a type of its own.
    let start = line.find("sender: <")? + "sender: ".len();
    let mut deep = 0;
    let len = line[start..].find(|c| {
        deep += match c {
            '<' => 1,
            '>' => -1,
            _ => 0,
        };
        deep == 0
    })?;
    let (from, rest) = (
        &line[start..start + len],
        [&line[..start], &line[start + len..]].concat(),
    );
    if field(&rest, "bundleIdentifier")? != "com.apple.MobileSMS" {
        return None;
    }
    let sender = key(field(from, "value")?)?;
    let thread = field(&rest, "threadIdentifier").and_then(key);
    let direct = field(&rest, "type").map(|t| t == "Direct-Message");
    let kind = match (direct, thread) {
        (Some(true), Some(t)) if t == sender => Kind::Direct,
        (Some(false), Some(t)) if t != sender => Kind::Group(t),
        _ => Kind::Unclear,
    };
    Some(Sighting { at, kind, sender, seen })
}

/// A text that came lately.
#[derive(Debug, Clone)]
pub struct Text {
    pub id: i64,
    pub address: String,
    /// When it came, on the phone's clock.
    pub at: i64,
    /// When Pickup stored it.
    pub stored: i64,
}

/// What the log says about one text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub id: i64,
    pub address: String,
    pub kind: Kind,
    /// The phone calls this sender that, which wasn't known.
    pub learned: Option<String>,
}

/// Which line is about which text. `known` is whose key is whose. Anything that could be two ways is
/// left out.
pub fn pair(texts: &[Text], seen: &[Sighting], known: &HashMap<String, String>, now: i64) -> Vec<Found> {
    let mut found = Vec::new();
    let mut people: Vec<&str> = texts.iter().map(|t| t.address.as_str()).collect();
    people.sort_unstable();
    people.dedup();
    for who in people {
        let mut theirs: Vec<&Text> = texts.iter().filter(|t| t.address == who).collect();
        let mut lines: Vec<&Sighting> = seen
            .iter()
            .filter(|s| known.get(&s.sender).is_some_and(|a| a == who))
            .collect();
        theirs.sort_by_key(|t| (t.at, t.id));
        lines.sort_by_key(|s| s.at);
        // One stretch of texts and lines after the other, each with nothing near it.
        let mut times: Vec<i64> = theirs.iter().map(|t| t.at).chain(lines.iter().map(|s| s.at)).collect();
        times.sort_unstable();
        for stretch in times.chunk_by(|a, b| b - a <= APART) {
            let within = stretch[0]..=stretch[stretch.len() - 1];
            let theirs: Vec<_> = theirs.iter().filter(|t| within.contains(&t.at)).collect();
            let lines: Vec<_> = lines.iter().filter(|s| within.contains(&s.at)).collect();
            found.extend(in_order(&theirs, &lines).into_iter().map(|(t, s)| Found {
                id: t.id,
                address: t.address.clone(),
                kind: s.kind.clone(),
                learned: None,
            }));
        }
    }
    // Somebody whose key isn't known: only when there's one text and one line far and wide.
    for s in seen
        .iter()
        .filter(|s| !known.contains_key(&s.sender) && s.kind != Kind::Unclear)
    {
        let near: Vec<&Text> = texts.iter().filter(|t| (t.at - s.at).abs() <= ALONE).collect();
        let [t] = near[..] else { continue };
        let lines = seen.iter().filter(|o| (o.at - t.at).abs() <= ALONE).count();
        let settled = now - t.stored.max(s.seen) >= SETTLED;
        if lines == 1 && settled && (t.at - s.at).abs() <= APART {
            found.push(Found {
                id: t.id,
                address: t.address.clone(),
                kind: s.kind.clone(),
                learned: Some(s.sender.clone()),
            });
        }
    }
    found
}

/// One person's texts and lines, both in the order they came.
fn in_order<'a>(texts: &[&&'a Text], lines: &[&&'a Sighting]) -> Vec<(&'a Text, &'a Sighting)> {
    let Some(first) = lines.first() else {
        return Vec::new();
    };
    let one = lines.iter().all(|s| s.kind == first.kind);
    // All the same: a line whose text hasn't come yet changes nothing. A text without a line may be the
    // odd one out.
    let pairs: Vec<_> = match (one, texts.len().cmp(&lines.len())) {
        (_, std::cmp::Ordering::Equal) => texts.iter().zip(lines).map(|(t, s)| (**t, **s)).collect(),
        (true, std::cmp::Ordering::Less) => texts.iter().map(|t| (**t, **first)).collect(),
        _ => return Vec::new(),
    };
    // Two in the same second may be listed either way round.
    let mixed = |w: &[(&Text, &Sighting)]| w[0].0.at == w[1].0.at && w[0].1.kind != w[1].1.kind;
    let apart = |(t, s): &(&Text, &Sighting)| !one && (t.at - s.at).abs() > APART;
    match pairs.windows(2).any(mixed) || pairs.iter().any(apart) {
        true => Vec::new(),
        false => pairs,
    }
}
