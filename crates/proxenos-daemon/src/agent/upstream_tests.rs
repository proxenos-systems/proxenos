// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! gortyn/8.1: the upstream dial's two bounded behaviours, platform-neutral
//! (P8-8's busy retry, P8-7a's server check — the `discriminate` targets),
//! then the real named-pipe rigs on Windows (P8-7, P8-7a, P8-8).

use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::Duration;

use super::*;

const OWN: &str = "S-1-5-21-720390108-2935705586-3133287330-1000";
const SQUATTER: &str = "S-1-5-21-720390108-2935705586-3133287330-1005";

fn busy() -> io::Error {
    io::Error::from_raw_os_error(proxenos_ipc::ERROR_PIPE_BUSY)
}

fn admitted() -> Vec<String> {
    vec![proxenos_ipc::LOCAL_SYSTEM_SID.to_owned(), OWN.to_owned()]
}

/// A counter the opener (which runs on the blocking pool, so `'static`)
/// shares with the test.
fn counter() -> Arc<AtomicU32> {
    Arc::new(AtomicU32::new(0))
}

/// A stand-in client that records whether it was dropped.
struct Client {
    dropped: Arc<AtomicBool>,
}

impl Drop for Client {
    fn drop(&mut self) {
        self.dropped.store(true, Ordering::SeqCst);
    }
}

fn flag() -> Arc<AtomicBool> {
    Arc::new(AtomicBool::new(false))
}

/// P8-8: a pipe that stays busy fails `TimedOut` AT the deadline, measured
/// from the first attempt, after pausing between attempts. The outer timeout
/// is the splice's tripwire: a retry with no deadline never returns, the
/// outer timeout fires, and the `expect` turns this red.
#[tokio::test(start_paused = true)]
async fn a_pipe_that_stays_busy_fails_at_the_deadline() {
    let attempts = counter();
    let counted = attempts.clone();
    let started = tokio::time::Instant::now();
    let result = tokio::time::timeout(
        UPSTREAM_PROBE_DEADLINE * 4,
        open_checked(
            move || -> io::Result<()> {
                counted.fetch_add(1, Ordering::SeqCst);
                Err(busy())
            },
            |_| Ok(OWN.to_owned()),
            &admitted(),
            UPSTREAM_PROBE_DEADLINE,
            BUSY_RETRY_PAUSE,
            (),
        ),
    )
    .await
    .expect("the busy retry is bounded by its deadline");
    let error = result.expect_err("a pipe that never frees is unreachable");
    assert_eq!(error.kind(), io::ErrorKind::TimedOut);
    assert!(
        error
            .to_string()
            .contains("no answer within 2s: the pipe stayed busy"),
        "the probe's wording, the busy retry's own: {error}"
    );
    assert_eq!(
        started.elapsed(),
        UPSTREAM_PROBE_DEADLINE,
        "exactly the deadline"
    );
    // One attempt at t=0, one after each pause up to and including the
    // deadline: never a spin, never a single give-up.
    let expected = 1 + (UPSTREAM_PROBE_DEADLINE.as_millis() / BUSY_RETRY_PAUSE.as_millis()) as u32;
    assert_eq!(attempts.load(Ordering::SeqCst), expected);
}

/// A busy pipe that frees inside the deadline is connected, not refused.
#[tokio::test(start_paused = true)]
async fn a_pipe_that_frees_inside_the_deadline_connects() {
    let attempts = counter();
    let counted = attempts.clone();
    let dropped = flag();
    let handed = dropped.clone();
    let started = tokio::time::Instant::now();
    let client = open_checked(
        move || {
            if counted.fetch_add(1, Ordering::SeqCst) < 3 {
                Err(busy())
            } else {
                Ok(Client {
                    dropped: handed.clone(),
                })
            }
        },
        |_| Ok(OWN.to_owned()),
        &admitted(),
        UPSTREAM_PROBE_DEADLINE,
        BUSY_RETRY_PAUSE,
        (),
    )
    .await
    .expect("freed inside the deadline");
    assert_eq!(attempts.load(Ordering::SeqCst), 4);
    assert_eq!(started.elapsed(), BUSY_RETRY_PAUSE * 3);
    assert!(!dropped.load(Ordering::SeqCst));
    drop(client);
}

/// Only BUSY is transient: a missing pipe (or any other open error) fails at
/// once, unchanged, with no pause.
#[tokio::test(start_paused = true)]
async fn only_a_busy_pipe_is_retried() {
    for error in [
        io::ErrorKind::NotFound,
        io::ErrorKind::PermissionDenied,
        io::ErrorKind::ConnectionRefused,
    ] {
        let attempts = counter();
        let counted = attempts.clone();
        let started = tokio::time::Instant::now();
        let result = open_checked(
            move || -> io::Result<()> {
                counted.fetch_add(1, Ordering::SeqCst);
                Err(io::Error::from(error))
            },
            |_| Ok(OWN.to_owned()),
            &admitted(),
            UPSTREAM_PROBE_DEADLINE,
            BUSY_RETRY_PAUSE,
            (),
        )
        .await;
        assert_eq!(result.expect_err("not retried").kind(), error, "{error:?}");
        assert_eq!(attempts.load(Ordering::SeqCst), 1, "{error:?}");
        assert_eq!(started.elapsed(), Duration::ZERO, "{error:?}");
    }
}

/// gortyn/phase-8 review W52: an open — or an owner read — that never returns
/// is bounded too. Each blocks on the blocking pool until the test releases
/// it; the dial answers `TimedOut` "no answer within" one busy pause past the
/// deadline, as the busy deadline does, and the handle that arrives AFTER the
/// timer fired is dropped by the abandoned attempt, never handed to anyone
/// who could write to it.
///
/// A short REAL clock: the blocking pool holds a paused clock still while an
/// attempt is in flight, so a paused clock would never reach the deadline.
/// The release comes from a plain thread 500 ms in, so a splice that runs the
/// open on the runtime's own thread (no timer can fire there) returns the
/// late client and turns this red rather than hanging; a splice that drops
/// the outer timer waits for the release and turns it red the same way.
#[tokio::test]
async fn an_open_or_owner_read_that_never_returns_is_bounded() {
    const DEADLINE: Duration = Duration::from_millis(60);
    const PAUSE: Duration = Duration::from_millis(10);
    for stall_owner_read in [false, true] {
        let case = if stall_owner_read {
            "the owner read stalls"
        } else {
            "the open stalls"
        };
        let (release, gate) = std::sync::mpsc::channel::<()>();
        let gate = Arc::new(std::sync::Mutex::new(gate));
        let dropped = flag();
        let owner_reads = counter();
        let (open_gate, read_gate) = (gate.clone(), gate);
        let (handed, reads) = (dropped.clone(), owner_reads.clone());
        let releaser = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(500));
            let _ = release.send(());
        });
        let started = std::time::Instant::now();
        let result = open_checked(
            move || {
                if !stall_owner_read {
                    let _ = open_gate.lock().unwrap().recv();
                }
                Ok(Client {
                    dropped: handed.clone(),
                })
            },
            move |_| {
                reads.fetch_add(1, Ordering::SeqCst);
                if stall_owner_read {
                    let _ = read_gate.lock().unwrap().recv();
                }
                Ok(OWN.to_owned())
            },
            &admitted(),
            DEADLINE,
            PAUSE,
            (),
        )
        .await;
        let waited = started.elapsed();
        let Err(error) = result else {
            panic!("{case}: a client that arrived after the deadline was handed over");
        };
        assert_eq!(error.kind(), io::ErrorKind::TimedOut, "{case}: {error}");
        assert!(
            error.to_string().contains("no answer within 60ms"),
            "{case}: the probe's wording: {error}"
        );
        assert!(
            waited >= DEADLINE + PAUSE && waited < Duration::from_millis(500),
            "{case}: bounded by the deadline plus one pause, before the release: {waited:?}"
        );
        assert!(
            !dropped.load(Ordering::SeqCst),
            "{case}: the stalled attempt still holds its client"
        );
        // The release lets the abandoned attempt finish; its client is
        // dropped there, by the task nothing awaits.
        releaser.join().unwrap();
        let until = std::time::Instant::now() + Duration::from_secs(5);
        while !dropped.load(Ordering::SeqCst) {
            assert!(
                std::time::Instant::now() < until,
                "{case}: the late client was never dropped"
            );
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        assert_eq!(
            owner_reads.load(Ordering::SeqCst),
            1,
            "{case}: one attempt, never a second open behind the stalled one"
        );
    }
}

/// Astra review A8-04: the caller's claim rides the attempt. After the timer
/// answers `TimedOut`, the `hold` handed to `open_checked` — here the one
/// permit of a one-permit semaphore, in production the mesh tenant's upstream
/// slot — stays TAKEN while the stalled open (or owner read) still runs, and
/// is freed only once that call returns. A splice that leaves the hold out of
/// the blocking job frees the permit with the abandoned dial and turns the
/// first assertion red; one that never releases it turns the second red.
/// The never-returns fake of the test above, on the same short real clock.
#[tokio::test]
async fn a_timed_out_open_keeps_its_hold_until_the_os_call_returns() {
    const DEADLINE: Duration = Duration::from_millis(60);
    const PAUSE: Duration = Duration::from_millis(10);
    for stall_owner_read in [false, true] {
        let case = if stall_owner_read {
            "the owner read stalls"
        } else {
            "the open stalls"
        };
        let (release, gate) = std::sync::mpsc::channel::<()>();
        let gate = Arc::new(std::sync::Mutex::new(gate));
        let (open_gate, read_gate) = (gate.clone(), gate);
        let slots = Arc::new(tokio::sync::Semaphore::new(1));
        let slot = Arc::new(slots.clone().try_acquire_owned().unwrap());
        let result = open_checked(
            move || {
                if !stall_owner_read {
                    let _ = open_gate.lock().unwrap().recv();
                }
                Ok(())
            },
            move |_| {
                if stall_owner_read {
                    let _ = read_gate.lock().unwrap().recv();
                }
                Ok(OWN.to_owned())
            },
            &admitted(),
            DEADLINE,
            PAUSE,
            slot,
        )
        .await;
        let error = result.expect_err("a stalled open answers TimedOut");
        assert_eq!(error.kind(), io::ErrorKind::TimedOut, "{case}: {error}");
        assert_eq!(
            slots.available_permits(),
            0,
            "{case}: the slot was freed while the abandoned OS call still ran"
        );
        release.send(()).unwrap();
        let until = std::time::Instant::now() + Duration::from_secs(5);
        while slots.available_permits() == 0 {
            assert!(
                std::time::Instant::now() < until,
                "{case}: the slot was never freed after the OS call returned"
            );
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }
}

/// Astra review A8-04, the wiring nothing in the types forces: the mesh
/// tenant's `round_trip` hands its dial a CLONE of the upstream slot (and
/// keeps the slot for the connection after), and the Windows dial hands its
/// `hold` on to `open_checked`, which carries it into every blocking attempt
/// (the test above). Every lane: a scrape with comment lines dropped, CRLF
/// normalized (a Windows checkout).
#[test]
fn the_upstream_slot_rides_the_dial_into_the_blocking_attempt() {
    let code = |source: &str| -> String {
        source
            .replace("\r\n", "\n")
            .lines()
            .filter(|line| !line.trim_start().starts_with("//"))
            .map(|line| format!("{line}\n"))
            .collect()
    };
    let body = |code: &str, head: &str| -> String {
        code.split_once(head)
            .unwrap_or_else(|| panic!("`{head}` not found"))
            .1
            .split_once("\n}\n")
            .unwrap_or_else(|| panic!("`{head}` is unclosed"))
            .0
            .to_owned()
    };
    let mesh = code(include_str!("../mesh_ssh_agent.rs"));
    let round_trip = body(&mesh, "async fn round_trip(");
    let shared = round_trip
        .find("let slot = Arc::new(match reserved {")
        .expect("the mesh dial's slot is shared");
    let dial = round_trip
        .find("crate::agent::upstream::dial(&inner.upstream, slot.clone())")
        .expect("the mesh dial is handed a clone of its slot");
    let kept = round_trip
        .find("*permit = Some(slot);")
        .expect("the connection keeps its slot");
    assert!(shared < dial && dial < kept, "{round_trip}");

    let upstream = code(include_str!("upstream.rs"));
    assert!(
        body(&upstream, "pub(crate) async fn dial(")
            .contains("dial_pipe(path, production_admitted(), hold).await"),
        "the Windows dial hands its hold to the pipe dial"
    );
    assert!(
        body(&upstream, "pub(crate) async fn dial_pipe(")
            .contains("BUSY_RETRY_PAUSE,\n        hold,\n    )"),
        "the pipe dial hands its hold to open_checked"
    );
}

/// P8-7a, the check's half: a server the admitted set does not name is
/// refused AFTER the open and BEFORE anything else — the client comes back
/// dropped, never handed to a caller that could write to it — and the error
/// names the owner found. A splice that skips the check returns the client
/// and turns this red.
#[tokio::test]
async fn a_server_the_set_does_not_name_is_dropped_unread() {
    let dropped = flag();
    let handed = dropped.clone();
    let owner_reads = counter();
    let reads = owner_reads.clone();
    let result = open_checked(
        move || {
            Ok(Client {
                dropped: handed.clone(),
            })
        },
        move |_| {
            reads.fetch_add(1, Ordering::SeqCst);
            Ok(SQUATTER.to_owned())
        },
        &admitted(),
        UPSTREAM_PROBE_DEADLINE,
        BUSY_RETRY_PAUSE,
        (),
    )
    .await;
    let Err(error) = result else {
        panic!("a squatter's pipe was handed to the caller");
    };
    assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
    let Some(ServerRefusal::NotAdmitted { owner }) = error
        .get_ref()
        .and_then(|inner| inner.downcast_ref::<ServerRefusal>())
    else {
        panic!("the refusal carries the owner: {error}");
    };
    assert_eq!(owner, SQUATTER);
    assert_eq!(owner_reads.load(Ordering::SeqCst), 1);
    assert!(
        dropped.load(Ordering::SeqCst),
        "the squatter's handle is closed, not kept"
    );
}

/// An owner that cannot be read refuses too (fail closed), and the client is
/// dropped; an admitted owner is handed over intact.
#[tokio::test]
async fn an_unreadable_owner_refuses_and_an_admitted_one_connects() {
    let dropped = flag();
    let handed = dropped.clone();
    let unreadable = open_checked(
        move || {
            Ok(Client {
                dropped: handed.clone(),
            })
        },
        // Not PermissionDenied on ANY platform (raw 5 is on Windows), so the
        // kind assertion below discriminates a dropped re-map (review D4).
        |_| Err(io::Error::from(io::ErrorKind::Other)),
        &admitted(),
        UPSTREAM_PROBE_DEADLINE,
        BUSY_RETRY_PAUSE,
        (),
    )
    .await;
    let Err(error) = unreadable else {
        panic!("an unreadable owner was admitted");
    };
    // Review F5/D1: typed, so the WARN can name the check that refused, not
    // a bare OS error that would read as an unreachable agent.
    assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
    assert!(
        matches!(
            error
                .get_ref()
                .and_then(|inner| inner.downcast_ref::<ServerRefusal>()),
            Some(ServerRefusal::OwnerUnreadable { .. })
        ),
        "{error:?}"
    );
    assert!(
        error.to_string().contains("cannot read the pipe's owner"),
        "{error}"
    );
    assert!(dropped.load(Ordering::SeqCst));

    for owner in [proxenos_ipc::LOCAL_SYSTEM_SID, OWN] {
        let dropped = flag();
        let handed = dropped.clone();
        let client = open_checked(
            move || {
                Ok(Client {
                    dropped: handed.clone(),
                })
            },
            move |_| Ok(owner.to_owned()),
            &admitted(),
            UPSTREAM_PROBE_DEADLINE,
            BUSY_RETRY_PAUSE,
            (),
        )
        .await
        .unwrap_or_else(|error| panic!("{owner} is admitted: {error}"));
        assert!(!dropped.load(Ordering::SeqCst), "{owner}");
        drop(client);
    }
}

/// gortyn/phase-8 review W26: which open failures WARN once after the probe.
/// A missing pipe and a busy one stay silent (the probe's report; the busy
/// retry); access denied — another account holding the name — WARNs naming
/// that; any other OS error WARNs plainly; an error with no OS code (the
/// server check's refusals, the deadline) is not this arm's. Every lane.
#[test]
fn the_open_failure_warning_table() {
    let os = io::Error::from_raw_os_error;
    assert_eq!(open_failure_warning(&os(2)), None, "a missing pipe");
    assert_eq!(
        open_failure_warning(&os(proxenos_ipc::ERROR_PIPE_BUSY)),
        None,
        "a busy pipe"
    );
    let denied = open_failure_warning(&os(5)).expect("access denied WARNs");
    assert!(denied.contains("access denied"), "{denied}");
    assert!(
        denied.contains("another account may hold the agent pipe's name"),
        "{denied}"
    );
    let other = open_failure_warning(&os(1450)).expect("another OS error WARNs");
    assert!(
        other.contains("cannot open the upstream agent pipe"),
        "{other}"
    );
    assert!(!other.contains("another account"), "{other}");
    let refusal = io::Error::new(
        io::ErrorKind::PermissionDenied,
        ServerRefusal::NotAdmitted {
            owner: SQUATTER.to_owned(),
        },
    );
    assert_eq!(
        open_failure_warning(&refusal),
        None,
        "the server check's own arm"
    );
    let timed_out = io::Error::new(io::ErrorKind::TimedOut, "no answer within 2s");
    assert_eq!(open_failure_warning(&timed_out), None, "the deadline");
}

/// gortyn/phase-8 review W26's warn-once arm, and P8-7a's two: what the
/// Windows dial WARNs, as [`dial_warning`] decides it, against fresh latches.
/// Access denied WARNs once, and a silent error before it (a missing or busy
/// pipe, the deadline) does not spend the latch; after it no open failure
/// re-warns. Each refusal arm WARNs once on its own latch, independent of the
/// open failures'. Every lane: the glue only prints what this returns.
#[test]
fn the_dial_warn_once_table() {
    use super::{DialWarnLatches, DialWarning, dial_warning};
    let os = io::Error::from_raw_os_error;
    let refusal = |refusal| io::Error::new(io::ErrorKind::PermissionDenied, refusal);
    let not_admitted = || {
        refusal(ServerRefusal::NotAdmitted {
            owner: SQUATTER.to_owned(),
        })
    };
    let unreadable = || {
        refusal(ServerRefusal::OwnerUnreadable {
            error: "access is denied".to_owned(),
        })
    };
    let timed_out = io::Error::new(io::ErrorKind::TimedOut, "no answer within 2s");

    let latches = DialWarnLatches::new();
    assert_eq!(dial_warning(&os(2), &latches), None, "a missing pipe");
    assert_eq!(
        dial_warning(&os(proxenos_ipc::ERROR_PIPE_BUSY), &latches),
        None,
        "a busy pipe"
    );
    assert_eq!(dial_warning(&timed_out, &latches), None, "the deadline");
    let denied = os(5);
    match dial_warning(&denied, &latches) {
        Some(DialWarning::OpenFailed(warning)) => {
            assert!(warning.contains("access denied"), "{warning}")
        }
        other => panic!("access denied WARNs once the silent errors passed: {other:?}"),
    }
    assert_eq!(dial_warning(&os(5), &latches), None, "access denied, again");
    assert_eq!(
        dial_warning(&os(1450), &latches),
        None,
        "any later open failure"
    );
    let squatted = not_admitted();
    assert_eq!(
        dial_warning(&squatted, &latches),
        Some(DialWarning::NotAdmitted { owner: SQUATTER }),
        "the refusal's own latch is unspent"
    );
    assert_eq!(
        dial_warning(&not_admitted(), &latches),
        None,
        "not admitted, again"
    );
    let owner_unreadable = unreadable();
    assert_eq!(
        dial_warning(&owner_unreadable, &latches),
        Some(DialWarning::OwnerUnreadable {
            error: "access is denied"
        }),
    );
    assert_eq!(
        dial_warning(&unreadable(), &latches),
        None,
        "unreadable, again"
    );

    // The arms' latches are independent the other way too: refusals first.
    let latches = DialWarnLatches::new();
    assert!(dial_warning(&not_admitted(), &latches).is_some());
    assert!(dial_warning(&unreadable(), &latches).is_some());
    assert!(
        matches!(
            dial_warning(&os(1450), &latches),
            Some(DialWarning::OpenFailed(_))
        ),
        "another OS error WARNs after the refusals"
    );
}

/// The real named pipe (P8-7, P8-7a, P8-8): a tokio pipe server stands in for
/// the OpenSSH agent. Its owner is read from the SERVER's handle — the
/// object's ground truth, independent of the client-side read under test —
/// because an elevated test process owns its objects as Administrators.
#[cfg(windows)]
mod pipe {
    use std::os::windows::io::AsHandle as _;

    use proxenos_ssh_agent_broker::message::{kind, reply};
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    use tokio::net::windows::named_pipe::{ClientOptions, NamedPipeServer, ServerOptions};

    use super::*;

    fn rig_name(tag: &str) -> String {
        format!(
            r"\\.\pipe\proxenos-test-upstream-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        )
    }

    /// ONE instance: while a client holds it, every other open is BUSY.
    fn one_instance(name: &str) -> (NamedPipeServer, String) {
        let server = ServerOptions::new()
            .first_pipe_instance(true)
            .max_instances(1)
            .create(name)
            .expect("the rig's pipe binds");
        let owner = proxenos_ipc::pipe_owner_sid(server.as_handle()).expect("the rig's owner");
        (server, owner)
    }

    /// P8-8 through the real pipe: the one instance held by a first client,
    /// the dial sees `ERROR_PIPE_BUSY` until the deadline and fails
    /// `TimedOut` — and so does the startup probe, with its wording.
    #[tokio::test]
    async fn a_held_instance_is_busy_until_the_deadline() {
        let name = rig_name("busy");
        let (_server, owner) = one_instance(&name);
        let _holder = ClientOptions::new()
            .open(&name)
            .expect("the first client takes it");
        // The raw error the retry keys on, measured rather than assumed.
        let raw = ClientOptions::new()
            .open(&name)
            .expect_err("the second open is busy");
        assert_eq!(raw.raw_os_error(), Some(proxenos_ipc::ERROR_PIPE_BUSY));

        let started = std::time::Instant::now();
        let error = match dial_pipe(Path::new(&name), &[owner], ()).await {
            Ok(_) => panic!("a held instance must stay busy"),
            Err(error) => error,
        };
        let waited = started.elapsed();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut, "{error}");
        assert!(
            waited >= UPSTREAM_PROBE_DEADLINE && waited < UPSTREAM_PROBE_DEADLINE * 2,
            "bounded by the deadline: {waited:?}"
        );

        // Review F4: ONE bound on Windows — the dial's — so the probe reports
        // the busy wording, never a racing outer timer's generic one.
        let probe = crate::agent::probe_upstream(Path::new(&name))
            .await
            .expect_err("the probe reports a held pipe unreachable");
        assert_eq!(probe.kind(), io::ErrorKind::TimedOut);
        assert!(
            probe
                .to_string()
                .contains("no answer within 2s: the pipe stayed busy"),
            "{probe}"
        );
    }

    /// P8-7: an identities request round-trips through the dial exactly as
    /// both `round_trip`s drive it (write the framed request, `read_frame`).
    #[tokio::test]
    async fn an_identities_request_round_trips_through_the_pipe_dial() {
        let name = rig_name("echo");
        let (mut server, owner) = one_instance(&name);
        let agent = tokio::spawn(async move {
            server.connect().await.unwrap();
            let mut request = [0u8; 5];
            server.read_exact(&mut request).await.unwrap();
            assert_eq!(request, [0, 0, 0, 1, kind::REQUEST_IDENTITIES]);
            // IDENTITIES_ANSWER, zero keys.
            server
                .write_all(&[0, 0, 0, 5, reply::IDENTITIES_ANSWER, 0, 0, 0, 0])
                .await
                .unwrap();
        });
        let mut upstream = dial_pipe(Path::new(&name), &[owner], ())
            .await
            .expect("an admitted server connects");
        upstream
            .write_all(&[0, 0, 0, 1, kind::REQUEST_IDENTITIES])
            .await
            .unwrap();
        let frame = crate::agent::read_frame(&mut upstream)
            .await
            .expect("the answer frames");
        assert_eq!(frame.kind(), reply::IDENTITIES_ANSWER);
        assert_eq!(frame.payload(), &[0, 0, 0, 0]);
        agent.await.unwrap();
    }

    /// P8-7a through the real pipe: a rig cannot serve as another account, so
    /// the dial is handed a set WITHOUT the rig's owner and the counting
    /// server stands in for the squatter. It must see the client come and go
    /// with ZERO bytes; the dial refuses `PermissionDenied`.
    #[tokio::test]
    async fn a_server_outside_the_set_counts_zero_frames() {
        let name = rig_name("squat");
        let (mut server, owner) = one_instance(&name);
        assert_ne!(
            owner,
            proxenos_ipc::LOCAL_SYSTEM_SID,
            "the rig is not SYSTEM"
        );
        let counted = tokio::spawn(async move {
            server.connect().await.unwrap();
            let mut seen = Vec::new();
            // EOF (or a broken pipe) once the refused client is dropped.
            let _ = server.read_to_end(&mut seen).await;
            seen.len()
        });
        let error = match dial_pipe(
            Path::new(&name),
            &[proxenos_ipc::LOCAL_SYSTEM_SID.to_owned()],
            (),
        )
        .await
        {
            Ok(_) => panic!("a server outside the set was admitted"),
            Err(error) => error,
        };
        assert_eq!(error.kind(), io::ErrorKind::PermissionDenied, "{error}");
        assert_eq!(
            counted.await.unwrap(),
            0,
            "no frame reaches a refused server"
        );
    }

    /// P8-7a against a GENUINELY foreign owner (clause 1, `M8.1`; operator,
    /// 2026-10-13): another local account (8.0's `proxenos-probe`, via
    /// `runas`) serves a pipe that grants this account read/write, and the
    /// PRODUCTION dial must refuse it at the owner check —
    /// `ServerRefusal::NotAdmitted` naming EXACTLY that account's SID (passed
    /// in, as the server script recorded it), not an open failure and not
    /// some other holder of the name. "Before a byte" follows from the
    /// refusal itself: `dial_pipe` returns `Err` and no handle escapes it, so
    /// nothing can be written. The server script's byte count is its own
    /// record, NOT evidence of that — this test never writes, so the count
    /// reads 0 whether or not the check refused. No rig can serve as another
    /// account, so this leg exists only live. Opt-in, run by hand on the seat:
    /// `PROXENOS_LIVE_WINDOWS_FOREIGN_PIPE=\\.\pipe\proxenos-8.1-foreign` and
    /// `PROXENOS_LIVE_WINDOWS_FOREIGN_OWNER=<the server's SID>`.
    #[tokio::test]
    async fn live_a_pipe_another_account_serves_is_refused_before_a_byte() {
        let Some(name) = std::env::var_os("PROXENOS_LIVE_WINDOWS_FOREIGN_PIPE") else {
            eprintln!(
                "DEFERRED[opt-in]: set PROXENOS_LIVE_WINDOWS_FOREIGN_PIPE to a pipe another \
                 account serves to run the gortyn/8.1 foreign-owner leg"
            );
            return;
        };
        let expected = std::env::var("PROXENOS_LIVE_WINDOWS_FOREIGN_OWNER").expect(
            "INSTRUMENT: PROXENOS_LIVE_WINDOWS_FOREIGN_OWNER names the server's SID; \
             without it any other holder of the pipe name would pass",
        );
        let own = proxenos_ipc::current_process_user_sid().expect("own SID");
        assert_ne!(
            expected, own,
            "INSTRUMENT: the server must be ANOTHER account"
        );
        assert_ne!(expected, proxenos_ipc::LOCAL_SYSTEM_SID);
        let error = match dial_pipe(Path::new(&name), production_admitted(), ()).await {
            Ok(_) => panic!("a pipe another account serves was admitted"),
            Err(error) => error,
        };
        println!("M8.1 foreign kind={:?} error={error}", error.kind());
        let Some(ServerRefusal::NotAdmitted { owner }) = error
            .get_ref()
            .and_then(|inner| inner.downcast_ref::<ServerRefusal>())
        else {
            panic!("refused by something other than the owner check (an open failure?): {error}");
        };
        println!("M8.1 foreign owner={owner} expected={expected} daemon_sid={own}");
        assert_eq!(
            *owner, expected,
            "the refused owner is the server the leg started"
        );
    }

    /// P8-10, the live probe (clause 1, `M8.1`): against the seat's REAL
    /// OpenSSH agent pipe, the startup line proxd prints, the owner the server
    /// check reads, and — per impersonation level — whether the phase-8 key is
    /// LISTED and whether it SIGNS (gortyn/8.0: listing reads the clear `pub`
    /// values; a DPAPI failure would show only at a sign). EVERY level is
    /// measured and printed before anything is judged (decision 4's
    /// measurement); then the production level must LIST, and must SIGN unless
    /// the leg declares `PROXENOS_LIVE_WINDOWS_AGENT_SIGN=measured` — the
    /// network-logon leg, where signing at the production level is the
    /// measured limitation (M8.1), so it is recorded rather than required. The
    /// mode is printed. Opt-in, run by hand on the seat:
    /// `PROXENOS_LIVE_WINDOWS_AGENT_PIPE=1` and
    /// `PROXENOS_LIVE_WINDOWS_AGENT_KEY=SHA256:…` (the key's fingerprint).
    #[tokio::test]
    async fn live_the_seats_agent_pipe_lists_and_signs_through_the_dial() {
        use proxenos_ssh_agent_broker::fingerprint::Fingerprint;
        use proxenos_ssh_agent_broker::generators::encode_sign_request;
        use proxenos_ssh_agent_broker::identities::parse_identities_answer;

        if std::env::var_os("PROXENOS_LIVE_WINDOWS_AGENT_PIPE").is_none() {
            eprintln!(
                "DEFERRED[opt-in]: set PROXENOS_LIVE_WINDOWS_AGENT_PIPE=1 and \
                 PROXENOS_LIVE_WINDOWS_AGENT_KEY=SHA256:… to run the gortyn/8.1 live \
                 probe of the seat's OpenSSH agent pipe"
            );
            return;
        }
        let want = std::env::var("PROXENOS_LIVE_WINDOWS_AGENT_KEY").expect(
            "INSTRUMENT: PROXENOS_LIVE_WINDOWS_AGENT_KEY names the key that must list and \
             sign; without it a listing proves nothing",
        );
        let path = Path::new(crate::config::WINDOWS_AGENT_PIPE);
        // Thread-local, so no global subscriber outlives the test (the
        // `no_source_installs_a_global_tracing_subscriber` guard); the
        // current-thread test runtime runs every await below on this thread.
        let _log = tracing::subscriber::set_default(
            tracing_subscriber::fmt()
                .with_writer(std::io::stdout)
                .finish(),
        );

        // The startup line, exactly as proxd prints it, then its verdict.
        crate::agent::report_upstream_probe(Some(path), "live probe (gortyn/8.1)").await;
        crate::agent::probe_upstream(path)
            .await
            .expect("the probe reaches the agent pipe");
        println!(
            "M8.1 daemon_sid={} admitted={:?}",
            proxenos_ipc::current_process_user_sid().expect("own SID"),
            production_admitted()
        );

        // The flags exactly as the dial passes them: the level OR'd with
        // SECURITY_SQOS_PRESENT (0x0010_0000), as `UPSTREAM_PIPE_QOS` is.
        const LEVELS: [(&str, u32); 3] = [
            ("SECURITY_ANONYMOUS", 0x0010_0000),
            ("SECURITY_IDENTIFICATION", 0x0011_0000),
            ("SECURITY_IMPERSONATION", 0x0012_0000),
        ];
        assert_eq!(
            LEVELS[0].1,
            proxenos_ipc::UPSTREAM_PIPE_QOS,
            "the production level"
        );
        let sign_required =
            std::env::var("PROXENOS_LIVE_WINDOWS_AGENT_SIGN").as_deref() != Ok("measured");
        // The waiver is for the NETWORK-logon leg only: prove this process is
        // one, so the mode cannot be set on another leg to hide a failed sign.
        // `whoami /groups /fo csv` prints one quoted row per group, e.g. (leg
        // A's raw log, 72261c0e):
        //   "NT AUTHORITY\NETWORK","Well-known group","S-1-5-2","Mandatory group, Enabled by default, Enabled group"
        // The SID column must be exactly S-1-5-2 and the group enabled (a
        // deny-only group is not one the token acts as).
        if !sign_required {
            let groups = std::process::Command::new("whoami")
                .args(["/groups", "/fo", "csv"])
                .output()
                .expect("INSTRUMENT: whoami /groups runs");
            let groups = String::from_utf8_lossy(&groups.stdout);
            let network = groups.lines().any(|row| {
                let fields: Vec<&str> = row.trim().trim_matches('"').split("\",\"").collect();
                fields.len() == 4
                    && fields[2] == "S-1-5-2"
                    && fields[3]
                        .split(", ")
                        .any(|attribute| attribute == "Enabled group")
                    && !fields[3].contains("Group used for deny only")
            });
            assert!(
                network,
                "INSTRUMENT: PROXENOS_LIVE_WINDOWS_AGENT_SIGN=measured is for a network \
                 logon only, and this token has no enabled NETWORK (S-1-5-2) group"
            );
        }
        println!(
            "M8.1 mode sign_at_production={}",
            if sign_required {
                "required"
            } else {
                "measured (network logon)"
            }
        );

        /// One level's outcome, every failure recorded rather than a panic,
        /// so a failing level never hides the next one's measurement.
        struct Measured {
            owner: String,
            listing: String,
            listed: bool,
            sign: String,
        }

        fn agent_reply(kind: u8) -> String {
            format!("reply_{kind}")
        }

        async fn measure(path: &Path, qos: u32, want: &str) -> Measured {
            let mut options = ClientOptions::new();
            options.security_qos_flags(qos);
            // Shared with the blocking pool, where `open_checked` reads it.
            let owner = Arc::new(std::sync::Mutex::new(String::from("-")));
            let seen = owner.clone();
            let path = path.to_owned();
            let opened = open_checked(
                move || options.open(&path),
                move |client: &tokio::net::windows::named_pipe::NamedPipeClient| {
                    let sid = proxenos_ipc::pipe_owner_sid(client.as_handle())?;
                    *seen.lock().unwrap() = sid.clone();
                    Ok(sid)
                },
                production_admitted(),
                UPSTREAM_PROBE_DEADLINE,
                BUSY_RETRY_PAUSE,
                (),
            )
            .await;
            let mut measured = Measured {
                owner: std::mem::take(&mut *owner.lock().unwrap()),
                listing: String::new(),
                listed: false,
                sign: "not_attempted".into(),
            };
            let client = match opened {
                Ok(client) => client,
                Err(error) => {
                    measured.listing = format!("open_error({error})");
                    return measured;
                }
            };
            let mut agent = Upstream::Pipe(client);
            if let Err(error) = agent
                .write_all(&[0, 0, 0, 1, kind::REQUEST_IDENTITIES])
                .await
            {
                measured.listing = format!("write_error({error})");
                return measured;
            }
            let blob = match crate::agent::read_frame(&mut agent).await {
                Ok(frame) if frame.kind() == reply::IDENTITIES_ANSWER => {
                    match parse_identities_answer(frame.payload()) {
                        Ok(keys) => {
                            measured.listing = format!(
                                "{} keys={}",
                                agent_reply(reply::IDENTITIES_ANSWER),
                                keys.len()
                            );
                            keys.iter()
                                .find(|key| Fingerprint::of_blob(key.blob).as_str() == want)
                                .map(|key| key.blob.to_vec())
                        }
                        Err(error) => {
                            measured.listing = format!("parse_error({error:?})");
                            None
                        }
                    }
                }
                Ok(frame) => {
                    measured.listing = agent_reply(frame.kind());
                    None
                }
                Err(error) => {
                    measured.listing = format!("read_error({error:?})");
                    None
                }
            };
            let Some(blob) = blob else {
                return measured;
            };
            measured.listed = true;
            let body = encode_sign_request(&blob, b"proxenos gortyn/8.1 live probe", 0).bytes;
            let mut request = u32::try_from(body.len() + 1)
                .unwrap()
                .to_be_bytes()
                .to_vec();
            request.push(kind::SIGN_REQUEST);
            request.extend_from_slice(&body);
            measured.sign = match agent.write_all(&request).await {
                Err(error) => format!("write_error({error})"),
                Ok(()) => match crate::agent::read_frame(&mut agent).await {
                    Ok(frame) if frame.kind() == reply::SIGN_RESPONSE => "signed".to_owned(),
                    Ok(frame) => agent_reply(frame.kind()),
                    Err(error) => format!("read_error({error:?})"),
                },
            };
            measured
        }

        let mut production = None;
        for (level, qos) in LEVELS {
            let measured = measure(path, qos, &want).await;
            println!(
                "M8.1 level={level} qos=0x{qos:06x} owner={} listing={} key_listed={} sign={}",
                measured.owner, measured.listing, measured.listed, measured.sign
            );
            if qos == proxenos_ipc::UPSTREAM_PIPE_QOS {
                production = Some((level, measured));
            }
        }
        // Judged only after every level printed.
        let (level, measured) = production.expect("the production level was measured");
        assert_eq!(
            measured.owner,
            proxenos_ipc::LOCAL_SYSTEM_SID,
            "{level}: the production dial reached the agent service's pipe"
        );
        assert!(
            measured.listed,
            "{level}: the key must list at the production level"
        );
        if sign_required {
            assert_eq!(
                measured.sign, "signed",
                "{level}: the key must sign at the production level"
            );
        } else {
            // A network logon: either outcome is a measurement — the agent's
            // own refusal (SSH_AGENT_FAILURE) or a signature — but never a
            // transport or framing failure in proxd's dial.
            assert!(
                measured.sign == "signed" || measured.sign == agent_reply(reply::FAILURE),
                "{level}: an unmeasured outcome, not the agent's answer: {}",
                measured.sign
            );
        }
    }
}

/// P8-9: the startup line renders the upstream like the operator typed it, per
/// kind — a socket path exactly as before, a pipe path with its backslashes
/// literal — and escapes everything else the same way on both.
#[test]
fn the_probe_line_renders_each_path_kind_table() {
    let long_socket = format!("/run/{}", "s".repeat(300));
    let cases: &[(&str, &str, &str)] = &[
        (
            "a socket path",
            "/run/user/501/agent.sock",
            "/run/user/501/agent.sock",
        ),
        (
            "a socket path's backslash stays escaped",
            "/tmp/a\\b",
            "/tmp/a\\\\b",
        ),
        (
            "a socket path's control byte",
            "/tmp/a\x1bb",
            "/tmp/a\\x1bb",
        ),
        (
            "the agent service's pipe",
            crate::config::WINDOWS_AGENT_PIPE,
            r"\\.\pipe\openssh-ssh-agent",
        ),
        (
            "the \\\\?\\ form",
            r"\\?\pipe\openssh-ssh-agent",
            r"\\?\pipe\openssh-ssh-agent",
        ),
        (
            "a pipe name's non-ASCII",
            "\\\\.\\pipe\\agént",
            "\\\\.\\pipe\\ag\\xc3\\xa9nt",
        ),
    ];
    for (case, path, expected) in cases {
        assert_eq!(
            crate::agent::upstream_path_for_log(Path::new(path)),
            *expected,
            "{case}"
        );
    }
    let rendered = crate::agent::upstream_path_for_log(Path::new(&long_socket));
    assert!(rendered.ends_with("...[truncated]"), "{rendered}");
    assert_eq!(rendered.len(), 256 + "...[truncated]".len());
}
