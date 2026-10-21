# Splice report 2: does `moved_door_never_follows_a_symlink` catch S6? (ebe04039)

Verifier (not the author). Host: macOS (darwin). Worktree: `<repo>/.claude/worktrees/rr-ssh-door-splice`, detached at `ebe04039`. It was clean before checkout and clean after.

## Verdict

| Splice | Result | Red tests |
|---|---|---|
| control @ebe04039 (before) | GREEN | 74/74 passed |
| `S6a@ebe04039` | **CAUGHT** (73 passed, 1 failed) | `moved_door_never_follows_a_symlink` |
| `S6b@ebe04039` | **CAUGHT** (72 passed, 2 failed) | `moved_door_table`, `moved_door_never_follows_a_symlink` |
| control @ebe04039 (after) | GREEN | 74/74 passed, `git status --short` empty |

At 5a3a16a7, all 73 tests survived S6a. The new test closes that gap. Under both splices its control assertion (enable.rs:1895, "one file, two spellings") still passed, and the failure came at the discriminating assertion (enable.rs:1904). So the failure comes from the comparison changing, not from fixture setup.

## S6a@ebe04039: canonicalize, falling back to the lexical path on error

```diff
@@ -340,7 +340,7 @@ pub fn moved_door_warning(path: &Path, current_door: Option<&Path>) -> Option<St
 fn moved_door<'a>(include: &str, current_door: Option<&'a Path>) -> Option<(String, &'a Path)> {
     let frozen = embedded_identity_agent(include)?;
     let current = current_door?;
-    (Path::new(&frozen) != current).then_some((frozen, current))
+    (std::fs::canonicalize(&frozen).unwrap_or_else(|_| std::path::PathBuf::from(&frozen)) != std::fs::canonicalize(current).unwrap_or_else(|_| current.to_path_buf())).then_some((frozen, current))
 }
```

Red:
- `proxenos-ssh::bin/proxenos-ssh enable::tests::moved_door_never_follows_a_symlink`, panicked at `crates/proxenos-ssh/src/enable.rs:1904:9`: `assertion failed: moved_door(&include, Some(&current)).is_some()`

## S6b@ebe04039: canonicalize, then compare with `.ok()`

```diff
@@ -340,7 +340,7 @@ pub fn moved_door_warning(path: &Path, current_door: Option<&Path>) -> Option<St
 fn moved_door<'a>(include: &str, current_door: Option<&'a Path>) -> Option<(String, &'a Path)> {
     let frozen = embedded_identity_agent(include)?;
     let current = current_door?;
-    (Path::new(&frozen) != current).then_some((frozen, current))
+    (std::fs::canonicalize(&frozen).ok() != std::fs::canonicalize(current).ok()).then_some((frozen, current))
 }
```

Red:
- `proxenos-ssh::bin/proxenos-ssh enable::tests::moved_door_table`, panicked at `enable.rs:1872:13`: `assertion left == right failed: another runtime dir` (left: false, right: true). This was already red at 5a3a16a7. Neither path exists, so `None == None`.
- `proxenos-ssh::bin/proxenos-ssh enable::tests::moved_door_never_follows_a_symlink`, panicked at `enable.rs:1904:9`: `assertion failed: moved_door(&include, Some(&current)).is_some()`

## Scope notes

- The new test is `#[cfg(unix)]` and was observed only on macOS. It does not run on Windows. That matches the Unix-only host agent door, but the Windows lane has no symlink pin.
- A tempdir under `/var/folders/...` on macOS is itself reached through the `/var -> /private/var` symlink. The test's two spellings differ at the `alias`/`real` component, and both sides carry the same `/var` prefix, so that prefix does not affect the result.

## Commands

```
git -C <repo>/.claude/worktrees/rr-ssh-door-splice status --short   # empty
git -C <repo>/.claude/worktrees/rr-ssh-door-splice checkout --detach ebe04039
cd <repo>/.claude/worktrees/rr-ssh-door-splice
cargo nextest run -p proxenos-ssh --no-fail-fast                          # control: 74/74
python3 -I <scratch>/splice2/splice.py crates/proxenos-ssh/src/enable.rs '<old>' '<S6a new>'   # exact-match replacement, count asserted == 1
git diff > <scratch>/splice2/S6a.diff
cargo nextest run -p proxenos-ssh --no-fail-fast > <scratch>/splice2/S6a.log   # 73 pass / 1 fail
git checkout -- crates/proxenos-ssh/src/enable.rs && git diff --quiet
python3 -I <scratch>/splice2/splice.py crates/proxenos-ssh/src/enable.rs '<old>' '<S6b new>'
git diff > <scratch>/splice2/S6b.diff
cargo nextest run -p proxenos-ssh --no-fail-fast > <scratch>/splice2/S6b.log   # 72 pass / 2 fail
git checkout -- crates/proxenos-ssh/src/enable.rs && git diff --quiet
cargo nextest run -p proxenos-ssh --no-fail-fast                          # control after: 74/74
git status --short                                                        # empty
```

`<scratch>` = `<scratch>`. The logs and diffs are kept there.
