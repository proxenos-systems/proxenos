# Splice verifier report: rr-ssh-door-identityagent

Head under test: `5a3a16a7384984c6b1b3cd84c4c2c3cd96e44487`. Verifier: a separate session (Opus 5.5), not the author.
Splice worktree: `<repo>/.claude/worktrees/rr-ssh-door-splice` (detached at the head, left in place and clean).
Host: macOS (darwin). The cli pin is `cfg(unix)`, so it ran here. The Windows `None` arm was not exercised.

## Instrument choice

I hand-spliced every splice and did not use `panoptest check integrity-file`. That gate runs cargo-mutants over a whole file. `enable.rs` is more than 1800 lines, so the sweep would take hours, against the ~3.5 mutants/min measured in future/0072. It would also generate none of S3–S6: S3 drops a clause, S4 and S5 rewire `main.rs`, and S6 adds canonicalization. Those are semantic mutations, which CLAUDE.md says stay hand-spliced. S1 and S2 are mutant-shaped, but a file-wide sweep just to reach them was not worth its cost.

Splice ids are `<Sn>@5a3a16a7`.

## Control

- Before the splices: `cargo nextest run -p proxenos-ssh --no-fail-fast`, exit 0, **73 run, 73 passed, 0 skipped**. All three pins ran and PASSED: `enable::tests::moved_door_table`, `cli dial_warns_about_a_moved_door_and_proceeds`, and `cli dial_warns_once_about_a_stale_include_and_proceeds`.
- After all reverts: the same command rebuilt `proxenos-ssh` and gave exit 0, **73/73 passed**. `git status --short` is empty.

## Splices

Every run rebuilt `proxenos-ssh` (one `Compiling proxenos-ssh` line per log). A run exiting 100 means tests failed, not that the build failed.

### S1@5a3a16a7: `moved_door` always returns `None`. CAUGHT (2 red)
```diff
-    (Path::new(&frozen) != current).then_some((frozen, current))
+    let _ = (frozen, current);
+    None
```
- `enable::tests::moved_door_table`: enable.rs:1873, `failed: another runtime dir`, left false / right true.
- `cli dial_warns_about_a_moved_door_and_proceeds`: cli.rs:1031 (`lines.len()`), case `moved`, left 1 / right 2.

### S2@5a3a16a7: `!=` becomes `==` (inverted). CAUGHT (2 red)
```diff
-    (Path::new(&frozen) != current).then_some((frozen, current))
+    (Path::new(&frozen) == current).then_some((frozen, current))
```
- `moved_door_table`: enable.rs:1872, `failed: the same door`, left true / right false.
- `dial_warns_about_a_moved_door_and_proceeds`: cli.rs:1031, case `moved`, left 1 / right 2.

### S3@5a3a16a7: `stale_include_warning` drops the moved-door clause. CAUGHT (1 red; this proves pin 3)
```diff
-        && !(door && on_windows)
-        && moved_door(&existing, current_door).is_none();
+        && !(door && on_windows);
```
- `dial_warns_about_a_moved_door_and_proceeds`: cli.rs:1044 (`ends_with(tail)`), case `stale and moved`. The line ended `enable --identity-agent` where the pin expects `... --identity-agent --force`.

### S4@5a3a16a7: `main.rs` passes `None` as the door to `moved_door_warning`. CAUGHT (1 red)
```diff
-                let moved = enable::moved_door_warning(&include, door.as_deref());
+                let moved = enable::moved_door_warning(&include, None);
```
- `dial_warns_about_a_moved_door_and_proceeds`: cli.rs:1031, case `moved`, left 1 / right 2.

### S5@5a3a16a7: `main.rs` prints only the moved line when both fire. CAUGHT (1 red)
```diff
+                let stale = if moved.is_some() { None } else { stale };
                 for warning in stale.into_iter().chain(moved) {
```
- `dial_warns_about_a_moved_door_and_proceeds`: cli.rs:1031, case `stale and moved`, left 2 / right 3.

### S6: `moved_door` canonicalizes both sides. Two forms were run.

**S6b@5a3a16a7: canonicalize, then compare with `.ok()`. CAUGHT (1 red)**
```diff
-    (Path::new(&frozen) != current).then_some((frozen, current))
+    (std::fs::canonicalize(&frozen).ok() != std::fs::canonicalize(current).ok()).then_some((frozen, current))
```
- `moved_door_table`: enable.rs:1872, `failed: another runtime dir`, left false / right true. Neither path in the table exists, so both sides become `None` and compare equal. This red comes from the error handling, not from the symlink row.

**S6a@5a3a16a7: canonicalize, falling back to the lexical path on error. SURVIVED (73/73 green)**
```diff
-    (Path::new(&frozen) != current).then_some((frozen, current))
+    (std::fs::canonicalize(&frozen).unwrap_or_else(|_| std::path::PathBuf::from(&frozen)) != std::fs::canonicalize(current).unwrap_or_else(|_| current.to_path_buf())).then_some((frozen, current))
```
This is the realistic form of S6, and no test goes red.

## Survivors and gaps (reported, no tests added)

1. **S6a survives.** "Compared as paths, never resolved" is not pinned against a resolve-with-fallback implementation.
   - The table's `a symlinked spelling` row (`/private/run/user/1000/...`) uses paths that do not exist. `canonicalize` fails on them, the fallback gives back the lexical path, and the row passes.
   - In the cli test, the "not moved" case has the frozen door and the current door identical as text (both `/var/folders/...` tempdir paths, and both the bound socket). The two canonicalize to the same path, so no case ever has two different spellings of one existing door.
   - Discriminating S6a needs a row or case where the frozen door and the current door are different spellings of one EXISTING path. For example: the include names the `/private/var/...` form and the discovery text names `/var/...`, with the socket bound, expecting a warning.
2. **Platform scope.** The Windows `#[cfg(windows)] let door = None` arm and the Windows lane of `moved_door_table` were not run (the host is macOS). The handoff says the table runs on every lane, but it was observed here only on macOS.

## Commands run

```
git -C <repo>/.claude/worktrees/rr-ssh-door-identityagent worktree add --detach <repo>/.claude/worktrees/rr-ssh-door-splice 5a3a16a7
cd <repo>/.claude/worktrees/rr-ssh-door-splice
cargo nextest run -p proxenos-ssh --no-fail-fast            # control (before)
<scratch>/splice/run.sh S1 S2 S3 S4 S5 S6a S6b              # per id: splice.py applies one exact-match replacement (asserted unique),
                                                            # git diff > <id>.diff, cargo nextest run -p proxenos-ssh --no-fail-fast > <id>.log,
                                                            # git checkout -- <file>, git diff --quiet
cargo nextest run -p proxenos-ssh --no-fail-fast            # control (after), then git status --short (empty)
```
`<scratch>` = `<scratch>`. The per-splice `.diff` and `.log` files, `control.log`, `control-final.log`, `splice.py` and `run.sh` are all in `<scratch>/splice/`.
