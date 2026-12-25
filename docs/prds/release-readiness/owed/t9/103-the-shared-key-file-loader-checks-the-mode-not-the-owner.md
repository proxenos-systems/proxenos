# owed/release-readiness/t9/103 — The shared key-file loader checks the mode, not the owner

> **Status:** Fixed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** cost
> **Blocking:** None
> **Filed:** 2026-11-28 — join-r2b, from #867's first review round (the security review), on the arbiter's triage rr-867-round1-triage-1; number assigned by the orchestrator
> **Fixed:** PR #867, a8efbe2e (2026-11-28) — on Unix the shared loader also refuses a key file whose owner is not the process's effective user, after the mode check, with its own error (`KeyfileError::ForeignOwner`); deviation: the item's option text accepts root too, and this does not: a root-owned file is refused for a non-root process. Proved to discriminate by the T9d batch at 65246aa3: `a_key_file_owned_by_another_user_is_refused` (T1, the owner check removed from `check_unix`: `20261201-020443Z-68538-000000` MET, 1 run, 1 failed, at its predicted line, `keyfile.rs:655`); the mesh control `20261201-015551Z-56452-000000` VIOLATED, 1 run, 1 passed. Not pinned: the one line that passes the process's real effective user to the check; the Windows arm is unchanged. Release-readiness README, T9d's close text.

*Severity low is the filer's proposal; the severity is the operator's call, pending.*

Since `future/0179` the check stands in `crates/proxenos-ipc/src/owner_only.rs` (`check_owner_only`, and
`check_open_file` for an open file), which the mesh key loaders and the local model port's key share. What is not
pinned holds for both: each passes the process's real effective user to `check_unix`.

## The gap

`check_permissions` in `crates/proxenos-mesh/src/keyfile.rs` refuses a key file that is readable beyond
its owner. On Unix it reads only the file's mode (`mode & 0o077`), never which user owns the file, so a
key file with mode 0600 owned by another user passes the check. The relay door's transport key and the
coordinator's key are loaded through it. The Windows arm reads the file's ACL instead and is not this
item.

## Options

Also require the file's owner to be the process's effective user (or root), as sshd does for its host
keys.
