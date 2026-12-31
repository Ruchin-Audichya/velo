//! Which calls make one entry of the list, and what each of them was.
//!
//! Calling back and forth is one conversation to the person who did it, so
//! the list shows it as one. Nothing here draws.

use chrono::{NaiveDate, TimeDelta};
use velo_core::CallHistoryEntry;

use crate::components::ProductIcon;

/// The longest quiet between two calls of one entry, from the end of the
/// older one to the start of the newer one.
pub(super) const JOIN_WITHIN: TimeDelta = TimeDelta::hours(1);

/// An entry with more calls than this shows only the newest few.
const SHOWN_IN_FULL: usize = 5;
/// How many of the newest that is.
const SHOWN_OF_MANY: usize = 4;

/// How many of an entry's calls stand behind "earlier".
pub(super) fn earlier(calls: usize) -> usize {
    if calls > SHOWN_IN_FULL {
        calls - SHOWN_OF_MANY
    } else {
        0
    }
}

/// Calls shown as one, as places in the list they came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Entry {
    /// The id of the oldest call. New calls are added at the other end, so an
    /// entry keeps its key, and with it whether it is open, as it grows.
    pub key: String,
    /// Newest first, and never empty.
    pub calls: Vec<usize>,
}

/// Put `calls`, newest first, into entries. `day_of` says which local day a
/// moment falls on.
pub(super) fn join<'a>(
    calls: impl IntoIterator<Item = &'a CallHistoryEntry>,
    day_of: impl Fn(i64) -> Option<NaiveDate>,
) -> Vec<Entry> {
    let mut entries: Vec<Entry> = Vec::new();
    let mut newer: Option<&CallHistoryEntry> = None;
    for (index, call) in calls.into_iter().enumerate() {
        // Only ever compared with the call right above it: one with anybody
        // else in between ends the entry.
        match entries.last_mut() {
            Some(entry) if newer.is_some_and(|newer| belongs(call, newer, &day_of)) => {
                entry.key.clone_from(&call.id);
                entry.calls.push(index);
            }
            _ => entries.push(Entry {
                key: call.id.clone(),
                calls: vec![index],
            }),
        }
        newer = Some(call);
    }
    entries
}

fn belongs(
    older: &CallHistoryEntry,
    newer: &CallHistoryEntry,
    day_of: impl Fn(i64) -> Option<NaiveDate>,
) -> bool {
    let (Some(older_start), Some(newer_start)) = (older.started_ms, newer.started_ms) else {
        return false;
    };
    let same_chat =
        older.chat_jid.is_some() && older.chat_jid == newer.chat_jid && older.group == newer.group;
    let day = day_of(older_start);
    let ended = older_start.saturating_add(i64::from(older.duration_seconds.unwrap_or(0)) * 1_000);
    same_chat
        && day.is_some()
        && day == day_of(newer_start)
        && newer_start.saturating_sub(ended) <= JOIN_WITHIN.num_milliseconds()
}

/// How a call ended, from this side of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Outcome {
    Talked,
    /// They called and nobody here picked up: the one kind drawn in red.
    Missed,
    /// The same the other way round.
    NoAnswer,
    Declined,
    Cancelled,
    Unavailable,
    Failed,
    Ended,
    OtherDevice,
    Unknown,
}

impl Outcome {
    pub fn of(call: &CallHistoryEntry) -> Self {
        match call.outcome.as_deref() {
            Some("connected") => Self::Talked,
            Some("missed") if call.from_me == Some(true) => Self::NoAnswer,
            Some("missed") => Self::Missed,
            Some("declined") => Self::Declined,
            Some("cancelled") => Self::Cancelled,
            Some("unavailable") => Self::Unavailable,
            Some("failed") => Self::Failed,
            Some("abandoned") => Self::Ended,
            Some("answered_elsewhere") => Self::OtherDevice,
            _ => Self::Unknown,
        }
    }

    /// In a word or two, where there is no length to show.
    pub fn label(self) -> Option<&'static str> {
        Some(match self {
            Self::Talked | Self::Unknown => return None,
            Self::Missed => crate::tr!(CallResultMissed),
            Self::NoAnswer => crate::tr!(CallResultNoAnswer),
            Self::Declined => crate::tr!(CallResultDeclined),
            Self::Cancelled => crate::tr!(CallResultCancelled),
            Self::Unavailable => crate::tr!(CallResultUnavailable),
            Self::Failed => crate::tr!(CallResultFailed),
            Self::Ended => crate::tr!(CallResultEnded),
            Self::OtherDevice => crate::tr!(CallResultOtherDevice),
        })
    }

    /// The same inside a sentence.
    pub fn said(self) -> String {
        match self {
            Self::Talked => crate::tr!(CallSaidTalked).into(),
            Self::OtherDevice => crate::tr!(CallSaidOtherDevice).into(),
            other => other
                .label()
                .unwrap_or(crate::tr!(CallSaidUnknown))
                .to_lowercase(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Tone {
    Talked,
    Quiet,
    Missed,
}

/// The arrow of a call: straight when somebody picked up, bent when nobody
/// did. The colour only repeats what the shape says.
pub(super) fn arrow(call: &CallHistoryEntry) -> (ProductIcon, Tone) {
    let outgoing = call.from_me == Some(true);
    let straight = if outgoing {
        ProductIcon::CallOut
    } else {
        ProductIcon::CallIn
    };
    let bent = if outgoing {
        ProductIcon::CallNoAnswer
    } else {
        ProductIcon::CallMissed
    };
    match Outcome::of(call) {
        Outcome::Talked => (straight, Tone::Talked),
        Outcome::Missed => (bent, Tone::Missed),
        Outcome::OtherDevice => (ProductIcon::CallIn, Tone::Quiet),
        Outcome::Unknown => (straight, Tone::Quiet),
        Outcome::NoAnswer
        | Outcome::Declined
        | Outcome::Cancelled
        | Outcome::Unavailable
        | Outcome::Failed
        | Outcome::Ended => (bent, Tone::Quiet),
    }
}

/// How long the two talked, where that is known.
pub(super) fn talked(call: &CallHistoryEntry) -> Option<u64> {
    (Outcome::of(call) == Outcome::Talked)
        .then_some(call.duration_seconds)
        .flatten()
        .filter(|seconds| *seconds > 0)
        .map(u64::from)
}

/// All of it in one entry. In seconds, so it is rounded once.
pub(super) fn talked_in_all<'a>(calls: impl IntoIterator<Item = &'a CallHistoryEntry>) -> u64 {
    calls.into_iter().filter_map(talked).sum()
}

/// What stands level with the name of a closed entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Headline {
    Length(u64),
    Result(Outcome),
}

/// `calls` newest first. A missed call is news whatever came before it;
/// otherwise the talking is what the entry was about.
pub(super) fn headline(calls: &[&CallHistoryEntry]) -> Headline {
    let newest = calls
        .first()
        .map_or(Outcome::Unknown, |call| Outcome::of(call));
    match talked_in_all(calls.iter().copied()) {
        seconds if seconds > 0 && newest != Outcome::Missed => Headline::Length(seconds),
        _ => Headline::Result(newest),
    }
}

/// One call in words: "Missed voice call", "Outgoing video call, no answer".
pub(super) fn describe(call: &CallHistoryEntry) -> String {
    let video = call.video == Some(true);
    let outcome = Outcome::of(call);
    let pick = |voice: &'static str, with_video: &'static str| {
        if video { with_video } else { voice }
    };
    let kind = match (outcome, call.from_me) {
        (Outcome::Missed, _) => pick(crate::tr!(CallMissedVoice), crate::tr!(CallMissedVideo)),
        (_, Some(true)) => pick(crate::tr!(CallOutgoingVoice), crate::tr!(CallOutgoingVideo)),
        (_, Some(false)) => pick(crate::tr!(CallIncomingVoice), crate::tr!(CallIncomingVideo)),
        (_, None) => pick(crate::tr!(VoiceCall), crate::tr!(VideoCall)),
    };
    match outcome {
        Outcome::Talked | Outcome::Missed | Outcome::Unknown => kind.into(),
        other => format!("{kind}, {}", other.said()),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Entry, Headline, JOIN_WITHIN, Outcome, Tone, arrow, describe, earlier, headline, join,
        talked_in_all,
    };
    use crate::components::ProductIcon;
    use chrono::{DateTime, NaiveDate, TimeDelta};
    use velo_core::CallHistoryEntry;

    const MINUTE: i64 = 60_000;
    const HOUR: i64 = 60 * MINUTE;
    const DAY: i64 = 24 * HOUR;

    fn call(id: &str, who: &str, at: i64) -> CallHistoryEntry {
        CallHistoryEntry {
            id: id.into(),
            chat_jid: Some(who.into()),
            caller_jid: None,
            started_ms: Some(at),
            from_me: Some(true),
            video: Some(false),
            group: false,
            duration_seconds: None,
            outcome: Some("missed".into()),
            synced: true,
        }
    }

    fn ended(from_me: Option<bool>, outcome: &str, seconds: Option<u32>) -> CallHistoryEntry {
        CallHistoryEntry {
            from_me,
            outcome: (!outcome.is_empty()).then(|| outcome.into()),
            duration_seconds: seconds,
            ..call("c", "kai", 0)
        }
    }

    fn utc_day(ms: i64) -> Option<NaiveDate> {
        DateTime::from_timestamp_millis(ms).map(|time| time.date_naive())
    }

    /// The ids of every entry, newest first.
    fn joined(
        calls: &[CallHistoryEntry],
        day_of: impl Fn(i64) -> Option<NaiveDate>,
    ) -> Vec<Vec<&str>> {
        join(calls, day_of)
            .iter()
            .map(|entry| {
                entry
                    .calls
                    .iter()
                    .map(|at| calls[*at].id.as_str())
                    .collect()
            })
            .collect()
    }

    #[test]
    fn calls_back_and_forth_are_one_entry_that_keeps_its_key() {
        let mut calls = vec![
            call("b", "kai", 12 * HOUR + 7 * MINUTE),
            call("a", "kai", 12 * HOUR),
        ];
        calls[1].from_me = Some(false);
        calls[1].video = Some(true);
        let before = join(&calls, utc_day);
        assert_eq!(
            before,
            [Entry {
                key: "a".into(),
                calls: vec![0, 1],
            }]
        );
        calls.insert(0, call("c", "kai", 12 * HOUR + 20 * MINUTE));
        let after = join(&calls, utc_day);
        assert_eq!(after[0].key, before[0].key);
        assert_eq!(joined(&calls, utc_day), [["c", "b", "a"]]);
    }

    #[test]
    fn the_hour_is_counted_from_the_end_of_the_older_call() {
        let limit = JOIN_WITHIN.num_milliseconds();
        let start = 6 * HOUR;
        let mut older = call("a", "kai", start);
        older.outcome = Some("connected".into());
        older.duration_seconds = Some(1_800);
        let end = start + 30 * MINUTE;
        for (at, together) in [
            (end + limit, true),
            (end + limit + 1, false),
            // Begun while the record of the other says it was still going.
            (end - MINUTE, true),
        ] {
            let calls = [call("b", "kai", at), older.clone()];
            assert_eq!(join(&calls, utc_day).len() == 1, together, "at {at}");
        }
        // From call to call, so all of it may last longer than that.
        let chain: Vec<_> = (0..4)
            .rev()
            .map(|n| call(&n.to_string(), "kai", start + n * 50 * MINUTE))
            .collect();
        assert_eq!(join(&chain, utc_day).len(), 1);
    }

    #[test]
    fn somebody_in_between_keeps_the_order_and_ends_the_entry() {
        let calls = [
            call("d", "kai", 12 * HOUR + 21 * MINUTE),
            call("c", "mira", 12 * HOUR + 15 * MINUTE),
            call("b", "kai", 12 * HOUR + 5 * MINUTE),
            call("a", "kai", 12 * HOUR),
        ];
        assert_eq!(
            joined(&calls, utc_day),
            [vec!["d"], vec!["c"], vec!["b", "a"]]
        );
    }

    #[test]
    fn an_entry_never_crosses_midnight() {
        let calls = [
            call("b", "kai", DAY + 2 * MINUTE),
            call("a", "kai", DAY - 2 * MINUTE),
        ];
        assert_eq!(join(&calls, utc_day).len(), 2);
        // The same two moments, where it is not midnight.
        let east = |ms: i64| utc_day(ms + 5 * HOUR);
        assert_eq!(join(&calls, east).len(), 1);
    }

    /// Clocks change at 01:00 UTC, so what the wall says between two calls is
    /// an hour too little in autumn and an hour too much in spring.
    #[test]
    fn a_change_of_the_clocks_does_not_count_as_time() {
        let change = 10 * DAY + HOUR;
        let autumn = |ms: i64| utc_day(ms + if ms < change { 2 * HOUR } else { HOUR });
        let spring = |ms: i64| utc_day(ms + if ms < change { HOUR } else { 2 * HOUR });
        let near = [
            call("b", "kai", change + 10 * MINUTE),
            call("a", "kai", change - 10 * MINUTE),
        ];
        let far = [
            call("b", "kai", change + 40 * MINUTE),
            call("a", "kai", change - 40 * MINUTE),
        ];
        assert_eq!(join(&near, autumn).len(), 1);
        assert_eq!(join(&near, spring).len(), 1);
        assert_eq!(join(&far, autumn).len(), 2);
        assert_eq!(join(&far, spring).len(), 2);
    }

    #[test]
    fn a_group_is_joined_with_itself_and_not_with_a_member() {
        let group = |id: &str, who: &str, at| CallHistoryEntry {
            group: true,
            ..call(id, who, at)
        };
        let calls = [
            group("d", "hikes@g.us", 5 * MINUTE),
            group("c", "hikes@g.us", 4 * MINUTE),
            // A call of several people that belongs to no group has the
            // address of one of them.
            group("b", "kai", 3 * MINUTE),
            call("a", "kai", 2 * MINUTE),
        ];
        assert_eq!(
            joined(&calls, utc_day),
            [vec!["d", "c"], vec!["b"], vec!["a"]]
        );
    }

    #[test]
    fn a_call_without_a_time_or_a_person_stays_alone() {
        let mut calls = [call("b", "kai", MINUTE), call("a", "kai", 0)];
        calls[1].started_ms = None;
        assert_eq!(join(&calls, utc_day).len(), 2);
        let mut calls = [call("b", "kai", MINUTE), call("a", "kai", 0)];
        for call in &mut calls {
            call.chat_jid = None;
        }
        assert_eq!(join(&calls, utc_day).len(), 2);
        assert!(join(&[], utc_day).is_empty());
    }

    #[test]
    fn six_calls_and_more_show_the_newest_four() {
        assert_eq!([1, 2, 5, 6, 8].map(earlier), [0, 0, 0, 2, 4]);
    }

    #[test]
    fn each_result_has_its_arrow() {
        use ProductIcon::{CallIn, CallMissed, CallNoAnswer, CallOut};
        let (me, them) = (Some(true), Some(false));
        for (from_me, outcome, icon, tone) in [
            (me, "connected", CallOut, Tone::Talked),
            (them, "connected", CallIn, Tone::Talked),
            (None, "connected", CallIn, Tone::Talked),
            (me, "missed", CallNoAnswer, Tone::Quiet),
            (me, "declined", CallNoAnswer, Tone::Quiet),
            (me, "cancelled", CallNoAnswer, Tone::Quiet),
            (me, "unavailable", CallNoAnswer, Tone::Quiet),
            (me, "failed", CallNoAnswer, Tone::Quiet),
            (me, "abandoned", CallNoAnswer, Tone::Quiet),
            (them, "missed", CallMissed, Tone::Missed),
            (None, "missed", CallMissed, Tone::Missed),
            (them, "declined", CallMissed, Tone::Quiet),
            (them, "failed", CallMissed, Tone::Quiet),
            (them, "answered_elsewhere", CallIn, Tone::Quiet),
            (me, "", CallOut, Tone::Quiet),
            (them, "", CallIn, Tone::Quiet),
            (None, "something new", CallIn, Tone::Quiet),
        ] {
            assert_eq!(
                arrow(&ended(from_me, outcome, None)),
                (icon, tone),
                "{from_me:?} {outcome}"
            );
        }
    }

    #[test]
    fn a_closed_entry_says_how_long_or_what_came_of_it() {
        let me = Some(true);
        let talk = |seconds| ended(me, "connected", Some(seconds));
        let (missed, no_answer) = (
            ended(Some(false), "missed", None),
            ended(me, "missed", None),
        );
        // Added up before it is rounded: a missed call never lasted.
        let calls = [talk(89), talk(89), ended(me, "missed", Some(40))];
        assert_eq!(talked_in_all(&calls), 178);
        for (calls, expected) in [
            (vec![&calls[0], &calls[1]], Headline::Length(178)),
            (vec![&no_answer, &calls[0]], Headline::Length(89)),
            (vec![&missed, &calls[0]], Headline::Result(Outcome::Missed)),
            (
                vec![&no_answer, &missed],
                Headline::Result(Outcome::NoAnswer),
            ),
            (vec![&talk(0)], Headline::Result(Outcome::Talked)),
        ] {
            assert_eq!(headline(&calls), expected);
        }
        // Nothing is said about a length nobody knows.
        assert_eq!(Outcome::Talked.label(), None);
    }

    #[test]
    fn a_call_in_words() {
        let mut call = ended(Some(false), "missed", None);
        assert_eq!(describe(&call), "Missed voice call");
        call.from_me = Some(true);
        call.video = Some(true);
        assert_eq!(describe(&call), "Outgoing video call, no answer");
        assert_eq!(
            describe(&ended(Some(false), "answered_elsewhere", None)),
            "Incoming voice call, answered on another device"
        );
        assert_eq!(describe(&ended(None, "connected", Some(4))), "Voice call");
    }

    #[test]
    fn the_limit_is_an_hour() {
        assert_eq!(JOIN_WITHIN, TimeDelta::minutes(60));
    }
}
