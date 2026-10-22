# Re-splice results (t13/03, head f3f63eb6), 2026-10-20

Verifier: a fresh non-author subagent (Opus 5.5). Logs and diffs: `.claude/resplice-logs/`.
Restore after each splice: `git show HEAD:<path> > <path>`; `git status --short` was empty after each restore and at the end.

## Baseline (HEAD, unspliced): GREEN
- `cargo nextest run -p proxenos-sandbox --lib -E 'test(/stop/)'`: 11 passed (`base-stop.log`)
- `... -E 'test(/wall|deadline|never_drains|zero_wall/)'`: 10 passed (`base-wall.log`)
- `cargo nextest run -p proxenos-kernel --test integration -E 'test(=sandbox::a_shutdown_mid_exec_still_answers_an_exec_that_finished)'`: 1 passed (`base-kernel.log`)
- AVF `native_macos_vm::vm_exec_caller_stop` (built, signed, `PROXENOS_LIVE_AVF_TESTS=1`): ok, `stop -> return in 358.625µs` (`base-avf.log`)

## S1': exit-wait stop arm never fires: RED
Diff (`S1.diff`), crates/proxenos-sandbox/src/backend/control_host.rs:
```
-            _ = deadline_or_never() => Err(None),
-            cause = stop.stopped() => Err(Some(cause)),
+            _ = deadline_or_never() => Err(None::<crate::exec::ExecStopCause>),
+            _ = std::future::pending::<()>() => unreachable!(),
```
The `None::<ExecStopCause>` annotation was needed for the code to compile (E0282) and changes no behaviour.
- stop filter: 9 passed, **2 TIMEOUT at 360 s** (`a_stop_mid_exec_signals_that_exec_and_writes_one_row`, `an_exit_just_after_the_stop_is_still_client_disconnected`) (`S1-stop.log`)
- AVF live leg: **FAILED**, `stop -> return in 117.56 s`, panic exec_stop.rs:119 `AVF: the stopped error: Backend("control channel closed before exit_frame")` (`S1-avf.log`)

## S1'': wall clock under S1': stayed GREEN (as predicted)
- wall filter: 10 passed (`S1pp-wall.log`)

## S2': send-race stop removed: RED
Diff (`S2.diff`):
```
-        let sent = tokio::select! {
+        let sent: Result<_, crate::exec::ExecStopCause> = tokio::select! {
             biased;
-            cause = stop.stopped() => Err(cause),
```
The type annotation was needed for the code to compile.
- stop filter: 9 passed, **1 FAIL** `a_stop_before_the_send_never_starts_the_command` (control_host.rs:3450 "no request was sent"), **1 TIMEOUT at 360 s** `a_stop_during_a_parked_send_never_starts_the_command` (`S2-stop.log`)

## S5: shutdown answer block deleted: RED
Diff (`S5.diff`): crates/proxenos-kernel/src/dispatch/sandbox.rs, the `if gone == Some(ExecStopCause::DaemonShutdown) && let Ok(report) = &result { conn.send(..).await?; }` block was removed.
- kernel test: **FAIL** tests/integration/sandbox.rs:1603 `the exec's own request id`, left 0, right 5 (`S5-kernel.log`)

## Final restore: GREEN
- sandbox stop+wall union: 19 passed (`final-sandbox.log`); kernel test: 1 passed (`final-kernel.log`)
- AVF leg rebuilt (proxenos-sandbox recompiled), re-signed: ok, `stop -> return in 696.542µs` (`final-avf.log`)
- `git status --short`: empty (no modified tracked file)
