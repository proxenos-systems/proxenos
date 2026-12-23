# owed/release-readiness/t9/61 — A program running as the seat's own user can race the join's checks and acts in the state directory

> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** cost
> **Blocking:** After 1.0 (operator, 2026-12-22).
> **Filed:** 2026-11-17 — rr-join-j2, from the second outside read of PR #856 (items 1, 4a, 4b, 6b, 8c, 8d); recorded, not fixed, by the operator's scope ruling rr-856-delta-scope-1; widened by #856's third outside read and its scoped review (run 45740634670, finding 4; rr-856-scoped-triage-1); number assigned by proxenos-cf

## The gap

`proxd join`, `proxd leave` and mesh-key creation check a file, then act on
it by name: they read it, judge it, and later rename, link, unlink or open
it. Between the check and the act, another program can change what is at the
name. The second outside read of #856 found six such windows, the fixes
for its third outside read added one on Windows, and its scoped review
found one in `proxd identity`:

| item | the window |
|---|---|
| 1 | leave checks a marked member list (or finds no unmarked root), then a program replaces it before leave's `remove_file` |
| 4a | the join publishes its first record, then a program replaces it before a later rewrite renames over it |
| 4b | a temp is swapped between its writer's close and the link that publishes it (the trust files, the record, and the mesh keys; the keys' by-name reopen dates from byzantion/1.3, #50) |
| 6b | on a file system without hard links, a key is placed at the name between the create-new and a failed write's cleanup, which then removes it |
| 8c | a holder takes `daemon.lock` after the probe releases it, before preparation |
| 8d | `daemon.lock` is removed between the probe's check and its open, which then creates it before preparation |
| lock (Windows) | on Windows a lock file's name is judged for a symbolic link before its open (std has no no-follow open there), so a link placed between that look and the open is followed; on Unix the open itself refuses a link (`O_NOFOLLOW`). From the fixes for #856's third outside read (f7c3d4fe) |
| identity (node name) | `proxd identity` looks at the node-name pin before its lock, so a daemon started and stopped between that look and identity's write can pin another name, and identity saves the name it looked up. A later `proxd identity` rewrites the file with the pinned name: it saves the file whenever its content differs and it can take the lock. From #856's scoped review (its finding 4) |

## Why it is a limitation, not a defect

Each window needs a program running as the seat's own user, acting at the
right moment. The state directory is owned by that user and is owner-only (on
Unix 0700, the custody rule), so such a program can already read both mesh
keys and replace, write or delete any file under the state directory,
directly and at any time. Winning a race gives it nothing it could not do
without one. A finding that needed no race (a file merely left in place by a
person, a restored backup or a stopped join) was fixed in #856 instead,
except item 8b, kept as a stated limit below.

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
  0700, and only then refuses as interrupted. That is the ruled order
  (`rr-join-j2-startorder-1`): under the early lock, join and leave look at
  `daemon.lock` and open it to probe it, then prepare the directory before
  reading anything else in it. A busy refusal from that probe comes before
  any change to the state directory; one from a holder that takes
  `daemon.lock` after the probe (item 8c) comes after the preparation.
- **On Windows the by-hand list shows each backslash doubled.** `proxd
  leave` quotes each path it names for removal (Rust's quoted form, with
  escapes), so a state directory named with ", " cannot make one path read
  as two. On Windows that form doubles every backslash
  (`"C:\\Users\\…"`): a display limit of the quoting, stated here, not
  a different path.

From #856's last outside read (stated in its description too):

- **Files crafted in the owner-only state directory are not refused
  everywhere.** A record without a false `linked` field, root hex in upper
  case, or JSON arrays in place of objects; a temp equal to the record at
  steps 1 and 2 (only the first record's hard link can leave two equal
  records); a valid snapshot placed at the snapshot's TEMP name beside a
  first record, removed on its content alone. Each needs a file placed in
  the owner-only folder, which such a program could change directly.
- **A newline in the state directory's own name** shows as a line break
  in leave's single-path sentences (the by-hand list quotes its paths). The
  name is the operator's own path.
- **A key file's surrounding whitespace is trimmed** before its 64 hex
  digits are checked, so a key file ending in a newline or CRLF keeps
  loading. Intended; the digits themselves are strictly checked.
- **The Windows lock checks are tested, not proved.** The look before a
  lock file's open (C8, and the last read's findings 7 and 8: a lookup
  error refuses; the startup probe refuses a `daemon.lock` that is a link
  when it looks) is proved by no splice (Windows-only code; the
  development machine is a Mac). Its two pins ran on the Windows CI lane
  at `3ac94007`: attempt 1 of run 44264729141 failed both, because the CI
  runner could not make a symbolic link (os error 1314); the runner was
  then granted the right to make symbolic links, and in attempt 2 of the
  same run both pins passed. On CI each pin fails, rather than skips, when
  it cannot make a link, so a pass there means it made its link and saw
  the refusal. That is a test run, not a discrimination proof. A lookup
  that fails while the open would succeed needs fault injection and has no
  pin.

From #856's certified review (stated in its description too):

- **An I/O error between a trust file's link and its mark** (the review's
  finding 2) leaves what a crash at that point leaves: the join record
  does not mark the file, and `proxd leave` names it under "If the join
  placed it", with the by-hand steps. The join does not undo it in line.
- **A mesh key written in place can be left after a failed write**
  (finding 4). Where the file system has no hard links, the key is written
  at its own name. A crash during the write leaves a short key file; every
  load refuses it as malformed and leaves it, and a person deletes it. A
  write that fails while the process runs removes the file; if that
  removal fails too, the file is left, cut short or complete with a
  failed sync, and the error says "<path> was left, since removing it
  failed (<OS error>); delete it by hand", with the write's cause after
  it. That path is taken only when the link fails with ENOTSUP or
  EOPNOTSUPP, or on Linux EPERM. A key already at the name is loaded; any
  other link error fails the creation, naming it.
- **A new mesh key on a file system without hard links, per platform**
  (finding 4, and the scoped review's finding 2; the operator kept the
  rule and chose this stated limit, rr-856-nolinks-limit-1). Each fact is
  marked measured, read, or neither:
  - Released builds made a new key by a same-directory rename, which needs
    no hard link (`main`'s crates/proxenos-mesh/src/keyfile.rs at
    `e3ba77bd`, :309; read).
  - macOS: exFAT answers the link with ENOTSUP (measured), which takes the
    in-place path above.
  - Linux: vfat answers EPERM (read in link(2), which gives EPERM where the
    file system does not support hard links; not measured on a vfat
    mount). EPERM takes the in-place path, whatever its cause, and still
    never replaces a key. A FUSE mount without a link operation takes the
    in-place path where its link answers EPERM, and fails the key's
    creation where it answers a code other than ENOTSUP, EOPNOTSUPP or
    EPERM, such as ENOSYS. What the kernel's FUSE code answers was not
    read or measured.
  - Windows: no link error takes the in-place path, so a new key on a
    file system without hard links fails there. On exFAT the owner-only
    file's DACL cannot be set (`main`'s keyfile.rs comment at `e3ba77bd`,
    :285-287, and byzantion/phase-7-windows-seat.md:660-662), so a
    released build could not make a key there either (read, not
    measured).
  - No state directory on such a mount is known or documented. A report of
    one reopens this.

  The macOS exFAT custody question itself is owed t9/54.

## Update, 2026-12-21: what #1006 changes here

- **"Only the first record's hard link can leave two equal records" (above) now holds for Unix, and for a Windows join made by a build from before #1006.** On Windows this build places the
  first record by one rename, so it leaves no equal temp. `proxd leave` still accepts one there on purpose: a join that an older build left between its link and the temp's
  removal has exactly that file, and a person who updates must still be able to clean it up.
- **One more window, on Windows, in the class of item 4b.** The rename resolves the folder of its two paths in two calls. A program running as the seat's own user that swaps a folder
  above the state directory between them could send the record elsewhere on the same volume. "Why it is a limitation" above covers it. Resolving the shared folder once would close
  it; do that at the next change of `crates/proxenos-ipc/src/rename_new.rs`.
- **A wrong word in the join's own rule text.** The No-replace rule in `crates/proxenos-daemon/src/join/install.rs` names FAT and exFAT for the refusal at the root key's link on
  Windows. By reading, not measured, they are refused earlier there, when the join checks the state directory's owner and access list. The operator approved those words, so
  the correction needs the operator's yes, at the next change of that file.
