# owed/release-readiness/t9/103 — The shared key-file loader checks the mode, not the owner

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** cost
> **Blocking:** None
> **Filed:** 2026-11-28 — join-r2b, from #867's first review round (the security review), on the operator's ruling rr-867-round1-triage-1; number assigned by the orchestrator

*Severity low is the filer's proposal; the severity is the operator's call, pending.*

## The gap

`check_permissions` in `crates/proxenos-mesh/src/keyfile.rs` refuses a key file that is readable beyond
its owner. On Unix it reads only the file's mode (`mode & 0o077`), never which user owns the file, so a
key file with mode 0600 owned by another user passes the check. The relay door's transport key and the
coordinator's key are loaded through it. The Windows arm reads the file's ACL instead and is not this
item.

## Options

Also require the file's owner to be the process's effective user (or root), as sshd does for its host
keys.
