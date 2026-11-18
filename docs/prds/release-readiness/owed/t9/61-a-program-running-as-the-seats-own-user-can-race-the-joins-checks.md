# owed/release-readiness/t9/61 — A program running as the seat's own user can race the join's checks and acts in the state directory

> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** cost
> **Filed:** 2026-11-17 — rr-join-j2, from the second outside read of PR #856 (items 1, 4a, 4b, 6b, 8c, 8d); recorded, not fixed, by the operator's scope ruling rr-856-delta-scope-1; number assigned by proxenos-cf

## The gap

`proxd join`, `proxd leave` and mesh-key creation check a file, then act on
it by name: they read it, judge it, and later rename, link, unlink or open
it. Between the check and the act, another program can change what is at the
name. The second outside read of #856 found six such windows, and the
fixes for its third outside read added one on Windows:

| item | the window |
|---|---|
| 1 | leave checks a marked member list (or finds no unmarked root), then a program replaces it before leave's `remove_file` |
| 4a | the join publishes its first record, then a program replaces it before a later rewrite renames over it |
| 4b | a temp is swapped between its writer's close and the link that publishes it (the trust files, the record, and the mesh keys; the keys' by-name reopen dates from byzantion/1.3, #50) |
| 6b | on a file system without hard links, a key is placed at the name between the create-new and a failed write's cleanup, which then removes it |
| 8c | a holder takes `daemon.lock` after the probe releases it, before preparation |
| 8d | `daemon.lock` is removed between the probe's check and its open, which then creates it before preparation |
| lock (Windows) | on Windows a lock file's name is judged for a symbolic link before its open (std has no no-follow open there), so a link placed between that look and the open is followed; on Unix the open itself refuses a link (`O_NOFOLLOW`). From the fixes for #856's third outside read (f7c3d4fe) |

## Why it is a limitation, not a defect

Each window needs a program running as the seat's own user, acting at the
right moment. The state directory is owned by that user and is owner-only (on
Unix 0700, the custody rule), so such a program can already read both mesh
keys and replace, write or delete any file under the state directory,
directly and at any time. Winning a race gives it nothing it could not do
without one. A finding that needed no race (a file merely left in place by a
person, a restored backup or a stopped join) was fixed in #856 instead.

This does not hold where the owner-only check itself does not hold: on a
macOS exFAT mount without ownership, `owed/release-readiness/t9/54`.

## What closing it would take

Acting on what was checked rather than on the name: `openat`-relative
operations on a held directory descriptor, `renameat2(RENAME_NOREPLACE)` or
`RENAME_EXCL` where the platform has it, unlinking only after re-checking the
same inode, and on Windows handle-based deletion. Each is per-platform work
across the join, leave and the key path, at a cost not justified while the
attacker it stops already holds the state directory.

## Limits recorded beside it (not races; not part of this item's fate)

Stated in #856's description with this item:

- **A retried join resets the state directory's mode before refusing**
  (the outside read's item 8b). A join run after an interrupted one (its
  record present) prepares the state directory, so a 0750 directory becomes
  0700, and only then refuses as interrupted. That is the ruled order: join
  and leave prepare the directory under their exclusion before reading
  anything in it (`rr-join-j2-startorder-1`). The busy refusal still comes
  before every change.
- **One error can hide another when a key is made without hard links.** On
  a file system without hard links (macOS exFAT answers ENOTSUP), a new
  mesh key is created in place. If that fails and removing the key's
  temporary file fails too, the error shown is the temp's, not the
  creation's. Either way nothing is replaced and the command fails.
- **On Windows the by-hand list shows each backslash doubled.** `proxd
  leave` quotes each path it names for removal (Rust's quoted form, with
  escapes), so a state directory named with ", " cannot make one path read
  as two. On Windows that form doubles every backslash
  (`"C:\\Users\\…"`): a display limit of the quoting, stated here, not
  a different path.
