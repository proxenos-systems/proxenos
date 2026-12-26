// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Deterministic table over the FULL presence transition matrix (byzantion/
//! 1.3) — the sibling of `presence_proptest.rs`, per the repo's proptest +
//! table convention. Also pins the `Display` strings: they ARE the
//! `presence_changed`/`conn_closed` reason vocabulary the m13 live-run
//! harness parses, so a change here is a contract change.

use proxenos_mesh::presence::{
    ConnHealth, ConnMachine, GoneReason, Input, KeylessEnd, PeerPresence, Step, Thresholds,
    derive_peer,
};

const THRESHOLDS: Thresholds = Thresholds {
    degraded_misses: 2,
    gone_misses: 4,
};

fn machine_after(prelude: &[Input]) -> ConnMachine {
    let mut m = ConnMachine::new(THRESHOLDS);
    for input in prelude {
        m.on_input(input.clone());
    }
    m
}

fn peer_closed(code: u64, reason: &str) -> Input {
    Input::PeerClosed {
        code,
        reason: reason.to_string(),
    }
}

#[test]
fn full_transition_matrix() {
    struct Case {
        name: &'static str,
        prelude: Vec<Input>,
        input: Input,
        expect_health: ConnHealth,
        expect_transition: bool,
        expect_close: Option<(u32, &'static [u8])>,
        expect_misses: u32,
    }
    let cases = vec![
        Case {
            name: "up + pong is a no-op",
            prelude: vec![],
            input: Input::Pong,
            expect_health: ConnHealth::Up,
            expect_transition: false,
            expect_close: None,
            expect_misses: 0,
        },
        Case {
            name: "first miss stays up (below the degraded threshold)",
            prelude: vec![],
            input: Input::MissedPing,
            expect_health: ConnHealth::Up,
            expect_transition: false,
            expect_close: None,
            expect_misses: 1,
        },
        Case {
            name: "second miss degrades",
            prelude: vec![Input::MissedPing],
            input: Input::MissedPing,
            expect_health: ConnHealth::Degraded,
            expect_transition: true,
            expect_close: None,
            expect_misses: 2,
        },
        Case {
            name: "third miss stays degraded (below the gone threshold)",
            prelude: vec![Input::MissedPing, Input::MissedPing],
            input: Input::MissedPing,
            expect_health: ConnHealth::Degraded,
            expect_transition: false,
            expect_close: None,
            expect_misses: 3,
        },
        Case {
            name: "a pong recovers degraded to up and resets the counter",
            prelude: vec![Input::MissedPing, Input::MissedPing],
            input: Input::Pong,
            expect_health: ConnHealth::Up,
            expect_transition: true,
            expect_close: None,
            expect_misses: 0,
        },
        Case {
            name: "the counter recounts from zero after a recovery",
            prelude: vec![Input::MissedPing, Input::MissedPing, Input::Pong],
            input: Input::MissedPing,
            expect_health: ConnHealth::Up,
            expect_transition: false,
            expect_close: None,
            expect_misses: 1,
        },
        Case {
            name: "the fourth miss is the keepalive verdict (close 3)",
            prelude: vec![Input::MissedPing; 3],
            input: Input::MissedPing,
            expect_health: ConnHealth::Gone(GoneReason::KeepaliveTimeout),
            expect_transition: true,
            expect_close: Some((3, b"keepalive-timeout")),
            expect_misses: 4,
        },
        Case {
            name: "up + peer close carries code AND reason, no local close",
            prelude: vec![],
            input: peer_closed(42, "bye"),
            expect_health: ConnHealth::Gone(GoneReason::PeerClosed {
                code: 42,
                reason: "bye".into(),
            }),
            expect_transition: true,
            expect_close: None,
            expect_misses: 0,
        },
        Case {
            name: "degraded + peer close goes gone",
            prelude: vec![Input::MissedPing; 2],
            input: peer_closed(0, "shutdown"),
            expect_health: ConnHealth::Gone(GoneReason::PeerClosed {
                code: 0,
                reason: "shutdown".into(),
            }),
            expect_transition: true,
            expect_close: None,
            expect_misses: 2,
        },
        Case {
            name: "up + revoked closes (2, revoked)",
            prelude: vec![],
            input: Input::Revoked,
            expect_health: ConnHealth::Gone(GoneReason::Revoked),
            expect_transition: true,
            expect_close: Some((2, b"revoked")),
            expect_misses: 0,
        },
        Case {
            name: "degraded + revoked closes (2, revoked)",
            prelude: vec![Input::MissedPing; 2],
            input: Input::Revoked,
            expect_health: ConnHealth::Gone(GoneReason::Revoked),
            expect_transition: true,
            expect_close: Some((2, b"revoked")),
            expect_misses: 2,
        },
        Case {
            name: "up + a keyless peer closes (2, revoked)",
            prelude: vec![],
            input: Input::Keyless {
                end: KeylessEnd::Peer,
            },
            expect_health: ConnHealth::Gone(GoneReason::Keyless {
                end: KeylessEnd::Peer,
            }),
            expect_transition: true,
            expect_close: Some((2, b"revoked")),
            expect_misses: 0,
        },
        Case {
            name: "up + a keyless local end the peer dialed closes (2, revoked)",
            prelude: vec![],
            input: Input::Keyless {
                end: KeylessEnd::Local { dialed: false },
            },
            expect_health: ConnHealth::Gone(GoneReason::Keyless {
                end: KeylessEnd::Local { dialed: false },
            }),
            expect_transition: true,
            expect_close: Some((2, b"revoked")),
            expect_misses: 0,
        },
        Case {
            name: "degraded + a keyless local end that dialed closes (2, its own reason)",
            prelude: vec![Input::MissedPing; 2],
            input: Input::Keyless {
                end: KeylessEnd::Local { dialed: true },
            },
            expect_health: ConnHealth::Gone(GoneReason::Keyless {
                end: KeylessEnd::Local { dialed: true },
            }),
            expect_transition: true,
            expect_close: Some((2, b"dialer-has-no-capability-key")),
            expect_misses: 2,
        },
        Case {
            name: "up + relay-deauthorized closes (5, relay-deauthorized)",
            prelude: vec![],
            input: Input::RelayDeauthorized,
            expect_health: ConnHealth::Gone(GoneReason::RelayDeauthorized),
            expect_transition: true,
            expect_close: Some((5, b"relay-deauthorized")),
            expect_misses: 0,
        },
        Case {
            name: "degraded + relay-deauthorized closes (5, relay-deauthorized)",
            prelude: vec![Input::MissedPing; 2],
            input: Input::RelayDeauthorized,
            expect_health: ConnHealth::Gone(GoneReason::RelayDeauthorized),
            expect_transition: true,
            expect_close: Some((5, b"relay-deauthorized")),
            expect_misses: 2,
        },
        Case {
            name: "up + local shutdown closes (0, shutdown)",
            prelude: vec![],
            input: Input::LocalShutdown,
            expect_health: ConnHealth::Gone(GoneReason::LocalShutdown),
            expect_transition: true,
            expect_close: Some((0, b"shutdown")),
            expect_misses: 0,
        },
        Case {
            name: "up + transport error goes gone, nothing left to close",
            prelude: vec![],
            input: Input::TransportError("timed out".into()),
            expect_health: ConnHealth::Gone(GoneReason::TransportError("timed out".into())),
            expect_transition: true,
            expect_close: None,
            expect_misses: 0,
        },
    ];
    for case in cases {
        let mut m = machine_after(&case.prelude);
        let step = m.on_input(case.input.clone());
        assert_eq!(m.health(), &case.expect_health, "{}: health", case.name);
        assert_eq!(
            step.transition.is_some(),
            case.expect_transition,
            "{}: transition presence",
            case.name
        );
        if let Some((from, to)) = &step.transition {
            assert_eq!(to, &case.expect_health, "{}: transition target", case.name);
            assert_ne!(from, to, "{}: a transition actually moves", case.name);
        }
        assert_eq!(
            step.close, case.expect_close,
            "{}: close directive",
            case.name
        );
        assert_eq!(
            m.misses(),
            case.expect_misses,
            "{}: miss counter",
            case.name
        );
    }
}

#[test]
fn gone_is_absorbing_for_every_input() {
    let terminal_preludes: Vec<(&str, Vec<Input>)> = vec![
        ("revoked", vec![Input::Revoked]),
        (
            "keyless",
            vec![Input::Keyless {
                end: KeylessEnd::Peer,
            }],
        ),
        ("relay_deauthorized", vec![Input::RelayDeauthorized]),
        ("keepalive_timeout", vec![Input::MissedPing; 4]),
        ("peer_closed", vec![peer_closed(1, "x")]),
        ("local_shutdown", vec![Input::LocalShutdown]),
        ("transport_error", vec![Input::TransportError("e".into())]),
    ];
    let followups = [
        Input::Pong,
        Input::MissedPing,
        peer_closed(9, "late"),
        Input::Revoked,
        Input::Keyless {
            end: KeylessEnd::Local { dialed: true },
        },
        Input::RelayDeauthorized,
        Input::LocalShutdown,
        Input::TransportError("late".into()),
    ];
    for (name, prelude) in terminal_preludes {
        let mut m = machine_after(&prelude);
        let terminal = m.health().clone();
        assert!(
            matches!(terminal, ConnHealth::Gone(_)),
            "{name} is terminal"
        );
        for input in &followups {
            let step = m.on_input(input.clone());
            assert_eq!(step, Step::default(), "{name}: Gone absorbs {input:?}");
            assert_eq!(
                m.health(),
                &terminal,
                "{name}: health pinned after {input:?}"
            );
        }
    }
}

#[test]
fn peer_presence_fold() {
    let up = ConnHealth::Up;
    let degraded = ConnHealth::Degraded;
    let gone = ConnHealth::Gone(GoneReason::Revoked);
    let cases: Vec<(&str, Vec<&ConnHealth>, PeerPresence)> = vec![
        ("no live conns is gone", vec![], PeerPresence::Gone),
        ("one up", vec![&up], PeerPresence::Up),
        ("one degraded", vec![&degraded], PeerPresence::Degraded),
        ("one gone", vec![&gone], PeerPresence::Gone),
        ("any up wins", vec![&gone, &degraded, &up], PeerPresence::Up),
        (
            "degraded beats gone",
            vec![&gone, &degraded],
            PeerPresence::Degraded,
        ),
        ("all gone", vec![&gone, &gone], PeerPresence::Gone),
    ];
    for (name, healths, expect) in cases {
        assert_eq!(derive_peer(healths.into_iter()), expect, "{name}");
    }
}

#[test]
fn display_strings_are_the_parsing_contract() {
    assert_eq!(ConnHealth::Up.to_string(), "up");
    assert_eq!(ConnHealth::Degraded.to_string(), "degraded");
    assert_eq!(ConnHealth::Gone(GoneReason::Revoked).to_string(), "gone");
    assert_eq!(PeerPresence::Up.to_string(), "up");
    assert_eq!(PeerPresence::Degraded.to_string(), "degraded");
    assert_eq!(PeerPresence::Gone.to_string(), "gone");
    assert_eq!(GoneReason::Revoked.to_string(), "revoked");
    for (end, rendered) in [
        (KeylessEnd::Peer, "keyless(peer)"),
        (KeylessEnd::Local { dialed: true }, "keyless(local)"),
        (KeylessEnd::Local { dialed: false }, "keyless(local)"),
    ] {
        assert_eq!(GoneReason::Keyless { end }.to_string(), rendered);
    }
    assert_eq!(
        GoneReason::RelayDeauthorized.to_string(),
        "relay_deauthorized"
    );
    assert_eq!(
        GoneReason::KeepaliveTimeout.to_string(),
        "keepalive_timeout"
    );
    assert_eq!(
        GoneReason::PeerClosed {
            code: 2,
            reason: "revoked".into()
        }
        .to_string(),
        "peer_closed(code=2, reason=\"revoked\")"
    );
    assert_eq!(GoneReason::LocalShutdown.to_string(), "local_shutdown");
    assert_eq!(
        GoneReason::TransportError("timed out".into()).to_string(),
        "transport_error(\"timed out\")"
    );
}
