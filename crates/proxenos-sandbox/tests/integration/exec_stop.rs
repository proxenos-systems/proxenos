// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

//! The cross-backend caller-stop arm (`owed/release-readiness/t13/03`).
//!
//! **No `#[test]` here, deliberately**, as in `exec_wall_clock`: each tier's
//! test lives in its own module and calls [`assert_exec_stop`] on a sandbox
//! it booted.
//!
//! What it asserts on one live sandbox: an exec with NO wall time (so only
//! the stop can end it) whose caller's stop fires mid-run is stopped, its
//! whole process tree, within one stop grace of the stop (so the guest
//! confirmed the SIGTERM); the call returns the stopped error; the one
//! `sandbox.exec_failed` row names the cause; and the sandbox still serves
//! (the exec was stopped, never the sandbox).
//!
//! [`measure_early_stop`] is the `owed/release-readiness/t7/08` measurement:
//! a stop fired within milliseconds of the call, classified per run.

#![allow(dead_code)] // each tier's module uses it under its own cfg

use proxenos_audit::{AuditLog, AuditQuery};
use proxenos_sandbox::{ExecStop, ExecStopCause, ExecutionReport};
use proxenos_types::SandboxId;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Run `argv` in the sandbox under test with NO per-exec wall time, ending
/// when `stop` fires (each tier mints its own pass and calls its backend's
/// `exec_in_until`). `Err` carries the error's `Debug` text.
pub type ExecUntilFn<'a> = dyn Fn(
        &'static [&'static str],
        ExecStop,
    ) -> Pin<Box<dyn Future<Output = Result<ExecutionReport, String>> + Send + 'a>>
    + Sync
    + 'a;

/// The daemon's per-signal stop grace (`control_host.rs` `EXEC_STOP_GRACE`,
/// production value).
const STOP_GRACE: Duration = Duration::from_secs(5);
/// How long the exec runs before its stop fires.
const RUN_BEFORE_STOP: Duration = Duration::from_secs(2);
/// The stopped error's text (`control_host.rs` `STOPPED_DETAIL`).
const STOPPED: &str = "exec stopped: its caller is gone";

/// `exec_in_until`, bounded host-side so a stop that never lands fails the
/// test instead of hanging it (two graces is the stop's own worst case).
pub async fn capped<E: std::fmt::Debug>(
    argv: &[&str],
    fut: impl Future<Output = Result<ExecutionReport, E>>,
) -> Result<ExecutionReport, String> {
    match tokio::time::timeout(Duration::from_secs(150), fut).await {
        Err(_) => Err(format!("exec_in_until({argv:?}) never returned")),
        Ok(r) => r.map_err(|e| format!("{e:?}")),
    }
}

fn stdout(r: &ExecutionReport) -> String {
    String::from_utf8_lossy(r.stdout.as_deref().unwrap_or_default()).into_owned()
}

async fn exec_failed_rows(
    audit: &Arc<dyn AuditLog>,
    sandbox_id: SandboxId,
) -> Vec<proxenos_proto::audit::SandboxExecFailedPayload> {
    audit
        .query(AuditQuery {
            event_kind: Some("sandbox.exec_failed".into()),
            actor_sandbox: Some(sandbox_id),
            ..Default::default()
        })
        .await
        .unwrap()
        .iter()
        .map(|e| {
            <proxenos_proto::audit::SandboxExecFailedPayload as prost::Message>::decode(
                e.payload.as_slice(),
            )
            .unwrap()
        })
        .collect()
}

pub async fn assert_exec_stop(
    tier: &str,
    audit: &Arc<dyn AuditLog>,
    sandbox_id: SandboxId,
    exec_until: &ExecUntilFn<'_>,
) {
    let before = exec_failed_rows(audit, sandbox_id).await.len();
    let count_120 = &[
        "sh",
        "-c",
        "for p in /proc/[0-9]*; do tr '\\0' ' ' < $p/cmdline 2>/dev/null; echo; done \
         | grep -c '^sleep 120 ' || true",
    ];
    // The forked `sleep 120` (the trailing `true` keeps the shell from
    // exec-ing it) is the tree the stop must reach.
    let stop = ExecStop::new();
    let run = exec_until(&["sh", "-c", "sleep 120; true"], stop.clone());
    let fire = async {
        tokio::time::sleep(RUN_BEFORE_STOP).await;
        // Positive control for the scan below: the tree is there to stop.
        let running = exec_until(count_120, ExecStop::new()).await.unwrap();
        assert_eq!(
            stdout(&running).trim(),
            "1",
            "{tier}: the exec's sleep runs"
        );
        stop.stop(ExecStopCause::ClientDisconnected);
        Instant::now()
    };
    let (result, fired_at) = tokio::join!(run, fire);
    let stop_to_return = fired_at.elapsed();
    eprintln!("{tier}-EXEC-STOP: stop -> return in {stop_to_return:?}");
    match &result {
        Err(e) => assert!(e.contains(STOPPED), "{tier}: the stopped error: {e}"),
        Ok(r) => panic!("{tier}: a stopped exec returned a report: {r:?}"),
    }
    assert!(
        stop_to_return < STOP_GRACE,
        "{tier}: the guest confirmed the SIGTERM within one grace ({stop_to_return:?})"
    );

    let rows = exec_failed_rows(audit, sandbox_id).await;
    assert_eq!(
        rows.len(),
        before + 1,
        "{tier}: one exec_failed row: {rows:?}"
    );
    let row = rows.last().unwrap();
    assert_eq!(row.reason, "client_disconnected", "{tier}: {row:?}");
    assert!(row.detail.starts_with("exit observed"), "{tier}: {row:?}");

    let left = exec_until(count_120, ExecStop::new()).await.unwrap();
    assert_eq!(
        stdout(&left).trim(),
        "0",
        "{tier}: no process of the stopped exec's tree is left (and the sandbox still serves)"
    );
}

/// `owed/release-readiness/t7/08`: fire the stop `delay` after the call,
/// `runs` times per delay, on an exec that exits 7 on SIGTERM, and print
/// each run's class from its row: `never-started` (the stop beat the send),
/// `sigterm` (exit 7: the SIGTERM landed), `sigkill` (the SIGTERM was
/// dropped, the SIGKILL one grace later ended it), or `not-observed`. A
/// measurement: it asserts only that every call returns.
pub async fn measure_early_stop(
    tier: &str,
    audit: &Arc<dyn AuditLog>,
    sandbox_id: SandboxId,
    exec_until: &ExecUntilFn<'_>,
    delays_ms: &[u64],
    runs: usize,
) {
    for &delay in delays_ms {
        for run in 0..runs {
            let stop = ExecStop::new();
            let call = exec_until(
                &["sh", "-c", "trap 'exit 7' TERM; sleep 60 & wait"],
                stop.clone(),
            );
            let fire = async {
                tokio::time::sleep(Duration::from_millis(delay)).await;
                stop.stop(ExecStopCause::ClientDisconnected);
                Instant::now()
            };
            let (result, fired_at) = tokio::join!(call, fire);
            let took = fired_at.elapsed();
            assert!(
                result.is_err(),
                "{tier}: the stopped call returns its error"
            );
            let row = exec_failed_rows(audit, sandbox_id).await.pop().unwrap();
            let class = if row.detail.contains("never started") {
                "never-started"
            } else if row.detail.contains("exit_code=7") {
                "sigterm"
            } else if row.detail.contains("signal=9") {
                "sigkill"
            } else {
                "not-observed"
            };
            eprintln!(
                "{tier}-T7-08: delay={delay}ms run={run} class={class} \
                 stop->return={took:?} detail={:?}",
                row.detail
            );
        }
    }
}
