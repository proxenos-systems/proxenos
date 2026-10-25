# Round-2 splice results (t13/03, PR #699; non-author verifier, 2026-10-20)

Worktree: <worktree>. Logs: .claude/r2-splice-logs/ (one .log per run, one .diff per splice, diffs against .claude/r2-pristine/). Runner: cargo nextest, --no-fail-fast, each run bounded by perl alarm 900.

## Baseline (pristine tree)

```
$ cargo nextest run -p proxenos-kernel --test integration -E test(=recipe_dispatch::a_client_gone_during_the_setup_ready_wait_ends_it) --no-fail-fast
     Summary [   0.592s] 1 test run: 1 passed, 163 skipped
$ cargo nextest run -p proxenos-kernel --test integration -E test(=recipe_dispatch::a_shutdown_mid_setup_still_answers_a_launch_that_finished) | test(=recipe_dispatch::a_shutdown_mid_setup_still_answers_a_setup_that_failed) | test(=sandbox::a_shutdown_mid_exec_still_answers_an_exec_that_finished) --no-fail-fast
     Summary [   0.045s] 3 tests run: 3 passed, 161 skipped
$ cargo nextest run -p proxenos-kernel --test integration -E test(/a_shutdown_mid_exec_stops_it|shutdown_mid/) --no-fail-fast
     Summary [   0.181s] 4 tests run: 4 passed, 160 skipped
$ cargo nextest run -p proxenos-kernel --lib -E test(=dispatch::end_after_exec_tests::exec_stop_close_reasons_are_the_pinned_table) --no-fail-fast
     Summary [   0.009s] 1 test run: 1 passed, 98 skipped
$ cargo nextest run -p proxenos-sandbox --lib -E test(=backend::control_host::tests::a_stop_mid_exec_signals_that_exec_and_writes_one_row) | test(=backend::control_host::tests::a_stop_before_the_send_never_starts_the_command) --no-fail-fast
     Summary [   2.031s] 2 tests run: 2 passed, 151 skipped
```
All GREEN. (The S8 filter is a subset of S7's, GREEN within baseline-S7.)

| splice | expected | observed | restored GREEN |
|---|---|---|---|
| S6 ready-wait break (19898b24 shape) | RED a_client_gone_during_the_setup_ready_wait_ends_it | RED (execs_after_stop left 1, right 0) | yes |
| S6b plain sleep (pre-round-1 shape) | RED same test | RED (left 1, right 0) | yes |
| S7 delete the DaemonShutdown arm | RED 3 still_answers pins | RED all 3 (request id left 0, right 4/4/5) | yes |
| S8 launch Err arm -> Err(_) => {} | RED ..._setup_that_failed; ..._launch_that_finished GREEN | as expected (left 0, right 4; finished PASS) | yes |
| S9 delete both stop.mark_ended() in control_host.rs | RED 2 sandbox lib pins | RED both ("the stop ended this exec") | yes |
| S10 if !stop.ended() -> if true | RED the shutdown-stops pin | RED sandbox::a_shutdown_mid_exec_stops_it_and_closes_the_session only (request id left 5, right 0) | yes |
| S11 "request_during_exec" -> "request_during_exec2" | RED exec_stop_close_reasons_are_the_pinned_table | RED (left "request_during_exec2", right "request_during_exec") | yes |

## S6 — ready-wait break, the 19898b24 shape (recipe_launch.rs)

Expected: RED recipe_dispatch::a_client_gone_during_the_setup_ready_wait_ends_it (execs_after_stop == 1)

```diff
diff --git a/.claude/r2-pristine/crates/proxenos-kernel/src/recipe_launch.rs b/crates/proxenos-kernel/src/recipe_launch.rs
index b2e1236f..c77720da 100644
--- a/.claude/r2-pristine/crates/proxenos-kernel/src/recipe_launch.rs
+++ b/crates/proxenos-kernel/src/recipe_launch.rs
@@ -676,18 +676,10 @@ pub async fn recipe_launch_until(
             {
                 // The stop ends the wait at once, not a poll later, and
                 // never tries the exec again: no command starts, no row.
-                Err(SandboxError::NotFound) if stop.is_stopped() => {
-                    stop.mark_ended();
-                    break Err(SandboxError::NotFound);
-                }
-                Err(SandboxError::NotFound) if tokio::time::Instant::now() < deadline => {
+                Err(SandboxError::NotFound) if tokio::time::Instant::now() < deadline && !stop.is_stopped() => {
                     tokio::select! {
-                        biased;
-                        _ = stop.stopped() => {
-                            stop.mark_ended();
-                            break Err(SandboxError::NotFound);
-                        }
                         _ = tokio::time::sleep(SETUP_READY_POLL) => {}
+                        _ = stop.stopped() => {}
                     }
                 }
                 other => break other,
```

Command:
```
$ cargo nextest run -p proxenos-kernel --test integration -E test(=recipe_dispatch::a_client_gone_during_the_setup_ready_wait_ends_it) --no-fail-fast
```

Spliced:
```
        FAIL [   0.575s] (1/1) proxenos-kernel::integration recipe_dispatch::a_client_gone_during_the_setup_ready_wait_ends_it
     Summary [   0.576s] 1 test run: 0 passed, 1 failed, 163 skipped
```

Failing assertion text:
```
    thread 'recipe_dispatch::a_client_gone_during_the_setup_ready_wait_ends_it' (28667132) panicked at crates/proxenos-kernel/tests/integration/recipe_dispatch.rs:814:5:
    assertion `left == right` failed: the stop ended the wait without trying the exec again
      left: 1
     right: 0
```

Restored (cp from .claude/r2-pristine/), same command:
```
     Summary [   0.562s] 1 test run: 1 passed, 163 skipped
```

Verdict: RED as expected.

## S6b — ready-wait arm with a plain sleep body, the pre-round-1 shape (recipe_launch.rs)

Expected: RED on the same test

```diff
diff --git a/.claude/r2-pristine/crates/proxenos-kernel/src/recipe_launch.rs b/crates/proxenos-kernel/src/recipe_launch.rs
index b2e1236f..3462f2e4 100644
--- a/.claude/r2-pristine/crates/proxenos-kernel/src/recipe_launch.rs
+++ b/crates/proxenos-kernel/src/recipe_launch.rs
@@ -676,19 +676,8 @@ pub async fn recipe_launch_until(
             {
                 // The stop ends the wait at once, not a poll later, and
                 // never tries the exec again: no command starts, no row.
-                Err(SandboxError::NotFound) if stop.is_stopped() => {
-                    stop.mark_ended();
-                    break Err(SandboxError::NotFound);
-                }
-                Err(SandboxError::NotFound) if tokio::time::Instant::now() < deadline => {
-                    tokio::select! {
-                        biased;
-                        _ = stop.stopped() => {
-                            stop.mark_ended();
-                            break Err(SandboxError::NotFound);
-                        }
-                        _ = tokio::time::sleep(SETUP_READY_POLL) => {}
-                    }
+                Err(SandboxError::NotFound) if tokio::time::Instant::now() < deadline && !stop.is_stopped() => {
+                    tokio::time::sleep(SETUP_READY_POLL).await;
                 }
                 other => break other,
             }
```

Command:
```
$ cargo nextest run -p proxenos-kernel --test integration -E test(=recipe_dispatch::a_client_gone_during_the_setup_ready_wait_ends_it) --no-fail-fast
```

Spliced:
```
        FAIL [   0.656s] (1/1) proxenos-kernel::integration recipe_dispatch::a_client_gone_during_the_setup_ready_wait_ends_it
     Summary [   0.657s] 1 test run: 0 passed, 1 failed, 163 skipped
```

Failing assertion text:
```
    thread 'recipe_dispatch::a_client_gone_during_the_setup_ready_wait_ends_it' (28669752) panicked at crates/proxenos-kernel/tests/integration/recipe_dispatch.rs:814:5:
    assertion `left == right` failed: the stop ended the wait without trying the exec again
      left: 1
     right: 0
```

Restored (cp from .claude/r2-pristine/), same command:
```
     Summary [   0.562s] 1 test run: 1 passed, 163 skipped
```

Verdict: RED as expected. (S6b.diff is against pristine; S6-restored.log is the single restore after S6+S6b.)

## S7 — shutdown answers nothing (shared.rs answer_after_watch)

Expected: RED on the two recipe_dispatch still_answers pins and sandbox::a_shutdown_mid_exec_still_answers_an_exec_that_finished

```diff
diff --git a/.claude/r2-pristine/crates/proxenos-kernel/src/dispatch/shared.rs b/crates/proxenos-kernel/src/dispatch/shared.rs
index 45ff4488..fbb599f3 100644
--- a/.claude/r2-pristine/crates/proxenos-kernel/src/dispatch/shared.rs
+++ b/crates/proxenos-kernel/src/dispatch/shared.rs
@@ -73,12 +73,6 @@ pub(crate) async fn answer_after_watch(
 ) -> Result<Option<ExecStopCause>, KernelError> {
     match gone {
         None => answer.await.map(|()| None),
-        Some(ExecStopCause::DaemonShutdown) if !stop.ended() => {
-            if let Err(e) = answer.await {
-                tracing::warn!(error = %e, "a sync door's answer during shutdown was not sent");
-            }
-            Ok(gone)
-        }
         Some(_) => Ok(gone),
     }
 }
```

Command:
```
$ cargo nextest run -p proxenos-kernel --test integration -E test(=recipe_dispatch::a_shutdown_mid_setup_still_answers_a_launch_that_finished) | test(=recipe_dispatch::a_shutdown_mid_setup_still_answers_a_setup_that_failed) | test(=sandbox::a_shutdown_mid_exec_still_answers_an_exec_that_finished) --no-fail-fast
```

Spliced:
```
        FAIL [   0.084s] (1/3) proxenos-kernel::integration recipe_dispatch::a_shutdown_mid_setup_still_answers_a_launch_that_finished
        FAIL [   0.084s] (2/3) proxenos-kernel::integration recipe_dispatch::a_shutdown_mid_setup_still_answers_a_setup_that_failed
        FAIL [   0.084s] (3/3) proxenos-kernel::integration sandbox::a_shutdown_mid_exec_still_answers_an_exec_that_finished
     Summary [   0.085s] 3 tests run: 0 passed, 3 failed, 161 skipped
```

Failing assertion text:
```
    thread 'recipe_dispatch::a_shutdown_mid_setup_still_answers_a_launch_that_finished' (28674338) panicked at crates/proxenos-kernel/tests/integration/recipe_dispatch.rs:870:5:
    assertion `left == right` failed: the launch's own request id
      left: 0
     right: 4
--
    thread 'recipe_dispatch::a_shutdown_mid_setup_still_answers_a_setup_that_failed' (28674337) panicked at crates/proxenos-kernel/tests/integration/recipe_dispatch.rs:870:5:
    thread 'sandbox::a_shutdown_mid_exec_still_answers_an_exec_that_finished' (28674339) panicked at crates/proxenos-kernel/tests/integration/sandbox.rs:1603:5:
    assertion `left == right` failed: the exec's own request id
     right: 5
```

Restored (cp from .claude/r2-pristine/), same command:
```
     Summary [   0.056s] 3 tests run: 3 passed, 161 skipped
```

Verdict: RED on all three, as expected.

## S8 — round-1 launch shape, refusals dropped (recipes.rs)

Expected: RED a_shutdown_mid_setup_still_answers_a_setup_that_failed; a_launch_that_finished stays GREEN

```diff
diff --git a/.claude/r2-pristine/crates/proxenos-kernel/src/dispatch/recipes.rs b/crates/proxenos-kernel/src/dispatch/recipes.rs
index 5ff6dcf3..ca055875 100644
--- a/.claude/r2-pristine/crates/proxenos-kernel/src/dispatch/recipes.rs
+++ b/crates/proxenos-kernel/src/dispatch/recipes.rs
@@ -632,7 +632,7 @@ pub(crate) async fn handle_launch_recipe(
                 })
                 .await?;
             }
-            Err(f) => send_error(conn, request_id, f.code, &f.message).await?,
+            Err(_) => {}
         }
         Ok(())
     })
```

Command:
```
$ cargo nextest run -p proxenos-kernel --test integration -E test(=recipe_dispatch::a_shutdown_mid_setup_still_answers_a_launch_that_finished) | test(=recipe_dispatch::a_shutdown_mid_setup_still_answers_a_setup_that_failed) --no-fail-fast
```

Spliced:
```
        PASS [   0.054s] (1/2) proxenos-kernel::integration recipe_dispatch::a_shutdown_mid_setup_still_answers_a_launch_that_finished
        FAIL [   0.054s] (2/2) proxenos-kernel::integration recipe_dispatch::a_shutdown_mid_setup_still_answers_a_setup_that_failed
     Summary [   0.055s] 2 tests run: 1 passed, 1 failed, 162 skipped
```

Failing assertion text:
```
    thread 'recipe_dispatch::a_shutdown_mid_setup_still_answers_a_setup_that_failed' (28677946) panicked at crates/proxenos-kernel/tests/integration/recipe_dispatch.rs:870:5:
    assertion `left == right` failed: the launch's own request id
      left: 0
     right: 4
```

Restored (cp from .claude/r2-pristine/), same command:
```
     Summary [   0.040s] 2 tests run: 2 passed, 162 skipped
```

Verdict: As expected: setup_that_failed RED, launch_that_finished GREEN.

## S9 — the ended flag (control_host.rs, both stop.mark_ended() lines deleted)

Expected: RED both control_host lib pins

```diff
diff --git a/.claude/r2-pristine/crates/proxenos-sandbox/src/backend/control_host.rs b/crates/proxenos-sandbox/src/backend/control_host.rs
index d181ea11..4f2b4899 100644
--- a/.claude/r2-pristine/crates/proxenos-sandbox/src/backend/control_host.rs
+++ b/crates/proxenos-sandbox/src/backend/control_host.rs
@@ -636,7 +636,6 @@ impl ControlHost {
                     "exec_request not sent: the command never started",
                 )
                 .await;
-                stop.mark_ended();
                 return Err(SandboxError::Backend(STOPPED_DETAIL.into()));
             }
             Ok(Some(Ok(()))) => {}
@@ -731,7 +730,6 @@ impl ControlHost {
                     let _ = stderr_collector.await;
                     self.audit_exec_failed(sandbox_id, &argv_hash, cause.reason_str(), &observed)
                         .await;
-                    stop.mark_ended();
                     return Err(SandboxError::Backend(STOPPED_DETAIL.into()));
                 }
                 let elapsed = started_at.elapsed();
```

Command:
```
$ cargo nextest run -p proxenos-sandbox --lib -E test(=backend::control_host::tests::a_stop_mid_exec_signals_that_exec_and_writes_one_row) | test(=backend::control_host::tests::a_stop_before_the_send_never_starts_the_command) --no-fail-fast
```

Spliced:
```
        FAIL [   0.024s] (1/2) proxenos-sandbox backend::control_host::tests::a_stop_before_the_send_never_starts_the_command
        FAIL [   2.031s] (2/2) proxenos-sandbox backend::control_host::tests::a_stop_mid_exec_signals_that_exec_and_writes_one_row
     Summary [   2.031s] 2 tests run: 0 passed, 2 failed, 151 skipped
```

Failing assertion text:
```
    thread 'backend::control_host::tests::a_stop_before_the_send_never_starts_the_command' (28681201) panicked at crates/proxenos-sandbox/src/backend/control_host.rs:3459:9:
    the stop ended this exec

--
    thread 'backend::control_host::tests::a_stop_mid_exec_signals_that_exec_and_writes_one_row' (28681202) panicked at crates/proxenos-sandbox/src/backend/control_host.rs:3366:9:
```

Restored (cp from .claude/r2-pristine/), same command:
```
     Summary [   2.033s] 2 tests run: 2 passed, 151 skipped
```

Verdict: RED on both, as expected.

## S10 — the ended flag on the answer side (shared.rs, if !stop.ended() -> if true)

Expected: RED on the kernel pin where shutdown STOPS an exec and the client gets only request-0 unavailable

```diff
diff --git a/.claude/r2-pristine/crates/proxenos-kernel/src/dispatch/shared.rs b/crates/proxenos-kernel/src/dispatch/shared.rs
index 45ff4488..9a3055bd 100644
--- a/.claude/r2-pristine/crates/proxenos-kernel/src/dispatch/shared.rs
+++ b/crates/proxenos-kernel/src/dispatch/shared.rs
@@ -73,7 +73,7 @@ pub(crate) async fn answer_after_watch(
 ) -> Result<Option<ExecStopCause>, KernelError> {
     match gone {
         None => answer.await.map(|()| None),
-        Some(ExecStopCause::DaemonShutdown) if !stop.ended() => {
+        Some(ExecStopCause::DaemonShutdown) if true => {
             if let Err(e) = answer.await {
                 tracing::warn!(error = %e, "a sync door's answer during shutdown was not sent");
             }
```

Command:
```
$ cargo nextest run -p proxenos-kernel --test integration -E test(/a_shutdown_mid_exec_stops_it|shutdown_mid/) --no-fail-fast
```

Spliced:
```
        PASS [   0.064s] (1/4) proxenos-kernel::integration sandbox::a_shutdown_mid_exec_still_answers_an_exec_that_finished
        PASS [   0.067s] (2/4) proxenos-kernel::integration recipe_dispatch::a_shutdown_mid_setup_still_answers_a_setup_that_failed
        PASS [   0.068s] (3/4) proxenos-kernel::integration recipe_dispatch::a_shutdown_mid_setup_still_answers_a_launch_that_finished
        FAIL [   0.193s] (4/4) proxenos-kernel::integration sandbox::a_shutdown_mid_exec_stops_it_and_closes_the_session
     Summary [   0.194s] 4 tests run: 3 passed, 1 failed, 160 skipped
```

Failing assertion text:
```
    thread 'sandbox::a_shutdown_mid_exec_stops_it_and_closes_the_session' (28685628) panicked at crates/proxenos-kernel/tests/integration/handshake.rs:1482:5:
    assertion `left == right` failed
      left: 5
     right: 0
```

Restored (cp from .claude/r2-pristine/), same command:
```
     Summary [   0.198s] 4 tests run: 4 passed, 160 skipped
```

Verdict: RED: sandbox::a_shutdown_mid_exec_stops_it_and_closes_the_session (expect_error at handshake.rs:1482 got the exec's request id 5 before the loop's request-0 unavailable). The three still_answers pins stay GREEN, as they should. Finding: that is the ONLY kernel pin for this guard. No kernel integration test drives a daemon shutdown that ENDS a recipe launch (setup-ready wait or setup exec stopped by shutdown) and asserts the client gets only request-0 unavailable. The only shutdown.cancel() uses in tests/integration are handshake.rs (harness + shutdown_signals_unavailable), recipe_dispatch.rs:864 (the still_answers helper) and sandbox.rs:1575/1597. The launch door's ended-on-shutdown behavior under S10 is therefore not pinned at the kernel level. (Build warning under this splice: unused variable stop.)

## S11 — close-reason literal (dispatch/mod.rs end_after_exec)

Expected: RED dispatch::end_after_exec_tests::exec_stop_close_reasons_are_the_pinned_table

```diff
diff --git a/.claude/r2-pristine/crates/proxenos-kernel/src/dispatch/mod.rs b/crates/proxenos-kernel/src/dispatch/mod.rs
index b483722a..3d535193 100644
--- a/.claude/r2-pristine/crates/proxenos-kernel/src/dispatch/mod.rs
+++ b/crates/proxenos-kernel/src/dispatch/mod.rs
@@ -479,7 +479,7 @@ fn end_after_exec(
     *close_reason = match gone {
         ExecStopCause::DaemonShutdown => return None,
         ExecStopCause::ClientDisconnected => "client_disconnect",
-        ExecStopCause::RequestDuringExec => "request_during_exec",
+        ExecStopCause::RequestDuringExec => "request_during_exec2",
     };
     Some(Ok(()))
 }
```

Command:
```
$ cargo nextest run -p proxenos-kernel --lib -E test(=dispatch::end_after_exec_tests::exec_stop_close_reasons_are_the_pinned_table) --no-fail-fast
```

Spliced:
```
        FAIL [   0.007s] (1/1) proxenos-kernel dispatch::end_after_exec_tests::exec_stop_close_reasons_are_the_pinned_table
     Summary [   0.007s] 1 test run: 0 passed, 1 failed, 98 skipped
```

Failing assertion text:
```
    thread 'dispatch::end_after_exec_tests::exec_stop_close_reasons_are_the_pinned_table' (28688503) panicked at crates/proxenos-kernel/src/dispatch/mod.rs:894:13:
    assertion `left == right` failed: RequestDuringExec
      left: "request_during_exec2"
     right: "request_during_exec"
```

Restored (cp from .claude/r2-pristine/), same command:
```
     Summary [   0.008s] 1 test run: 1 passed, 98 skipped
```

Verdict: RED as expected.

## Final tree check

Every file under .claude/r2-pristine/ is byte-identical (cmp) to its working-tree copy.

```
$ git diff | shasum
5874964f384f15bdedcb7f3ab9a4fb90df876aca  -
$ cat .claude/r2-pristine.diff.sha
5874964f384f15bdedcb7f3ab9a4fb90df876aca  -
```

git diff | shasum = 5874964f384f15bdedcb7f3ab9a4fb90df876aca: MATCHES .claude/r2-pristine.diff.sha

## S10' (launch door)

Splice: `answer_after_watch` in crates/proxenos-kernel/src/dispatch/shared.rs answers even an operation the shutdown stop ended (log: .claude/r2-splice-logs/S10p.diff).

```diff
-        Some(ExecStopCause::DaemonShutdown) if !stop.ended() => {
+        Some(ExecStopCause::DaemonShutdown) if true => {
```

Command (bounded with `perl -e 'alarm 900; exec @ARGV' --`; `--no-fail-fast` added to the spliced run):
```
cargo nextest run -p proxenos-kernel --test integration -E 'test(=recipe_dispatch::a_shutdown_mid_setup_stops_it_and_answers_only_unavailable) | test(=sandbox::a_shutdown_mid_exec_stops_it_and_closes_the_session)'
```

Baseline (pristine; .claude/r2-splice-logs/S10p-baseline.log):
```
        PASS [   0.041s] (1/2) proxenos-kernel::integration recipe_dispatch::a_shutdown_mid_setup_stops_it_and_answers_only_unavailable
        PASS [   0.167s] (2/2) proxenos-kernel::integration sandbox::a_shutdown_mid_exec_stops_it_and_closes_the_session
     Summary [   0.168s] 2 tests run: 2 passed, 163 skipped
```

Spliced (.claude/r2-splice-logs/S10p.log):
```
        FAIL [   0.059s] (1/2) proxenos-kernel::integration recipe_dispatch::a_shutdown_mid_setup_stops_it_and_answers_only_unavailable
        FAIL [   0.185s] (2/2) proxenos-kernel::integration sandbox::a_shutdown_mid_exec_stops_it_and_closes_the_session
     Summary [   0.187s] 2 tests run: 0 passed, 2 failed, 163 skipped
```

Failing assertion text (both at `expect_error`'s `assert_eq!(frame.request_id, req_id)`; the first frame is the stopped request's answer, not request 0's `unavailable`):
```
    thread 'recipe_dispatch::a_shutdown_mid_setup_stops_it_and_answers_only_unavailable' (28699815) panicked at crates/proxenos-kernel/tests/integration/handshake.rs:1482:5:
    assertion `left == right` failed
      left: 4
     right: 0

    thread 'sandbox::a_shutdown_mid_exec_stops_it_and_closes_the_session' (28699816) panicked at crates/proxenos-kernel/tests/integration/handshake.rs:1482:5:
    assertion `left == right` failed
      left: 5
     right: 0
```

Restored (cp from .claude/r2-pristine/; .claude/r2-splice-logs/S10p-restored.log):
```
        PASS [   0.053s] (1/2) proxenos-kernel::integration recipe_dispatch::a_shutdown_mid_setup_stops_it_and_answers_only_unavailable
        PASS [   0.179s] (2/2) proxenos-kernel::integration sandbox::a_shutdown_mid_exec_stops_it_and_closes_the_session
     Summary [   0.180s] 2 tests run: 2 passed, 163 skipped
```

Tree check: every file under .claude/r2-pristine/ cmp-identical to the working tree.
```
$ git diff | shasum
43fe926c7599547a203c6a8a7c6bb2f05fd1bed8  -
$ cat .claude/r2-pristine.diff.sha
43fe926c7599547a203c6a8a7c6bb2f05fd1bed8  -
```
MATCHES.

Verdict: both RED as expected (launch door: request 4; exec door: request 5).
