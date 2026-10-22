// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The cross-backend per-exec wall-clock arm (`owed/release-readiness/t7/05`).
//!
//! **No `#[test]` here, deliberately** — the `lifecycle_parity` rule: the live
//! suites are serialized by test-name prefix (`.config/nextest.toml`), so each
//! tier's test lives in its own module and calls [`assert_per_exec_wall_clock`]
//! on a sandbox it booted.
//!
//! What it asserts on one live sandbox: an exec under its wall time is
//! untouched; an exec past it is stopped — its whole process tree — and
//! reported `WallClockExceeded` within one stop grace of the deadline (so the
//! guest confirmed the SIGTERM; an unconfirmed stop takes two graces); a
//! sibling exec running alongside survives; the sandbox still serves; and the
//! one `sandbox.exec_failed` row says `wall_clock`. Then the sandbox-wide
//! signal (`exec_id = 0`, `kill(-1)` in the guest): a SIGKILL reaches a
//! finished exec's leftover background process — which sits in that exec's
//! own process group, out of the entrypoint's — and the sandbox survives it.

#![allow(dead_code)] // each tier's module uses it under its own cfg

use proxenos_audit::{AuditLog, AuditQuery};
use proxenos_sandbox::{ExecutionReport, TerminationReason};
use proxenos_types::SandboxId;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

/// Run `argv` in the sandbox under test with the given per-exec wall time
/// (each tier mints its own pass and bounds the call host-side).
pub type ExecFn<'a> = dyn Fn(
        &'static [&'static str],
        Duration,
    ) -> Pin<Box<dyn Future<Output = Result<ExecutionReport, String>> + Send + 'a>>
    + Sync
    + 'a;

/// Send the sandbox-wide SIGKILL (`Signal` RPC, `exec_id = 0`).
pub type SignalAllFn<'a> =
    dyn Fn() -> Pin<Box<dyn Future<Output = Result<(), String>> + Send + 'a>> + Sync + 'a;

/// The daemon's per-signal stop grace (`control_host.rs` `EXEC_STOP_GRACE`,
/// production value).
const STOP_GRACE: Duration = Duration::from_secs(5);
const WALL: Duration = Duration::from_secs(3);

/// One tier's `exec_in`, bounded host-side past the wall time so a guest
/// that never answers fails the test fast instead of hanging it.
pub async fn capped<E: std::fmt::Debug>(
    argv: &[&str],
    wall: Duration,
    fut: impl Future<Output = Result<ExecutionReport, E>>,
) -> Result<ExecutionReport, String> {
    match tokio::time::timeout(wall + Duration::from_secs(20), fut).await {
        Err(_) => Err(format!("exec_in({argv:?}) never returned")),
        Ok(r) => r.map_err(|e| format!("exec_in({argv:?}): {e:?}")),
    }
}

fn stdout(r: &ExecutionReport) -> String {
    String::from_utf8_lossy(r.stdout.as_deref().unwrap_or_default()).into_owned()
}

pub async fn assert_per_exec_wall_clock(
    tier: &str,
    audit: &Arc<dyn AuditLog>,
    sandbox_id: SandboxId,
    exec: &ExecFn<'_>,
    kill_all: &SignalAllFn<'_>,
) {
    let under = exec(&["sh", "-c", "sleep 1"], WALL).await.unwrap();
    assert_eq!(
        (under.exit_code, under.termination),
        (Some(0), None),
        "{tier}: an exec under its wall time is untouched"
    );

    // The forked `sleep 30` (the trailing `true` keeps the shell from
    // exec-ing it) is the tree the stop must reach.
    let (over, sibling) = tokio::join!(
        exec(&["sh", "-c", "sleep 30; true"], WALL),
        exec(
            &["sh", "-c", "sleep 8; echo sibling-ok"],
            Duration::from_secs(20)
        ),
    );
    let over = over.unwrap();
    assert_eq!(
        (over.exit_code, over.termination.clone()),
        (None, Some(TerminationReason::WallClockExceeded)),
        "{tier}: an exec past its wall time is stopped and says so"
    );
    let stop = over.wall_time_elapsed.saturating_sub(WALL);
    eprintln!(
        "{tier}-EXEC-WALL: elapsed {:?} at a {WALL:?} wall; deadline -> exit observed in {stop:?}",
        over.wall_time_elapsed
    );
    assert!(
        over.wall_time_elapsed >= WALL && stop < STOP_GRACE,
        "{tier}: the guest confirmed the SIGTERM within one grace (elapsed {:?})",
        over.wall_time_elapsed
    );
    let sibling = sibling.unwrap();
    assert_eq!(
        (sibling.exit_code, stdout(&sibling).as_str()),
        (Some(0), "sibling-ok\n"),
        "{tier}: a sibling exec survives the stop"
    );

    let left = exec(
        &[
            "sh",
            "-c",
            "for p in /proc/[0-9]*; do tr '\\0' ' ' < $p/cmdline 2>/dev/null; echo; done \
             | grep -c '^sleep 30 ' || true",
        ],
        Duration::from_secs(10),
    )
    .await
    .unwrap();
    assert_eq!(
        stdout(&left).trim(),
        "0",
        "{tier}: no process of the stopped exec's tree is left (and the sandbox still serves)"
    );

    let failed = audit
        .query(AuditQuery {
            event_kind: Some("sandbox.exec_failed".into()),
            actor_sandbox: Some(sandbox_id),
            ..Default::default()
        })
        .await
        .unwrap();
    let payloads: Vec<_> = failed
        .iter()
        .map(|e| {
            <proxenos_proto::audit::SandboxExecFailedPayload as prost::Message>::decode(
                e.payload.as_slice(),
            )
            .unwrap()
        })
        .collect();
    assert_eq!(
        payloads.len(),
        1,
        "{tier}: one exec_failed row: {payloads:?}"
    );
    assert_eq!(payloads[0].reason, "wall_clock", "{tier}: {payloads:?}");
    assert!(
        payloads[0].detail.contains("exit observed"),
        "{tier}: {payloads:?}"
    );

    // A finished exec's leftover: the shell exits 0 at once, its
    // `sleep 300` (stdio closed, so the exec completes) stays in the shell's
    // process group.
    let leftover = exec(
        &[
            "sh",
            "-c",
            "sleep 300 </dev/null >/dev/null 2>&1 & echo started",
        ],
        Duration::from_secs(10),
    )
    .await
    .unwrap();
    assert_eq!(leftover.exit_code, Some(0), "{tier}: the leftover's exec");
    let count_300 = &[
        "sh",
        "-c",
        "for p in /proc/[0-9]*; do tr '\\0' ' ' < $p/cmdline 2>/dev/null; echo; done \
         | grep -c '^sleep 300 ' || true",
    ];
    let before = exec(count_300, Duration::from_secs(10)).await.unwrap();
    assert_eq!(stdout(&before).trim(), "1", "{tier}: the leftover runs");
    kill_all().await.unwrap();
    // The entrypoint survives its own sandbox-wide SIGKILL (PID 1 ignores
    // SIGKILL from inside), so the probe below also proves the sandbox
    // still serves.
    let mut after = String::new();
    for _ in 0..20 {
        let r = exec(count_300, Duration::from_secs(10)).await.unwrap();
        after = stdout(&r).trim().to_string();
        if after == "0" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    assert_eq!(
        after, "0",
        "{tier}: the sandbox-wide SIGKILL reaches a finished exec's leftover"
    );
}
