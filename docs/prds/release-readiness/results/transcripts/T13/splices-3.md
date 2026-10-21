# Splice report 3 — S3@55d2d769

- Verifier: splice verifier (not the author), worktree `.claude/worktrees/rr-ssh-door-splice` (detached), 2026-10-18
- Head: `55d2d7690dcb4fde1f64eb61787ab3e8355cb990` (pre-check `git status --short`: clean)
- Control: `cargo nextest run -p proxenos-ssh` (full crate) — **75 run, 75 passed, 0 skipped**

## Splice S3 — `stale_include_warning`'s `plain_update` loses the moved-door clause

```diff
@@ -293,8 +293,7 @@ pub fn stale_include_warning(
     };
     let plain_update = unedited_generated_form(&existing, on_windows) == Some(form)
         && current_exe.and_then(Path::to_str) == Some(exe.as_str())
-        && !(door && on_windows)
-        && moved_door(&existing, current_door).is_none();
+        && !(door && on_windows);
     let force = if plain_update { "" } else { " --force" };
     Some(format!(
         "proxenos-ssh: warning: {} (if your ssh config includes it) was written by an earlier \
```
(file: `crates/proxenos-ssh/src/enable.rs`; compiles with one `warning: unused variable: current_door`)

## Result under the splice — 75 run, 73 passed, **2 failed**

- `proxenos-ssh::bin/proxenos-ssh enable::tests::a_stale_include_asks_for_force_only_when_its_door_moved` — the TARGET; panicked at `crates/proxenos-ssh/src/enable.rs:1949:13`
- `proxenos-ssh::cli dial_warns_about_a_moved_door_and_proceeds` — expected red; panicked at `crates/proxenos-ssh/tests/cli.rs:1044:13`

No other test went red. Verdict: the target test DISCRIMINATES S3 (plus the expected CLI twin).

## Revert

`git checkout --` was refused by the destructive-git hook; the exact two lines were restored by a targeted edit.
After restore: `git status --short` clean, HEAD still `55d2d769`, full crate **75/75 passed**.
No commits, pushes, stash, or rm.
