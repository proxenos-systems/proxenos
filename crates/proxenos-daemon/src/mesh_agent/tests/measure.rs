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
//! Both are opt-in. They spend real wall clock and one of them needs OpenSSH
//! on the host; the default gate must stay fast, and a measurement that
//! silently self-skipped into a pass would be worse than no measurement.

use super::*;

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
/// It is not the per-requester bound either. The per-peer TURN already holds
/// one requester seat to ONE in-flight request (P4-26 / decision 12), so a
/// single peer can never hold two permits.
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
         the per-peer turn holds each to one in-flight sign, so {} of the cap is reachable \
         today.\n",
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
/// absorb — and the census of distinct reasons it can reach.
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
/// 3. **The reason census.** The budget is per (peer, REASON), so a peer's
///    per-window ceiling is `reasons_reachable × events_per_window`. The
///    registered array is 41 strings, but a peer cannot reach all of them, and
///    using 41 would overstate the bound by an order of magnitude.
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
    let rig = Rig::new(EnforcePosture::On).await;
    rig.install(1, rig.binding(&[PEER]));
    let sink = Sink::ok();

    // (1) The event rate: a covered key in an uncovered namespace, refused by
    // the VERDICT — the most expensive refusal a peer can ask for, so this is
    // the conservative end of the rate.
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

    // (2) The chain's append rate, on the SAME store, with the same payload
    // shape the refusal path writes.
    let started = Instant::now();
    let mut appended = 0u64;
    while started.elapsed() < SAMPLE {
        rig.audit
            .append_or_log(proxenos_audit::build_event(
                AgentRequestPayload {
                    outcome: "refused".into(),
                    reason: "no_matching_grant".into(),
                    ..Default::default()
                },
                None,
                None,
                None,
                None,
            ))
            .await;
        appended += 1;
    }
    let append_rate = appended as f64 / started.elapsed().as_secs_f64();

    // (3) The census: every DISTINCT reason this peer reached, from a fresh
    // rig driven through the hostile shapes a named member can send.
    let census = reason_census().await;

    eprintln!("\n=== gortyn/4.2 OQ5 — the refusal-row budget ===");
    eprintln!("refusal EVENTS a named peer forces:  {event_rate:>10.0} /s");
    eprintln!("rows the audit chain absorbs:        {append_rate:>10.0} /s");
    eprintln!(
        "unbudgeted, one peer would write:    {:>10.0} rows/s (2 per verdict-denial event)",
        event_rate.min(append_rate) * 2.0
    );
    eprintln!(
        "\ndistinct reasons one named peer can reach: {}",
        census.len()
    );
    for reason in &census {
        eprintln!("  {reason}");
    }
    eprintln!(
        "\nbudget {AGENT_REFUSAL_EVENTS_PER_WINDOW} events / {AGENT_REFUSAL_WINDOW_SECS}s \
         per (peer, reason):"
    );
    let per_peer_day = census.len() as f64
        * f64::from(AGENT_REFUSAL_EVENTS_PER_WINDOW)
        * 2.0
        * (86400.0 / AGENT_REFUSAL_WINDOW_SECS as f64);
    eprintln!("  one peer, worst case:  {per_peer_day:>12.0} rows/day");
    eprintln!(
        "  nine members:          {:>12.0} rows/day",
        per_peer_day * 9.0
    );
    eprintln!(
        "  vs unbudgeted:         {:>12.0} rows/day\n",
        event_rate.min(append_rate) * 2.0 * 86400.0
    );

    assert!(
        event_rate > 1.0 && append_rate > 1.0,
        "INSTRUMENT: a rate at or below 1/s means nothing ran"
    );
}

/// Drive a named peer through every hostile shape it can send and collect the
/// DISTINCT reasons that reached the chain.
///
/// A fresh rig per shape: the budget would otherwise withhold the later ones,
/// and this is a census of what is REACHABLE, not of what one window admits.
async fn reason_census() -> Vec<String> {
    let mut reasons = std::collections::BTreeSet::new();
    let shapes: Vec<(&str, Vec<u8>)> = vec![
        (
            "uncovered key",
            sign_request(
                &TestKey::from_seed(KeyAlgorithm::Ed25519, [2; 32]),
                &sshsig("git"),
            ),
        ),
        (
            "uncovered namespace",
            sign_request(
                &TestKey::from_seed(KeyAlgorithm::Ed25519, [1; 32]),
                &sshsig("not-git"),
            ),
        ),
        (
            "uncovered user",
            userauth(
                &TestKey::from_seed(KeyAlgorithm::Ed25519, [1; 32]),
                None,
                "root",
            ),
        ),
        ("add identity", vec![17]),
        ("remove identity", vec![18]),
        ("lock", vec![22]),
        ("unknown type", vec![200]),
        ("malformed sign", vec![kind::SIGN_REQUEST, 0, 0]),
        ("identities", identities_request()),
    ];
    for (label, message) in shapes {
        let rig = Rig::new(EnforcePosture::On).await;
        rig.install(1, rig.binding(&[PEER]));
        let mut session = rig.accept(endpoint(2)).await;
        let outcome = session
            .request(endpoint(2), rig.snapshot(), message.into(), &Sink::ok())
            .await;
        for row in rig.rows().await {
            if row.outcome == "refused" {
                reasons.insert(row.reason);
            }
        }
        eprintln!("  census: {label:<22} -> {}", describe(&outcome));
    }
    // The open gate's own two, each on a fresh rig for the same reason.
    let rig = Rig::new(EnforcePosture::On).await;
    rig.install(1, rig.binding(&[PEER]));
    if let AgentOpenVerdict::Refused { reason } = rig.open(endpoint(9)).await {
        reasons.insert(reason);
    }
    if let AgentOpenVerdict::Refused { reason } = rig.open(endpoint(1)).await {
        reasons.insert(reason);
    }
    reasons.into_iter().collect()
}
