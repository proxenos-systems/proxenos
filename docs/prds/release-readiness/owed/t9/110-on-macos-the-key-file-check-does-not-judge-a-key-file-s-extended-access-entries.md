# owed/release-readiness/t9/110 — On macOS, the key-file check does not judge a key file's extended access entries

> **Status:** Fixed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** second-opinion
> **Blocking:** The first public production release; its first step is the run that confirms it (the operator's pick, rr-867-secreview-d1-1).
> **Filed:** 2026-11-30 — join-r2b, from #867's second security review (rr-867-secreview-d1-1); number assigned by the orchestrator
> **Fixed:** PR #948 (2026-12-16) — shipped: `crates/proxenos-ipc/src/macos_acl.rs` reads a file's
> extended ACL on its open handle and reports any entry but a deny entry; every mesh key loader
> refuses a key file that carries one, the key create path checks the new file before the write and
> removes it, and the state directory is judged the same way when it is prepared (9a32cb42,
> rr-macos-acl-1); each refusal prints its fix with the path quoted, `chmod -R -N` for a directory
> (d336ea7d, a76c6b59, e0219265; rr-batch-d-fix1-1); the inherited copy is read by the create path's
> check, which finds the folder's inheritable allow entry on the new key file; deviation: no run
> read whether another local user can read a key through such an entry, and a path holding a single
> quote still breaks the quoted fix; pins, record T9e, at 5e9ed2a5: splice S3v2
> (`66f5f518da85f2bb`), an allow entry read as none: `20261216-190500Z-25018-000000` MET, 3 run / 3
> failed; S4v2 (`0ed672520f2979af`), a deny entry refuses: `20261216-190521Z-33890-000000` MET, 2
> run / 2 failed; S5v4 (`a9206dc3601c5544`), no check at create: `20261216-190549Z-45478-000000`
> MET, 2 run / 1 failed (`a_key_that_would_inherit_an_allow_entry_is_never_written`); S6v2
> (`92c43ab12085bc17`), no check on the state directory: `20261216-190556Z-46308-000000` MET, 1 run
> / 1 failed; S7v4 (`93cd1f7fce776864`), no check at load: `20261216-190625Z-50595-000000` MET, 2
> run / 1 failed (`a_key_file_with_an_extended_allow_entry_is_refused`); S15v3 (`7ee19b4ea5d2e881`),
> the path unquoted: `20261216-190848Z-90327-000000` MET, 2 run / 2 failed, and
> `20261216-190900Z-94547-000000` MET, 1 run / 1 failed; S16v3 (`aa43b077ab6e1b3b`), a directory's
> fix not recursive: `20261216-190945Z-13449-000000` MET, 2 run / 1 failed, and
> `20261216-190955Z-19819-000000` MET, 1 run / 1 failed; S18v2 (`b736218af791462f`), the refusal
> names the temp file: `20261216-191043Z-39155-000000` MET, 2 run / 1 failed; controls
> `20261216-191254Z-95116-000000` VIOLATED, 13 run / 13 passed, and `20261216-191302Z-97355-000000`
> VIOLATED, 2 run / 2 passed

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
