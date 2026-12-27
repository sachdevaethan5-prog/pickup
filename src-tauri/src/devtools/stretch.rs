//! How far back a conversation is read for an AI tool: to the time that was asked for, or else to
//! where the current conversation began. One rule for `read_conversation` and
//! `read_conversation_on_phone`, so nothing from before that point leaves either of them.

const HOUR: i64 = 3_600_000;
/// Nobody wrote for this long: what comes after is a new conversation.
const SILENCE: i64 = 24 * HOUR;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stop {
    Since,
    /// How long it was quiet.
    Silence(i64),
    Limit,
}

/// `times` are the texts' times, oldest first, `None` where there's no telling. Gives the first
/// text to pass on, and why it stops there. No reason: every text so far belongs, so it's either
/// the start or there are older ones to look for.
pub fn stretch(times: &[Option<i64>], since: Option<i64>, limit: usize) -> (usize, Option<Stop>) {
    let mut from = 0;
    let mut stop = None;
    let mut newer = None;
    for (i, time) in times.iter().enumerate().rev() {
        let found = match (since, time, newer) {
            (Some(since), Some(t), _) if *t < since => Some(Stop::Since),
            (None, Some(t), Some(newer)) if newer - t >= SILENCE => Some(Stop::Silence(newer - t)),
            _ if times.len() - 1 - i == limit => Some(Stop::Limit),
            _ => None,
        };
        if found.is_some() {
            (from, stop) = (i + 1, found);
            break;
        }
        newer = time.or(newer);
    }
    // A text that could be from before `since` never leaves. Looking further up may tell.
    if since.is_some() {
        let unknown = times[from..].iter().take_while(|t| t.is_none()).count();
        from += unknown;
        if unknown > 0 {
            stop = None;
        }
    }
    (from, stop)
}

/// `stopped_at`, as the tools give it.
pub fn stopped_at(stop: Option<Stop>) -> String {
    match stop {
        Some(Stop::Since) => "since".into(),
        Some(Stop::Silence(quiet)) => match quiet / (24 * HOUR) {
            1 => "silence (1 day)".into(),
            days => format!("silence ({days} days)"),
        },
        Some(Stop::Limit) => "limit".into(),
        None => "start".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(hours: &[i64]) -> Vec<Option<i64>> {
        hours.iter().map(|h| Some(h * HOUR)).collect()
    }

    #[test]
    fn a_chat_over_several_days_is_one_conversation() {
        // Evenings and mornings with a night in between, never a whole day of quiet.
        let days = at(&[0, 2, 14, 22, 36, 37, 59, 61]);
        assert_eq!(stretch(&days, None, 100), (0, None));
        assert_eq!(stopped_at(None), "start");
    }

    #[test]
    fn a_text_after_three_quiet_days_is_a_new_one() {
        let (from, stop) = stretch(&at(&[0, 1, 73, 74]), None, 100);
        assert_eq!((from, stopped_at(stop).as_str()), (2, "silence (3 days)"));
        assert_eq!(stretch(&at(&[0, 24]), None, 100), (1, Some(Stop::Silence(24 * HOUR))));
        assert_eq!(stretch(&at(&[0, 23]), None, 100), (0, None));
        // Asked for further back than the quiet days: that's what counts.
        assert_eq!(stretch(&at(&[0, 1, 73, 74]), Some(HOUR), 100), (1, Some(Stop::Since)));
    }

    #[test]
    fn the_limit_caps_both() {
        assert_eq!(stretch(&at(&[1, 2, 3]), None, 2), (1, Some(Stop::Limit)));
        assert_eq!(stretch(&at(&[1, 2, 3]), Some(0), 2), (1, Some(Stop::Limit)));
        assert_eq!(stretch(&at(&[1, 2, 3]), None, 3), (0, None));
        assert_eq!(stretch(&[], None, 3), (0, None));
    }

    #[test]
    fn a_text_of_unknown_time_never_passes_for_a_recent_one() {
        let times = [None, None, Some(5 * HOUR)];
        assert_eq!(stretch(&times, Some(HOUR), 100), (2, None));
        assert_eq!(stretch(&times, Some(HOUR), 2), (2, None), "still to be looked for");
        assert_eq!(stretch(&times, None, 100), (0, None));
        assert_eq!(stretch(&[None, None], Some(HOUR), 100), (2, None));
    }
}
