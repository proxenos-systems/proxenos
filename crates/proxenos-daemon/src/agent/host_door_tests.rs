// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! gortyn/4.4: the host door's SELECTOR, as a pure function.
//!
//! Kept out of `host_door.rs` so that file stays scrapeable by
//! `door_sources()` — a test asserting on a reason string would otherwise red
//! the door's single-producer pin for the wrong reason. Kept out of
//! `forward_tests.rs`, whose socket rig the pure selector does not need. Since
//! gortyn/8.1 (`mod agent` compiles everywhere) it runs on the Windows lane
//! too; the tests of the door's Unix bind are gated beside the bind.

use proxenos_capabilities::{Capability, CapabilityGrant};
use proxenos_types::{CapabilityId, SessionId, UserId};
use time::OffsetDateTime;

use super::host_door::pick_pair;

const SEAT: &str = "6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b";
const OTHER_SEAT: &str = "00000000-0000-4000-8000-0000000000aa";

fn at(secs: i64) -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(1_700_000_000 + secs).unwrap()
}

/// A User-bound row: both `bound_to_*` absent, which is the shape the store's
/// query has already narrowed to by the time `pick_pair` sees anything.
fn user_bound(id: u128, grant: CapabilityGrant, issued: i64, expires: Option<i64>) -> Capability {
    Capability {
        id: CapabilityId(uuid::Uuid::from_u128(id)),
        parent_id: None,
        grant,
        bound_to_task: None,
        bound_to_session: None,
        owner_user: UserId(uuid::Uuid::from_u128(1)),
        issued_by_session: SessionId(uuid::Uuid::from_u128(2)),
        issued_at: at(issued),
        expires_at: expires.map(at),
        revoked_at: None,
        revoke_reason: None,
        label: "ssh-agent-forward".into(),
    }
}

fn forward_to(seats: &[&str]) -> CapabilityGrant {
    CapabilityGrant::AgentForward {
        target_device_uuids: seats.iter().map(|s| (*s).to_owned()).collect(),
    }
}

fn brokering(id: u128, issued: i64) -> Capability {
    user_bound(
        id,
        CapabilityGrant::agent_brokering_presence(),
        issued,
        None,
    )
}

fn forward(id: u128, seats: &[&str], issued: i64) -> Capability {
    user_bound(id, forward_to(seats), issued, None)
}

/// `now`, for every case that is not about expiry.
fn now() -> OffsetDateTime {
    at(10_000)
}

#[test]
fn the_selector_table() {
    struct Case {
        name: &'static str,
        rows: Vec<Capability>,
        want: Option<(u128, u128)>,
    }
    let cases = vec![
        Case {
            name: "an owner holding nothing arms nothing",
            rows: vec![],
            want: None,
        },
        Case {
            name: "the brokering half alone is not a pair",
            rows: vec![brokering(10, 0)],
            want: None,
        },
        Case {
            name: "the forward half alone is not a pair",
            rows: vec![forward(20, &[SEAT], 0)],
            want: None,
        },
        Case {
            name: "a full pair arms the door",
            rows: vec![brokering(10, 0), forward(20, &[SEAT], 0)],
            want: Some((10, 20)),
        },
        Case {
            name: "a forward capability for ANOTHER seat never covers this one",
            rows: vec![brokering(10, 0), forward(20, &[OTHER_SEAT], 0)],
            want: None,
        },
        Case {
            name: "a capability naming several seats, this one among them, covers",
            rows: vec![brokering(10, 0), forward(20, &[OTHER_SEAT, SEAT], 0)],
            want: Some((10, 20)),
        },
        Case {
            // The lattice BOTTOM, held rather than required: it forwards
            // nowhere, so it covers nothing — including this seat.
            name: "a forward capability naming NO seat covers nothing",
            rows: vec![brokering(10, 0), forward(20, &[], 0)],
            want: None,
        },
        Case {
            name: "the oldest live half of each kind is chosen",
            rows: vec![
                brokering(11, 50),
                brokering(10, 10),
                forward(21, &[SEAT], 60),
                forward(20, &[SEAT], 20),
            ],
            want: Some((10, 20)),
        },
        Case {
            name: "a tie on issued_at breaks on the id, deterministically",
            rows: vec![
                brokering(11, 0),
                brokering(10, 0),
                forward(21, &[SEAT], 0),
                forward(20, &[SEAT], 0),
            ],
            want: Some((10, 20)),
        },
        Case {
            // Filtering expiry AFTER the pick would let this expired oldest
            // shadow the live newer one and refuse a door that is armed.
            name: "an expired oldest half never shadows a live newer one",
            rows: vec![
                user_bound(9, CapabilityGrant::agent_brokering_presence(), 0, Some(5)),
                brokering(10, 100),
                user_bound(19, forward_to(&[SEAT]), 0, Some(5)),
                forward(20, &[SEAT], 100),
            ],
            want: Some((10, 20)),
        },
        Case {
            name: "an expired pair arms nothing",
            rows: vec![
                user_bound(9, CapabilityGrant::agent_brokering_presence(), 0, Some(5)),
                user_bound(19, forward_to(&[SEAT]), 0, Some(5)),
            ],
            want: None,
        },
        Case {
            // Decision 14's A→B→A story: tag 28 carries no seat, so one
            // brokering half serves every seat the owner ever arms, and the
            // two halves need never have been issued together.
            name: "the halves are chosen independently, from different pairs",
            rows: vec![
                brokering(10, 0),
                forward(21, &[OTHER_SEAT], 5),
                forward(22, &[SEAT], 900),
            ],
            want: Some((10, 22)),
        },
    ];
    for case in cases {
        let got = pick_pair(&case.rows, SEAT, now());
        let want = case.want.map(|(p, f)| (id_of(p), id_of(f)));
        assert_eq!(got, want, "{}", case.name);
    }
}

fn id_of(n: u128) -> CapabilityId {
    CapabilityId(uuid::Uuid::from_u128(n))
}

/// Expiry is read against the instant the caller passes, not a fresh clock
/// read inside the selector: one request judges every row by one `now`.
#[test]
fn expiry_is_judged_against_the_instant_the_caller_passes() {
    let rows = vec![
        user_bound(
            10,
            CapabilityGrant::agent_brokering_presence(),
            0,
            Some(100),
        ),
        user_bound(20, forward_to(&[SEAT]), 0, Some(100)),
    ];
    assert!(pick_pair(&rows, SEAT, at(99)).is_some(), "live at 99");
    assert!(
        pick_pair(&rows, SEAT, at(100)).is_none(),
        "expiry is exclusive: a row expiring AT `now` is spent"
    );
    assert!(pick_pair(&rows, SEAT, at(101)).is_none(), "expired at 101");
}

/// A capability of an unrelated kind never stands in for either half — the
/// store filters by kind, and the selector matches on grant CONTENT, so a row
/// that reached it wrongly is still refused.
#[test]
fn an_unrelated_grant_is_never_either_half() {
    let rows = vec![
        user_bound(10, CapabilityGrant::SystemMetadata, 0, None),
        user_bound(20, CapabilityGrant::CapabilityIssue, 0, None),
    ];
    assert_eq!(pick_pair(&rows, SEAT, now()), None);
}

/// The door is the IPC socket's SIBLING: same parent, a different name, and so
/// under any directory exactly when the IPC socket is.
///
/// The derivation alone establishes that biconditional. Startup separately
/// refuses runtime-at-or-under-state while a host door is configured; rigs that
/// isolate IPC in the state directory leave the door unset. That placement
/// refusal is lexical, so aliases remain outside its claim, just as for N12.
///
/// Lives here beside its proptest twin; this module runs on every lane.
#[test]
fn the_door_path_is_the_ipc_sockets_sibling_table() {
    use std::path::Path;
    // (the IPC socket, the door)
    for (ipc, door) in [
        (
            "/run/user/1000/proxenos-1000.sock",
            "/run/user/1000/proxenos-1000-agent.sock",
        ),
        (
            "/var/folders/pz/x/T/proxenos-501.sock",
            "/var/folders/pz/x/T/proxenos-501-agent.sock",
        ),
        ("/tmp/proxenos-0.sock", "/tmp/proxenos-0-agent.sock"),
        // `--socket` hands a client any path at all: the stem is kept whatever
        // the extension is, and a name with no extension still gets a sibling.
        ("/s p'ace/custom.socket", "/s p'ace/custom-agent.sock"),
        ("relative/daemon", "relative/daemon-agent.sock"),
        // The rigs' shape: the runtime dir IS the state dir.
        ("/state/proxenos-501.sock", "/state/proxenos-501-agent.sock"),
    ] {
        let derived = proxenos_ipc::agent_door_socket_path(Path::new(ipc)).expect(ipc);
        assert_eq!(derived, Path::new(door), "{ipc}");
        assert_eq!(
            derived.parent(),
            Path::new(ipc).parent(),
            "{ipc}: same parent"
        );
        assert_ne!(
            derived,
            Path::new(ipc),
            "{ipc}: never the IPC socket itself"
        );
    }
    // The old location, by name: a state dir that is not the runtime dir never
    // contains the door.
    let door = proxenos_ipc::agent_door_socket_path(Path::new("/run/user/1000/proxenos-1000.sock"))
        .unwrap();
    assert!(!door.starts_with("/home/u/.local/state/proxenos"));
    // No file name ⇒ no sibling. A trailing `/` or `/.` HAS one by `Path`'s
    // rules — the directory's own — and would name a sibling of the DIRECTORY
    // (`/tmp-agent.sock`), outside the directory the IPC socket is in.
    for nameless in ["/", "/run/user/1000/..", "/tmp/", "/run/user/1000/."] {
        assert_eq!(
            proxenos_ipc::agent_door_socket_path(Path::new(nameless)),
            None,
            "{nameless}"
        );
    }
}

/// P4-49: NO daemon code path mints a capability. The host door's authority
/// is a pair the OWNER issues through the ordinary `IssueCapability` door, from
/// an owner session — the engine requires an issuing session and the store's
/// `issued_by_session` is `NOT NULL` — so issuance lives in the kernel's
/// dispatch and nowhere in this crate. A scrape, because the property is an
/// ABSENCE: every production source file of the daemon crate is read, and none
/// may call the engine's three minting methods. (Test files mint freely; they
/// are skipped by name.)
///
/// The needles cover every spelling that reaches a new `capabilities` row, not
/// only the method-call one (review F-68): a UFCS call (`Engine::issue(`), the
/// engine's session instantiation, the store's `pub` insert that bypasses the
/// engine entirely, the kernel's `pub` `recipe_launch` (which issues), and raw
/// SQL that inserts or updates a capabilities row. The source is case-folded
/// and whitespace-collapsed before matching, and SQL quoting and the `main.`
/// schema are folded away. SQL block comments between `INTO` / `UPDATE` and
/// the table name are skipped too: SQLite accepts that spelling, and a source
/// scrape that looks only for adjacent words silently misses the write.
#[test]
fn no_daemon_code_path_mints_a_capability() {
    fn names_capabilities_after(source: &str, verb: &str) -> bool {
        source.match_indices(verb).any(|(at, _)| {
            let mut tail = &source[at + verb.len()..];
            loop {
                tail = tail.trim_start();
                if let Some(comment) = tail.strip_prefix("/*") {
                    let Some(end) = comment.find("*/") else {
                        return false;
                    };
                    tail = &comment[end + 2..];
                } else {
                    break;
                }
            }
            tail.starts_with("capabilities")
        })
    }

    fn production_sources(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if path.is_dir() {
                if name != "tests" {
                    production_sources(&path, out);
                }
            } else if name.ends_with(".rs") && name != "tests.rs" && !name.ends_with("_tests.rs") {
                out.push(path);
            }
        }
    }
    let mut sources = Vec::new();
    production_sources(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut sources,
    );
    assert!(
        sources.iter().any(|p| p.ends_with("agent/host_door.rs")) && sources.len() > 20,
        "the scrape found {} files — it is reading the wrong tree",
        sources.len()
    );
    for source in sources {
        let text = std::fs::read_to_string(&source).unwrap();
        // Case-folded, every whitespace run collapsed to one space, quoting
        // (`"` `` ` `` `[` `]`, and the `\` that escapes a quote inside a Rust
        // string) removed and the `main.` schema folded away, so
        // `INSERT INTO\n  \"capabilities\"` and `INTO main.capabilities`
        // meet the same needle as `into capabilities`.
        let normalized = text
            .to_ascii_lowercase()
            .replace(['"', '`', '[', ']', '\\'], "")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .replace("main.capabilities", "capabilities");
        for mint in [
            ".issue(",
            ".issue_from_template(",
            ".attenuate(",
            "::issue(",
            "::issue_from_template(",
            "::attenuate(",
            "instantiate_session_capabilities",
            "insert_capability",
            // `pub` in proxenos-kernel, and it ISSUES the recipe's grants.
            "recipe_launch(",
            "into capabilities",
            "update capabilities",
        ] {
            let found = match mint {
                "into capabilities" => names_capabilities_after(&normalized, "into"),
                "update capabilities" => names_capabilities_after(&normalized, "update"),
                _ => normalized.contains(mint),
            };
            assert!(
                !found,
                "{} calls `{mint}`: the daemon mints no capability — the host door's pair \
                 is the owner's, issued from an owner session through the kernel's door",
                source.display()
            );
        }
    }
    assert!(
        names_capabilities_after("insert into /* audit */ capabilities", "into"),
        "a SQL block comment cannot hide the capabilities table"
    );
}

mod proptests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        // The case count in code (CLAUDE.md): proptest's default, pinned, so
        // the run is the same whatever the library's default becomes.
        #![proptest_config(ProptestConfig::with_cases(256))]

        /// The twin of `the_door_path_is_the_ipc_sockets_sibling_table`: for any
        /// IPC socket path built of normal components (optionally written
        /// with a trailing `/` or `/.`, which must yield NO door) and any
        /// directory, the door is under the directory iff the IPC socket is —
        /// so no state dir / runtime dir pair can put the door somewhere the
        /// IPC listener is not.
        #[test]
        fn the_door_is_under_a_directory_iff_the_ipc_socket_is(
            socket_dir in proptest::collection::vec("[a-z]{1,6}", 0..5),
            other_dir in proptest::collection::vec("[a-z]{1,6}", 0..5),
            stem in "[a-z0-9-]{1,12}",
            extension in proptest::option::of("[a-z]{1,5}"),
            trailing in proptest::sample::select(vec!["", "/", "/."]),
        ) {
            let dir_of = |parts: &[String]| {
                parts.iter().fold(std::path::PathBuf::from("/"), |dir, part| dir.join(part))
            };
            let name = match &extension {
                Some(extension) => format!("{stem}.{extension}"),
                None => stem.clone(),
            };
            let ipc = dir_of(&socket_dir).join(name);
            if !trailing.is_empty() {
                let mut written = ipc.clone().into_os_string();
                written.push(trailing);
                prop_assert_eq!(
                    proxenos_ipc::agent_door_socket_path(std::path::Path::new(&written)),
                    None
                );
            }
            let door = proxenos_ipc::agent_door_socket_path(&ipc).expect("has a file name");
            prop_assert_eq!(door.parent(), ipc.parent());
            prop_assert_ne!(&door, &ipc);
            for dir in [dir_of(&other_dir), dir_of(&socket_dir)] {
                // A directory is never the socket file itself: `/l` as the
                // socket and `/l` as "a directory" would compare a path with
                // itself, which `starts_with` always admits.
                if dir == ipc {
                    continue;
                }
                prop_assert_eq!(door.starts_with(&dir), ipc.starts_with(&dir));
            }
        }
    }

    /// One generated row: a kind, an age, an optional expiry, and (for a
    /// forward grant) the seats it names.
    ///
    /// The `issued_at` range is deliberately TINY. A wide one makes ties
    /// vanishingly rare, and the order-independence property is exactly
    /// about ties — a first draft using `0..20_000` stayed green against a
    /// splice that dropped the id tie-break, which is how this range was
    /// chosen rather than guessed.
    fn row() -> impl Strategy<Value = (bool, Vec<bool>, i64, Option<i64>)> {
        (
            any::<bool>(),
            proptest::collection::vec(any::<bool>(), 0..3),
            0i64..3,
            proptest::option::of(0i64..20_000),
        )
    }

    fn build(rows: &[(bool, Vec<bool>, i64, Option<i64>)]) -> Vec<Capability> {
        rows.iter()
            .enumerate()
            .map(|(n, (is_brokering, seats, issued, expires))| {
                let grant = if *is_brokering {
                    CapabilityGrant::agent_brokering_presence()
                } else {
                    forward_to(
                        &seats
                            .iter()
                            .map(|mine| if *mine { SEAT } else { OTHER_SEAT })
                            .collect::<Vec<_>>(),
                    )
                };
                user_bound(n as u128 + 1, grant, *issued, *expires)
            })
            .collect()
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(512))]

        /// Whatever the selector returns satisfies every predicate the door
        /// relies on: the ids exist among the rows, the brokering half is a
        /// tag 28, the forward half COVERS this seat under the engine's own
        /// lattice, and neither is expired.
        #[test]
        fn a_chosen_pair_always_satisfies_every_predicate(rows in proptest::collection::vec(row(), 0..8)) {
            use proxenos_capabilities::Attenuable as _;
            let rows = build(&rows);
            let Some((presence, forward)) = pick_pair(&rows, SEAT, now()) else { return Ok(()); };
            let required = forward_to(&[SEAT]);
            let find = |id: CapabilityId| rows.iter().find(|c| c.id == id).expect("a chosen id is one of the rows");
            let presence = find(presence);
            let forward = find(forward);
            prop_assert!(
                matches!(presence.grant, CapabilityGrant::AgentBrokering { .. }),
                "the presence half is a tag-28 grant"
            );
            prop_assert!(required.is_at_most_as_permissive_as(&forward.grant));
            for cap in [presence, forward] {
                prop_assert!(cap.expires_at.is_none_or(|e| e > now()));
            }
        }

        /// The pick does not depend on the order the store returned the rows
        /// in: two requests a millisecond apart name the same pair on their
        /// audit rows.
        #[test]
        fn the_pick_is_independent_of_row_order(rows in proptest::collection::vec(row(), 0..8)) {
            let rows = build(&rows);
            let forwards: Vec<Capability> = rows.iter().rev().cloned().collect();
            prop_assert_eq!(pick_pair(&rows, SEAT, now()), pick_pair(&forwards, SEAT, now()));
        }

        /// A pair EXISTS whenever the rows hold both halves — the selector
        /// never refuses a door that is in fact armed.
        #[test]
        fn a_door_whose_rows_hold_both_halves_is_never_refused(rows in proptest::collection::vec(row(), 0..8)) {
            use proxenos_capabilities::Attenuable as _;
            let rows = build(&rows);
            let required = forward_to(&[SEAT]);
            let live = |c: &Capability| c.expires_at.is_none_or(|e| e > now());
            let has_presence = rows.iter().any(|c| live(c) && matches!(c.grant, CapabilityGrant::AgentBrokering { .. }));
            let has_forward = rows.iter().any(|c| live(c) && required.is_at_most_as_permissive_as(&c.grant));
            prop_assert_eq!(pick_pair(&rows, SEAT, now()).is_some(), has_presence && has_forward);
        }
    }
}

/// gortyn/8.3 (P8-18; operator ruling 2026-10-14 on review Q-B): the Windows
/// door's SID gate, as a pure table on every lane. STRICT equality, so
/// `LocalSystem` — which the R39 DACL admits — is refused like anyone else. A
/// client with no SID never reaches it (review N7): the order table's
/// unattributed rows refuse it first.
#[test]
fn the_pipe_peer_verdict_table() {
    use super::host_door::pipe_peer_verdict;
    const OWNER: &str = "S-1-5-21-720390108-2935705586-3133287330-1000";
    // (peer sid, daemon sid, admitted)
    for (peer, daemon, want) in [
        (OWNER, OWNER, true),
        (
            "S-1-5-21-720390108-2935705586-3133287330-1005",
            OWNER,
            false,
        ),
        ("S-1-5-18", OWNER, false),
        ("S-1-5-20", OWNER, false),
        ("", OWNER, false),
        ("S-1-5-18", "S-1-5-18", true),
    ] {
        assert_eq!(
            pipe_peer_verdict(peer, daemon),
            want,
            "{peer:?} vs {daemon}"
        );
    }
}

/// gortyn/phase-8 review W20: the door's own pid converts by `try_from`, as
/// `proxenos_ipc` converts a pipe client's. A pid that fits is itself; one
/// that does not is `-1`, which no client pid can be (such a client is dropped
/// as pid-unreadable) — never a saturated `i32::MAX`. Every lane.
#[test]
fn the_door_pid_conversion_table() {
    use super::host_door::pid_to_compare;
    assert_eq!(pid_to_compare(4), 4);
    assert_eq!(pid_to_compare(i32::MAX as u32), i32::MAX);
    for wide in [1u32 << 31, u32::MAX] {
        assert_eq!(pid_to_compare(wide), -1, "{wide}");
    }
}

/// W20's call site, which the table above cannot see (every real pid fits):
/// the door's own pid goes through `pid_to_compare` — the ONE read of
/// `std::process::id()` in `host_door.rs` is `own_pid`'s, through the helper,
/// which is `proxenos_ipc::client_pid_i32` with `Err` read as `-1` — and no
/// `as i32` cast (a wrap) comes back anywhere in the file's code.
/// Every lane: a scrape of `host_door.rs` with comment lines dropped, CRLF
/// normalized (a Windows checkout).
#[test]
fn the_door_own_pid_goes_through_pid_to_compare() {
    let code: String = include_str!("host_door.rs")
        .replace("\r\n", "\n")
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .map(|line| format!("{line}\n"))
        .collect();
    let own_pid = code
        .split_once("fn own_pid() -> i32 {\n")
        .expect("host_door.rs has no `own_pid`")
        .1
        .split_once("\n}\n")
        .expect("`own_pid` is unclosed")
        .0;
    assert_eq!(
        own_pid.trim(),
        "pid_to_compare(std::process::id())",
        "own_pid converts through the helper"
    );
    // #667 round: the helper CALLS `proxenos_ipc`'s conversion, so the door's
    // and the pipe reader's cannot drift apart again.
    let helper = code
        .split_once("fn pid_to_compare(pid: u32) -> i32 {\n")
        .expect("host_door.rs has no `pid_to_compare`")
        .1
        .split_once("\n}\n")
        .expect("`pid_to_compare` is unclosed")
        .0;
    assert_eq!(
        helper.trim(),
        "proxenos_ipc::client_pid_i32(pid).unwrap_or(-1)",
        "pid_to_compare converts through proxenos_ipc::client_pid_i32"
    );
    assert_eq!(
        code.matches("process::id()").count(),
        1,
        "the door reads its own pid in `own_pid` only"
    );
    assert!(
        !code.contains(" as i32"),
        "a raw `as i32` cast is back in host_door.rs"
    );
}

/// Every captured event, as `(level, message)`.
type Events = std::sync::Arc<std::sync::Mutex<Vec<(tracing::Level, String)>>>;

/// Every event emitted on THIS thread while the guard it returns lives,
/// as `(level, message)`. A thread-local default (`set_default`), never
/// the global subscriber: nextest isolates processes, but nothing here may
/// leak into another test's logging.
fn capture_events() -> (Events, tracing::subscriber::DefaultGuard) {
    use tracing_subscriber::layer::SubscriberExt as _;

    struct Capture(Events);
    impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for Capture {
        fn on_event(
            &self,
            event: &tracing::Event<'_>,
            _: tracing_subscriber::layer::Context<'_, S>,
        ) {
            struct Message(String);
            impl tracing::field::Visit for Message {
                fn record_debug(
                    &mut self,
                    field: &tracing::field::Field,
                    value: &dyn std::fmt::Debug,
                ) {
                    if field.name() == "message" {
                        self.0 = format!("{value:?}");
                    }
                }
            }
            let mut message = Message(String::new());
            event.record(&mut message);
            self.0
                .lock()
                .unwrap()
                .push((*event.metadata().level(), message.0));
        }
    }
    let events = std::sync::Arc::default();
    let subscriber = tracing_subscriber::registry().with(Capture(std::sync::Arc::clone(&events)));
    (events, tracing::subscriber::set_default(subscriber))
}

/// gortyn/phase-8 review W14: the door's fail-stop guard. A task that ends
/// holding it while shutdown is live — a panic unwinding it, an abort, or a
/// plain return — cancels the daemon's shutdown token and logs an ERROR; one
/// dropped after shutdown began does neither. Every lane: the guard is pure
/// over the token and the thread's log.
#[tokio::test]
async fn the_door_fail_stop_table() {
    use super::host_door::DoorFailStop;
    use tokio_util::sync::CancellationToken;

    let shutdown = CancellationToken::new();
    let guard = DoorFailStop::arm(shutdown.clone());
    let joined = tokio::spawn(async move {
        let _guard = guard;
        panic!("a door loop panics (expected by this test)");
    })
    .await;
    assert!(joined.expect_err("the task panicked").is_panic());
    assert!(shutdown.is_cancelled(), "a panic fail-stops the daemon");

    let shutdown = CancellationToken::new();
    let guard = DoorFailStop::arm(shutdown.clone());
    let parked = tokio::spawn(async move {
        let _guard = guard;
        std::future::pending::<()>().await;
    });
    parked.abort();
    assert!(parked.await.expect_err("aborted").is_cancelled());
    assert!(
        shutdown.is_cancelled(),
        "an aborted loop fail-stops the daemon"
    );

    // A plain return: observed through its ERROR too, so the last row's
    // silence is a measurement (this thread's events; the drop is synchronous).
    let shutdown = CancellationToken::new();
    let (events, log) = capture_events();
    drop(DoorFailStop::arm(shutdown.clone()));
    drop(log);
    assert!(
        shutdown.is_cancelled(),
        "a return without stop fail-stops too"
    );
    let errors = |events: &Events| {
        events
            .lock()
            .unwrap()
            .iter()
            .filter(|(level, _)| *level == tracing::Level::ERROR)
            .count()
    };
    assert_eq!(errors(&events), 1, "the fail-stop names itself at ERROR");

    // After shutdown began: nothing to do — no ERROR on an ordinary shutdown
    // (the early return; a second cancel would be a no-op, so the token alone
    // cannot show it), and the child a door serves under is cancelled by its
    // parent, not by the guard.
    let shutdown = CancellationToken::new();
    let child = shutdown.child_token();
    let guard = DoorFailStop::arm(shutdown.clone());
    shutdown.cancel();
    let (events, log) = capture_events();
    drop(guard);
    drop(log);
    assert!(shutdown.is_cancelled() && child.is_cancelled());
    assert_eq!(
        errors(&events),
        0,
        "a guard dropped after shutdown began logs nothing"
    );
}

/// W14's wiring in `main.rs`, which nothing in the types forces: the Windows
/// door's accept loop runs holding a [`DoorFailStop`] armed over `shutdown`;
/// the main loop takes a cancelled `shutdown` as a shutdown and records it;
/// and proxd then exits with an error after the ordinary drain. Every lane:
/// a scrape of `main.rs`'s code.
#[test]
fn the_windows_door_loop_runs_under_the_fail_stop_in_main() {
    let main = crate::main_rs_code();
    let at = |needle: &str| {
        main.find(needle)
            .unwrap_or_else(|| panic!("main.rs no longer contains `{needle}`"))
    };
    let bind = at("host_door::bind_door_pipe(");
    let arm = at("host_door::DoorFailStop::arm(shutdown.clone())");
    let held = at("let _fail_stop = fail_stop;");
    let serve = at("host_door::run_door_pipe_accept_loop(");
    assert!(
        bind < arm && arm < held && held < serve,
        "the guard is held by the loop's task"
    );
    let spawn = main[..held].rfind("spawn(").expect("the loop's spawn");
    assert!(
        arm < spawn && spawn < held,
        "the guard moves into the spawned task"
    );

    let ready = at("        \"ready\"\n    );");
    let cancelled = at("() = shutdown.cancelled() => {");
    let recorded = at("fail_stopped = true;");
    let complete = at("tracing::info!(\"shutdown complete\");");
    let errs = at("if fail_stopped {");
    assert!(
        ready < cancelled && cancelled < recorded && recorded < complete && complete < errs,
        "the main loop takes the fail-stop as a shutdown, drains, then exits non-zero"
    );
}

/// The Windows door's admission (gortyn/8.3 review F6 and D7, and the
/// operator's ruling of 2026-10-14). proxd's own process is refused whatever
/// its identity, as on Unix: without a SID as the anonymous upstream dial
/// (the configuration advice), with one as `OwnProcess` (no advice, rows 2
/// and 3). Then no SID is unattributed and a SID meets strict equality.
#[test]
fn the_pipe_client_refusal_order_table() {
    use super::host_door::{PipeRefusal, pipe_client_refusal};
    const OWNER: &str = "S-1-5-21-720390108-2935705586-3133287330-1000";
    const DAEMON_PID: i32 = 4242;
    // (peer pid, peer sid, refusal)
    for (pid, sid, want) in [
        (Some(DAEMON_PID), None, Some(PipeRefusal::SelfDial)),
        (Some(DAEMON_PID), Some(OWNER), Some(PipeRefusal::OwnProcess)),
        (
            Some(DAEMON_PID),
            Some("S-1-5-18"),
            Some(PipeRefusal::OwnProcess),
        ),
        (Some(7), Some(OWNER), None),
        (None, Some(OWNER), None),
        (Some(7), None, Some(PipeRefusal::Unattributed)),
        (None, None, Some(PipeRefusal::Unattributed)),
        (Some(7), Some("S-1-5-18"), Some(PipeRefusal::OtherAccount)),
        (
            Some(7),
            Some("S-1-5-21-720390108-2935705586-3133287330-1005"),
            Some(PipeRefusal::OtherAccount),
        ),
    ] {
        assert_eq!(
            pipe_client_refusal(pid, sid, DAEMON_PID, OWNER),
            want,
            "pid {pid:?} sid {sid:?}"
        );
    }
}

/// gortyn/8.3 review, D2, N1 and N2: which door refusals WARN. Each refused
/// principal once: another account by SID, an anonymous client by pid, so a
/// NEW one is never hidden behind an earlier one. Those share the cap, and the
/// first of proxd's own refusals and the first anonymous client are reserved.
#[test]
fn the_door_refusal_warnings_table() {
    use super::host_door::{PipeRefusal, REFUSAL_WARN_CAP, RefusalWarnings};
    let mut warned = RefusalWarnings::default();
    let system = Some("S-1-5-18");
    let other = Some("S-1-5-21-720390108-2935705586-3133287330-1005");
    assert!(warned.first(PipeRefusal::OtherAccount, system, Some(10)));
    assert!(
        !warned.first(PipeRefusal::OtherAccount, system, Some(11)),
        "a repeat of the account, whatever its pid"
    );
    assert!(
        warned.first(PipeRefusal::OtherAccount, other, Some(10)),
        "a NEW foreign principal WARNs after another one did"
    );
    assert!(warned.first(PipeRefusal::Unattributed, None, Some(20)));
    assert!(
        !warned.first(PipeRefusal::Unattributed, None, Some(20)),
        "a repeat of the anonymous process"
    );
    assert!(
        warned.first(PipeRefusal::Unattributed, None, Some(21)),
        "a NEW anonymous process WARNs (review N2)"
    );
    assert!(warned.first(PipeRefusal::SelfDial, None, Some(1)));
    assert!(
        !warned.first(PipeRefusal::SelfDial, None, Some(1)),
        "a repeat"
    );

    // Foreign SIDs and anonymous pids share the cap; neither crowds out
    // proxd's own first refusal or the first anonymous client (review N1).
    let mut full = RefusalWarnings::default();
    for n in 0..REFUSAL_WARN_CAP {
        let sid = format!("S-1-5-21-{n}");
        assert!(full.first(PipeRefusal::OtherAccount, Some(&sid), Some(7)));
    }
    assert!(
        !full.first(PipeRefusal::OtherAccount, Some("S-1-5-21-cap"), Some(7)),
        "past the cap a new principal logs at debug"
    );
    assert!(
        full.first(PipeRefusal::SelfDial, None, Some(1)),
        "the self-dial's first WARN is reserved"
    );
    assert!(
        full.first(PipeRefusal::OwnProcess, other, Some(1)),
        "the own-process first WARN is reserved"
    );
    assert!(
        full.first(PipeRefusal::Unattributed, None, Some(30)),
        "the first anonymous client's WARN is reserved"
    );
    assert!(
        !full.first(PipeRefusal::Unattributed, None, Some(31)),
        "past the cap a second anonymous process logs at debug"
    );
}

/// gortyn/8.3 (P8-18): the Windows door's EARLY look at its pipe's name, as a
/// pure table over the listing's answer. A listed name refuses (a pipe lives
/// only while a server holds it, so listed = a live holder); an absent one
/// passes; a listing that failed passes, because the bind's first-instance
/// claim is the authority and refuses a held name itself.
#[test]
fn the_early_door_pipe_check_table() {
    use super::host_door::classify_door_pipe;
    let door = std::path::Path::new(r"\\.\pipe\proxenos-agent");
    classify_door_pipe(door, Ok(false)).expect("an absent name binds");
    let held = classify_door_pipe(door, Ok(true))
        .expect_err("a name another process holds refuses startup")
        .to_string();
    assert!(held.contains(r"\\.\pipe\proxenos-agent"), "{held}");
    assert!(held.contains("already held"), "{held}");
    // A restart can meet this proxd's own predecessor still exiting: the text
    // names that case first and never asserts a squatter (review F4).
    assert!(held.contains("has not finished exiting"), "{held}");
    assert!(!held.contains("held by another process"), "{held}");
    classify_door_pipe(door, Err(std::io::Error::other("listing failed")))
        .expect("a failed listing defers to the bind");
}

/// gortyn/phase-8 code security review, W37: with `ssh_agent_forward_seat`
/// UNSET, a LISTED twin is someone else's, and a leftover `IdentityAgent`
/// line would hand it the owner's agent requests — so it WARNs, naming the
/// pipe and both remedies, and never asserts a squatter. An absent name is
/// silent; a failed listing WARNs like the Unix inspect failure. Nothing here
/// refuses (no door is configured). Every lane: pure over the listing.
#[test]
fn the_unset_door_pipe_warning_table() {
    use super::host_door::unset_door_pipe_warning;
    let door = std::path::Path::new(r"\\.\pipe\proxenos-agent");
    assert_eq!(unset_door_pipe_warning(door, Ok(false)), None);
    let held = unset_door_pipe_warning(door, Ok(true)).expect("a listed twin WARNs");
    assert!(held.contains(r"\\.\pipe\proxenos-agent"), "{held}");
    assert!(held.contains("held by another process"), "{held}");
    assert!(held.contains("ssh_agent_forward_seat is unset"), "{held}");
    assert!(held.contains("a proxd still exiting"), "{held}");
    assert!(held.contains("agent requests"), "{held}");
    assert!(held.contains("proxenos-ssh enable --force"), "{held}");
    assert!(held.contains("remove the `IdentityAgent` line"), "{held}");
    let failed = unset_door_pipe_warning(door, Err(std::io::Error::other("listing failed")))
        .expect("a failed listing WARNs");
    assert!(failed.contains("listing failed"), "{failed}");
    assert!(failed.contains(r"\\.\pipe\proxenos-agent"), "{failed}");
}

/// The SOCKET (P4-51): the bind's hygiene, the uid gate, and the
/// identity-checked unlink. Unix-only because the socket door is (the Windows
/// pipe door's rigs are `mod pipe`, below; the `main.rs` scrapes here cover
/// both platforms' blocks).
#[cfg(unix)]
mod socket {
    use super::super::host_door::{
        DoorPeer, DoorSocket, PeerUidReader, bind_door_socket, fatal_door_socket, peer_verdict,
        run_door_accept_loop,
    };
    use super::capture_events;
    use std::os::unix::fs::{FileTypeExt as _, PermissionsExt as _};
    use std::path::{Path, PathBuf};
    use std::sync::Arc;
    use tempfile::TempDir;
    use tokio_util::sync::CancellationToken;

    fn uid() -> u32 {
        rustix::process::getuid().as_raw()
    }

    /// The door's path under a runtime directory inside `dir`: the ONE
    /// derivation, over the IPC socket path a daemon at this uid would bind
    /// there. Creates nothing — the parent's shape is each test's subject.
    fn door_path(dir: &Path) -> PathBuf {
        proxenos_ipc::agent_door_socket_path(
            &dir.join("runtime").join(format!("proxenos-{}.sock", uid())),
        )
        .expect("has a file name")
    }

    /// A door path whose parent is what a real runtime directory is: present
    /// before the daemon, owned by this uid, at 0700. (`tempfile` creates at
    /// the umask's mode — 0755 — which the door REFUSES.)
    fn door_path_in_a_private_runtime_dir(dir: &Path) -> PathBuf {
        use std::os::unix::fs::DirBuilderExt as _;
        let path = door_path(dir);
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(path.parent().unwrap())
            .unwrap();
        path
    }

    fn mode_of(path: &Path) -> u32 {
        std::fs::symlink_metadata(path)
            .unwrap()
            .permissions()
            .mode()
            & 0o7777
    }

    /// The happy path: the socket ends up a socket at exactly 0600, owned by
    /// this uid, and the parent — the runtime directory, not this daemon's — is
    /// exactly as it was found.
    #[tokio::test]
    async fn the_socket_is_verified_at_0600_and_the_parent_is_left_as_found() {
        let dir = TempDir::new().unwrap();
        let path = door_path_in_a_private_runtime_dir(dir.path());
        let socket = bind_door_socket(&path, uid()).await.unwrap();
        assert_eq!(mode_of(path.parent().unwrap()), 0o700, "the parent");
        assert_eq!(mode_of(&path), 0o600, "the socket");
        assert!(
            std::fs::symlink_metadata(&path)
                .unwrap()
                .file_type()
                .is_socket()
        );
        drop(socket);
        assert!(!path.exists(), "the Drop unlinks its own socket");
    }

    /// A WIDE parent refuses, names the remedy, and is left byte-unchanged.
    ///
    /// Refused rather than tightened because the parent is the runtime
    /// directory, not the daemon's: under the `/tmp` fallback a root daemon
    /// passes the owner check, and a tighten arm would chmod `/tmp` to 0700.
    /// The mode is asserted AFTER the refusal — a refusal that still repaired
    /// the directory on its way out would pass a message-only assertion.
    #[tokio::test]
    async fn a_wide_parent_refuses_and_is_left_byte_unchanged() {
        for wide in [0o755u32, 0o750, 0o701, 0o1777] {
            let dir = TempDir::new().unwrap();
            let path = door_path_in_a_private_runtime_dir(dir.path());
            let parent = path.parent().unwrap();
            std::fs::set_permissions(parent, std::fs::Permissions::from_mode(wide)).unwrap();
            let error = bind_door_socket(&path, uid())
                .await
                .map(|_| ())
                .expect_err(&format!("a parent at {wide:o} must refuse"))
                .to_string();
            assert!(
                error.contains("XDG_RUNTIME_DIR") && error.contains(&format!("{wide:o}")),
                "{wide:o}: the refusal names the mode and the remedy: {error}"
            );
            assert_eq!(mode_of(parent), wide, "{wide:o}: left byte-unchanged");
            assert!(path.symlink_metadata().is_err(), "{wide:o}: nothing bound");
        }
    }

    /// An exported-but-EMPTY `XDG_RUNTIME_DIR` is `Some("")`, not unset: the
    /// daemon's socket path is then relative and its parent is the EMPTY path.
    /// The refusal names that, rather than "cannot inspect : No such file".
    #[tokio::test]
    async fn an_empty_or_relative_runtime_dir_refuses_by_name() {
        for ipc in ["proxenos-501.sock", "relative/proxenos-501.sock"] {
            let path = proxenos_ipc::agent_door_socket_path(Path::new(ipc)).unwrap();
            let error = bind_door_socket(&path, uid())
                .await
                .map(|_| ())
                .expect_err(ipc)
                .to_string();
            assert!(
                error.contains("not an absolute path") && error.contains("XDG_RUNTIME_DIR"),
                "{ipc}: {error}"
            );
        }
    }

    /// An ABSENT parent refuses and is not created: the runtime directory
    /// exists before the daemon or the door does not open.
    #[tokio::test]
    async fn an_absent_parent_refuses_and_is_not_created() {
        let dir = TempDir::new().unwrap();
        let path = door_path(dir.path());
        let error = bind_door_socket(&path, uid())
            .await
            .map(|_| ())
            .expect_err("an absent parent must refuse")
            .to_string();
        assert!(
            error.contains("XDG_RUNTIME_DIR"),
            "names the remedy: {error}"
        );
        assert!(
            !path.parent().unwrap().exists(),
            "must not create the parent"
        );
    }

    /// The door never WRITES to its parent. STRUCTURAL, because the hazard is
    /// an arm that only fires on a host no test runs on: a root daemon under
    /// the `/tmp` fallback, where a create-or-tighten step would chmod `/tmp`.
    #[test]
    fn the_door_module_never_creates_or_chmods_a_directory() {
        let src = include_str!("host_door.rs");
        for forbidden in ["DirBuilder", "create_dir", "DOOR_PARENT_MODE"] {
            assert!(
                !src.contains(forbidden),
                "host_door.rs names `{forbidden}`: the door's parent is the runtime \
                 directory, which is verified and never created"
            );
        }
        assert_eq!(
            src.matches("set_permissions(").count(),
            1,
            "exactly one chmod in the door module — the socket's own, to 0600"
        );
    }

    /// The three shapes of parent that REFUSE. A symlink is the sharp one:
    /// following it would let any process at this uid aim the bind — and the
    /// Drop's unlink — at a path of its choosing.
    #[tokio::test]
    async fn a_symlinked_or_foreign_or_non_directory_parent_refuses_the_bind() {
        // (what the parent is, a needle the refusal must name)
        for (shape, needle) in [("symlink", "SYMLINK"), ("file", "not a directory")] {
            let dir = TempDir::new().unwrap();
            let path = door_path(dir.path());
            let parent = path.parent().unwrap();
            match shape {
                "symlink" => {
                    let real = dir.path().join("elsewhere");
                    std::fs::create_dir_all(&real).unwrap();
                    std::os::unix::fs::symlink(&real, parent).unwrap();
                }
                "file" => std::fs::write(parent, b"not a directory").unwrap(),
                _ => unreachable!(),
            }
            let error = bind_door_socket(&path, uid())
                .await
                .map(|_| ())
                .expect_err(&format!("{shape} must refuse"))
                .to_string();
            assert!(error.contains(needle), "{shape}: {error}");
        }
        // A parent owned by ANOTHER uid, without needing to be another uid:
        // the daemon's uid is a PARAMETER, so the test supplies a foreign one.
        let dir = TempDir::new().unwrap();
        let path = door_path_in_a_private_runtime_dir(dir.path());
        let error = bind_door_socket(&path, uid().wrapping_add(1))
            .await
            .map(|_| ())
            .expect_err("a foreign-owned parent must refuse")
            .to_string();
        // Named precisely: `chmod_and_verify` ALSO refuses a foreign owner,
        // with a message that contains "owned by uid" too, so a looser
        // assertion here passed against a splice that removed the PARENT's
        // check entirely and let the bind happen first.
        assert!(
            error.contains("directory") && error.contains("owned by uid"),
            "the refusal must name the DIRECTORY's owner, before any bind: {error}"
        );
    }

    /// The path itself pre-existing: a symlink, a regular file and a directory
    /// all REFUSE rather than being replaced. `clear_leftover_door_socket`
    /// leaves a symlink alone with a WARN, which is right at STARTUP with an
    /// unset key and wrong here — this daemon is about to bind the name.
    #[tokio::test]
    async fn a_pre_existing_non_socket_at_the_path_refuses_the_bind() {
        for (shape, needle) in [
            ("symlink", "SYMLINK"),
            ("file", "not a socket"),
            ("directory", "not a socket"),
        ] {
            let dir = TempDir::new().unwrap();
            let path = door_path_in_a_private_runtime_dir(dir.path());
            match shape {
                "symlink" => std::os::unix::fs::symlink(dir.path().join("target"), &path).unwrap(),
                "file" => std::fs::write(&path, b"mine").unwrap(),
                "directory" => std::fs::create_dir(&path).unwrap(),
                _ => unreachable!(),
            }
            let error = bind_door_socket(&path, uid())
                .await
                .map(|_| ())
                .expect_err(&format!("{shape} must refuse"))
                .to_string();
            assert!(error.contains(needle), "{shape}: {error}");
            assert!(path.symlink_metadata().is_ok(), "{shape}: left in place");
        }
    }

    /// A DEAD socket left by an earlier run is unlinked and replaced; a LIVE
    /// one is replaced too, but only after the probe establishes that
    /// something is LISTENING there. Both end with this daemon owning the name.
    #[tokio::test]
    async fn a_stale_socket_is_replaced_whether_or_not_anything_answers() {
        for answering in [false, true] {
            let dir = TempDir::new().unwrap();
            let path = door_path_in_a_private_runtime_dir(dir.path());
            let squatter = tokio::net::UnixListener::bind(&path).unwrap();
            let before = std::fs::symlink_metadata(&path).unwrap();
            let task = if answering {
                Some(tokio::spawn(async move {
                    while squatter.accept().await.is_ok() {}
                }))
            } else {
                // Bound but never accepting is still "answers a connect" on a
                // Unix socket with a backlog, so the DEAD case drops the
                // listener entirely and leaves only the inode behind.
                drop(squatter);
                // A second name keeps that inode allocated. Once the door
                // unlinks the path nothing references it, and ext4 hands the
                // freed number straight to the door's new socket (GitHub's
                // hosted runner failed this assertion that way; the guests'
                // tmpfs does not reuse numbers), so (dev, ino) would no longer
                // tell the old socket from the new one.
                std::fs::hard_link(&path, dir.path().join("dead-squatter")).unwrap();
                None
            };
            let socket = bind_door_socket(&path, uid())
                .await
                .unwrap_or_else(|e| panic!("answering={answering}: {e}"));
            let after = std::fs::symlink_metadata(&path).unwrap();
            use std::os::unix::fs::MetadataExt as _;
            assert_ne!(
                (before.dev(), before.ino()),
                (after.dev(), after.ino()),
                "answering={answering}: the door bound a NEW socket"
            );
            assert_eq!(mode_of(&path), 0o600, "answering={answering}");
            drop(socket);
            if let Some(task) = task {
                task.abort();
            }
        }
    }

    /// The identity check: a LATE Drop must not unlink a SUCCESSOR's socket.
    /// A daemon lingering past a restart would otherwise leave a door that
    /// answers nothing — indistinguishable, to a client, from an unset key.
    #[tokio::test]
    async fn a_late_drop_never_unlinks_a_successors_socket() {
        let dir = TempDir::new().unwrap();
        let path = door_path_in_a_private_runtime_dir(dir.path());
        let first = bind_door_socket(&path, uid()).await.unwrap();
        // The successor takes the name, exactly as a restarted daemon would.
        std::fs::remove_file(&path).unwrap();
        let second = bind_door_socket(&path, uid()).await.unwrap();
        drop(first);
        assert!(
            path.symlink_metadata().is_ok(),
            "the late Drop unlinked the successor's socket"
        );
        drop(second);
        assert!(!path.exists(), "the successor's own Drop does unlink it");
    }

    /// STRICT equality, so root is refused like anyone else: the door forwards
    /// under the OWNER's capabilities, and a root process is not that owner.
    #[test]
    fn the_peer_verdict_table() {
        // (peer uid, daemon uid, admitted)
        for (peer, daemon, want) in [
            (501, 501, true),
            (502, 501, false),
            (0, 501, false),
            (501, 0, false),
            (0, 0, true),
            (u32::MAX, 501, false),
        ] {
            assert_eq!(peer_verdict(peer, daemon), want, "{peer} vs {daemon}");
        }
    }

    /// One channel whose receiver the test keeps, so an assertion can be
    /// about the QUEUE rather than about a log line.
    fn watched_handle() -> (
        proxenos_sandbox::agent::AgentChannelHandle,
        tokio::sync::mpsc::Receiver<proxenos_sandbox::agent::BoxedAgentStream>,
    ) {
        let (sender, receiver) = tokio::sync::mpsc::channel(8);
        (
            proxenos_sandbox::agent::AgentChannelHandle::new(sender, CancellationToken::new()),
            receiver,
        )
    }

    /// The uid boundary, asserted on the QUEUE and the client's EOF — never on
    /// the WARN. The smallest splice that breaks this boundary keeps the WARN
    /// and the counter and returns the stream instead of dropping it, so a
    /// log assertion would stay green through it.
    ///
    /// Both refusal shapes run: a peer whose uid DIFFERS, and a peer whose
    /// credentials cannot be read at all. An unreadable credential is not a
    /// pass; it is the absence of the only evidence this door has.
    #[tokio::test]
    async fn a_wrong_uid_or_unreadable_peer_never_reaches_the_queue() {
        for shape in ["wrong uid", "unreadable credentials"] {
            let dir = TempDir::new().unwrap();
            let path = door_path_in_a_private_runtime_dir(dir.path());
            let socket = bind_door_socket(&path, uid()).await.unwrap();
            let (handle, mut queue) = watched_handle();
            let stop = CancellationToken::new();
            let reader: PeerUidReader = match shape {
                "wrong uid" => {
                    let daemon = uid();
                    Arc::new(move |_: &tokio::net::UnixStream| {
                        Ok(DoorPeer {
                            uid: daemon.wrapping_add(1),
                            pid: None,
                        })
                    })
                }
                "unreadable credentials" => Arc::new(|_: &tokio::net::UnixStream| {
                    Err(std::io::Error::other("no credentials here"))
                }),
                _ => unreachable!(),
            };
            let loop_stop = stop.clone();
            let task = tokio::spawn(run_door_accept_loop(socket, handle, reader, loop_stop));

            let mut client = tokio::net::UnixStream::connect(&path).await.unwrap();
            use tokio::io::AsyncReadExt as _;
            let mut byte = [0u8; 1];
            let read =
                tokio::time::timeout(std::time::Duration::from_secs(5), client.read(&mut byte))
                    .await;
            assert!(
                matches!(read, Ok(Ok(0))),
                "{shape}: the refused client reads EOF, got {read:?}"
            );
            assert!(
                queue.try_recv().is_err(),
                "{shape}: a peer the door refused reached the driver queue"
            );
            stop.cancel();
            let _ = tokio::time::timeout(std::time::Duration::from_secs(5), task).await;
        }
    }

    /// An admitted peer DOES reach the queue — the control that makes the
    /// refusal above mean something rather than "the loop never works".
    #[tokio::test]
    async fn a_matching_uid_reaches_the_queue() {
        let dir = TempDir::new().unwrap();
        let path = door_path_in_a_private_runtime_dir(dir.path());
        // The client below is THIS process; the daemon is named as pid 1 so the
        // self-refusal is not what this control exercises.
        let socket = bind_door_socket(&path, uid())
            .await
            .unwrap()
            .with_daemon_pid(1);
        let (handle, mut queue) = watched_handle();
        let stop = CancellationToken::new();
        let reader: PeerUidReader = Arc::new(super::super::host_door::real_peer_uid);
        let loop_stop = stop.clone();
        let task = tokio::spawn(run_door_accept_loop(socket, handle, reader, loop_stop));
        let _client = tokio::net::UnixStream::connect(&path).await.unwrap();
        let admitted = tokio::time::timeout(std::time::Duration::from_secs(5), queue.recv()).await;
        assert!(
            matches!(admitted, Ok(Some(_))),
            "a peer at the daemon's own uid must be admitted, got {:?}",
            admitted.map(|o| o.is_some())
        );
        stop.cancel();
        let _ = tokio::time::timeout(std::time::Duration::from_secs(5), task).await;
    }

    /// The daemon ITSELF never reaches its own door's queue — the loop that an
    /// upstream agent socket pointed at the door would otherwise close, with
    /// a tag-28-only sandbox's request re-asked under the owner's pair. The
    /// real credential reader runs, and the client is this process, which is
    /// exactly what proxd's own upstream dial presents. The control above is
    /// the same connect with the daemon named as another pid.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[tokio::test]
    async fn the_daemon_itself_never_reaches_its_own_doors_queue() {
        let dir = TempDir::new().unwrap();
        let path = door_path_in_a_private_runtime_dir(dir.path());
        let socket = bind_door_socket(&path, uid()).await.unwrap();
        let (handle, mut queue) = watched_handle();
        let stop = CancellationToken::new();
        let reader: PeerUidReader = Arc::new(super::super::host_door::real_peer_uid);
        let task = tokio::spawn(run_door_accept_loop(socket, handle, reader, stop.clone()));
        let mut client = tokio::net::UnixStream::connect(&path).await.unwrap();
        assert_eq!(
            super::super::host_door::real_peer_uid(&client).unwrap().pid,
            Some(i32::try_from(std::process::id()).unwrap()),
            "the platform must report this process's pid, or the refusal below proves nothing"
        );
        use tokio::io::AsyncReadExt as _;
        let mut byte = [0u8; 1];
        let read =
            tokio::time::timeout(std::time::Duration::from_secs(5), client.read(&mut byte)).await;
        assert!(
            matches!(read, Ok(Ok(0))),
            "the daemon's own connection reads EOF, got {read:?}"
        );
        assert!(
            queue.try_recv().is_err(),
            "the daemon's own connection reached the driver queue"
        );
        stop.cancel();
        let _ = tokio::time::timeout(std::time::Duration::from_secs(5), task).await;
    }

    /// A fatal accept fault ENDS the loop rather than spinning on it. The
    /// injection is a socketpair end, whose `accept(2)` the kernel refuses
    /// `EINVAL` on both platforms.
    #[tokio::test]
    async fn a_fatal_accept_fault_ends_the_loop() {
        let (socket, peer) = fatal_door_socket();
        let (handle, _queue) = watched_handle();
        let reader: PeerUidReader =
            Arc::new(|_: &tokio::net::UnixStream| Ok(DoorPeer { uid: 0, pid: None }));
        let task = tokio::spawn(run_door_accept_loop(
            socket,
            handle,
            reader,
            CancellationToken::new(),
        ));
        // Make the "listener" readable so tokio polls the accept at once.
        use std::io::Write as _;
        (&peer).write_all(b"x").unwrap();
        let ended = tokio::time::timeout(std::time::Duration::from_secs(10), task).await;
        assert!(
            ended.is_ok(),
            "the loop must END on a fatal accept fault, not spin or park"
        );
    }

    /// Shutdown ends the loop AND unlinks the socket: a door whose socket
    /// outlives its daemon is the leftover shape that makes a dangling
    /// `IdentityAgent` line hide the operator's own keys.
    #[tokio::test]
    async fn shutdown_ends_the_loop_and_unlinks_the_socket() {
        let dir = TempDir::new().unwrap();
        let path = door_path_in_a_private_runtime_dir(dir.path());
        let socket = bind_door_socket(&path, uid()).await.unwrap();
        let (handle, _queue) = watched_handle();
        let stop = CancellationToken::new();
        let reader: PeerUidReader = Arc::new(super::super::host_door::real_peer_uid);
        let task = tokio::spawn(run_door_accept_loop(socket, handle, reader, stop.clone()));
        assert!(path.exists());
        stop.cancel();
        tokio::time::timeout(std::time::Duration::from_secs(5), task)
            .await
            .expect("the loop ends on shutdown")
            .unwrap();
        assert!(!path.exists(), "shutdown unlinks the door's socket");
    }

    /// The door's two `main.rs` couplings, structurally. Neither is observable
    /// from a behaviour test — the difference is WHEN and FROM WHAT — and a
    /// splice of either left the whole daemon suite green. The first is the
    /// difference between a daemon that unlinks its own leftover and one that
    /// unlinks a live neighbour's door on its way to failing startup; the
    /// second keeps the door beside the socket this daemon ACTUALLY bound.
    #[test]
    fn the_door_is_named_from_the_bound_listener_in_main() {
        let main = crate::main_rs_code();
        let at = |needle: &str| {
            main.find(needle)
                .unwrap_or_else(|| panic!("main.rs no longer contains `{needle}`"))
        };
        assert!(
            at("Listener::bind(socket_path") < at("config::clear_leftover_door_socket("),
            "main.rs unlinks a leftover door BEFORE owning the runtime directory's \
             name; a daemon that then fails startup has unlinked a live neighbour's"
        );
        for call in [
            "proxenos_ipc::agent_door_socket_path(listener.socket_path())",
            "door_path_beside(listener.socket_path())",
        ] {
            assert_eq!(
                main.matches(call).count(),
                1,
                "`{call}`: the leftover clear and the bind both name the door from the \
                 listener's actual path, never from a second read of the environment"
            );
        }
        // N12's fourth hook is the directory of that same bound socket. Unset,
        // the hook is silently never checked — and the runtime directory is
        // the one directory whose bind reaches this door.
        assert_eq!(
            main.matches("if let Some(runtime_dir) = listener.socket_path().parent()")
                .count(),
            1,
            "N12's runtime-dir hook is taken from the listener's actual path"
        );
        assert!(
            main.contains("let mut spellings = vec![runtime_dir.to_path_buf()];")
                && main.contains("kernel.runtime_dir.set(spellings)"),
            "main.rs no longer hands the runtime directory to the N12 warn"
        );
        // gortyn/4.6 review F-35: the hook is one-way, so a bind naming the
        // IPC socket or the door itself is caught only through this name.
        // The name must be the BOUND listener's: taken from any other path, the
        // hook would name sockets the daemon never binds, and a bind of the
        // real IPC socket or door would pass unwarned. So the setter's own line
        // must follow the binding from `listener.socket_path()` directly.
        let lines: Vec<&str> = main
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .collect();
        let setter = lines
            .iter()
            .position(|line| *line == "let _ = kernel.ipc_socket_name.set(name.to_owned());");
        assert!(
            setter.is_some_and(|at| at > 0
                && lines[at - 1] == "if let Some(name) = listener.socket_path().file_name() {"),
            "main.rs no longer hands the N12 warn the BOUND IPC socket's name: a bind of \
             the IPC socket or the door itself would pass unwarned"
        );
        assert!(
            main.contains("std::fs::canonicalize(runtime_dir)"),
            "the N12 hook lost its canonical spelling: on macOS the daemon's string is \
             `/var/folders/…` and a bind of `/private/var/folders/…` would not warn"
        );
        // The early `sun_path` refusal legitimately runs long before the bind,
        // so it is the ONE place the hoisted path is used — and it must exist.
        assert_eq!(
            main.matches("door_path_beside(&socket_path)").count(),
            1,
            "the early sun_path refusal is gone, or a second site re-derives the door"
        );
        // Deriving the path is not the refusal. Pin the length check that
        // CONSUMES it, and its place before any state is touched.
        let sun_path = at("config::refuse_door_path_if_too_long(&door, config::SUN_PATH_LEN)?;");
        assert!(
            at("door_path_beside(&socket_path)") < sun_path
                && sun_path < at("Store::open_prepared("),
            "a door path over sun_path must refuse before any state is touched"
        );
        // The runtime directory is judged EARLY too. At the bind alone the
        // refusal lands after `reconcile_at_startup` has orphaned every live
        // sandbox — an orphan-and-die loop under a restart policy.
        let early = at("agent::host_door::verify_parent(runtime_dir, uid)?;");
        assert!(
            early < at("Store::open_prepared(") && early < at(".reconcile_at_startup()"),
            "a runtime directory the door refuses must fail startup before any state \
             is touched and before any sandbox is orphaned"
        );
        let placement = at("config::refuse_runtime_dir_if_in_state_dir(runtime_dir, &state_dir)?;");
        assert!(
            early < placement && placement < at("Store::open_prepared("),
            "the state/runtime placement refusal must follow verify_parent before state opens"
        );
        // The PATH is judged early as well (review F-33): a file or symlink
        // left there refuses at the bind, after the orphaning.
        let path = at("agent::host_door::classify_door_path(&door)?;");
        assert!(
            path < at("Store::open_prepared(") && path < at(".reconcile_at_startup()"),
            "a door path the bind will refuse must fail startup before any state is \
             touched and before any sandbox is orphaned"
        );
        // And the unset-key leftover clear unlinks only where the door could
        // have been bound.
        assert!(
            at("agent::host_door::verify_parent(runtime_dir, uid).is_ok()")
                < at("config::clear_leftover_door_socket("),
            "the leftover clear no longer checks the directory it unlinks in"
        );
    }

    /// Nothing in the types orders the local-seat check before the bind — the
    /// check returns `()` and the bind takes neither it nor the seat, so
    /// swapping the two statements COMPILES. This scrape of `main.rs` is the
    /// pin. All three anchors are CALL syntax: a bare `MeshSupervisor::start`
    /// once matched a comment ~1,500 lines above the real call, which left
    /// every assertion green for a door block moved above the supervisor —
    /// where `seat_device_uuid()` is always `None` and the refusal is dead.
    #[test]
    fn the_local_seat_check_precedes_the_bind_in_main() {
        // Anchored on CALL syntax, not bare names: `main.rs` carries prose
        // about this very ordering, and a substring scrape matched the
        // comment instead of the code the first time it was written.
        let main = crate::main_rs_code();
        let at = |needle: &str| {
            main.find(needle)
                .unwrap_or_else(|| panic!("main.rs no longer contains `{needle}`"))
        };
        // gortyn/8.3: one block per platform — the Unix socket door, then the
        // Windows pipe twin — each its own local-seat check, bind and loop.
        let checks: Vec<usize> = main
            .match_indices("config::refuse_forward_seat_if_local(")
            .map(|(at, _)| at)
            .collect();
        assert_eq!(
            checks.len(),
            2,
            "main.rs must run the local-seat check once per platform's door block"
        );
        let ready = at("        \"ready\"\n    );");
        for (check, bind, serve, platform) in [
            (
                checks[0],
                at("host_door::bind_door_socket("),
                at("host_door::run_door_accept_loop("),
                "Unix",
            ),
            (
                checks[1],
                at("host_door::bind_door_pipe("),
                at("host_door::run_door_pipe_accept_loop("),
                "Windows",
            ),
        ] {
            assert!(
                check < bind,
                "{platform}: main.rs binds the host door BEFORE checking that its seat \
                 is not this one; a seat that names itself would then own a live door"
            );
            assert!(
                bind < ready,
                "{platform}: the host door binds AFTER the ready line; a line saying \
                 the daemon is up must not precede a door that can still refuse startup"
            );
            // The accept loop lives in `tasks`: the shutdown drain then covers
            // it, so the door closes before `store.close()` rather than racing
            // a successor, and a panic in the loop is WARNed. A bare
            // `tokio::spawn` compiles, serves, and loses all three.
            let spawn = main[..serve]
                .rfind("spawn(")
                .unwrap_or_else(|| panic!("{platform}: the door's accept loop is not spawned"));
            assert!(
                main[..spawn].ends_with("tasks."),
                "{platform}: the host door's accept loop is spawned outside `tasks`: `{}`",
                &main[spawn.saturating_sub(12)..serve]
            );
            // And the door is wired after the mesh block, because the seat's
            // own uuid does not exist until the boot snapshot installs inside it.
            assert!(
                at("MeshSupervisor::start(") < check,
                "{platform}: the local-seat check runs before the supervisor starts, \
                 where `seat_device_uuid()` is still None and the check cannot mean \
                 anything"
            );
        }
        // The Unix block's check binds the Unix door, the Windows block's the
        // pipe: the second check comes after the first block's loop.
        assert!(
            at("host_door::run_door_accept_loop(") < checks[1],
            "the Windows block's local-seat check must belong to the Windows block"
        );
    }

    /// The Windows door binds through the host pipe's OWN call, so the twin's
    /// DACL is the host pipe's by construction (what `windows_seam` reads back
    /// off a live twin): never `bind_pipe_scoped` with an SDDL of this module's.
    #[test]
    fn the_pipe_door_binds_through_the_host_pipes_own_call() {
        let door = include_str!("host_door.rs");
        let bind = door
            .split_once("pub(crate) fn bind_door_pipe(")
            .expect("host_door.rs binds the pipe door")
            .1;
        let body = &bind[..bind.find("\n}\n").expect("the fn ends")];
        assert!(
            body.contains("proxenos_ipc::Listener::bind_pipe("),
            "the pipe door must bind through `Listener::bind_pipe`: {body}"
        );
        assert!(
            !door.contains("bind_pipe_scoped("),
            "host_door.rs names `bind_pipe_scoped`: the door's DACL must be the host pipe's"
        );
    }

    /// `DoorSocket` is the only thing that unlinks the door's path, and it is
    /// identity-checked. A second unlink site would be a way to lose a
    /// successor's socket without this file's tests noticing.
    #[test]
    fn the_door_module_has_exactly_one_unlink_of_its_own_path() {
        let src = include_str!("host_door.rs");
        assert_eq!(
            src.matches("remove_file").count(),
            2,
            "expected exactly two `remove_file` calls in host_door.rs (one spelling \
             of one API — an `unlinkat` would evade this count): the \
             identity-checked Drop and the PRE-BIND stale-socket clear"
        );
        assert!(
            src.contains("fn unlink_stale_socket"),
            "the stale-socket clear's unlink is the second"
        );
    }

    /// The Drop's unlink lexically PRECEDES the listener's close. STRUCTURAL,
    /// because no behaviour test can see the reorder: a successor binds while
    /// the first listener is still open either way. What the order buys is
    /// that the freed INODE NUMBER cannot be recycled onto a successor's socket
    /// before the identity check has acted (ext4 reuses it at once: 200/200
    /// closed-first, 0/200 held) — so `a_late_drop_never_unlinks_a_successors_
    /// socket` pins the CHECK, and this pins what makes the check mean
    /// something.
    #[test]
    fn the_unlink_lexically_precedes_the_listener_drop() {
        let drop_impl = include_str!("host_door.rs")
            .split_once("impl Drop for DoorSocket")
            .expect("DoorSocket's Drop moved")
            .1
            .split_once("\n}\n")
            .expect("DoorSocket's Drop is unclosed")
            .0;
        let unlink = drop_impl
            .find("std::fs::remove_file(")
            .expect("the Drop no longer unlinks");
        let close = drop_impl
            .find("drop(self.listener.take())")
            .expect("the Drop no longer closes the listener explicitly");
        assert!(
            unlink < close,
            "DoorSocket's Drop closes the listener BEFORE the identity-checked unlink: \
             the inode number is then free to be recycled onto a successor's socket, \
             which the check would match and unlink"
        );
    }

    /// A probe TIMEOUT is not "nothing answered", and neither is every
    /// refusal: the connect is non-blocking, so a live listener with a full
    /// backlog fails it AT ONCE — `EAGAIN` on Linux, `ECONNREFUSED` on XNU,
    /// where a dead socket says the same (review F-34). Both kernels' rows run
    /// on both Unix lanes.
    #[test]
    fn a_stale_probe_timeout_is_undetermined_not_refused() {
        use super::super::host_door::{StaleProbe, stale_probe};
        use std::io::{Error, ErrorKind};
        // (case, the probe, xnu, the verdict)
        type Row = (
            &'static str,
            Result<std::io::Result<()>, ()>,
            bool,
            StaleProbe,
        );
        let rows: &[Row] = &[
            ("connected, linux", Ok(Ok(())), false, StaleProbe::Listening),
            ("connected, xnu", Ok(Ok(())), true, StaleProbe::Listening),
            (
                "a full backlog, linux (EAGAIN)",
                Ok(Err(Error::from(ErrorKind::WouldBlock))),
                false,
                StaleProbe::Listening,
            ),
            (
                "refused, linux: nothing listens",
                Ok(Err(Error::from(ErrorKind::ConnectionRefused))),
                false,
                StaleProbe::Refused,
            ),
            (
                "refused, xnu: dead OR a full backlog",
                Ok(Err(Error::from(ErrorKind::ConnectionRefused))),
                true,
                StaleProbe::Ambiguous,
            ),
            (
                "another error",
                Ok(Err(Error::from(ErrorKind::PermissionDenied))),
                true,
                StaleProbe::Refused,
            ),
            (
                "the deadline elapsed",
                Err(()),
                false,
                StaleProbe::Undetermined,
            ),
        ];
        for (case, probe, xnu, expected) in rows {
            let probe = match probe {
                Ok(Ok(())) => Ok(Ok(())),
                Ok(Err(error)) => Ok(Err(Error::from(error.kind()))),
                Err(()) => Err(()),
            };
            assert_eq!(stale_probe(probe, *xnu), *expected, "{case}");
        }
    }

    /// The pre-bind clear's DISPATCH, observed through a real bind (round-2
    /// review of F-34): the level table above is only worth something if
    /// `clear_stale_socket` logs at the level it returns. A LIVE squatter that
    /// accepts is the impersonator the WARN exists for: exactly one WARN,
    /// carrying the Listening line. A DEAD leftover logs no WARN at all and
    /// exactly one INFO: XNU's Ambiguous line on macOS, the Refused line
    /// elsewhere. Current-thread runtime, so every event lands on the guarded
    /// thread.
    #[tokio::test(flavor = "current_thread")]
    async fn the_pre_bind_clear_logs_each_probe_at_its_level() {
        use super::super::host_door::StaleProbe;

        for live in [true, false] {
            let dir = TempDir::new().unwrap();
            let path = door_path_in_a_private_runtime_dir(dir.path());
            let squatter = tokio::net::UnixListener::bind(&path).unwrap();
            let task = if live {
                Some(tokio::spawn(async move {
                    while squatter.accept().await.is_ok() {}
                }))
            } else {
                drop(squatter);
                None
            };
            let (events, guard) = capture_events();
            let socket = bind_door_socket(&path, uid()).await.unwrap();
            drop(guard);
            let events = events.lock().unwrap().clone();
            let warns: Vec<&String> = events
                .iter()
                .filter(|(level, _)| *level == tracing::Level::WARN)
                .map(|(_, message)| message)
                .collect();
            let infos: Vec<&String> = events
                .iter()
                .filter(|(level, _)| *level == tracing::Level::INFO)
                .map(|(_, message)| message)
                .collect();
            if live {
                assert_eq!(
                    warns,
                    [StaleProbe::Listening.message()],
                    "a live squatter: exactly one WARN, the Listening line ({events:?})"
                );
            } else {
                let expected = if cfg!(target_os = "macos") {
                    StaleProbe::Ambiguous.message()
                } else {
                    StaleProbe::Refused.message()
                };
                assert!(warns.is_empty(), "a dead leftover never WARNs: {events:?}");
                assert_eq!(infos, [expected], "a dead leftover: one INFO ({events:?})");
            }
            drop(socket);
            if let Some(task) = task {
                task.abort();
            }
        }
    }

    /// The level each probe outcome logs at, and what XNU's ambiguous refusal
    /// says (operator ruling 2026-09-23 on review F-34). WARN where a listener
    /// is live, or a timeout leaves it possible. XNU's refusal is INFO, because
    /// a dead leftover and a full backlog look the same there, and its line
    /// names both. Linux's `EAGAIN` stays `Listening`, at WARN.
    #[test]
    fn the_stale_probe_log_level_table() {
        use super::super::host_door::StaleProbe;
        use tracing::Level;
        for (probe, level) in [
            (StaleProbe::Listening, Level::WARN),
            (StaleProbe::Refused, Level::INFO),
            (StaleProbe::Ambiguous, Level::INFO),
            (StaleProbe::Undetermined, Level::WARN),
        ] {
            assert_eq!(probe.level(), level, "{probe:?}");
        }
        let ambiguous = StaleProbe::Ambiguous.message();
        assert!(
            ambiguous.contains("stale socket") && ambiguous.contains("live listener"),
            "the ambiguous line names both possibilities: {ambiguous}"
        );
    }

    /// F-34 against a REAL listener: one at backlog 1 whose queue this test
    /// fills with parked connects, never accepting — the same-uid impersonator
    /// the WARN exists for. The probe must not call it "nothing listening".
    #[tokio::test]
    async fn a_listener_with_a_full_backlog_is_never_probed_as_stale() {
        use super::super::host_door::{StaleProbe, probe_stale_socket};
        let dir = TempDir::new().unwrap();
        let path = door_path_in_a_private_runtime_dir(dir.path());
        let listener = rustix::net::socket(
            rustix::net::AddressFamily::UNIX,
            rustix::net::SocketType::STREAM,
            None,
        )
        .unwrap();
        rustix::net::bind(
            &listener,
            &rustix::net::SocketAddrUnix::new(path.as_path()).unwrap(),
        )
        .unwrap();
        // Backlog 1, not 0: XNU reads a zero backlog as `somaxconn`.
        rustix::net::listen(&listener, 1).unwrap();
        let mut parked = Vec::new();
        let full = loop {
            match tokio::net::UnixStream::connect(&path).await {
                Ok(stream) if parked.len() < 64 => parked.push(stream),
                Ok(_) => panic!("64 connects never filled a backlog-1 queue"),
                Err(error) => break error,
            }
        };
        let expected = if cfg!(target_os = "macos") {
            StaleProbe::Ambiguous
        } else {
            StaleProbe::Listening
        };
        assert_eq!(
            probe_stale_socket(&path).await,
            expected,
            "a full backlog ({full}) was probed as a stale socket"
        );
        drop((parked, listener));
    }

    /// F-50: a stale socket that VANISHED between the classification and the
    /// unlink — a lingering predecessor's identity-checked Drop, say — is done,
    /// not a startup refusal. Any other unlink fault still refuses.
    #[test]
    fn an_already_vanished_stale_socket_is_not_a_startup_refusal() {
        use super::super::host_door::unlink_stale_socket;
        let dir = TempDir::new().unwrap();
        unlink_stale_socket(&dir.path().join("gone.sock")).expect("vanished is done");
        let nonempty = dir.path().join("a-directory");
        std::fs::create_dir(&nonempty).unwrap();
        unlink_stale_socket(&nonempty).expect_err("a real fault still refuses");
    }

    /// F-33: the ONE classification the bind and `main`'s early block share.
    /// Absent and a socket pass; a symlink (dangling, or to a live socket), a
    /// file and a directory refuse, and each is left where it was.
    #[tokio::test]
    async fn the_door_path_classification_admits_only_absent_or_a_socket() {
        use super::super::host_door::{DoorPath, classify_door_path};
        let dir = TempDir::new().unwrap();
        let elsewhere = dir.path().join("elsewhere.sock");
        let _live = tokio::net::UnixListener::bind(&elsewhere).unwrap();
        for shape in [
            "absent",
            "socket",
            "dangling symlink",
            "symlink to a socket",
            "file",
            "directory",
        ] {
            let path = dir.path().join(format!("{}.sock", shape.replace(' ', "-")));
            let _held = match shape {
                "socket" => Some(tokio::net::UnixListener::bind(&path).unwrap()),
                "dangling symlink" => {
                    std::os::unix::fs::symlink(dir.path().join("nowhere"), &path).unwrap();
                    None
                }
                "symlink to a socket" => {
                    std::os::unix::fs::symlink(&elsewhere, &path).unwrap();
                    None
                }
                "file" => {
                    std::fs::write(&path, b"mine").unwrap();
                    None
                }
                "directory" => {
                    std::fs::create_dir(&path).unwrap();
                    None
                }
                _ => None,
            };
            let verdict = classify_door_path(&path);
            match shape {
                "absent" => assert_eq!(verdict.unwrap(), DoorPath::Absent),
                "socket" => assert_eq!(verdict.unwrap(), DoorPath::Socket),
                _ => {
                    verdict.expect_err(&format!("{shape} must refuse"));
                    assert!(path.symlink_metadata().is_ok(), "{shape}: left in place");
                }
            }
        }
    }

    /// Every refused peer is COUNTED, and the count is the loop's own — not
    /// `UnixAcceptSupport`'s, which counts absorbed accept faults. Before this
    /// the gate latched after one refusal: uncounted, and the repeat line
    /// carried no uid.
    #[tokio::test]
    async fn every_refused_peer_is_counted() {
        let dir = TempDir::new().unwrap();
        let path = door_path_in_a_private_runtime_dir(dir.path());
        let socket = bind_door_socket(&path, uid()).await.unwrap();
        let (handle, mut queue) = watched_handle();
        let stop = CancellationToken::new();
        // Alternate the two refusal shapes, then admit one: 4 refused, 1 not.
        let calls = Arc::new(std::sync::atomic::AtomicU32::new(0));
        let daemon = uid();
        let reader: PeerUidReader = Arc::new(move |_: &tokio::net::UnixStream| {
            match calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst) {
                0 | 2 => Ok(DoorPeer {
                    uid: daemon.wrapping_add(1),
                    pid: None,
                }),
                1 | 3 => Err(std::io::Error::other("no credentials here")),
                _ => Ok(DoorPeer {
                    uid: daemon,
                    pid: None,
                }),
            }
        });
        let task = tokio::spawn(run_door_accept_loop(socket, handle, reader, stop.clone()));
        use tokio::io::AsyncReadExt as _;
        for refused in 0..4 {
            let mut client = tokio::net::UnixStream::connect(&path).await.unwrap();
            let mut byte = [0u8; 1];
            let read =
                tokio::time::timeout(std::time::Duration::from_secs(5), client.read(&mut byte))
                    .await;
            assert!(
                matches!(read, Ok(Ok(0))),
                "refusal {refused}: EOF, got {read:?}"
            );
        }
        let _admitted = tokio::net::UnixStream::connect(&path).await.unwrap();
        let queued = tokio::time::timeout(std::time::Duration::from_secs(5), queue.recv()).await;
        assert!(matches!(queued, Ok(Some(_))), "the fifth peer is admitted");
        stop.cancel();
        let refused = tokio::time::timeout(std::time::Duration::from_secs(5), task)
            .await
            .expect("the loop ends on shutdown")
            .unwrap();
        assert_eq!(
            refused, 4,
            "four peers refused, the admitted one not counted"
        );
    }

    /// The type exists to be dropped; naming it here keeps the import honest.
    #[allow(dead_code)]
    fn _door_socket_is_named(_: &DoorSocket) {}
}

// ---- the `agent.connection_closed` vocabulary -----------------------------------

/// The close-reason vocabulary, DECLARED once on the code side.
///
/// `proxenos-audit` deliberately registers NO array for these — the PRD gives
/// it exactly one, for the `agent.request` vocabulary — so unlike a refusal
/// reason, a close reason has never had a guard. It was appended twice
/// (`mesh_closed` at gortyn/4.2, `door_closed` at 4.4) by adding a string to a
/// match arm and a phrase to a proto comment, with nothing anywhere able to
/// notice.
///
/// This is that guard, and it is deliberately the CHEAP half: it does not
/// register the set, it makes the set's two existing records agree. An append
/// now has to touch this const AND the proto comment AND move a counted
/// number, which is three reviewable edits in two files instead of one
/// literal.
const AGENT_CLOSED_REASONS: &[&str] = &[
    "eof",
    "framing",
    "io",
    "sandbox_closed",
    "capability_denied",
    "mesh_closed",
    "door_closed",
];

/// The proto's own reason comment is the WIRE-side record of the vocabulary;
/// [`AGENT_CLOSED_REASONS`] is the code-side one. They must say the same
/// thing, in the same order, and the count is stated as a literal so that
/// growing the set is a visible arithmetic change rather than a longer list.
///
/// Read from DISK rather than `include_str!`ed, the cross-tree mould
/// `the_two_key_holding_reasons_are_authored_by_the_serving_seat` already
/// uses: the proto is not in this crate, and a stale copy compiled in would
/// defeat the point.
#[test]
fn the_closed_reason_vocabulary_is_declared_in_lockstep_with_the_proto() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../proto/audit_events.proto"
    );
    let proto = std::fs::read_to_string(path)
        .unwrap_or_else(|e| panic!("read {path} for the close-reason lockstep: {e}"));
    let message = proto
        .split_once("message AgentConnectionClosedPayload {")
        .expect("AgentConnectionClosedPayload moved")
        .1;
    let (comment, _) = message
        .split_once("string reason = 3;")
        .expect("the reason field moved");
    // The comment lines immediately above the field, joined: the vocabulary is
    // written across three wrapped `//` lines with parenthetical asides.
    let vocabulary: String = comment
        .lines()
        .filter_map(|line| line.trim().strip_prefix("//"))
        .collect::<Vec<_>>()
        .join(" ");
    assert!(
        vocabulary.contains("Append-only."),
        "the proto's reason comment no longer states the append-only discipline; \
         that sentence is what tells a reader the set cannot be edited in place"
    );
    // Each `|`-separated alternative starts with its reason; the rest of the
    // alternative is prose explaining when it is written.
    let declared_in_proto: Vec<&str> = vocabulary
        .split('|')
        .filter_map(|alternative| {
            alternative
                .split_whitespace()
                .next()
                .filter(|token| token.chars().all(|c| c.is_ascii_lowercase() || c == '_'))
        })
        .collect();
    assert_eq!(
        declared_in_proto, AGENT_CLOSED_REASONS,
        "the proto's `agent.connection_closed` reason comment and \
         AGENT_CLOSED_REASONS disagree. Appending a reason is append-only and \
         needs BOTH records moved together — and a ruling, not a number bump."
    );
    assert_eq!(
        AGENT_CLOSED_REASONS.len(),
        7,
        "the close-reason vocabulary is SEVEN (gortyn/4.4 added `door_closed`, \
         the host door's listener being shut). An append moves this literal, \
         which is the point: it cannot be a silent widening."
    );
}

/// Every reason a door can put on a close row is in the declared set, and
/// there are exactly THREE writers of the payload in the tree.
///
/// The writer count is the half that catches an append arriving as a NEW
/// producer rather than as a new string: a fourth construction site would be
/// a door writing close rows that none of the vocabulary's records knows
/// about.
///
/// What this does NOT catch, stated so nobody over-trusts it: a reason
/// returned from a match arm deep inside an existing writer's helper, spelled
/// as a bare literal. Those reach the row through `&'static str` returns that
/// no scrape can follow. The lockstep test above is the backstop — such a
/// string would still have to appear in both records to be legitimate, and a
/// reviewer reading a diff that adds one to neither has the question handed
/// to them.
#[test]
fn every_declared_close_reason_is_reachable_and_the_writers_are_counted() {
    // The three WRITERS, plus the module that declares the two reasons an
    // asker chooses between. `door_closed` and `sandbox_closed` reach a row
    // through `Ask::closed()` rather than as literals in a writer, so for
    // those two this scrape sees the DECLARATION and the by-value assertion
    // at the end of this test is the real pin.
    let sources = [
        ("agent.rs", include_str!("../agent.rs")),
        ("forward.rs", include_str!("forward.rs")),
        ("mesh_ssh_agent.rs", include_str!("../mesh_ssh_agent.rs")),
        ("host_door.rs", include_str!("host_door.rs")),
    ];
    let writers: usize = sources
        .iter()
        .map(|(_, src)| src.matches("AgentConnectionClosedPayload {").count())
        .sum();
    assert_eq!(
        writers, 3,
        "exactly three sites construct an `agent.connection_closed` payload: the \
         local door, the forwarding door (both askers), and the key-holding \
         seat. A fourth is a new producer of this vocabulary and needs its \
         reasons classified first"
    );

    // Every declared reason is spelled SOMEWHERE in those writers' sources —
    // a reason in the records that nothing can ever write is as much a drift
    // as a reason written that the records do not know.
    for reason in AGENT_CLOSED_REASONS {
        let literal = format!("\"{reason}\"");
        assert!(
            sources.iter().any(|(_, src)| src.contains(&literal)),
            "`{reason}` is declared in the close-reason vocabulary but no writer \
             names it — either it is dead and should be retired deliberately, or \
             its producer moved out of the scraped sources"
        );
    }

    // The two the ASKER chooses between are the structured half, so pin them
    // by value rather than by scrape.
    let scope = proxenos_sandbox::agent::AgentScope {
        sandbox: proxenos_types::SandboxId(uuid::Uuid::from_u128(1)),
        session: proxenos_types::SessionId(uuid::Uuid::from_u128(2)),
        capability: CapabilityId(uuid::Uuid::from_u128(3)),
    };
    let forward = proxenos_sandbox::agent::AgentForwardScope {
        target_device_uuid: SEAT.to_owned(),
        capability: CapabilityId(uuid::Uuid::from_u128(4)),
        recipe_content_hash: String::new(),
    };
    let door = super::host_door::HostDoor::new(SEAT.to_owned());
    for ask in [
        super::Ask::Local(scope),
        super::Ask::Sandbox {
            scope,
            forward: &forward,
        },
        super::Ask::Host { door: &door },
    ] {
        assert!(
            AGENT_CLOSED_REASONS.contains(&ask.closed()),
            "an asker's close reason `{}` is not in the declared vocabulary",
            ask.closed()
        );
    }
}

/// gortyn/8.3 (P8-18): the Windows door against REAL pipes — the squat
/// refusal at both the early listing and the bind, and the accept loop's
/// gates with the client attributed by `proxenos_ipc` exactly as a stock
/// `ssh` would be. The daemon's identity is INJECTED (`DoorPipeIdentity`), so
/// one test process can be the owner, a foreign account, and proxd itself.
#[cfg(windows)]
mod pipe {
    use super::super::host_door::{
        DoorPipeIdentity, PipeRefusals, bind_door_pipe, classify_door_pipe,
        run_door_pipe_accept_loop,
    };
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::time::Duration;
    use tokio::io::AsyncReadExt as _;
    use tokio::net::windows::named_pipe::{ClientOptions, ServerOptions};
    use tokio_util::sync::CancellationToken;

    static SEQ: AtomicU32 = AtomicU32::new(0);

    /// A door twin no other test or seat holds.
    fn unique_door() -> PathBuf {
        let daemon = PathBuf::from(format!(
            r"\\.\pipe\proxenos-doortest-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        proxenos_ipc::agent_door_pipe_name(&daemon).expect("a pipe has a twin")
    }

    fn own_sid() -> String {
        proxenos_ipc::current_process_user_sid().expect("this process's SID")
    }

    /// A name another process holds refuses at the EARLY listing and at the
    /// bind: the first-instance claim fails, and startup refuses rather than
    /// serving without the door.
    #[tokio::test]
    async fn a_door_pipe_another_process_holds_refuses_early_and_at_the_bind() {
        let door = unique_door();
        let _squatter = ServerOptions::new()
            .first_pipe_instance(true)
            .create(&door)
            .expect("the squatter's pipe");
        let early = classify_door_pipe(&door, proxenos_ipc::pipe_exists(&door))
            .expect_err("the early check refuses a held name")
            .to_string();
        assert!(early.contains("already held"), "{early}");
        let bind = bind_door_pipe(&door)
            .err()
            .expect("the bind refuses a held name")
            .to_string();
        assert!(bind.contains(door.to_str().unwrap()), "{bind}");
        assert!(bind.contains("Refusing to start"), "{bind}");
    }

    /// The control: a free name binds, and while the door holds it the early
    /// check would refuse a SECOND daemon.
    #[tokio::test]
    async fn a_free_door_pipe_binds_and_then_reads_as_held() {
        let door = unique_door();
        classify_door_pipe(&door, proxenos_ipc::pipe_exists(&door)).expect("free");
        let _listener = bind_door_pipe(&door).expect("a free name binds");
        assert!(
            classify_door_pipe(&door, proxenos_ipc::pipe_exists(&door)).is_err(),
            "a second daemon would refuse the name this one holds"
        );
    }

    fn watched_handle() -> (
        proxenos_sandbox::agent::AgentChannelHandle,
        tokio::sync::mpsc::Receiver<proxenos_sandbox::agent::BoxedAgentStream>,
    ) {
        let (sender, receiver) = tokio::sync::mpsc::channel(8);
        (
            proxenos_sandbox::agent::AgentChannelHandle::new(sender, CancellationToken::new()),
            receiver,
        )
    }

    /// One door, one client, under the given daemon identity: whether the
    /// client reached the driver queue, whether it was disconnected, and what
    /// the loop counted as refused, by kind (review N5).
    async fn one_client_under(daemon: DoorPipeIdentity) -> (bool, bool, PipeRefusals) {
        one_client_with_qos(daemon, None).await
    }

    /// [`one_client_under`], the client opening at the given security QoS
    /// (`None`: tokio's default, identification).
    async fn one_client_with_qos(
        daemon: DoorPipeIdentity,
        qos: Option<u32>,
    ) -> (bool, bool, PipeRefusals) {
        let door = unique_door();
        let listener = bind_door_pipe(&door).expect("bind");
        let (handle, mut queue) = watched_handle();
        let stop = CancellationToken::new();
        let task = tokio::spawn(run_door_pipe_accept_loop(
            listener,
            handle,
            daemon,
            stop.clone(),
        ));
        let mut options = ClientOptions::new();
        if let Some(qos) = qos {
            options.security_qos_flags(qos);
        }
        let mut client = options.open(&door).expect("open the door");
        let admitted = tokio::time::timeout(Duration::from_secs(2), queue.recv())
            .await
            .is_ok_and(|stream| stream.is_some());
        let mut byte = [0u8; 1];
        let read = tokio::time::timeout(Duration::from_millis(500), client.read(&mut byte)).await;
        // A refused client is disconnected: EOF, the broken pipe Windows
        // reports for a server end that went away, or ERROR_PIPE_NOT_CONNECTED
        // (233), which std maps to no kind (review F8; std maps 109 and 232,
        // library/std/src/sys/io/error/windows.rs).
        let disconnected = matches!(read, Ok(Ok(0)))
            || matches!(&read, Ok(Err(e)) if e.kind() == std::io::ErrorKind::BrokenPipe
                || e.raw_os_error() == Some(233));
        stop.cancel();
        let refused = tokio::time::timeout(Duration::from_secs(5), task)
            .await
            .expect("the loop ends on stop")
            .expect("the loop task");
        // gortyn/phase-8 review W23, the Unix rig's `!path.exists()` twin:
        // once the loop has ended on stop and this rig's handles are closed,
        // the door's name is unlisted — no instance outlives the listener the
        // loop owned.
        drop(client);
        drop(queue);
        assert_door_name_released(&door).await;
        (admitted, disconnected, refused)
    }

    /// Poll the pipe namespace until `door` is unlisted: a closed instance
    /// leaves the namespace when its last handle closes, which the OS may
    /// finish a moment after the close returns.
    async fn assert_door_name_released(door: &std::path::Path) {
        for _ in 0..100 {
            if !proxenos_ipc::pipe_exists(door).expect("the pipe namespace lists") {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("{} is still listed after the door stopped", door.display());
    }

    /// The owner's own process reaches the queue — the control that makes the
    /// refusals below mean something. The daemon is named as another pid so
    /// the self gate is not what this exercises.
    #[tokio::test]
    async fn the_owners_process_reaches_the_queue() {
        let (admitted, _, refused) = one_client_under(DoorPipeIdentity {
            sid: own_sid(),
            pid: 1,
        })
        .await;
        assert!(
            admitted,
            "a client at the daemon's own SID must be admitted"
        );
        assert_eq!(refused, PipeRefusals::default());
    }

    /// A client of ANOTHER account — here, the daemon is named as
    /// `LocalSystem`, so this process is the foreign one — never reaches the
    /// queue, is disconnected, and is counted. Asserted on the QUEUE, never on
    /// the WARN: the smallest splice that breaks the gate keeps the WARN.
    #[tokio::test]
    async fn a_client_of_another_account_never_reaches_the_queue() {
        let (admitted, disconnected, refused) = one_client_under(DoorPipeIdentity {
            sid: "S-1-5-18".into(),
            pid: 1,
        })
        .await;
        assert!(!admitted, "a foreign account reached the driver queue");
        assert!(disconnected, "the refused client is disconnected");
        assert_eq!(
            refused,
            PipeRefusals {
                other_account: 1,
                ..PipeRefusals::default()
            },
            "the refusal is counted, as another account's"
        );
    }

    /// proxd's OWN process never reaches its door's queue, even carrying the
    /// owner's SID (the operator's ruling of 2026-10-14, the Unix door's rule):
    /// an identification-level open from the daemon's pid is refused as
    /// `OwnProcess`, without the upstream advice.
    #[tokio::test]
    async fn the_daemons_own_process_never_reaches_its_doors_queue() {
        let (admitted, disconnected, refused) = one_client_under(DoorPipeIdentity {
            sid: own_sid(),
            pid: i32::try_from(std::process::id()).unwrap(),
        })
        .await;
        assert!(
            !admitted,
            "the daemon's own process reached the driver queue"
        );
        assert!(disconnected, "the daemon's own connection is disconnected");
        assert_eq!(
            refused,
            PipeRefusals {
                own_process: 1,
                ..PipeRefusals::default()
            },
            "refused as proxd's own process, not as a self-dial or another account"
        );
    }

    /// Review F6: proxd's OWN upstream dial — anonymous, as
    /// `proxenos_ipc::UPSTREAM_PIPE_QOS` opens it — now REACHES the door's
    /// gates and is refused and counted there, instead of vanishing inside
    /// `proxenos_ipc` as an unreadable credential. It is refused as the
    /// self-dial on the live pipe, as in the order table
    /// (`the_pipe_client_refusal_order_table`; review N5).
    #[tokio::test]
    async fn the_daemons_own_anonymous_dial_is_refused_at_the_door() {
        let (admitted, disconnected, refused) = one_client_with_qos(
            DoorPipeIdentity {
                sid: own_sid(),
                pid: i32::try_from(std::process::id()).unwrap(),
            },
            Some(proxenos_ipc::UPSTREAM_PIPE_QOS),
        )
        .await;
        assert!(!admitted, "an anonymous self-dial reached the driver queue");
        assert!(disconnected, "the self-dial is disconnected");
        assert_eq!(
            refused,
            PipeRefusals {
                self_dial: 1,
                ..PipeRefusals::default()
            },
            "the door counts it as the self-dial: it reached the gates"
        );
    }

    /// An anonymous client that is not proxd is refused as unattributed:
    /// `sid: None` matches no account, the owner's included.
    #[tokio::test]
    async fn an_anonymous_client_never_reaches_the_queue() {
        let (admitted, disconnected, refused) = one_client_with_qos(
            DoorPipeIdentity {
                sid: own_sid(),
                pid: 1,
            },
            Some(proxenos_ipc::UPSTREAM_PIPE_QOS),
        )
        .await;
        assert!(!admitted, "an anonymous client reached the driver queue");
        assert!(disconnected, "the anonymous client is disconnected");
        assert_eq!(
            refused,
            PipeRefusals {
                unattributed: 1,
                ..PipeRefusals::default()
            },
            "refused as unattributed"
        );
    }
}
