// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! Milestone 4.9 LIVE end-to-end test (Linux half): the lifecycle and the
//! security scenarios of a sandbox through the host-facing IPC RPCs, against a
//! real `proxd` subprocess that starts a REAL Firecracker micro-VM.
//!
//! This complements the hermetic `sandbox_e2e.rs` (capability / error /
//! ownership wiring with no live sandbox) and the backend's own live tests
//! (`proxenos-sandbox/tests/integration/firecracker.rs`), which bypass the IPC /
//! dispatch / capability wire. The macOS twin is `sandbox_live_e2e_macos.rs`; what
//! only this tier has, and a credential's way into the guest, is in
//! `sandbox_live_e2e_firecracker.rs`.
//!
//! A host without the tier (KVM, the firecracker binary, an embedded guest)
//! answers a create `unavailable`, which skips, or fails where the tier is
//! required (`common::defer_firecracker_tier`).

#![cfg(target_os = "linux")]

use crate::common::*;
use anyhow::{Context, Result, anyhow};
use prost::Message;
use proxenos_audit::{AuditLog, AuditQuery};
use proxenos_proto::audit as audit_proto;
use proxenos_proto::ipc as proto;
use proxenos_proto::sandbox as sbx;
use std::time::Duration;
use tempfile::TempDir;

/// wall-clock (AC5): a 3s-wall-time sandbox terminates with
/// `WallClockExceeded`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_wall_clock_terminates() -> Result<()> {
    let _serial = serial_guard().await;
    let mut d = LiveDaemon::spawn().await?;
    let lifecycle = open_owner_lifecycle(&mut d).await?;
    let mut limits = minimal_limits();
    limits.wall_time_ms = 3_000;
    let Some((sandbox_id, _exec_cap)) = create_live(
        &mut d,
        &lifecycle,
        vec![daemon_socket_mount()],
        vec![],
        limits,
        "live-wall",
        "live_wall_clock_terminates",
    )
    .await?
    else {
        return Ok(());
    };

    ending_vms_on_failure(&mut d, async |d: &mut LiveDaemon| {
        // Poll for wall-clock termination rather than a fixed 7s sleep: return as soon
        // as the supervisor terminates the sandbox (a few seconds past its 3s wall-time
        // limit). A generous bound still FAILS with a clear message if termination
        // never fires — a broken wall-clock arm must surface as a failure, never a hang
        // or a silent pass.
        let deadline = std::time::Instant::now() + Duration::from_secs(20);
        let summary = loop {
            let s = sandbox_get(d, &sandbox_id).await?;
            if !s.terminated_at.is_empty() {
                break s;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "sandbox not terminated within 20s of its 3s wall-clock limit \
                 (wall-clock termination appears broken); last summary: {s:?}"
            );
            tokio::time::sleep(Duration::from_millis(200)).await;
        };
        assert_eq!(
            summary.termination_reason, "wall_clock_exceeded",
            "expected wall_clock_exceeded; got {:?}",
            summary.termination_reason
        );
        Ok(())
    })
    .await?;
    Ok(())
}

// =============================================================================
// Test C — live multi-user isolation (ownership opacity against a real
// sandbox). A second live IPC identity isn't obtainable from one test
// process (auth is SO_PEERCRED uid -> user), so we reassign a live sandbox's
// owner to a side-channel-seeded user B and assert A can no longer see it.
// =============================================================================

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_multi_user_isolation() -> Result<()> {
    let _serial = serial_guard().await;
    let mut d = LiveDaemon::spawn().await?;
    let lifecycle = open_owner_lifecycle(&mut d).await?;
    let Some((sandbox_id, _exec_cap)) = create_live(
        &mut d,
        &lifecycle,
        vec![daemon_socket_mount()],
        vec![],
        minimal_limits(),
        "live-iso",
        "live_multi_user_isolation",
    )
    .await?
    else {
        return Ok(());
    };

    ending_vms_on_failure(&mut d, async |d: &mut LiveDaemon| {
        // Sanity: A (the owner) sees its own live sandbox.
        let summary = sandbox_get(d, &sandbox_id).await?;
        assert_eq!(summary.id, sandbox_id);

        // Side-channel: seed user B and reassign the live sandbox's owner to B.
        let pool = open_side_pool(d.state_dir.path()).await?;
        let user_b = seed_user_b(&pool).await?;

        let hidden: Result<()> = async {
            reassign_owner(&pool, &sandbox_id, &user_b).await?;

            // A can no longer see B's sandbox: get -> not_found, list excludes it.
            let id = d.req_id();
            let body = round_trip(
                &mut d.conn,
                id,
                proto::client_frame::Body::SandboxGet(proto::SandboxGetRequest {
                    sandbox_id: sandbox_id.clone(),
                }),
            )
            .await?;
            match body {
                proto::server_frame::Body::Error(e) => {
                    anyhow::ensure!(
                        e.code == "not_found",
                        "A must not see B's sandbox; got {e:?}"
                    )
                }
                other => return Err(anyhow!("expected not_found, got {other:?}")),
            }
            let lid = d.req_id();
            let list_body = round_trip(
                &mut d.conn,
                lid,
                proto::client_frame::Body::SandboxList(proto::SandboxListRequest {
                    include_terminated: true,
                }),
            )
            .await?;
            let listed = expect_ok(list_body, |b| match b {
                proto::server_frame::Body::SandboxList(r) => Some(r),
                _ => None,
            })?;
            anyhow::ensure!(
                !listed.sandboxes.iter().any(|s| s.id == sandbox_id),
                "A's list leaked B's sandbox"
            );
            Ok(())
        }
        .await;

        // Back to A first, whatever was seen: only the owner can destroy it.
        reassign_owner(&pool, &sandbox_id, &summary.owner_user).await?;
        pool.close().await;
        hidden?;
        sandbox_destroy(d, &sandbox_id, &lifecycle).await
    })
    .await
}

// =============================================================================
// Test H — v1.0/3.4–3.7: DnsAllowList egress, BOTH paths proven live.
//
// The in-guest relay reaches the daemon's egress proxy, and the proxy enforces
// policy. Two tests drive a real `curl` through `HTTPS_PROXY` and assert the
// audit log:
//   * `..._denies`: an OUT-of-policy destination -> `destination_not_in_policy`
//     (the policy gate rejects on the CONNECT host:port, before any DNS).
//   * `..._allows` (v1.0/3.7): an IN-policy destination -> the per-connection
//     capability re-check PASSES (create now registers the threaded
//     `NetworkPolicy` capability, not the `SandboxLifecycle` grant), the proxy
//     splices the tunnel, and `network.connection_allowed` (authorized by the
//     issued cap) + `network.connection_closed` (bytes crossed) land.
// =============================================================================

/// A `curl` exec that routes through the in-guest egress relay. `HTTPS_PROXY`
/// is set explicitly on the exec env (don't rely on the init's inherited
/// proxy env); curl then issues `CONNECT <host>:<port>` to the relay
/// (`127.0.0.2:3128`), which the daemon proxy parses + policy-checks.
///
/// `-k` (insecure): the guest image ships `curl` without a CA bundle (and the
/// allow-path echo upstream isn't a real TLS server anyway), so `-k` skips CA
/// loading and lets curl reach the handshake and push its ClientHello through
/// the tunnel. The allow-path proof is the bytes crossing + the `network.*`
/// audits, never a completed HTTPS request or curl's exit code.
fn curl_via_proxy(url: &str) -> sbx::ExecCommandProto {
    sbx::ExecCommandProto {
        argv: vec![
            "/usr/bin/curl".into(),
            "-sS".into(),
            "-k".into(),
            // Override the spec-injected NO_PROXY (v1.0/7.4): this fixture
            // deliberately proxies a loopback URL (the allowed destination
            // is a HOST-side echo server the daemon dials), which production
            // guests never do — real loopback targets bypass the relay.
            "--noproxy".into(),
            String::new(),
            "--max-time".into(),
            "10".into(),
            url.into(),
        ],
        env: vec![sbx::EnvEntryProto {
            name: "HTTPS_PROXY".into(),
            value: Some(sbx::EnvValueProto {
                value: Some(sbx::env_value_proto::Value::Literal(
                    "http://127.0.0.2:3128".into(),
                )),
            }),
        }],
        cwd: String::new(),
        stdin: vec![],
        has_stdin: false,
        capture_stdout: true,
        capture_stderr: true,
        wall_time_ms: 20_000,
    }
}

/// The spec of a `DnsAllowList` sandbox with this policy.
fn egress_spec(
    policy: proxenos_proto::capabilities::NetworkPolicyProto,
    mounts: Vec<sbx::MountProto>,
    name_hint: &str,
) -> sbx::SandboxSpecProto {
    sbx::SandboxSpecProto {
        kind_requested: sbx::SandboxKindRequestProto::SandboxKindRequestNativeVm as i32,
        limits: Some(minimal_limits()),
        mounts,
        networking: sbx::NetworkingModeProto::NetworkingModeDnsAllowList as i32,
        label: format!("live-e2e {name_hint}"),
        name_hint: name_hint.into(),
        policy: Some(policy),
        ..Default::default()
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_dns_allow_list_egress_denies() -> Result<()> {
    let _serial = serial_guard().await;

    let mut d = LiveDaemon::spawn().await?;
    let lifecycle_cap = open_owner_lifecycle(&mut d).await?;

    // Policy: allow `example.com:443` (HTTPS) only. v1.0/3.7: a
    // DnsAllowList sandbox now REQUIRES a matching `NetworkPolicy`
    // capability — the create-time gate enforces `requested ⊆ grant` —
    // so mint one from the same policy the spec embeds.
    let (policy, policy_proto) = https_policy("example.com", 443);
    let np_cap = issue_network_policy(&mut d, policy, "live-egress-deny-np").await?;
    let spec = egress_spec(policy_proto, vec![daemon_socket_mount()], "live-egress");
    let Some((sandbox_id, exec_cap)) = create_live_spec(
        &mut d,
        &lifecycle_cap,
        &np_cap,
        &spec,
        "live_dns_allow_list_egress_denies",
    )
    .await?
    else {
        return Ok(());
    };
    ending_vms_on_failure(&mut d, async |d: &mut LiveDaemon| {
        // OUT-of-policy destination -> denied at the policy gate. `.invalid`
        // never resolves, but the proxy denies on the CONNECT host:port string
        // BEFORE any DNS, so the result is deterministic. (The IN-policy ALLOW
        // path is proven live by `live_dns_allow_list_egress_allows`.)
        let out = sandbox_exec_when_ready(
            d,
            &sandbox_id,
            &curl_via_proxy("https://blocked.invalid/"),
            &exec_cap,
        )
        .await?;
        eprintln!(
            "out-of-policy curl: exit={} stderr={}",
            out.exit_code,
            String::from_utf8_lossy(&out.stderr)
        );

        sandbox_destroy(d, &sandbox_id, &lifecycle_cap).await
    })
    .await?;

    // ---- Shutdown + audit asserts -------------------------------------------
    let (store, audit) = d.shutdown_and_open_audit().await?;
    assert!(
        audit.verify_chain(false).await?.valid,
        "audit chain invalid"
    );

    // All `network.connection_denied` reasons attributed to this sandbox.
    let reasons: Vec<String> = audit
        .query(AuditQuery::default())
        .await?
        .into_iter()
        .filter(|e| e.event_kind == "network.connection_denied")
        .filter(|e| e.actor_sandbox.as_ref().map(|s| s.0.to_string()) == Some(sandbox_id.clone()))
        .filter_map(|e| audit_proto::NetworkConnectionDeniedPayload::decode(&e.payload[..]).ok())
        .map(|p| p.denial_reason)
        .collect();

    assert!(
        reasons.iter().any(|r| r == "destination_not_in_policy"),
        "expected a network.connection_denied/destination_not_in_policy for the \
         out-of-policy CONNECT (proves the egress socket is connectable in-guest \
         and the policy gate denies); reasons seen: {reasons:?}"
    );

    // v1.0/3.8: the denial is also mirrored into network_connections — a
    // terminal `denied` row (no close) carrying the policy reason.
    let conn_rows = network_connection_rows(store.pool(), &sandbox_id).await?;
    assert!(
        conn_rows.iter().any(|(decision, reason, _up, closed)| {
            decision == "denied"
                && reason.as_deref() == Some("destination_not_in_policy")
                && !*closed
        }),
        "expected a denied network_connections row (destination_not_in_policy, no close); \
         rows: {conn_rows:?}"
    );

    store.close().await;
    Ok(())
}

/// v1.0/3.7: the egress ALLOW path, live. A `DnsAllowList` sandbox holding a
/// real `NetworkPolicy` capability reaches an in-policy destination — the
/// per-connection capability re-check passes, the proxy opens the tunnel, and
/// bytes flow. The destination is a host-side echo server: the daemon proxy
/// `connect`s to it host-side (the guest has no network device), so the test
/// is deterministic and needs no internet. curl's TLS handshake against the
/// non-TLS echo fails — we assert the AUDITS, not curl's exit:
/// `network.connection_allowed` (authorized by the issued np cap) and
/// `network.connection_closed` with bytes that crossed the tunnel. That allow
/// audit is unreachable under the pre-3.7 fail-closed code.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_dns_allow_list_egress_allows() -> Result<()> {
    let _serial = serial_guard().await;

    // Host-side echo server: the in-policy destination the proxy connects to.
    // future/0158: the egress proxy refuses a loopback upstream, so the
    // echo listens on this host's own non-loopback address and the policy
    // opts in to private addresses.
    let Some(lan) = primary_dialable_ipv4() else {
        require_live_sandbox(
            "live_dns_allow_list_egress_allows",
            "this host has no non-loopback IPv4 the egress proxy would dial (none, or link-local or 0/8 only)",
        );
        eprintln!(
            "skipping live_dns_allow_list_egress_allows: this host has no non-loopback IPv4 the egress proxy would dial (none, or link-local or 0/8 only)"
        );
        return Ok(());
    };
    let echo_port = spawn_echo_server(lan).await;

    let mut d = LiveDaemon::spawn().await?;
    let lifecycle_cap = open_owner_lifecycle(&mut d).await?;

    // Policy + matching capability: allow only the echo server
    // (<lan>:<echo_port>, HTTPS/CONNECT).
    let (policy, policy_proto) = lan_https_policy(&lan.to_string(), echo_port);
    let np_cap = issue_network_policy(&mut d, policy, "live-egress-allow-np").await?;
    let spec = egress_spec(
        policy_proto,
        vec![daemon_socket_mount()],
        "live-egress-allow",
    );
    let Some((sandbox_id, exec_cap)) = create_live_spec(
        &mut d,
        &lifecycle_cap,
        &np_cap,
        &spec,
        "live_dns_allow_list_egress_allows",
    )
    .await?
    else {
        return Ok(());
    };
    ending_vms_on_failure(&mut d, async |d: &mut LiveDaemon| {
        // In-policy CONNECT to the echo server. curl's TLS handshake fails
        // against a non-TLS echo (non-zero exit, ignored) — the point is that
        // the tunnel OPENS and bytes cross it.
        let inn = sandbox_exec_when_ready(
            d,
            &sandbox_id,
            &curl_via_proxy(&format!("https://{lan}:{echo_port}/")),
            &exec_cap,
        )
        .await?;
        eprintln!(
            "in-policy curl: exit={} stderr={}",
            inn.exit_code,
            String::from_utf8_lossy(&inn.stderr)
        );

        sandbox_destroy(d, &sandbox_id, &lifecycle_cap).await
    })
    .await?;

    // ---- Shutdown + audit asserts -------------------------------------------
    let (store, audit) = d.shutdown_and_open_audit().await?;
    assert!(
        audit.verify_chain(false).await?.valid,
        "audit chain invalid"
    );
    let entries = audit.query(AuditQuery::default()).await?;
    let for_sandbox = |kind: &str| -> Vec<Vec<u8>> {
        entries
            .iter()
            .filter(|e| e.event_kind == kind)
            .filter(|e| {
                e.actor_sandbox.as_ref().map(|s| s.0.to_string()) == Some(sandbox_id.clone())
            })
            .map(|e| e.payload.clone())
            .collect()
    };

    // The load-bearing proof: a `network.connection_allowed` authorized by the
    // issued NetworkPolicy capability (NOT the SandboxLifecycle pass). This is
    // unreachable under the pre-3.7 fail-closed registration.
    let allowed_caps: Vec<String> = for_sandbox("network.connection_allowed")
        .iter()
        .filter_map(|p| audit_proto::NetworkConnectionAllowedPayload::decode(&p[..]).ok())
        .map(|p| p.policy_capability_id)
        .collect();
    assert!(
        allowed_caps.contains(&np_cap),
        "expected network.connection_allowed authorized by the issued NetworkPolicy cap \
         {np_cap}; allow audits named: {allowed_caps:?}"
    );

    // Bytes crossed the tunnel (curl's TLS ClientHello), proving a live splice.
    let uploaded: u64 = for_sandbox("network.connection_closed")
        .iter()
        .filter_map(|p| audit_proto::NetworkConnectionClosedPayload::decode(&p[..]).ok())
        .map(|p| p.bytes_uploaded)
        .sum();
    assert!(
        uploaded > 0,
        "expected bytes to cross the egress tunnel; got 0 uploaded"
    );

    // The fail-closed reason must NOT appear for this sandbox (the 3.7 flip).
    let disagreed = for_sandbox("network.connection_denied")
        .iter()
        .filter_map(|p| audit_proto::NetworkConnectionDeniedPayload::decode(&p[..]).ok())
        .any(|p| p.denial_reason == "policy_disagrees_with_capability");
    assert!(
        !disagreed,
        "in-policy CONNECT must not be denied with policy_disagrees_with_capability (3.7 flip)"
    );

    // v1.0/3.8: the same connection is mirrored into the queryable
    // `network_connections` table — an `allowed` row stamped closed with
    // bytes. Proves the real sandbox's egress reached the table, not just
    // the audit log.
    let conn_rows = network_connection_rows(store.pool(), &sandbox_id).await?;
    assert!(
        conn_rows
            .iter()
            .any(|(decision, _reason, up, closed)| decision == "allowed" && *up > 0 && *closed),
        "expected an allowed+closed network_connections row with bytes; rows: {conn_rows:?}"
    );

    store.close().await;
    Ok(())
}

/// v1.0/3.8 (the deferred manual gate): the egress allow path against the REAL
/// internet with REAL TLS verification. A `DnsAllowList` sandbox holding a
/// `NetworkPolicy` capability for `github.com` shallow-clones a tiny public repo
/// over HTTPS through the egress proxy. Unlike the echo-server allow test, this
/// asserts the clone actually SUCCEEDS (`exit 0` + the repo's `README` present)
/// — which only holds if the guest's CA bundle validates github's certificate
/// end-to-end through the spliced tunnel. Opt-in: needs outbound internet, so it
/// self-skips unless `PROXENOS_LIVE_INTERNET_TESTS` is set (CI / offline devboxes
/// stay green). Run on the x86_64 devbox:
///   PROXENOS_LIVE_INTERNET_TESTS=1 cargo test -p proxenos-daemon \
///     --test integration live_real_internet -- --nocapture
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_real_internet_git_clone_allows() -> Result<()> {
    let _serial = serial_guard().await;
    if let Some(reason) = real_internet_skip_reason() {
        eprintln!("skipping live_real_internet_git_clone_allows: {reason}");
        return Ok(());
    }

    let mut d = LiveDaemon::spawn().await?;
    let lifecycle_cap = open_owner_lifecycle(&mut d).await?;

    // Allow github.com (apex + subdomains), 443/HTTPS — mint the cap from
    // the SAME policy the spec embeds so the create-time `requested ⊆ grant`
    // gate passes.
    let (policy, policy_proto) = github_clone_policy();
    let np_cap = issue_network_policy(&mut d, policy, "live-git-clone-np").await?;
    let spec = egress_spec(
        policy_proto,
        vec![daemon_socket_mount(), tmpfs_mount("/tmp", 64 * 1024 * 1024)],
        "live-git-clone",
    );
    let Some((sandbox_id, exec_cap)) = create_live_spec(
        &mut d,
        &lifecycle_cap,
        &np_cap,
        &spec,
        "live_real_internet_git_clone_allows",
    )
    .await?
    else {
        return Ok(());
    };
    ending_vms_on_failure(&mut d, async |d: &mut LiveDaemon| {
        // The real clone over verified HTTPS. exit 0 is the proof that the CA
        // bundle validated github's cert through the spliced tunnel.
        let clone = sandbox_exec_when_ready(
            d,
            &sandbox_id,
            &git_clone_cmd(HELLO_WORLD_REPO, "/tmp/hello"),
            &exec_cap,
        )
        .await?;
        eprintln!(
            "git clone: exit={} stderr={}",
            clone.exit_code,
            String::from_utf8_lossy(&clone.stderr)
        );
        assert_eq!(
            clone.exit_code,
            0,
            "git clone of {HELLO_WORLD_REPO} should succeed over verified HTTPS; stderr: {}",
            String::from_utf8_lossy(&clone.stderr)
        );

        // The clone really materialized content (not just an empty exit 0).
        let checked = sandbox_exec(
            d,
            &sandbox_id,
            &sh_check("test -f /tmp/hello/README"),
            &exec_cap,
        )
        .await?;
        assert_eq!(
            checked.exit_code,
            0,
            "cloned repo should contain README; stderr: {}",
            String::from_utf8_lossy(&checked.stderr)
        );

        sandbox_destroy(d, &sandbox_id, &lifecycle_cap).await
    })
    .await?;

    // ---- Shutdown + audit asserts -------------------------------------------
    let (store, audit) = d.shutdown_and_open_audit().await?;
    assert!(
        audit.verify_chain(false).await?.valid,
        "audit chain invalid"
    );
    let entries = audit.query(AuditQuery::default()).await?;
    let for_sandbox = |kind: &str| -> Vec<Vec<u8>> {
        entries
            .iter()
            .filter(|e| e.event_kind == kind)
            .filter(|e| {
                e.actor_sandbox.as_ref().map(|s| s.0.to_string()) == Some(sandbox_id.clone())
            })
            .map(|e| e.payload.clone())
            .collect()
    };

    // A `network.connection_allowed` authorized by the issued NetworkPolicy cap.
    let allowed_caps: Vec<String> = for_sandbox("network.connection_allowed")
        .iter()
        .filter_map(|p| audit_proto::NetworkConnectionAllowedPayload::decode(&p[..]).ok())
        .map(|p| p.policy_capability_id)
        .collect();
    assert!(
        allowed_caps.contains(&np_cap),
        "expected network.connection_allowed authorized by the issued NetworkPolicy cap \
         {np_cap}; allow audits named: {allowed_caps:?}"
    );

    // Bytes crossed the tunnel (git's smart-HTTP request bodies).
    let uploaded: u64 = for_sandbox("network.connection_closed")
        .iter()
        .filter_map(|p| audit_proto::NetworkConnectionClosedPayload::decode(&p[..]).ok())
        .map(|p| p.bytes_uploaded)
        .sum();
    assert!(
        uploaded > 0,
        "expected bytes to cross the egress tunnel; got 0 uploaded"
    );

    // The same egress is mirrored into the queryable `network_connections` table.
    let conn_rows = network_connection_rows(store.pool(), &sandbox_id).await?;
    assert!(
        conn_rows
            .iter()
            .any(|(decision, _reason, up, closed)| decision == "allowed" && *up > 0 && *closed),
        "expected an allowed+closed network_connections row with bytes; rows: {conn_rows:?}"
    );

    store.close().await;
    Ok(())
}

/// v1.0/3.8 (the deferred manual gate): the egress deny path against a real,
/// resolvable, OUT-of-policy host. The policy allows only `github.com`; a clone
/// of `gitlab.com` is 403'd by the proxy on the CONNECT host:port string before
/// any connection leaves the host, so git exits non-zero and the denial is
/// audited + mirrored. Opt-in (`PROXENOS_LIVE_INTERNET_TESTS`); pairs with the
/// allow test above.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_real_internet_git_clone_denies() -> Result<()> {
    let _serial = serial_guard().await;
    if let Some(reason) = real_internet_skip_reason() {
        eprintln!("skipping live_real_internet_git_clone_denies: {reason}");
        return Ok(());
    }

    let mut d = LiveDaemon::spawn().await?;
    let lifecycle_cap = open_owner_lifecycle(&mut d).await?;

    // Policy allows github.com only; the gitlab clone below is out of policy.
    let (policy, policy_proto) = github_clone_policy();
    let np_cap = issue_network_policy(&mut d, policy, "live-git-deny-np").await?;
    let spec = egress_spec(
        policy_proto,
        vec![daemon_socket_mount(), tmpfs_mount("/tmp", 64 * 1024 * 1024)],
        "live-git-deny",
    );
    let Some((sandbox_id, exec_cap)) = create_live_spec(
        &mut d,
        &lifecycle_cap,
        &np_cap,
        &spec,
        "live_real_internet_git_clone_denies",
    )
    .await?
    else {
        return Ok(());
    };
    ending_vms_on_failure(&mut d, async |d: &mut LiveDaemon| {
        // Out-of-policy clone -> the proxy 403s the CONNECT, so git fails.
        let clone = sandbox_exec_when_ready(
            d,
            &sandbox_id,
            &git_clone_cmd(GITLAB_OUT_OF_POLICY_REPO, "/tmp/blocked"),
            &exec_cap,
        )
        .await?;
        eprintln!(
            "out-of-policy git clone: exit={} stderr={}",
            clone.exit_code,
            String::from_utf8_lossy(&clone.stderr)
        );
        assert_ne!(
            clone.exit_code,
            0,
            "git clone of an out-of-policy host must fail (proxy 403); stderr: {}",
            String::from_utf8_lossy(&clone.stderr)
        );

        sandbox_destroy(d, &sandbox_id, &lifecycle_cap).await
    })
    .await?;

    // ---- Shutdown + audit asserts -------------------------------------------
    let (store, audit) = d.shutdown_and_open_audit().await?;
    assert!(
        audit.verify_chain(false).await?.valid,
        "audit chain invalid"
    );

    let reasons: Vec<String> = audit
        .query(AuditQuery::default())
        .await?
        .into_iter()
        .filter(|e| e.event_kind == "network.connection_denied")
        .filter(|e| e.actor_sandbox.as_ref().map(|s| s.0.to_string()) == Some(sandbox_id.clone()))
        .filter_map(|e| audit_proto::NetworkConnectionDeniedPayload::decode(&e.payload[..]).ok())
        .map(|p| p.denial_reason)
        .collect();
    assert!(
        reasons.iter().any(|r| r == "destination_not_in_policy"),
        "expected a network.connection_denied/destination_not_in_policy for the \
         out-of-policy gitlab clone; reasons seen: {reasons:?}"
    );

    let conn_rows = network_connection_rows(store.pool(), &sandbox_id).await?;
    assert!(
        conn_rows.iter().any(|(decision, reason, _up, closed)| {
            decision == "denied"
                && reason.as_deref() == Some("destination_not_in_policy")
                && !*closed
        }),
        "expected a denied network_connections row (destination_not_in_policy, no close); \
         rows: {conn_rows:?}"
    );

    store.close().await;
    Ok(())
}

// =============================================================================
// Test H — byzantion/9.2: the writable-bind live roundtrip: it proves the
// rw claim in BOTH directions (guest-touch → host-observe AND host-touch →
// guest-observe) and decodes the 9.1 sandbox.created mount record — the
// suite's first SandboxCreatedPayload decode.
// =============================================================================

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_sandbox_writable_bind_roundtrip() -> Result<()> {
    let _serial = serial_guard().await;

    // Host workspace seeded with a file (the host-touch direction).
    let workspace = TempDir::new()?;
    let seed_bytes = b"proxenos-9-2-host-seed\n";
    std::fs::write(workspace.path().join("host-seed.txt"), seed_bytes)?;

    let mut d = LiveDaemon::spawn().await?;
    let lifecycle_cap = open_owner_lifecycle(&mut d).await?;
    let Some((sandbox_id, exec_cap)) = create_live(
        &mut d,
        &lifecycle_cap,
        vec![
            daemon_socket_mount(),
            bind_mount(workspace.path(), "/workspace", /* readonly= */ false),
        ],
        vec![],
        minimal_limits(),
        "live-rw-bind",
        "live_sandbox_writable_bind_roundtrip",
    )
    .await?
    else {
        return Ok(());
    };
    ending_vms_on_failure(&mut d, async |d: &mut LiveDaemon| {
        // host-touch → guest-observe: the seeded file reads back in-guest.
        let report = sandbox_exec_when_ready(
            d,
            &sandbox_id,
            &recipe_sh("cat /workspace/host-seed.txt", 15_000),
            &exec_cap,
        )
        .await?;
        let stderr = String::from_utf8_lossy(&report.stderr).into_owned();
        assert!(
            report.has_exit_code && report.exit_code == 0,
            "in-guest read of the host-seeded file failed; stderr: {stderr}"
        );
        assert_eq!(
            &report.stdout[..],
            &seed_bytes[..],
            "stdout should be the host-seeded bytes"
        );

        // guest-touch → host-observe: write in-guest, read it host-side.
        let report = sandbox_exec(
            d,
            &sandbox_id,
            &recipe_sh(
                "printf proxenos-9-2-from-guest > /workspace/from-guest.txt",
                15_000,
            ),
            &exec_cap,
        )
        .await?;
        let stderr = String::from_utf8_lossy(&report.stderr).into_owned();
        assert!(
            report.has_exit_code && report.exit_code == 0,
            "in-guest write into the rw bind failed; stderr: {stderr}"
        );
        let host_read = std::fs::read(workspace.path().join("from-guest.txt"))
            .context("the guest-written file must appear host-side")?;
        assert_eq!(&host_read[..], b"proxenos-9-2-from-guest");

        sandbox_destroy(d, &sandbox_id, &lifecycle_cap).await
    })
    .await?;

    // ---- Shutdown + the 9.1 mount record --------------------------------
    let (store, audit) = d.shutdown_and_open_audit().await?;
    assert!(
        audit.verify_chain(false).await?.valid,
        "audit chain invalid"
    );
    let created = audit
        .query(AuditQuery {
            event_kind: Some("sandbox.created".into()),
            ..Default::default()
        })
        .await?
        .into_iter()
        .filter_map(|e| audit_proto::SandboxCreatedPayload::decode(&e.payload[..]).ok())
        .find(|p| p.sandbox_id == sandbox_id)
        .expect("a sandbox.created payload for the rw-bind sandbox");
    // Backend truth: exactly the rw bind, realized "9p"; the DaemonSocket
    // channel is never recorded as a mount; backend records carry no role.
    assert_eq!(
        created.mounts.len(),
        1,
        "exactly the bind record (channels are not mounts): {:?}",
        created.mounts
    );
    let m = &created.mounts[0];
    assert_eq!(m.guest_path, "/workspace");
    // The path without links: the scratch folder may lie behind one of the system.
    let resolved = std::fs::canonicalize(workspace.path()).unwrap();
    assert_eq!(m.host_path, resolved.to_string_lossy());
    assert!(m.read_write, "the record must say read_write");
    assert_eq!(m.realization, "9p");
    assert!(m.role.is_empty(), "backend records carry no role");
    store.close().await;
    Ok(())
}

/// owed/release-readiness/t13/03 end to end on a real daemon: the shipped
/// CLI's sync exec (`sleep 120`, no wall time) is killed mid-run, and its
/// session closes within seconds (`common::assert_killed_cli_closes_its_session`).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn live_killed_cli_closes_its_session() -> Result<()> {
    let _serial = serial_guard().await;
    let mut d = LiveDaemon::spawn().await?;
    let lifecycle = open_owner_lifecycle(&mut d).await?;
    let Some((sandbox_id, exec_cap)) = create_live(
        &mut d,
        &lifecycle,
        vec![daemon_socket_mount()],
        vec![],
        minimal_limits(),
        "live-dead-cli",
        "live_killed_cli_closes_its_session",
    )
    .await?
    else {
        return Ok(());
    };
    // The control channel is up before the CLI's exec (a VM boots first).
    ending_vms_on_failure(&mut d, async |d: &mut LiveDaemon| {
        sandbox_exec_when_ready(d, &sandbox_id, &sh_check("true"), &exec_cap).await?;
        assert_killed_cli_closes_its_session(d, &sandbox_id, "FIRECRACKER").await?;
        sandbox_destroy(d, &sandbox_id, &lifecycle).await
    })
    .await
}
