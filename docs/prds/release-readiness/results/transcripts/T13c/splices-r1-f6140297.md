# Splice results (t13/03, PR #699, head f6140297), 2026-10-20

Verifier: fresh, non-author (Opus 5.5). Bounds: there is no `timeout` binary on this host, so each command was wrapped in a `perl -e 'alarm N; exec ...'` bound, plus nextest's profile slow-timeout (3 x 120 s). Logs: `.claude/splice-logs/`.

## GREEN baselines (before any splice)
- sandbox `--lib -E 'test(/stop/) | test(exec_stop_cause_reason_strs_are_the_pinned_table)'`: 11/11 passed (`base-sandbox.log`)
- kernel `--test integration -E 'test(/mid_exec|setup_command_stops/)'`: 4/4 passed (`base-kernel.log`)
- AVF live `native_macos_vm::vm_exec_caller_stop`: `AVF-EXEC-STOP: stop -> return in 452.791µs`, ok (`base-avf-run.log`)
- AVF e2e `live_macos_killed_cli_closes_its_session`: `AVF-E2E-DEAD-CLI: kill -> session.closed in 52.881625ms`, PASS (`base-avf-e2e.log`)

## S1: the exit-wait stop arm (control_host.rs `exec_in`)
```diff
diff --git a/crates/proxenos-sandbox/src/backend/control_host.rs b/crates/proxenos-sandbox/src/backend/control_host.rs
index ec6267fb..c5bfa450 100644
--- a/crates/proxenos-sandbox/src/backend/control_host.rs
+++ b/crates/proxenos-sandbox/src/backend/control_host.rs
@@ -713,7 +713,7 @@ impl ControlHost {
             biased;
             exited = &mut exit_rx => Waited::Exited(exited),
             _ = deadline_or_never => Waited::WallClock,
-            cause = stop.stopped() => Waited::Stopped(cause),
+            _ = std::future::pending::<()>() => unreachable!(),
         } {
             Waited::Exited(exited) => exited,
             Waited::Stopped(cause) => {
```
- `cargo nextest run -p proxenos-sandbox --lib --no-fail-fast -E 'test(/stop/)'` gave RED: `TIMEOUT [360.010s] an_exit_just_after_the_stop_is_still_client_disconnected` and `TIMEOUT [360.010s] a_stop_mid_exec_signals_that_exec_and_writes_one_row`. 9 passed, 2 timed out (`S1-sandbox.log`).
- AVF live (rebuilt, re-signed) gave RED: `AVF-EXEC-STOP: stop -> return in 117.566423084s`, then a panic at `exec_stop.rs:119:19`: `AVF: the stopped error: Backend("control channel closed before exit_frame")`, `test result: FAILED` (`S1-avf-run.log`).
- Restored with `git show HEAD:... >`.

## S2: the send-race stop arm (the same fn)
The bare arm removal failed to compile (E0282: the `Err` type no longer inferred), so the splice also annotates the binding's type. This changes no behaviour:
```diff
diff --git a/crates/proxenos-sandbox/src/backend/control_host.rs b/crates/proxenos-sandbox/src/backend/control_host.rs
index ec6267fb..672a2201 100644
--- a/crates/proxenos-sandbox/src/backend/control_host.rs
+++ b/crates/proxenos-sandbox/src/backend/control_host.rs
@@ -620,9 +620,8 @@ impl ControlHost {
                 None => std::future::pending().await,
             }
         };
-        let sent = tokio::select! {
+        let sent: Result<_, crate::exec::ExecStopCause> = tokio::select! {
             biased;
-            cause = stop.stopped() => Err(cause),
             r = sender.send(frame) => Ok(Some(r)),
             _ = deadline_or_never => Ok(None),
         };
```
- The same command gave RED: `FAIL [2.057s] a_stop_before_the_send_never_starts_the_command` (panicked at `control_host.rs:3467:9`: `no request was sent`) and `TIMEOUT [360.007s] a_stop_during_a_parked_send_never_starts_the_command` (`S2-sandbox.log`).
- Restored.

## S3: the dispatch watcher (shared.rs `await_watching_client`)
```diff
diff --git a/crates/proxenos-kernel/src/dispatch/shared.rs b/crates/proxenos-kernel/src/dispatch/shared.rs
index 1416edf5..21659726 100644
--- a/crates/proxenos-kernel/src/dispatch/shared.rs
+++ b/crates/proxenos-kernel/src/dispatch/shared.rs
@@ -50,6 +50,8 @@ pub(crate) async fn await_watching_client<T>(
     stop: &ExecStop,
     op: impl std::future::Future<Output = T>,
 ) -> (T, Option<ExecStopCause>) {
+    #[allow(unreachable_code)]
+    return (op.await, None);
     tokio::pin!(op);
     let mut gone = None;
     loop {
```
- `cargo nextest run -p proxenos-kernel --test integration --no-fail-fast -E 'test(/mid_exec|setup_command_stops/)'` gave RED, 4/4 FAIL: `the exec's stop fired: Elapsed(())` at `sandbox.rs:1471:10` (x3) and `the setup command's stop fired: Elapsed(())` at `recipe_dispatch.rs:716:10` (`S3-kernel.log`).
- AVF e2e gave RED: `Error: AVF: the session closed 58.283345041s after the kill, not well before the command's end`, FAIL (`S3-avf-e2e.log`). Note: the session did eventually close, at about 60 s, after `control channel closed before exit_frame`. The session was not still open at 60 s, as the brief predicted. The test's "well before" assertion still catches it.
- Restored.

## S4: the cause string (exec.rs `reason_str`)
```diff
diff --git a/crates/proxenos-sandbox/src/exec.rs b/crates/proxenos-sandbox/src/exec.rs
index 76d9805d..624c483f 100644
--- a/crates/proxenos-sandbox/src/exec.rs
+++ b/crates/proxenos-sandbox/src/exec.rs
@@ -31,7 +31,7 @@ impl ExecStopCause {
     pub fn reason_str(self) -> &'static str {
         match self {
             Self::ClientDisconnected => "client_disconnected",
-            Self::RequestDuringExec => "request_during_exec",
+            Self::RequestDuringExec => "client_disconnected",
             Self::DaemonShutdown => "daemon_shutdown",
         }
     }
```
- The test `exec_stop_cause_reason_strs_are_the_pinned_table` gave RED: `assertion left == right failed: RequestDuringExec / left: "client_disconnected" / right: "request_during_exec"` (`S4-sandbox.log`).
- Restored.

## GREEN after the final restore
- sandbox stop set: 11/11 passed. kernel: 4/4 passed (`final-*.log`).
- AVF live: `stop -> return in 370.042µs`, ok. AVF e2e: `kill -> session.closed in 53.217042ms`, PASS.

## Every splice went RED. No pin failed to discriminate.

## Worktree state
The splice files are restored, and `git diff` shows none of them. **`.github/workflows/ci.yml` is modified, and the verifier did NOT make that change.** Its mtime is 14:50:20 local, during this run. The change bumps the Windows live-inventory counts (native_windows_vm 7->8, windows_daemon_e2e 3->4, live-gated 13->15). It looks like a concurrent session's work in progress, so it was left untouched.
