# owed/release-readiness/t9/110 — On macOS, the key-file check does not judge a key file's extended access entries

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** second-opinion
> **Blocking:** The first public production release; its first step is the run that confirms it (the operator's pick, rr-867-secreview-d1-1).
> **Filed:** 2026-11-30 — join-r2b, from #867's second security review (rr-867-secreview-d1-1); number assigned by the orchestrator

## The gap

The mesh key-file check (`check_unix`, `crates/proxenos-mesh/src/keyfile.rs`) judges a key file's
mode and its owner. On macOS a file can also carry extended access entries, which its mode does not
show, and the check does not read them. A key file whose mode and owner pass can therefore still
grant another local user access. The state directory's Unix arm (`crates/proxenos-store/src/lib.rs`)
sets the directory's mode and does not read such entries either. The custody invariant calls this
owner-only custody on both platforms (`docs/architecture/invariants.md`).

Pre-existing: #867's owner rule (t9/103) reworked the check and did not add this.

This item is a reading of the code. Nothing in it was run: not whether such an entry lets another
user read the key, nor whether a key created in a directory that carries one inherits it.

## What closing it takes

1. The run that confirms it, on a macOS seat: a key file of mode 0600 owned by the daemon's user,
   with one extended entry granting another user read; what the loader does; and whether a new key
   created in that directory inherits such an entry.
2. The key-file check refuses a file whose extended entries grant another user any access, and the
   state directory's arm judges its directory the same way; or a written decision that extended
   entries are out of scope. Either way the invariant's text follows it.
3. A pin each way. Reading the entries needs a platform call or a new dependency, a security review
   either way.
