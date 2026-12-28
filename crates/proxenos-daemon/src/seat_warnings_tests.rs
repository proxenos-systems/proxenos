// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

use super::*;

use proxenos_proto::ipc::SignedArtifactStateProto;

use crate::keryx::tests::logged;

const EPOCH: u64 = 7;
const SEQ: u64 = 5;
const OWN: [Option<u64>; 2] = [Some(EPOCH), Some(SEQ)];
const MARKER: &str = "peer MARKER";

const MIN: Duration = Duration::from_secs(60);
const HOUR: Duration = Duration::from_secs(3600);
const DAY: Duration = Duration::from_secs(24 * 3600);

fn state(word: &str) -> Option<SignedArtifactStateProto> {
    (!word.is_empty()).then(|| SignedArtifactStateProto {
        state: word.into(),
        seq: Some(3),
        reason: MARKER.into(),
    })
}

/// The machine `n` with these words for its list and its set; "" = neither has one.
fn member(n: u8, connected: bool, list: &str, set: &str) -> MemberSignedStateProto {
    MemberSignedStateProto {
        device_uuid: format!("machine-{n}"),
        connected,
        posture: MARKER.into(),
        list: state(list),
        set: state(set),
        ..Default::default()
    }
}

/// What is due, without the number and the time.
fn due(warnings: Vec<Warning>) -> Vec<(String, File, Why)> {
    warnings
        .into_iter()
        .map(|warning| match warning {
            Warning::Member {
                device_uuid,
                file,
                why,
                ..
            } => (device_uuid, file, why),
            Warning::OwnFault => panic!("this seat has no fault of its own"),
        })
        .collect()
}

/// Test 1. Which words warn, and when: just before and just after each of the two times.
#[test]
fn which_words_warn_and_when_table() {
    for (word, open) in [
        ("older", true),
        ("too_large", true),
        ("not_confirmed", true),
        ("proof_refused", true),
        ("in_force", false),
        ("stale", false),
        ("not_saved", false),
        ("newer", false),
        ("none", false),
        ("refused", false),
        ("waiting", false),
        ("other_root", false),
        ("", false),
        ("a_word_of_later", false),
        ("conflict", false),
    ] {
        for connected in [true, false] {
            for file in [File::List, File::Set] {
                let start = Instant::now();
                let mut warnings = Warnings::default();
                let mut seen = Vec::new();
                for after in [Duration::ZERO, HOUR - MIN, HOUR + MIN, DAY - MIN, DAY + MIN] {
                    let (list, set) = match file {
                        File::List => (word, "in_force"),
                        File::Set => ("in_force", word),
                    };
                    let members = [member(1, connected, list, set)];
                    for (_, of, why) in due(warnings.look(start + after, OWN, &members, false)) {
                        assert_eq!(of, file, "{word}");
                        seen.push((after, why));
                    }
                }
                let expected = match (word, open, connected) {
                    ("conflict", ..) => vec![(Duration::ZERO, Why::Conflict)],
                    (_, false, _) => vec![],
                    (_, true, true) => vec![(HOUR + MIN, Why::NotConfirmed)],
                    (_, true, false) => vec![(DAY + MIN, Why::NotConfirmed)],
                };
                assert_eq!(seen, expected, "{word}, connected {connected}, {file:?}");
            }
        }
    }
}

/// A member without a capability key is never asked, so it is never warned about. With any
/// other word or reason it is.
#[test]
fn a_member_that_nobody_can_ask_is_not_warned_about() {
    const KEYLESS: &str = "issuer_has_no_capability_key";
    for (word, reason, warned) in [
        ("proof_refused", KEYLESS, false),
        ("proof_refused", "expired", true),
        ("not_confirmed", KEYLESS, true),
    ] {
        for connected in [true, false] {
            let held = SignedArtifactStateProto {
                state: word.into(),
                seq: None,
                reason: reason.into(),
            };
            let machine = MemberSignedStateProto {
                list: Some(held.clone()),
                set: Some(held),
                ..member(1, connected, "", "")
            };
            let start = Instant::now();
            let mut warnings = Warnings::default();
            let mut look = |after| {
                let members = std::slice::from_ref(&machine);
                due(warnings.look(start + after, OWN, members, false)).len()
            };
            let said = look(Duration::ZERO) + look(DAY + MIN) + look(30 * DAY);
            let expected = if warned { 2 } else { 0 };
            assert_eq!(said, expected, "{word}: {reason}, connected {connected}");
        }
    }
}

/// Test 2. A break starts the hour again, and the day goes on through it.
#[test]
fn a_break_starts_the_hour_again_and_not_the_day() {
    let start = Instant::now();
    let mut warnings = Warnings::default();
    let mut look = |after, connected| {
        let members = [member(1, connected, "in_force", "older")];
        due(warnings.look(start + after, OWN, &members, false))
    };
    let mut at = Duration::ZERO;
    while at + HOUR < DAY {
        assert_eq!(look(at, true), [], "{at:?}");
        assert_eq!(look(at + 59 * MIN, true), [], "{at:?}");
        assert_eq!(look(at + 60 * MIN, false), [], "{at:?}");
        at += 61 * MIN;
    }
    assert_eq!(look(at, true), []);
    assert_eq!(look(DAY, true), [], "connected for less than an hour");
    let away = [("machine-1".to_owned(), File::Set, Why::NotConfirmed)];
    assert_eq!(look(DAY + MIN, false), away);
}

/// Test 3. A confirmation ends both clocks and stays while the machine is away; a new set
/// here starts them again.
#[test]
fn a_confirmation_stays_and_a_new_set_starts_again() {
    let start = Instant::now();
    let mut warnings = Warnings::default();
    let mut look = |after, seq, connected, word| {
        let members = [member(1, connected, "in_force", word)];
        due(warnings.look(start + after, [Some(EPOCH), Some(seq)], &members, false))
    };
    assert_eq!(look(Duration::ZERO, SEQ, true, "older"), []);
    assert_eq!(look(59 * MIN, SEQ, true, "in_force"), []);
    assert_eq!(look(61 * MIN, SEQ, true, "in_force"), []);
    let mut at = 62 * MIN;
    while at < 7 * DAY {
        assert_eq!(look(at, SEQ, false, "in_force"), [], "asleep at {at:?}");
        at += HOUR;
    }
    // It has not confirmed set 6 for a day only from now on.
    assert_eq!(look(at, SEQ + 1, false, "older"), []);
    assert_eq!(look(at + DAY - MIN, SEQ + 1, false, "older"), []);
    // Set 7: from the start again, with the same word all the time.
    assert_eq!(look(at + DAY - MIN / 2, SEQ + 2, false, "older"), []);
    assert_eq!(look(at + DAY + MIN, SEQ + 2, false, "older"), []);
    let away = [("machine-1".to_owned(), File::Set, Why::NotConfirmed)];
    assert_eq!(look(at + 2 * DAY, SEQ + 2, false, "older"), away);
}

/// Test 4. Each warning once for a machine, a file and a number; nothing is kept of a
/// machine that left the list, nor of a file that this seat has no longer.
#[test]
fn each_warning_once_and_nothing_kept_of_who_left() {
    let start = Instant::now();
    let mut warnings = Warnings::default();
    let of = |n: u8, file, why| (format!("machine-{n}"), file, why);
    let two = [
        member(1, true, "older", "conflict"),
        member(2, false, "not_confirmed", "not_confirmed"),
    ];
    let mut look =
        |after, own, members: &[_]| due(warnings.look(start + after, own, members, false));
    let conflict = [of(1, File::Set, Why::Conflict)];
    assert_eq!(look(Duration::ZERO, OWN, &two), conflict);
    let connected = [of(1, File::List, Why::NotConfirmed)];
    assert_eq!(look(HOUR, OWN, &two), connected);
    let away = [File::List, File::Set].map(|file| of(2, file, Why::NotConfirmed));
    assert_eq!(look(DAY, OWN, &two), away);
    for days in 2..30 {
        assert_eq!(look(days * DAY, OWN, &two), []);
    }
    // The first one goes away and the second one comes: the same machines and numbers.
    let turned = [
        member(1, false, "older", "conflict"),
        member(2, true, "not_confirmed", "not_confirmed"),
    ];
    assert_eq!(look(30 * DAY, OWN, &turned), []);
    assert_eq!(look(30 * DAY + HOUR, OWN, &turned), []);
    assert_eq!(look(31 * DAY - MIN, OWN, &turned), []);
    // The next set: that file alone.
    let next = [Some(EPOCH), Some(SEQ + 1)];
    assert_eq!(look(31 * DAY, next, &turned), conflict);

    assert_eq!(look(32 * DAY, next, &turned[..1]), []);
    // No set is in force here.
    assert_eq!(look(33 * DAY, [Some(EPOCH), None], &turned[..1]), []);
    assert_eq!(warnings.clocks.len(), 1, "the second machine left");
    assert!(warnings.clocks["machine-1"][1].is_none());
}

/// A seat that can ask nobody says that once after an hour without a break, and nothing
/// about the others' missing confirmations, whose clocks begin when it can ask again.
#[test]
fn a_fault_of_this_seat_is_told_once_and_not_about_the_others() {
    let start = Instant::now();
    let mut warnings = Warnings::default();
    let members = [
        member(1, true, "not_confirmed", "conflict"),
        member(2, false, "not_confirmed", "older"),
    ];
    let mut look = |after, fault, members: &[_]| {
        let due = warnings.look(start + after, OWN, members, fault);
        let whys = due.into_iter().map(|warning| match warning {
            Warning::Member { file, why, .. } => Some((file, why)),
            Warning::OwnFault => None,
        });
        whys.collect::<Vec<_>>()
    };
    let conflict = [Some((File::Set, Why::Conflict))];
    assert_eq!(look(Duration::ZERO, true, &members), conflict);
    assert_eq!(look(59 * MIN, true, &members), []);
    // A break. Being alone in the list is one too: there is nobody to ask.
    assert_eq!(look(60 * MIN, false, &members), []);
    assert_eq!(look(61 * MIN, true, &members), []);
    assert_eq!(look(120 * MIN, true, &members), []);
    assert_eq!(look(121 * MIN, true, &[]), []);
    let again = 122 * MIN;
    assert_eq!(look(again, true, &members[..1]), conflict, "it had left");
    assert_eq!(look(again + 59 * MIN, true, &members), []);
    assert_eq!(look(again + 61 * MIN, true, &members), [None]);
    for days in 1..10 {
        assert_eq!(look(again + days * DAY, true, &members), []);
    }
    let end = again + 10 * DAY;
    assert_eq!(look(end - MIN, true, &members), []);
    assert_eq!(look(end, false, &members), []);
    assert_eq!(look(end + 59 * MIN, false, &members), []);
    let connected = [Some((File::List, Why::NotConfirmed))];
    assert_eq!(look(end + 61 * MIN, false, &members), connected);
    assert_eq!(look(end + DAY - 2 * MIN, false, &members), []);
    let away = [File::List, File::Set].map(|file| Some((file, Why::NotConfirmed)));
    assert_eq!(look(end + DAY + MIN, false, &members), away);
    // Another fault in the same run of proxd.
    assert_eq!(look(end + 2 * DAY, true, &members), []);
    assert_eq!(look(end + 3 * DAY, true, &members), []);
}

/// Test 5. The lines: the machine, the number, the time of its last answer and a text of
/// this build. Nothing that the machine said.
#[test]
fn the_lines_name_the_machine_and_nothing_it_said() {
    let start = Instant::now();
    let mut warnings = Warnings::default();
    let answered = |n, connected, word| MemberSignedStateProto {
        last_exchange_at_unix: Some(1_760_000_000),
        ..member(n, connected, word, word)
    };
    let members = [
        member(1, true, "older", "older"),
        answered(2, false, "older"),
        answered(3, true, "conflict"),
    ];
    let (log, _guard) = logged();
    for after in [Duration::ZERO, HOUR, DAY] {
        for warning in warnings.look(start + after, OWN, &members, false) {
            warning.say();
        }
    }
    Warning::OwnFault.say();
    let lines = std::fs::read_to_string(log.path()).unwrap();
    assert!(!lines.contains("MARKER"), "{lines}");
    let answer = " last_answer_at_unix=1760000000";
    let unconfirmed = "has not confirmed the newest member list or grant set: what was removed \
                       may still work there";
    let conflict = "has another member list or grant set with this number: sign a new one on \
                    the phone";
    let expected = [
        (3, conflict, true, answer),
        (1, unconfirmed, true, ""),
        (2, unconfirmed, false, answer),
    ]
    .into_iter()
    .flat_map(|(n, text, connected, answer)| {
        [("member_list", EPOCH), ("grant_set", SEQ)].map(|(file, number)| {
            format!(
                " WARN mesh: a machine of the mesh {text} peer=\"machine-{n}\" file=\"{file}\" \
                 connected={connected} number={number}{answer}"
            )
        })
    });
    let own = " WARN mesh: this machine cannot ask the others which member list and grant set \
               they have";
    let expected: Vec<_> = expected.chain([own.to_owned()]).collect();
    assert_eq!(lines.lines().collect::<Vec<_>>(), expected);
}
