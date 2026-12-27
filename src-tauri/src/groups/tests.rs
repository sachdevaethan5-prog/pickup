use tug_bridge::protocol::ConversationText;

use super::*;
use crate::messages::{IncomingMessage, SOURCE_IPHONE_MAP};

const DANA: &str = "+15550100001";
const ROBIN: &str = "+15550100002";
const SAM: &str = "+15550100003";
const DANAS: &str = "00000000000000da";
const ROBINS: &str = "0000000000000b1b";
const CREW: &str = "00000000000c4e3a";
/// 2026-12-24 18:00:00 UTC.
const T0: i64 = 1_798_135_200_000;
const UTC: Resolver = Resolver::Fixed(0);

fn line(kind: &str, sender: &str, thread: &str) -> String {
    format!(
        "Resolving <DNDMutableClientEventDetails: 0x1; identifier: 'A1'; bundleIdentifier: com.apple.MobileSMS; \
         type: {kind}; urgency: 0; sender: <DNDMutableContactHandle: 0x2; type: phone; value: {sender}>; \
         threadIdentifier: {thread}; body: '<redacted>'>"
    )
}

fn direct(at: i64, sender: &str) -> Sighting {
    log::parse(at, &line("Direct-Message", sender, sender), at).unwrap()
}

fn group(at: i64, sender: &str, thread: &str) -> Sighting {
    log::parse(at, &line("Group-Message", sender, thread), at).unwrap()
}

fn text(s: &Store, address: &str, body: &str, at: i64) -> i64 {
    let sent_at = tug_bridge::time::iso_utc(at);
    s.insert_incoming(&IncomingMessage {
        source: SOURCE_IPHONE_MAP,
        handle: &format!("{address}{at}{body}"),
        address,
        sender_name: None,
        body,
        sent_at: Some(&sent_at),
        received_at: at + 2_000,
        unread_on_phone: true,
        msg_type: None,
    })
    .unwrap()
    .unwrap()
    .id
}

/// Dana and Robin have texted alone before, so the phone's names for them are known.
fn store() -> Store {
    let s = Store::in_memory().unwrap();
    let book = [(DANA, "Dana Cole"), (ROBIN, "Robin Park"), (SAM, "Sam Lee")];
    s.save_phonebook(&book.map(|(a, n)| (a.to_string(), n.to_string())))
        .unwrap();
    s.learn_sender_key(DANAS, DANA).unwrap();
    s.learn_sender_key(ROBINS, ROBIN).unwrap();
    s
}

fn group_of(s: &Store, id: i64) -> Option<i64> {
    s.message(id).unwrap().unwrap().group_id
}

#[test]
fn a_line_says_what_sort_of_conversation_it_is() {
    assert_eq!(direct(T0, DANAS).kind, Kind::Direct);
    assert_eq!(group(T0, DANAS, CREW).kind, Kind::Group(CREW.into()));
    // It contradicts itself, or has no conversation: never a guess.
    let kind = |t: &str, thread: &str| log::parse(T0, &line(t, DANAS, thread), T0).unwrap().kind;
    assert_eq!(kind("Direct-Message", CREW), Kind::Unclear);
    assert_eq!(kind("Group-Message", DANAS), Kind::Unclear);
    assert_eq!(kind("Group-Message", "(null)"), Kind::Unclear);
    // Another app, no sender, something else entirely.
    let other = line("Direct-Message", DANAS, DANAS).replace("MobileSMS", "mobilemail");
    assert!(log::parse(T0, &other, T0).is_none());
    assert!(log::parse(T0, &line("Direct-Message", "(null)", DANAS), T0).is_none());
    for odd in [
        "",
        "ClientEventDetails",
        "ClientEventDetails sender: <",
        "sender: <a> ClientEventDetails \u{1F600}",
    ] {
        assert!(log::parse(T0, odd, T0).is_none());
    }
}

#[test]
fn a_groups_text_goes_to_the_group_and_a_direct_one_stays() {
    let s = store();
    let mine = text(&s, DANA, "are you home", T0);
    let ours = text(&s, DANA, "who brings bread", T0 + 60_000);
    let too = text(&s, ROBIN, "me", T0 + 90_000);
    let seen = [
        direct(T0 + 300, DANAS),
        group(T0 + 60_400, DANAS, CREW),
        group(T0 + 90_100, ROBINS, CREW),
    ];
    let moved = settle(&s, &seen, UTC, T0 + 95_000).unwrap();
    assert_eq!(moved.len(), 2);
    assert_eq!(group_of(&s, mine), None);
    assert!(group_of(&s, ours).is_some());
    assert_eq!(group_of(&s, ours), group_of(&s, too));
    assert_eq!(moved[0].group_name.as_deref(), Some("Group with Dana Cole; Robin Park"));
    assert_eq!(
        moved[1].group_name.as_deref(),
        Some(s.text_groups().unwrap()[0].title.as_str())
    );
    // Nothing of it is in Dana's own conversation, and it says nothing new the second time.
    let hers = s.conversation_messages(&[DANA.into()], 10).unwrap();
    assert_eq!(hers.iter().map(|m| m.id).collect::<Vec<_>>(), [mine]);
    assert!(settle(&s, &seen, UTC, T0 + 95_000).unwrap().is_empty());
    let heads = s.conversation_heads(10).unwrap();
    assert_eq!(heads.iter().map(|m| m.id).collect::<Vec<_>>(), [too, mine]);
}

#[test]
fn whatever_could_be_two_ways_stays_with_its_sender() {
    // Two texts and only one line: the other one's may still come.
    let s = store();
    let (a, b) = (text(&s, DANA, "one", T0), text(&s, DANA, "two", T0 + 4_000));
    let seen = [group(T0 + 4_100, DANAS, CREW)];
    assert!(settle(&s, &seen, UTC, T0 + 200_000).unwrap().is_empty());
    // It does: they're told apart by which came first.
    let seen = [direct(T0 + 100, DANAS), group(T0 + 4_100, DANAS, CREW)];
    settle(&s, &seen, UTC, T0 + 5_000).unwrap();
    assert_eq!((group_of(&s, a), group_of(&s, b).is_some()), (None, true));

    // The same second, one for the group and one for the owner.
    let s = store();
    let (a, b) = (text(&s, DANA, "one", T0), text(&s, DANA, "two", T0));
    let seen = [direct(T0 + 100, DANAS), group(T0 + 200, DANAS, CREW)];
    assert!(settle(&s, &seen, UTC, T0 + 200_000).unwrap().is_empty());
    assert_eq!((group_of(&s, a), group_of(&s, b)), (None, None));

    // Too far apart, somebody else's line, and one that isn't clear.
    let s = store();
    text(&s, DANA, "one", T0);
    let odd = log::parse(T0, &line("Group-Message", DANAS, "(null)"), T0).unwrap();
    for seen in [group(T0 + 60_000, DANAS, CREW), group(T0, ROBINS, CREW), odd] {
        assert!(settle(&s, &[seen], UTC, T0 + 200_000).unwrap().is_empty());
    }
}

#[test]
fn one_taken_for_a_groups_too_early_goes_back() {
    let s = store();
    let late = text(&s, DANA, "just you", T0 + 5_000);
    let first = [group(T0, DANAS, CREW)];
    settle(&s, &first, UTC, T0 + 6_000).unwrap();
    assert!(group_of(&s, late).is_some());
    // The group's own text and the other line come after it.
    let early = text(&s, DANA, "all of you", T0);
    let both = [group(T0, DANAS, CREW), direct(T0 + 5_000, DANAS)];
    settle(&s, &both, UTC, T0 + 9_000).unwrap();
    assert_eq!(group_of(&s, late), None);
    assert!(group_of(&s, early).is_some());
}

#[test]
fn a_new_sender_is_learned_only_when_nothing_else_is_near() {
    let sams = "0000000000005a3a";
    let s = store();
    let one = text(&s, SAM, "hello all", T0);
    let seen = [group(T0 + 200, sams, CREW)];
    assert!(
        settle(&s, &seen, UTC, T0 + 5_000).unwrap().is_empty(),
        "something may still come"
    );
    assert_eq!(settle(&s, &seen, UTC, T0 + 30_000).unwrap().len(), 1);
    assert!(group_of(&s, one).is_some());
    assert_eq!(s.sender_keys().unwrap()[sams], SAM);

    // Another text, or another line, within half a minute.
    let s = store();
    text(&s, SAM, "hello all", T0);
    text(&s, DANA, "hi", T0 + 20_000);
    assert!(settle(&s, &seen, UTC, T0 + 60_000).unwrap().is_empty());
    assert!(!s.sender_keys().unwrap().contains_key(sams));
}

#[test]
fn a_sender_the_phone_calls_something_new_is_learned_again() {
    let s = store();
    let new = "1111111111111111";
    let m = text(&s, DANA, "back again", T0);
    let seen = [direct(T0 + 100, new)];
    settle(&s, &seen, UTC, T0 + 60_000).unwrap();
    assert_eq!((s.sender_keys().unwrap()[new].as_str(), group_of(&s, m)), (DANA, None));
}

#[test]
fn a_group_gets_a_name_and_two_with_the_same_one_become_one() {
    let s = store();
    let a = text(&s, DANA, "one", T0);
    let b = text(&s, ROBIN, "two", T0 + 60_000);
    let seen = [group(T0, DANAS, CREW), group(T0 + 60_000, ROBINS, "2222222222222222")];
    settle(&s, &seen, UTC, T0 + 70_000).unwrap();
    let (first, second) = (group_of(&s, a).unwrap(), group_of(&s, b).unwrap());
    assert_ne!(first, second);
    assert_eq!(s.name_group(first, " Bakery  crew ", false).unwrap(), Some(first));
    assert_eq!(
        s.message(a).unwrap().unwrap().group_name.as_deref(),
        Some("Bakery crew")
    );
    assert_eq!(
        s.name_group(second, "bakery crew", false).unwrap(),
        None,
        "it asks first"
    );
    assert_eq!(group_of(&s, b), Some(second));
    assert_eq!(s.name_group(second, "bakery crew", true).unwrap(), Some(first));
    assert_eq!(group_of(&s, b), Some(first));
    let groups = s.text_groups().unwrap();
    assert_eq!(groups.len(), 1);
    let names: Vec<_> = groups[0].members.iter().map(|m| m.name.as_str()).collect();
    assert_eq!(names, ["Dana Cole", "Robin Park"]);
    // Both of what the phone calls it lead there now.
    assert_eq!(s.group_of_key("2222222222222222", T0).unwrap(), first);
}

#[test]
fn deleting_one_conversation_leaves_the_other() {
    let s = store();
    let mine = text(&s, DANA, "are you home", T0);
    let ours = text(&s, DANA, "who brings bread", T0 + 60_000);
    settle(&s, &[group(T0 + 60_000, DANAS, CREW)], UTC, T0 + 70_000).unwrap();
    let crew = group_of(&s, ours).unwrap();
    let shown = |s: &Store| s.recent_messages(10).unwrap().iter().map(|m| m.id).collect::<Vec<_>>();
    s.set_conversation_hidden(&[], &[DANA.into()], T0 + 100_000, true)
        .unwrap();
    assert_eq!(shown(&s), [ours]);
    s.set_conversation_hidden(&[], &[DANA.into()], T0 + 100_000, false)
        .unwrap();
    // The phone's own notifications, one for each, go with the text they're about.
    let note = |uid: u32, message: &str, received_at: i64| {
        s.upsert_notification(&crate::store::NewNotification {
            session: "s1",
            uid,
            category: crate::ancs::Category::Social,
            flags: Default::default(),
            attrs: &crate::ancs::NotificationAttributes {
                app_id: "com.apple.MobileSMS".into(),
                title: "Dana Cole".into(),
                message: message.into(),
                ..Default::default()
            },
            received_at,
        })
        .unwrap()
        .id
    };
    let about_mine = note(1, "are you home", T0 + 1_000);
    note(2, "who brings bread", T0 + 61_000);
    let notes = |s: &Store| s.recent(10, None, None).unwrap().len();
    let gone = s.set_group_hidden(crew, T0 + 200_000, true).unwrap();
    assert_eq!((gone.texts, gone.notifications, notes(&s)), (1, 1, 1));
    assert!(s.get(about_mine, None).unwrap().is_some());
    assert_eq!(shown(&s), [mine]);
    assert!(s.group_messages(crew, 10).unwrap().is_empty());
    s.set_group_hidden(crew, T0 + 200_000, false).unwrap();
    assert_eq!((shown(&s), notes(&s)), (vec![mine, ours], 2));
    s.clear_history().unwrap();
    assert!(s.text_groups().unwrap().is_empty() && s.sender_keys().unwrap().is_empty());
}

fn on_screen(texts: &[(&str, &str, i64)]) -> Conversation {
    Conversation {
        with: "Bakery crew".into(),
        texts: texts
            .iter()
            .map(|(from, text, at)| ConversationText {
                from: from.to_string(),
                time: tug_bridge::time::iso_utc(*at),
                text: text.to_string(),
                reply_to: None,
            })
            .collect(),
        stopped_at: "limit".into(),
        photos: Vec::new(),
        photos_left_out: None,
    }
}

#[test]
fn a_group_read_on_the_screen_brings_its_texts_over() {
    let s = store();
    let bread = text(&s, DANA, "who brings bread", T0 + 30_000);
    let ok = text(&s, ROBIN, "ok", T0 + 60_000);
    let ok_too = text(&s, ROBIN, "ok", T0 + 120_000);
    let other = text(&s, DANA, "are you home", T0 + 90_000);
    let old = text(&s, SAM, "count me in", T0 - 5 * 60 * 60_000);
    let shown = on_screen(&[
        ("Dana Cole", "who brings bread", T0),
        ("Robin Park", "ok", T0 + 60_000),
        ("Sam Lee", "count me in", T0 + 60_000),
        ("You", "are you home", T0 + 60_000),
        ("Jules", "hi", T0 + 60_000),
    ]);
    let (crew, moved) = from_screen(&s, None, &shown, UTC).unwrap();
    assert_eq!(moved.iter().map(|m| m.id).collect::<Vec<_>>(), [bread]);
    // "ok" twice could be either, Sam's is hours older, and the last one is the owner's own.
    for id in [ok, ok_too, other, old] {
        assert_eq!(group_of(&s, id), None);
    }
    let groups = s.text_groups().unwrap();
    assert_eq!(
        (groups.len(), groups[0].id, groups[0].name.as_deref()),
        (1, crew, Some("Bakery crew"))
    );
    let who: Vec<_> = groups[0].members.iter().map(|m| m.who.as_str()).collect();
    assert_eq!(who, [DANA, ROBIN, SAM, "Jules"]);
    // Once more: the same group, and nothing left to move.
    let again = from_screen(&s, None, &shown, UTC).unwrap();
    assert_eq!((again.0, again.1.len()), (crew, 0));
}

#[test]
fn an_answer_to_a_groups_text_never_goes_to_one_person() {
    let s = store();
    let mine = text(&s, DANA, "are you home", T0);
    let ours = text(&s, DANA, "who brings bread", T0 + 60_000);
    settle(&s, &[group(T0 + 60_000, DANAS, CREW)], UTC, T0 + 70_000).unwrap();
    assert!(is_in_a_group(&s, ours) && !is_in_a_group(&s, mine) && !is_in_a_group(&s, 999));
    assert!(popup_is_a_groups(&s, TEXT_POPUPS + ours, DANA));
    assert!(!popup_is_a_groups(&s, TEXT_POPUPS + mine, DANA));
    assert!(!popup_is_a_groups(&s, 5, DANA));
}

#[test]
fn a_text_to_a_group_is_nobodys_number() {
    let s = store();
    let crew = s.new_group(Some("Bakery crew"), T0).unwrap();
    let m = s.insert_to_group(crew, "I'll bring some", T0).unwrap();
    assert_eq!((m.address.as_str(), m.group_id), ("", Some(crew)));
    // A report over Bluetooth is never about it.
    s.set_outgoing_status(m.id, crate::messages::Status::Accepted, None)
        .unwrap();
    assert!(s.outgoing_unconfirmed(SOURCE_IPHONE_MAP, T0).unwrap().is_empty());
    assert_eq!(s.conversation_heads(10).unwrap()[0].id, m.id);
}

#[test]
fn only_a_text_to_a_group_that_hasnt_gone_is_taken_back() {
    let s = store();
    let crew = s.new_group(Some("Bakery crew"), T0).unwrap();
    let theirs = text(&s, DANA, "hi", T0);
    let [waits, went] = ["one", "two"].map(|t| s.insert_to_group(crew, t, T0).unwrap().id);
    s.set_outgoing_status(went, crate::messages::Status::Accepted, None)
        .unwrap();
    for id in [theirs, waits, went] {
        s.take_back(id).unwrap();
    }
    let there = [theirs, waits, went].map(|id| s.message(id).unwrap().is_some());
    assert_eq!(there, [true, false, true]);
}
