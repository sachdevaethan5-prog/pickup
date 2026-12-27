//! PBAP call history (`telecom/cch.vcf`, or `ich`/`och`/`mch`): who called, which way, when.
//! Each call is a vCard whose `X-IRMC-CALL-DATETIME` carries the direction as a parameter
//! (`;MISSED` in 2.1, `;TYPE=MISSED` in 3.0) and the time, phone-local unless it ends in `Z`.

use serde::{Deserialize, Serialize};

use super::address::normalize;
use super::vcard::{property, structured_name, unfold};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CallDirection {
    Incoming,
    Outgoing,
    Missed,
}

impl CallDirection {
    fn from_param(p: &str) -> Option<Self> {
        let p = p.strip_prefix("TYPE=").unwrap_or(p);
        p.split(',').find_map(|t| match t.trim() {
            "RECEIVED" => Some(Self::Incoming),
            "DIALED" => Some(Self::Outgoing),
            "MISSED" => Some(Self::Missed),
            _ => None,
        })
    }
}

/// One call from the phone's recents. Mirrored in `src/types/protocol.ts`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CallRecord {
    pub direction: CallDirection,
    /// The name the phone showed, if the caller is a contact.
    pub name: Option<String>,
    /// Normalised like message addresses; `None` for a withheld number.
    pub number: Option<String>,
    /// ISO time: phone-local without a zone, or UTC with `Z` when the phone says so.
    pub at: Option<String>,
    /// The app it came through, by its notification on the phone ("com.apple.facetime"), when that's
    /// clear ([`with_apps`]). The phone's call history doesn't say it.
    #[serde(default)]
    pub app_id: Option<String>,
}

/// A call's notification, ringing or missed, as far as it helps to tell which app it came through.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallNote {
    pub app_id: String,
    pub title: String,
    /// When the ringing stopped, in ms on the phone's own clock. That's the time the phone's history
    /// has, too: seen on hardware to the second.
    pub ended: i64,
}

/// How far the two times may be apart.
const SAME_CALL_MS: u64 = 3_000;

/// Whether two names can be the same person's: the notification of a ringing call can have more of
/// the name ("Dana Miller") than the history ("Dana"). Only good enough together with the time.
fn could_be(a: &str, b: &str) -> bool {
    let (a, b) = (crate::store::name_key(a), crate::store::name_key(b));
    let words = |s: &str| s.split(' ').map(str::to_string).collect::<Vec<_>>();
    let (a, b) = (words(&a), words(&b));
    let (short, long) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    short.iter().all(|w| !w.is_empty() && long.contains(w))
}

/// Whether it's that very call: the same person and the same time.
fn is_call(c: &CallRecord, n: &CallNote) -> bool {
    // A time with a zone isn't on the phone's clock.
    let at = c.at.as_deref().and_then(crate::backup::import::parse_iso_ms);
    let then = matches!(at, Some((at, false)) if n.ended.abs_diff(at) <= SAME_CALL_MS);
    let number = || c.number.as_deref().is_some_and(|x| normalize(&n.title) == x);
    then && (number() || c.name.as_deref().is_some_and(|name| could_be(name, &n.title)))
}

/// The numbers of the missed calls that can be this one.
pub fn number_of(calls: &[CallRecord], note: &CallNote) -> Vec<String> {
    let missed = calls.iter().filter(|c| c.direction == CallDirection::Missed);
    missed
        .filter(|c| is_call(c, note))
        .filter_map(|c| c.number.clone())
        .collect()
}

/// Fill in which app each call came through, from the notifications: the same person and the same
/// time. Unknown when they don't agree. What was known `before` stays known once a notification is gone.
pub fn with_apps(mut calls: Vec<CallRecord>, notes: &[CallNote], before: &[CallRecord]) -> Vec<CallRecord> {
    for c in calls.iter_mut().filter(|c| c.direction != CallDirection::Outgoing) {
        let mut apps: Vec<&String> = notes.iter().filter(|n| is_call(c, n)).map(|n| &n.app_id).collect();
        apps.sort();
        apps.dedup();
        c.app_id = match apps[..] {
            [app] => Some(app.clone()),
            [] => before
                .iter()
                .find(|b| (b.direction, &b.at, &b.number) == (c.direction, &c.at, &c.number))
                .and_then(|b| b.app_id.clone()),
            _ => None,
        };
    }
    calls
}

/// Settings key for the last recent-calls list, so Recents isn't empty after every launch until the
/// phone answers again.
pub const RECENT_CALLS: &str = "recent_calls";

/// The recent calls saved by `save`; empty if none (or unreadable).
pub fn load(store: &crate::store::Store) -> Vec<CallRecord> {
    store
        .setting(RECENT_CALLS)
        .ok()
        .flatten()
        .and_then(|json| serde_json::from_str(&json).ok())
        .unwrap_or_default()
}

/// Keep the latest recent-calls list for the next launch (an empty list clears it).
pub fn save(store: &crate::store::Store, calls: &[CallRecord]) {
    let saved = if calls.is_empty() {
        store.delete_setting(RECENT_CALLS)
    } else {
        store.set_setting(RECENT_CALLS, &serde_json::to_string(calls).expect("calls serialize"))
    };
    if let Err(e) = saved {
        log::warn!("saving recent calls failed: {e}");
    }
}

/// Parse a call-history object. `default` is the direction for a list that is one kind of
/// call (`mch` is all missed); a combined list's cards each say which they are, and a card
/// that says nothing in a combined list is skipped rather than guessed.
pub fn parse(raw: &str, default: Option<CallDirection>) -> Vec<CallRecord> {
    let mut out = Vec::new();
    let mut card: Option<Card> = None;
    for line in unfold(raw) {
        let Some((key, params, value)) = property(&line) else {
            continue;
        };
        let value = value.trim();
        match key.as_str() {
            "BEGIN" if value.eq_ignore_ascii_case("VCARD") => card = Some(Card::default()),
            "END" if value.eq_ignore_ascii_case("VCARD") => {
                if let Some(record) = card.take().and_then(|c| c.finish(default)) {
                    out.push(record);
                }
            }
            _ => {
                let Some(c) = card.as_mut() else { continue };
                match key.as_str() {
                    "FN" if !value.is_empty() => c.fn_name = Some(value.to_string()),
                    "N" => c.n_name = structured_name(value),
                    // The first number is the one that called; a contact's others don't matter here.
                    "TEL" if !value.is_empty() && c.number.is_none() => c.number = Some(value.to_string()),
                    "X-IRMC-CALL-DATETIME" => {
                        c.direction = params.iter().find_map(|p| CallDirection::from_param(p));
                        c.at = call_time(value);
                    }
                    _ => {}
                }
            }
        }
    }
    out
}

#[derive(Default)]
struct Card {
    fn_name: Option<String>,
    n_name: Option<String>,
    number: Option<String>,
    direction: Option<CallDirection>,
    at: Option<String>,
}

impl Card {
    fn finish(self, default: Option<CallDirection>) -> Option<CallRecord> {
        let direction = self.direction.or(default)?;
        let number = self.number.map(|n| normalize(&n)).filter(|n| !n.is_empty());
        // Unknown callers come back named after their number (or nothing): that's not a name.
        let digits = |s: &str| s.chars().filter(char::is_ascii_digit).collect::<String>();
        let name = self.fn_name.or(self.n_name).filter(|name| {
            let d = digits(name);
            let is_number = !d.is_empty() && number.as_deref().is_some_and(|n| digits(n).ends_with(&d));
            !is_number && !name.trim().is_empty()
        });
        Some(CallRecord {
            direction,
            name,
            number,
            at: self.at,
            app_id: None,
        })
    }
}

/// `20250320T100000` → `2025-03-20T10:00:00`; a trailing `Z` or `±hhmm` is kept as a zone.
fn call_time(s: &str) -> Option<String> {
    let iso = crate::ancs::ancs_date_to_iso(s.get(..15)?)?;
    match &s.as_bytes()[15..] {
        [] => Some(iso),
        [b'Z'] => Some(format!("{iso}Z")),
        [sign @ (b'+' | b'-'), rest @ ..] if rest.len() == 4 && rest.iter().all(u8::is_ascii_digit) => {
            Some(format!("{iso}{}{}:{}", *sign as char, &s[16..18], &s[18..20]))
        }
        _ => Some(iso),
    }
}

/// Several lists (`ich`, `och`, `mch`) as one, newest first, at most `max`. Calls without a
/// time can't be placed, so they go last.
pub fn merge(lists: Vec<Vec<CallRecord>>, max: usize) -> Vec<CallRecord> {
    let mut all: Vec<CallRecord> = lists.into_iter().flatten().collect();
    // Stable, so each list's own (newest-first) order holds among equal or missing times.
    all.sort_by(|a, b| match (&a.at, &b.at) {
        (Some(x), Some(y)) => y.cmp(x),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => std::cmp::Ordering::Equal,
    });
    all.truncate(max);
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recent_calls_survive_a_restart() {
        let store = crate::store::Store::in_memory().unwrap();
        assert!(load(&store).is_empty());
        let calls = vec![
            CallRecord {
                direction: CallDirection::Missed,
                name: Some("Priya".into()),
                number: Some("+13025550100".into()),
                at: Some("2026-10-07T09:15:00".into()),
                app_id: None,
            },
            CallRecord {
                direction: CallDirection::Incoming,
                name: None,
                number: None,
                at: None,
                app_id: None,
            },
        ];
        save(&store, &calls);
        assert_eq!(load(&store), calls);
        save(&store, &[]);
        assert!(load(&store).is_empty(), "an empty list clears it");
    }

    #[test]
    fn a_call_gets_its_app_from_the_notification_of_that_very_call() {
        let call = |direction, name: Option<&str>, number: &str, at: &str| CallRecord {
            direction,
            name: name.map(str::to_string),
            number: Some(number.into()),
            at: Some(at.into()),
            app_id: None,
        };
        let note = |app: &str, title: &str, at: &str| CallNote {
            app_id: app.into(),
            title: title.into(),
            ended: crate::backup::import::parse_iso_ms(at).unwrap().0,
        };
        const FACETIME: &str = "com.apple.facetime";
        const PHONE: &str = "com.apple.mobilephone";
        use CallDirection::{Incoming, Missed, Outgoing};
        let dana = |direction, at| call(direction, Some("Dana"), "+15550100199", at);
        let calls = vec![
            dana(Missed, "2026-10-05T21:02:08"),
            // Called back from the phone in that same moment: that one says nothing about its app.
            dana(Outgoing, "2026-10-05T21:02:08"),
            // Answered, and the ringing call had her whole name.
            dana(Incoming, "2026-10-05T20:00:09"),
            // Somebody else at the same time, and Dana at another time.
            call(Missed, Some("Danielle"), "+15550100142", "2026-10-05T21:02:08"),
            dana(Missed, "2026-10-05T21:03:08"),
            // Nobody in the contacts.
            call(Missed, None, "+15550100177", "2026-10-05T19:00:00"),
            // Two apps at once isn't clear.
            dana(Missed, "2026-10-05T18:00:00"),
            // On another clock.
            dana(Missed, "2026-10-05T21:02:08Z"),
        ];
        let notes = [
            note(FACETIME, "Dana", "2026-10-05T21:02:08"),
            note(FACETIME, "Dana Miller", "2026-10-05T20:00:08"),
            note(PHONE, "+1 (555) 010-0177", "2026-10-05T19:00:00"),
            note(FACETIME, "Dana", "2026-10-05T18:00:00"),
            note(PHONE, "Dana", "2026-10-05T18:00:01"),
        ];
        let apps = |calls: &[CallRecord]| calls.iter().map(|c| c.app_id.clone()).collect::<Vec<_>>();
        let known = with_apps(calls.clone(), &notes, &[]);
        let (facetime, phone) = (Some(FACETIME.to_string()), Some(PHONE.to_string()));
        let want = vec![facetime.clone(), None, facetime, None, None, phone, None, None];
        assert_eq!(apps(&known), want);
        // The notifications can be cleared, and the next list still knows.
        assert_eq!(apps(&with_apps(calls, &[], &known)), want);
        // A list saved by an earlier version has no such field.
        let old = r#"{"direction":"missed","name":null,"number":null,"at":null}"#;
        assert_eq!(serde_json::from_str::<CallRecord>(old).unwrap().app_id, None);
    }

    #[test]
    fn parses_a_combined_list_in_either_vcard_version() {
        let raw = "BEGIN:VCARD\r\nVERSION:3.0\r\nFN:Zoe\r\nN:;Zoe;;;\r\nTEL;TYPE=CELL:+1 (302) 555-0142\r\n\
                   X-IRMC-CALL-DATETIME;TYPE=MISSED:20261005T093012\r\nEND:VCARD\r\n\
                   BEGIN:VCARD\r\nVERSION:2.1\r\nN:Smith;Chris\r\nTEL:2145550199\r\n\
                   X-IRMC-CALL-DATETIME;DIALED:20261004T181500Z\r\nEND:VCARD\r\n\
                   BEGIN:VCARD\r\nVERSION:3.0\r\nFN:\r\nN:;;;;\r\nTEL:+44 20 7946 0958\r\n\
                   X-IRMC-CALL-DATETIME;TYPE=RECEIVED:20261003T080000+0100\r\nEND:VCARD\r\n";
        assert_eq!(
            parse(raw, None),
            vec![
                CallRecord {
                    direction: CallDirection::Missed,
                    name: Some("Zoe".into()),
                    number: Some("+13025550142".into()),
                    at: Some("2026-10-05T09:30:12".into()),
                    app_id: None,
                },
                CallRecord {
                    direction: CallDirection::Outgoing,
                    name: Some("Chris Smith".into()),
                    number: Some("+12145550199".into()),
                    at: Some("2026-10-04T18:15:00Z".into()),
                    app_id: None,
                },
                CallRecord {
                    direction: CallDirection::Incoming,
                    name: None,
                    number: Some("+442079460958".into()),
                    at: Some("2026-10-03T08:00:00+01:00".into()),
                    app_id: None,
                },
            ]
        );
    }

    #[test]
    fn a_name_that_is_just_the_number_is_no_name() {
        let raw = "BEGIN:VCARD\nVERSION:3.0\nFN:(302) 555-0100\nTEL:+13025550100\n\
                   X-IRMC-CALL-DATETIME;TYPE=RECEIVED:20261005T100000\nEND:VCARD\n";
        let got = parse(raw, None);
        assert_eq!(got[0].name, None);
        assert_eq!(got[0].number.as_deref(), Some("+13025550100"));
    }

    #[test]
    fn withheld_numbers_and_single_kind_lists() {
        // `mch.vcf`: every card is a missed call even when its parameter is missing.
        let raw = "BEGIN:VCARD\nVERSION:3.0\nFN:\nTEL:\nX-IRMC-CALL-DATETIME:20261005T070000\nEND:VCARD\n";
        assert_eq!(
            parse(raw, Some(CallDirection::Missed)),
            vec![CallRecord {
                direction: CallDirection::Missed,
                name: None,
                number: None,
                at: Some("2026-10-05T07:00:00".into()),
                app_id: None,
            }]
        );
        assert!(
            parse(raw, None).is_empty(),
            "a combined-list card with no direction is skipped"
        );
    }

    #[test]
    fn bad_times_are_dropped_not_fatal() {
        let raw = "BEGIN:VCARD\nTEL:72975\nX-IRMC-CALL-DATETIME;MISSED:yesterday\nEND:VCARD\n";
        let got = parse(raw, None);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].at, None);
        assert_eq!(got[0].number.as_deref(), Some("72975"));
    }

    #[test]
    fn merge_orders_newest_first_and_caps() {
        let call = |direction, at: Option<&str>| CallRecord {
            direction,
            name: None,
            number: Some("+13025550142".into()),
            at: at.map(str::to_string),
            app_id: None,
        };
        let incoming = vec![call(CallDirection::Incoming, Some("2026-10-05T09:00:00"))];
        let outgoing = vec![
            call(CallDirection::Outgoing, Some("2026-10-05T10:00:00")),
            call(CallDirection::Outgoing, None),
        ];
        let missed = vec![call(CallDirection::Missed, Some("2026-10-04T23:00:00"))];
        let got = merge(vec![incoming, outgoing, missed], 3);
        let order: Vec<_> = got.iter().map(|c| (c.direction, c.at.clone())).collect();
        assert_eq!(
            order,
            vec![
                (CallDirection::Outgoing, Some("2026-10-05T10:00:00".into())),
                (CallDirection::Incoming, Some("2026-10-05T09:00:00".into())),
                (CallDirection::Missed, Some("2026-10-04T23:00:00".into())),
            ],
            "the untimed call falls off the end of the cap"
        );
    }
}
