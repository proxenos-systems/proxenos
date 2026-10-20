# t7/05 splice verifier results — AVF tier (the Mac)

Head under test: e8e94c112ed5efd962c2b65bc9f3c466bb138bfd. Verifier: non-author (Opus 5.5 subagent), 2026-10-19.
Test: `native_macos_vm::vm_per_exec_wall_clock` (integration binary `target/debug/deps/integration-de40b2eb1a64424f`).
`PROXENOS_PREBUILT_MACOS_GUEST_IMAGE` unset for every build; Docker available.

Per run:
1. `cargo test -p proxenos-sandbox --test integration --no-run > .claude/splices/<run>-build.log 2>&1`
2. `bash scripts/codesign-proxd-macos.sh target/debug/deps/integration-de40b2eb1a64424f` (ad-hoc; virtualization entitlement verified each run)
3. `PROXENOS_LIVE_AVF_TESTS=1 ./target/debug/deps/integration-de40b2eb1a64424f --exact native_macos_vm::vm_per_exec_wall_clock --nocapture > .claude/splices/<run>-test.log 2>&1`

Restore after each splice: `git show HEAD:<path> > <path>`, then `git diff --quiet` (passed each time).

## Run 0 — control, clean head

- Splice: none.
- Exit code: 0. Build 4 s (already built), test 13 s.
- `AVF-EXEC-WALL: elapsed 3.0023815s at a 3s wall; deadline -> exit observed in 2.3815ms`
- `test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 71 filtered out; finished in 12.25s`
- Verdict: **GREEN**
- Logs: `.claude/splices/run0-build.log`, `.claude/splices/run0-test.log`

## Run 1 — S1: host deadline out (`control_host.rs`)

```diff
diff --git a/crates/proxenos-sandbox/src/backend/control_host.rs b/crates/proxenos-sandbox/src/backend/control_host.rs
index b6b7769b..f336e933 100644
--- a/crates/proxenos-sandbox/src/backend/control_host.rs
+++ b/crates/proxenos-sandbox/src/backend/control_host.rs
@@ -589,11 +589,7 @@ impl ControlHost {
         // add to the clock (the wire carries any u64) is no deadline.
         // (`is_zero`, not `wall_time_ms == 0`: a sub-millisecond wall time
         // is a deadline, never a silently disabled one.)
-        let deadline = if command.wall_time.is_zero() {
-            None
-        } else {
-            tokio::time::Instant::now().checked_add(command.wall_time)
-        };
+        let deadline: Option<tokio::time::Instant> = None;
         let want_stdout = command.capture_stdout;
         let want_stderr = command.capture_stderr;
         // The request's own send is under the deadline too: a guest that
```

- Exit code: 101. Build 3 s (recompiled proxenos-sandbox), test 28 s.
- `AVF-EXEC-WALL:` line: absent (the panic precedes it).
- `test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 71 filtered out; finished in 26.99s`
- `panicked at crates/proxenos-sandbox/tests/integration/exec_wall_clock.rs:89:21:`
  `called \`Result::unwrap()\` on an \`Err\` value: "exec_in([\"sh\", \"-c\", \"sleep 30; true\"]) never returned"`
- Verdict: **RED-other** — red because of the splice, but not at the assertion the brief
  predicted. The brief expected the past-wall exec to run to completion and fail
  "an exec past its wall time is stopped" with `(Some(0), None)`. That message can't
  be reached: the test's host-side cap (`capped`: wall + 20 s = 23 s) is shorter than the
  exec's `sleep 30`, so with no deadline the cap fires first and `over.unwrap()` panics
  at :89 with "never returned". The failure still comes from the removed deadline (the
  past-wall exec was never stopped). The caller should rule whether this counts as
  discrimination or whether the brief's expectation and the test's cap need lining up.
- Logs: `.claude/splices/run1-build.log`, `.claude/splices/run1-test.log`, diff `.claude/splices/run1-S1.diff`

## Run 2 — S2: entrypoint per-exec signal out (`linux.rs` `signal_exec_group` no-op)

```diff
diff --git a/crates/proxenos-agent-entrypoint/src/linux.rs b/crates/proxenos-agent-entrypoint/src/linux.rs
index 63718d71..bda3b092 100644
--- a/crates/proxenos-agent-entrypoint/src/linux.rs
+++ b/crates/proxenos-agent-entrypoint/src/linux.rs
@@ -1979,15 +1979,7 @@ impl Drop for ExecGroupEntry<'_> {
 }
 
 fn signal_exec_group(groups: &ExecGroups, exec_id: i64, signal: i32) {
-    let groups = lock_exec_groups(groups);
-    if let Some(&pgid) = groups.get(&exec_id) {
-        // SAFETY: kill(2) with a negative pid signals that process group;
-        // scalar arguments only. See `ExecGroups` for why the group is
-        // this exec's.
-        unsafe {
-            libc::kill(-pgid, signal);
-        }
-    }
+    let _ = (groups, exec_id, signal);
 }
 
 fn handle_exec_request(
```

- Exit code: 101. Build 50 s (embedded guest image rebuilt), test 18 s.
- `AVF-EXEC-WALL: elapsed 13.005233833s at a 3s wall; deadline -> exit observed in 10.005233833s`
  (= two 5 s graces: the exec was released only after the unconfirmed stop)
- `test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 71 filtered out; finished in 17.10s`
- `panicked at crates/proxenos-sandbox/tests/integration/exec_wall_clock.rs:100:5:`
  `AVF: the guest confirmed the SIGTERM within one grace (elapsed 13.005233833s)`
- Verdict: **RED-as-expected**
- Logs: `.claude/splices/run2-build.log`, `.claude/splices/run2-test.log`, diff `.claude/splices/run2-S2.diff`

## Run 3 — S3: sandbox-wide reach out (`linux.rs` `exec_id == 0` arm, `kill(-1)` → `kill(0)`)

```diff
diff --git a/crates/proxenos-agent-entrypoint/src/linux.rs b/crates/proxenos-agent-entrypoint/src/linux.rs
index 63718d71..8956a52d 100644
--- a/crates/proxenos-agent-entrypoint/src/linux.rs
+++ b/crates/proxenos-agent-entrypoint/src/linux.rs
@@ -1334,7 +1334,7 @@ fn control_loop(
                     // every process this one may signal, which in the
                     // sandbox's PID namespace (or VM) is the sandbox.
                     unsafe {
-                        libc::kill(-1, req.signal);
+                        libc::kill(0, req.signal);
                         libc::kill(libc::getpid(), req.signal);
                     }
                 } else {
```

- Exit code: 101. Build 48 s (embedded guest image rebuilt), test 19 s.
- `AVF-EXEC-WALL: elapsed 3.003837209s at a 3s wall; deadline -> exit observed in 3.837209ms`
- `test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 71 filtered out; finished in 17.65s`
- `panicked at crates/proxenos-sandbox/tests/integration/exec_wall_clock.rs:192:5:`
  `assertion \`left == right\` failed: AVF: the sandbox-wide SIGKILL reaches a finished exec's leftover`
  `left: "1"` / `right: "0"`
- Verdict: **RED-as-expected**
- Logs: `.claude/splices/run3-build.log`, `.claude/splices/run3-test.log`, diff `.claude/splices/run3-S3.diff`

## Run 4 — post-restore control (extra; confirms the restored tree and rebuilt guest image)

- Splice: none (after the S3 restore).
- Exit code: 0. Build 45 s (guest image rebuilt from HEAD sources), test 15 s.
- `AVF-EXEC-WALL: elapsed 3.00379075s at a 3s wall; deadline -> exit observed in 3.79075ms`
- `test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 71 filtered out; finished in 13.25s`
- Verdict: **GREEN**
- Logs: `.claude/splices/run4-postrestore-build.log`, `.claude/splices/run4-postrestore-test.log`

## Final `git status --porcelain`

```
```

(empty output: the tree is clean; `.claude/splices/` is untracked-ignored)
