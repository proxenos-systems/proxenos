// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The two MEASUREMENTS the key-holding seat's bounds rest on (gortyn/4.2,
//! OPEN QUESTIONS 5 and 6).
//!
//! The rule these exist to satisfy: a bound gets a NUMBER only after something
//! was measured, and the number's recorded rationale must describe the process
//! it runs in — `future/0083` is this repo's own example of a constant whose
//! stated basis quietly stopped being true.
//!
//! Both throughput measurements are opt-in. They spend real wall clock and
//! one needs OpenSSH. The refusal-reason witnesses run in the default gate;
//! an opt-in leg reports its skip explicitly so it cannot masquerade as data.

use super::*;
use tokio::net::UnixStream;

/// How long each throughput leg runs. Long enough that the rate is not a
/// scheduling artifact, short enough to sit inside one refusal window.
const SAMPLE: Duration = Duration::from_secs(2);

use std::time::Duration;

// ---- OPEN QUESTION 6: the daemon-wide pending-sign cap ----

/// What `AGENT_PENDING_SIGN_LIMIT` is a bound ON, measured at the resource.
///
/// # What the cap is not
///
/// It is not a descriptor bound. Each STREAM carries its own upstream agent
/// connection (P4-22), dialed lazily and closed with the stream, so the
/// descriptors are bounded by accepted streams whether a sign is pending or
/// not. Taking a permit costs no socket.
///
/// It is not the per-requester bound either. The per-peer TURN holds one
/// requester seat to ONE request at `served()` and the upstream (P4-26 /
/// decision 12). It does not bound VERDICTS: a cancelled request's verdict
/// finishes detached, holding the permit it took (gortyn/4.6 review F-21), so
/// one peer's sign+FIN pairs can hold several permits at once — which is
/// exactly why they are counted against this cap.
///
/// # What it IS
///
/// The fleet's share of ONE resource the operator also uses: the upstream
/// agent, a single process behind a single socket. The LOCAL door takes no
/// permit from this semaphore, deliberately — the operator's own request must
/// not be refused because the fleet is busy — which means the only thing
/// standing between a fleet-wide sign burst and the operator's own `git push`
/// is how much of the upstream the fleet may occupy at once.
///
/// So the number is a FAIR-SHARE bound, and the measurement is: does the
/// upstream serialize, and what does one sign cost? Then N is chosen so that
/// the operator's worst-case wait behind a saturated fleet stays inside a
/// stated budget.
///
/// Opt-in (`PROXENOS_LIVE_AGENT_SIGN_MEASUREMENT=1`) and skipped without
/// OpenSSH: it drives a REAL `ssh-agent`, because the property being measured
/// — whether the upstream serializes — is a property of that process and a
/// fake would simply answer whatever it was written to answer.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn measure_the_upstream_agents_sign_latency_and_concurrency() {
    if std::env::var_os("PROXENOS_LIVE_AGENT_SIGN_MEASUREMENT").is_none() {
        eprintln!(
            "DEFERRED[opt-in]: set PROXENOS_LIVE_AGENT_SIGN_MEASUREMENT=1 to run the \
             gortyn/4.2 pending-sign-cap measurement (needs OpenSSH; ~10 s)"
        );
        return;
    }
    for tool in ["ssh-agent", "ssh-add", "ssh-keygen"] {
        if which(tool).is_none() {
            panic!(
                "INSTRUMENT: {tool} is not on PATH, so the upstream cannot be measured. \
                 A measurement that skipped here would read as a number."
            );
        }
    }

    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("upstream.sock");
    run(
        dir.path(),
        &socket,
        "ssh-keygen",
        &["-q", "-t", "ed25519", "-N", "", "-f", "key"],
    )
    .await;
    let mut agent = tokio::process::Command::new("ssh-agent")
        .arg("-D")
        .arg("-a")
        .arg(&socket)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    tokio::time::timeout(Duration::from_secs(5), async {
        while !socket.exists() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("INSTRUMENT: ssh-agent never bound its socket");
    run(dir.path(), &socket, "ssh-add", &["key"]).await;

    // The key blob, from the agent itself.
    let mut probe = UnixStream::connect(&socket).await.unwrap();
    probe
        .write_all(&encode_frame(kind::REQUEST_IDENTITIES, &[]).unwrap())
        .await
        .unwrap();
    let answer = read_frame(&mut probe).await.unwrap();
    let blob = parse_identities_answer(answer.payload()).unwrap()[0]
        .blob
        .to_vec();
    drop(probe);

    // (a) Sequential: what ONE sign costs, on its own connection each time —
    // the shape the seat actually produces, since each stream dials its own.
    let mut sequential = Vec::new();
    for _ in 0..50 {
        let started = Instant::now();
        one_sign(&socket, &blob, None).await;
        sequential.push(started.elapsed());
    }
    sequential.sort_unstable();
    let median = sequential[sequential.len() / 2];
    let p99 = sequential[sequential.len() * 99 / 100];

    // (b) Concurrent: does the upstream serialize? If wall(K) grows linearly
    // in K, it does, and the per-sign cost is the queue the operator joins.
    eprintln!("\n=== gortyn/4.2 OQ6 — the upstream agent under concurrency ===");
    eprintln!("sequential sign: median {median:?}, p99 {p99:?} (n=50)");
    eprintln!(
        "{:>4}  {:>12}  {:>12}  {:>10}",
        "K", "wall", "per sign", "signs/s"
    );
    let mut walls = Vec::new();
    for concurrency in [1usize, 2, 4, 8, 16, 32] {
        let started = Instant::now();
        let mut set = tokio::task::JoinSet::new();
        for _ in 0..concurrency {
            let socket = socket.clone();
            let blob = blob.clone();
            set.spawn(async move { one_sign(&socket, &blob, None).await });
        }
        while let Some(done) = set.join_next().await {
            done.unwrap();
        }
        let wall = started.elapsed();
        walls.push((concurrency, wall));
        eprintln!(
            "{concurrency:>4}  {:>12}  {:>12}  {:>10.0}",
            format!("{:.1?}", wall),
            format!("{:.1?}", wall / concurrency as u32),
            concurrency as f64 / wall.as_secs_f64(),
        );
    }

    // (c) The quantity the number is actually chosen from, MEASURED rather
    // than extrapolated: what the operator's OWN sign waits when the mesh is
    // already holding K signs at the upstream. The local door takes no permit
    // from this semaphore, so it never queues at the DAEMON — but it does
    // queue at the upstream, and that is the whole exposure.
    //
    // The instrument needs a queue to actually FORM, and the first version of
    // this leg did not produce one: an ed25519 sign costs ~0.4 ms, so the K
    // signs drained as fast as they were issued and the operator's wait was
    // flat in K — a result about the instrument, not the upstream. Two fixes.
    // The K requests are RSA-4096, a real key type this agent is an order of
    // magnitude slower at, and every one of them must have WRITTEN its request
    // before the operator's is issued. The operator's own sign stays ed25519:
    // the question is what a cheap local request waits behind an expensive
    // fleet, which is the realistic shape.
    run(
        dir.path(),
        &socket,
        "ssh-keygen",
        &["-q", "-t", "rsa", "-b", "4096", "-N", "", "-f", "slow"],
    )
    .await;
    run(dir.path(), &socket, "ssh-add", &["slow"]).await;
    let mut probe = UnixStream::connect(&socket).await.unwrap();
    probe
        .write_all(&encode_frame(kind::REQUEST_IDENTITIES, &[]).unwrap())
        .await
        .unwrap();
    let answer = read_frame(&mut probe).await.unwrap();
    let listed = parse_identities_answer(answer.payload()).unwrap();
    let slow = listed
        .iter()
        .map(|identity| identity.blob.to_vec())
        .find(|candidate| candidate != &blob)
        .expect("INSTRUMENT: the rsa key was not loaded");
    drop(probe);

    let mut rsa = Vec::new();
    for _ in 0..20 {
        let started = Instant::now();
        one_sign(&socket, &slow, None).await;
        rsa.push(started.elapsed());
    }
    rsa.sort_unstable();
    let rsa_median = rsa[rsa.len() / 2];
    eprintln!("\nrsa-4096 sign: median {rsa_median:?} (n=20) — the queue's unit");
    eprintln!("\nthe operator's own ed25519 sign, behind K rsa-4096 signs:");
    eprintln!(
        "{:>4}  {:>12}  {:>12}  {:>14}",
        "K", "operator", "K x rsa", "vs unloaded"
    );
    for cap in [1usize, 4, 8, 16, 32, 64] {
        let outstanding = Arc::new(tokio::sync::Semaphore::new(0));
        let mut set = tokio::task::JoinSet::new();
        for _ in 0..cap {
            let socket = socket.clone();
            let slow = slow.clone();
            let wrote = outstanding.clone();
            set.spawn(async move { one_sign(&socket, &slow, Some(wrote)).await });
        }
        // Every one of the K is on the wire before the operator arrives.
        let _ = tokio::time::timeout(
            Duration::from_secs(30),
            outstanding.acquire_many(u32::try_from(cap).unwrap()),
        )
        .await
        .expect("INSTRUMENT: the K signs never all reached the upstream");
        let started = Instant::now();
        one_sign(&socket, &blob, None).await;
        let operator = started.elapsed();
        while let Some(done) = set.join_next().await {
            done.unwrap();
        }
        eprintln!(
            "{cap:>4}  {:>12}  {:>12}  {:>14}",
            format!("{:.1?}", operator),
            format!("{:.1?}", rsa_median * u32::try_from(cap).unwrap()),
            format!("{:.1}x", operator.as_secs_f64() / median.as_secs_f64()),
        );
    }

    // (d) And the extrapolation the measured serialization licenses, for the
    // upstream this really bounds: a hardware-backed or prompting agent.
    eprintln!("\nextrapolated from the measured serialization, by upstream speed:");
    eprintln!("{:>14}  {:>12}  {:>12}", "per sign", "cap 16", "cap 64");
    for per_sign in [
        median,
        rsa_median,
        Duration::from_millis(100),
        Duration::from_secs(1),
    ] {
        eprintln!(
            "{:>14}  {:>12}  {:>12}",
            format!("{:.1?}", per_sign),
            format!("{:.1?}", per_sign * 16),
            format!("{:.1?}", per_sign * 64),
        );
    }

    eprintln!(
        "\nAGENT_PENDING_SIGN_LIMIT is {AGENT_PENDING_SIGN_LIMIT}; the fleet is 9 members and \
         the per-peer turn holds each to one sign at the upstream, so {} of the cap is reachable \
         by signs in flight there today.\n",
        AGENT_PENDING_SIGN_LIMIT.min(9)
    );

    agent.kill().await.ok();
    assert!(
        walls[0].1 < SAMPLE,
        "INSTRUMENT: a single sign took longer than the whole sample window"
    );
}

/// One sign on its own connection, as a stream of this seat would do it.
///
/// `wrote` is released once the request is ON THE WIRE, so a caller can tell
/// "issued" from "answered" — the queue legs above are only meaningful if
/// every request they count is genuinely outstanding at the upstream.
async fn one_sign(
    socket: &std::path::Path,
    blob: &[u8],
    wrote: Option<Arc<tokio::sync::Semaphore>>,
) {
    let mut stream = UnixStream::connect(socket).await.unwrap();
    let request = encode_frame(
        kind::SIGN_REQUEST,
        &encode_sign_request(blob, &[7u8; 32], 0).bytes,
    )
    .unwrap();
    stream.write_all(&request).await.unwrap();
    if let Some(wrote) = wrote {
        wrote.add_permits(1);
    }
    let frame = read_frame(&mut stream).await.unwrap();
    assert_eq!(frame.kind(), 14, "the upstream must actually SIGN");
}

fn which(tool: &str) -> Option<std::path::PathBuf> {
    std::env::var_os("PATH").and_then(|path| {
        std::env::split_paths(&path)
            .map(|dir| dir.join(tool))
            .find(|candidate| candidate.is_file())
    })
}

async fn run(dir: &std::path::Path, socket: &std::path::Path, program: &str, args: &[&str]) {
    let output = tokio::process::Command::new(program)
        .args(args)
        .current_dir(dir)
        .env("SSH_AUTH_SOCK", socket)
        .env("HOME", dir)
        .output()
        .await
        .unwrap();
    assert!(
        output.status.success(),
        "INSTRUMENT: {program} {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

// ---- OPEN QUESTION 5: the refusal-row budget's numbers ----

/// The rate a hostile NAMED peer can force, against the rate the chain can
/// absorb — and concrete samples of reachable refusal reasons.
///
/// The question decision 8 left open is "rows per tick a hostile named peer
/// can force on a rig, and what tick". Three things have to be measured to
/// answer it, because the bound is a product:
///
/// 1. **The event rate.** How fast the handler will refuse, which is the
///    ceiling on events a peer can generate. Measured with the budget IN
///    place, which is fine: the budget skips the append, not the refusal, so
///    this is the attacker's request ceiling either way.
/// 2. **The chain's append rate.** The refusal row lands on an append-only
///    hash chain with ONE process-wide writer, shared with every other
///    subsystem's rows. If (1) exceeds (2) the budget is an AVAILABILITY
///    control, not merely a disk-growth one — that is the finding that decides
///    how tight the number has to be.
/// 3. **Reachable reason witnesses**, not an exhaustive census. The full
///    registered vocabulary is the conservative per-peer multiplier; a sample
///    cannot prove other reasons unreachable.
///
/// Opt-in (`PROXENOS_LIVE_AGENT_BUDGET_MEASUREMENT=1`): it spends ~5 s.
#[tokio::test]
async fn measure_the_refusal_rate_a_hostile_peer_can_force() {
    if std::env::var_os("PROXENOS_LIVE_AGENT_BUDGET_MEASUREMENT").is_none() {
        eprintln!(
            "DEFERRED[opt-in]: set PROXENOS_LIVE_AGENT_BUDGET_MEASUREMENT=1 to run the \
             gortyn/4.2 refusal-budget measurement (~5 s)"
        );
        return;
    }
    // Match proxd's enabled INFO/WARN formatter and include its synchronous
    // write cost. A temporary file is an explicit sink, not a fleet logging
    // benchmark; retain its byte count so logging cannot silently disappear.
    let log = tempfile::NamedTempFile::new().unwrap();
    // Thread-local, never global: a second global install panics under a
    // shared-process runner (plain `cargo test`, `gate.sh`'s fallback), and a
    // global sink would count other tests' lines (gortyn/4.6 review F-51).
    let _subscriber = tracing::subscriber::set_default(
        tracing_subscriber::fmt()
            .with_env_filter(tracing_subscriber::EnvFilter::new("info"))
            .with_ansi(false)
            .with_writer(log.reopen().unwrap())
            .finish(),
    );
    let rig = Rig::new(EnforcePosture::On).await;
    rig.install(1, rig.binding(&[PEER]));
    let sink = Sink::ok();

    // (1) The event rate: a covered key in an uncovered namespace, refused by
    // the VERDICT. This is one measured attack path, not a universal ceiling
    // on all request shapes, devices or logging configurations.
    let mut session = rig.accept(endpoint(2)).await;
    let started = Instant::now();
    let mut events = 0u64;
    while started.elapsed() < SAMPLE {
        let _ = session
            .request(
                endpoint(2),
                rig.snapshot(),
                sign_request(&rig.key, &sshsig("not-git")).into(),
                &sink,
            )
            .await;
        events += 1;
    }
    let event_rate = events as f64 / started.elapsed().as_secs_f64();
    let logged = std::fs::read_to_string(log.path()).unwrap();
    assert_eq!(
        logged.matches("agent tenant refused a request").count() as u64,
        events,
        "the measured verdict path must actually emit every unconditional WARN"
    );
    let log_bytes = logged.len();

    // (2) Append the actual populated denial pair from this run, including
    // its requester, key and context, rather than an unrealistically sparse row.
    let denial = rig.denials().await.into_iter().next().unwrap();
    let request = rig.rows().await.into_iter().next().unwrap();
    let started = Instant::now();
    let mut appended = 0u64;
    while started.elapsed() < SAMPLE {
        rig.audit
            .append_or_log(proxenos_audit::build_event(
                denial.clone(),
                None,
                None,
                None,
                None,
            ))
            .await;
        rig.audit
            .append_or_log(proxenos_audit::build_event(
                request.clone(),
                None,
                None,
                None,
                None,
            ))
            .await;
        appended += 2;
    }
    let append_rate = appended as f64 / started.elapsed().as_secs_f64();

    let samples = reason_samples().await;
    let reason_bound = proxenos_audit::AGENT_REQUEST_REASONS.len();
    eprintln!("\n=== gortyn/4.2 OQ5 — security-review correction ===");
    eprintln!("measured verdict-denial events: {event_rate:.0} /s");
    eprintln!("unconditional WARNs: {events}; log bytes: {log_bytes}");
    eprintln!("populated audit-pair rows: {append_rate:.0} /s");
    eprintln!(
        "witnessed named-peer reasons (sample, not a bound): {}",
        samples.len()
    );
    for reason in &samples {
        eprintln!("  {reason}");
    }
    eprintln!("conservative registered-reason bound: {reason_bound}");
    let per_peer_day = reason_bound as f64
        * f64::from(AGENT_REFUSAL_EVENTS_PER_WINDOW)
        * 2.0
        * (86400.0 / AGENT_REFUSAL_WINDOW_SECS as f64);
    let fleet_day = per_peer_day * 9.0;
    eprintln!(
        "budgeted-refusal rows/day, per peer: {per_peer_day:.0}; nine members: {fleet_day:.0}"
    );
    eprintln!(
        "conservative fleet rows/s: {:.2}; capacity margin: {:.1}x",
        fleet_day / 86400.0,
        append_rate / (fleet_day / 86400.0)
    );
    eprintln!(
        "at assumed 300 B/row: {:.0} bytes/day (budgeted refusals only)",
        fleet_day * 300.0
    );
    eprintln!(
        "unbudgeted demand on measured path: {:.0} rows/s; standalone capacity: {append_rate:.0} rows/s",
        event_rate * 2.0
    );

    assert!(
        event_rate > 1.0 && append_rate > 1.0,
        "INSTRUMENT: a rate at or below 1/s means nothing ran"
    );
}

/// Concrete named-remote-peer traces, including stateful extension failures.
/// These are witnesses, not proof that the remaining registered reasons are
/// unreachable. Every session uses the same authenticated remote endpoint.
async fn reason_samples() -> Vec<String> {
    let key = TestKey::from_seed(KeyAlgorithm::Ed25519, [1; 32]);
    let other = TestKey::from_seed(KeyAlgorithm::Ed25519, [2; 32]);
    let host = TestKey::from_seed(KeyAlgorithm::Ed25519, [3; 32]);
    let mut extension = Writer::new();
    extension.put_string(b"unsupported@test");
    let mut unsupported = vec![kind::EXTENSION];
    unsupported.extend_from_slice(&extension.into_bytes());
    let mut malformed_bind = Writer::new();
    malformed_bind.put_string(b"session-bind@openssh.com");
    let mut malformed_bind_message = vec![kind::EXTENSION];
    malformed_bind_message.extend_from_slice(&malformed_bind.into_bytes());
    let mut different_session = vec![kind::EXTENSION];
    different_session.extend_from_slice(
        &encode_session_bind(&host.public_blob(), &[9; 32], &host.sign(&[9; 32]), 0).bytes,
    );
    let mut empty_session = vec![kind::EXTENSION];
    empty_session.extend_from_slice(
        &encode_session_bind(&host.public_blob(), &[], &host.sign(&[]), 0).bytes,
    );
    let mut invalid_signature = vec![kind::EXTENSION];
    invalid_signature.extend_from_slice(
        &encode_session_bind(&host.public_blob(), &[8; 32], &other.sign(&[8; 32]), 0).bytes,
    );
    let shapes = vec![
        (
            "uncovered key",
            vec![sign_request(&other, &sshsig("git"))],
            vec![Some("key_not_covered")],
        ),
        (
            "uncovered namespace",
            vec![sign_request(&key, &sshsig("not-git"))],
            vec![Some("no_matching_grant")],
        ),
        (
            "uncovered user",
            vec![sign_request(&key, &userauth(&key, Some(&host), "root"))],
            vec![Some("no_matching_grant")],
        ),
        ("add identity", vec![vec![17]], vec![Some("forbidden_type")]),
        (
            "remove identity",
            vec![vec![18]],
            vec![Some("forbidden_type")],
        ),
        ("lock", vec![vec![22]], vec![Some("forbidden_type")]),
        ("unknown type", vec![vec![200]], vec![Some("unknown_type")]),
        (
            "malformed sign",
            vec![vec![kind::SIGN_REQUEST, 0, 0]],
            vec![Some("malformed")],
        ),
        ("identities", vec![identities_request()], vec![None]),
        (
            "unsupported extension",
            vec![unsupported],
            vec![Some("unsupported_extension")],
        ),
        (
            "malformed bind",
            vec![malformed_bind_message],
            vec![Some("bind_malformed")],
        ),
        (
            "forwarding then tainted",
            vec![forwarding_bind(&host), identities_request()],
            vec![Some("bind_forwarding"), Some("tainted")],
        ),
        (
            "bound non-userauth",
            vec![bind_message(&host), sign_request(&key, &sshsig("git"))],
            vec![None, Some("bound_connection_non_userauth")],
        ),
        (
            "second bind",
            vec![bind_message(&host), bind_message(&host)],
            vec![None, Some("already_bound")],
        ),
        (
            "session mismatch",
            vec![
                different_session,
                sign_request(&key, &userauth(&key, Some(&host), "git")),
            ],
            vec![None, Some("bind_session_mismatch")],
        ),
        (
            "destination disagreement",
            vec![
                bind_message(&host),
                sign_request(&key, &userauth(&key, Some(&other), "git")),
            ],
            vec![None, Some("destination_disagreement")],
        ),
        (
            "empty session",
            vec![empty_session],
            vec![Some("bind_session_id_empty")],
        ),
        (
            "invalid bind signature",
            vec![invalid_signature],
            vec![Some("bind_signature_invalid")],
        ),
    ];
    let mut reasons = std::collections::BTreeSet::new();
    for (label, messages, expected) in shapes {
        let rig = Rig::new(EnforcePosture::On).await;
        rig.install(1, rig.binding(&[PEER]));
        let mut session = rig.accept(endpoint(2)).await;
        for (message, expected) in messages.into_iter().zip(expected) {
            let outcome = session
                .request(endpoint(2), rig.snapshot(), message.into(), &Sink::ok())
                .await;
            let reason = match &outcome {
                AgentOutcome::Reply(_) => None,
                AgentOutcome::Refused { reason } | AgentOutcome::RefusedThenEnd { reason } => {
                    Some(reason.as_str())
                }
                AgentOutcome::End => panic!("{label}: unexpected stream end"),
            };
            assert_eq!(reason, expected, "{label} must exercise its stated path");
        }
        for row in rig.rows().await {
            if row.outcome == "refused" {
                assert!(proxenos_audit::AGENT_REQUEST_REASONS.contains(&row.reason.as_str()));
                reasons.insert(row.reason);
            }
        }
    }
    reasons.into_iter().collect()
}

#[tokio::test]
async fn reason_samples_include_extension_and_stateful_bind_refusals() {
    let reasons = reason_samples().await;
    for reason in [
        "unsupported_extension",
        "bind_forwarding",
        "tainted",
        "bind_session_mismatch",
    ] {
        assert!(
            reasons.iter().any(|seen| seen == reason),
            "the named-peer witnesses omitted reachable reason {reason}"
        );
    }
    assert!(
        !reasons
            .iter()
            .any(|reason| reason == "self_dial" || reason == "peer_not_member"),
        "an authenticated named remote peer's sample must not count synthetic self/nonmember opens"
    );
}

// ---- The security review's Q3: what the upstream agent will actually hold ----

/// How many concurrent connections a REAL `ssh-agent` serves before it refuses.
///
/// # Why this needs a number
///
/// Each accepted stream carries its OWN upstream connection (P4-22), and the
/// mesh layer admits `AGENT_PEER_STREAM_LIMIT` = 64 streams per peer. At the
/// fleet's nine members that is **576 potential concurrent upstream
/// connections** against a single `ssh-agent` process — and nothing in this
/// seat bounds them. `AGENT_PENDING_SIGN_LIMIT` bounds pending SIGNS, not
/// sockets: an idle stream holds its connection open without ever taking a
/// sign permit.
///
/// If the agent's ceiling is below 576 then some number of members can exhaust
/// it, and the failure lands on the OPERATOR — their own `git push` gets a
/// dead agent socket. That is a denial of service on precisely the thing this
/// tenant exists to protect, so the bound cannot stay unmeasured. It is the
/// same defect class as OQ5 and OQ6: a resource bound asserted rather than
/// measured.
///
/// Opt-in (`PROXENOS_LIVE_AGENT_FD_MEASUREMENT=1`); needs OpenSSH.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn measure_the_upstream_agents_concurrent_connection_ceiling() {
    if std::env::var_os("PROXENOS_LIVE_AGENT_FD_MEASUREMENT").is_none() {
        eprintln!(
            "DEFERRED[opt-in]: set PROXENOS_LIVE_AGENT_FD_MEASUREMENT=1 to run the \
             gortyn/4.2 upstream-connection-ceiling measurement (needs OpenSSH)"
        );
        return;
    }
    for tool in ["ssh-agent", "ssh-add", "ssh-keygen"] {
        assert!(
            which(tool).is_some(),
            "INSTRUMENT: {tool} is not on PATH, so the ceiling cannot be measured"
        );
    }

    /// Past 9 members x 64 streams, so the fleet's worst case is inside the
    /// range rather than at its edge.
    const PROBE_TO: usize = 700;

    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("upstream.sock");
    run(
        dir.path(),
        &socket,
        "ssh-keygen",
        &["-q", "-t", "ed25519", "-N", "", "-f", "key"],
    )
    .await;
    let mut agent = tokio::process::Command::new("ssh-agent")
        .arg("-D")
        .arg("-a")
        .arg(&socket)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    tokio::time::timeout(Duration::from_secs(5), async {
        while !socket.exists() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("INSTRUMENT: ssh-agent never bound its socket");
    run(dir.path(), &socket, "ssh-add", &["key"]).await;

    // Hold every connection OPEN, and prove each one is live by completing an
    // identities round trip on it. A connect that succeeds but is never served
    // would overstate the ceiling.
    let mut held: Vec<UnixStream> = Vec::new();
    let mut failure = None;
    for n in 1..=PROBE_TO {
        let mut stream = match UnixStream::connect(&socket).await {
            Ok(stream) => stream,
            Err(error) => {
                failure = Some(format!("connect failed at {n}: {error}"));
                break;
            }
        };
        if stream
            .write_all(&encode_frame(kind::REQUEST_IDENTITIES, &[]).unwrap())
            .await
            .is_err()
        {
            failure = Some(format!("write failed at {n}"));
            break;
        }
        match tokio::time::timeout(Duration::from_secs(5), read_frame(&mut stream)).await {
            Ok(Ok(frame)) if frame.kind() == 12 => held.push(stream),
            Ok(Ok(frame)) => {
                failure = Some(format!("unexpected reply {} at {n}", frame.kind()));
                break;
            }
            Ok(Err(_)) => {
                failure = Some(format!("the agent closed the connection at {n}"));
                break;
            }
            Err(_) => {
                failure = Some(format!("the agent stopped answering at {n}"));
                break;
            }
        }
    }

    eprintln!("\n=== gortyn/4.2 security-review Q3 — the upstream's connection ceiling ===");
    eprintln!("concurrent connections served:  {}", held.len());
    eprintln!(
        "outcome:                        {}",
        failure
            .clone()
            .unwrap_or_else(|| format!("no ceiling found below {PROBE_TO}"))
    );
    eprintln!(
        "the fleet's worst case:         {} (9 members x AGENT_PEER_STREAM_LIMIT {})",
        9 * proxenos_mesh::AGENT_PEER_STREAM_LIMIT,
        proxenos_mesh::AGENT_PEER_STREAM_LIMIT,
    );
    eprintln!(
        "verdict:                        {}\n",
        if held.len() >= 9 * proxenos_mesh::AGENT_PEER_STREAM_LIMIT as usize {
            "the agent outlasts the fleet's worst case; no seat-side cap is needed for IT"
        } else {
            "THE FLEET CAN EXHAUST THE OPERATOR'S AGENT — a seat-side bound is required"
        }
    );

    agent.kill().await.ok();
    drop(held);

    // The leg that makes the first one mean something. The agent above
    // inherited THIS PROCESS's descriptor limit, which is high; an operator's
    // agent is launched by launchd (or a login shell) with whatever limit that
    // gives it. So the first leg does not answer "is the operator safe" — it
    // answers "does ssh-agent impose a cap of its own", and the answer is no.
    // Run it again under a DELIBERATELY low limit to find what actually
    // governs the ceiling.
    const CONSTRAINED: usize = 128;
    let socket = dir.path().join("constrained.sock");
    let mut agent = tokio::process::Command::new("sh")
        .arg("-c")
        .arg(format!(
            "ulimit -n {CONSTRAINED}; exec ssh-agent -D -a {}",
            socket.display()
        ))
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    tokio::time::timeout(Duration::from_secs(5), async {
        while !socket.exists() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("INSTRUMENT: the constrained ssh-agent never bound its socket");

    let mut held: Vec<UnixStream> = Vec::new();
    for _ in 0..PROBE_TO {
        let Ok(mut stream) = UnixStream::connect(&socket).await else {
            break;
        };
        if stream
            .write_all(&encode_frame(kind::REQUEST_IDENTITIES, &[]).unwrap())
            .await
            .is_err()
        {
            break;
        }
        match tokio::time::timeout(Duration::from_secs(5), read_frame(&mut stream)).await {
            Ok(Ok(frame)) if frame.kind() == 12 => held.push(stream),
            _ => break,
        }
    }
    eprintln!(
        "under a {CONSTRAINED}-descriptor limit the SAME agent served: {}",
        held.len()
    );
    eprintln!(
        "=> the ceiling is the agent's RLIMIT_NOFILE, not a cap of its own. The fleet's \n\
         worst case of {} exhausts any agent whose limit is below it.\n",
        9 * proxenos_mesh::AGENT_PEER_STREAM_LIMIT
    );
    agent.kill().await.ok();

    assert!(
        held.len() < PROBE_TO,
        "INSTRUMENT: the constrained agent was not actually constrained, so this \
         leg proves nothing about what governs the ceiling"
    );
}
