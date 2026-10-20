# t7/05 AVF splice verification on cad77539 (non-author verifier)

Head: cad77539f40f22676ab385f5b345afee81c0c62a (pushed). Tree clean before start.
Test: `native_macos_vm::vm_per_exec_wall_clock` (proxenos-sandbox `integration` binary).
Runner (per run, PROXENOS_PREBUILT_MACOS_GUEST_IMAGE unset):
1. `cargo test -p proxenos-sandbox --test integration --no-run > .claude/splices/<tag>-build.log`
2. `bash scripts/codesign-proxd-macos.sh target/debug/deps/integration-de40b2eb1a64424f`
3. `PROXENOS_LIVE_AVF_TESTS=1 target/debug/deps/integration-de40b2eb1a64424f --exact native_macos_vm::vm_per_exec_wall_clock --nocapture > .claude/splices/<tag>-test.log 2>&1`

Each build log shows `Compiling proxenos-sandbox` (no guest-image rebuild: the
entrypoint's non-test code is unchanged since e8e94c11, see below).

## Run 0' — GREEN control (clean head)
- Exit code: 0
- `AVF-EXEC-WALL: elapsed 3.001912375s at a 3s wall; deadline -> exit observed in 1.912375ms`
- `test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 71 filtered out; finished in 12.24s`
- panicked at: none
- Verdict: **GREEN**
- Logs: .claude/splices/run0p-cad77539-build.log, .claude/splices/run0p-cad77539-test.log
- Elapsed: 19 s total (test 14 s)

## Run 1' — S1 host deadline out (control_host.rs)
Splice (saved before restore: .claude/splices/run1p-cad77539-S1.diff):
```diff
@@ -588,11 +588,8 @@ impl ControlHost {
-        let deadline = if command.wall_time.is_zero() {
-            None
-        } else {
-            tokio::time::Instant::now().checked_add(command.wall_time)
-        };
+        let deadline: Option<tokio::time::Instant> = None;
+        let _ = command.wall_time;
```
- Exit code: 101
- `AVF-EXEC-WALL:` line: absent (the past-wall exec was never stopped)
- `panicked at crates/proxenos-sandbox/tests/integration/exec_wall_clock.rs:89:21:`
  `called `Result::unwrap()` on an `Err` value: "exec_in([\"sh\", \"-c\", \"sleep 30; true\"]) never returned"`
- `test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 71 filtered out; finished in 26.99s`
- Verdict: **RED-as-expected** (the host-side wall+20 s cap fired before the `sleep 30`)
- Logs: .claude/splices/run1p-cad77539-build.log, .claude/splices/run1p-cad77539-test.log
- Elapsed: 32 s total (test 28 s)
- Restored with `git show HEAD:crates/proxenos-sandbox/src/backend/control_host.rs > …`; `git diff --quiet` → 0.

## Run 2' — GREEN control after restore
- Exit code: 0
- `AVF-EXEC-WALL: elapsed 3.00271075s at a 3s wall; deadline -> exit observed in 2.71075ms`
- `test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 71 filtered out; finished in 12.20s`
- panicked at: none
- Verdict: **GREEN**
- Logs: .claude/splices/run2p-cad77539-build.log, .claude/splices/run2p-cad77539-test.log
- Elapsed: 17 s total (test 13 s)

## Entrypoint S2/S3 not rerun — diff check
`git diff e8e94c11 cad77539 -- crates/proxenos-agent-entrypoint/src/linux.rs`: ONE hunk
(`@@ -4971,25 +4971,37 @@ mod tests {`), inside `#[cfg(test)] mod tests` which spans
lines 3159–5028 (EOF; its closing brace at 5028 is the only top-level line after 3159).
The hunk only changes the leader-pid parse (stdout-only, newline-buffered) and the
leader-gone sync (keyed on /proc start time). Verdict: every hunk is inside `mod tests`;
the entrypoint's non-test code is identical, so the e8e94c11 S2/S3 results carry.

## Final state
`git status --porcelain`: (empty)
