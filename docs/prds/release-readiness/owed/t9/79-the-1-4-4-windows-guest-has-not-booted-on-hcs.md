# owed/release-readiness/t9/79 — the Bun 1.4.4 Windows guest has not booted on HCS

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** cost
> **Blocking:** Gate RELEASE (rr-bun-bump-mjolnir-2): before a release, the release head's Windows
> guest boots on HCS in a run that passes the state directory's custody check, either under an
> unelevated token or with tests that create account-owned state directories.
> **Filed:** 2026-11-19 — PR #869 (the Bun 1.4.4 bump), from its mjolnir runs of `ad9a6a9a`, on the
> arbiter's terms (rr-bun-bump-mjolnir-2, rr-bun-bump-mjolnir-console-5); number assigned by
> proxenos-cf

*Severity low is the filer's proposal; the severity is the operator's call, pending.*

## The gap

#869 moves the Windows guest's Bun donor to 1.4.4. That image built on odin
(`guest-trust-check: ok (node 24.22.1, bun 1.4.4)`), but it has not booted on HCS. EmudhraGuest's
EG-2 boot was of the 1.4.2 image.

At `ad9a6a9a`, mjolnir's stock `native_windows_vm` tests failed 9 of 9 twice. Each test's state
directory is its `TempDir`
(`crates/proxenos-sandbox/tests/integration/native_windows_vm.rs:115-140`), and `Store::open`'s
custody check refused it (logs in `results/transcripts/BunBump/mjolnir/`):

- **From an elevated ssh session** (`run.log`, sha256 `a0d1819e…`; `diag-hcs-err.txt`,
  `843e0ecd…`; `diag-acl.txt`, `956e7be2…`): "it is owned by BUILTIN\Administrators
  (S-1-5-32-544)". The session's token carries `BUILTIN\Administrators` with the "Group owner"
  attribute.
- **From the second run**, in a new folder under `C:\Users\Public` owned by the account
  (`console-run-excerpt.log`, `558a9a7d…`; `diag-acl-console.txt`, `aa10a3ec…`): "its DACL grants
  BUILTIN\Administrators (S-1-5-32-544)". The folder's DACL is not protected and inherits
  `BUILTIN\Administrators Allow FullControl` (container and object inherit).

The check came from `43f8566f` (2026-10-15, "the Windows state dir is owner + SYSTEM only, or
startup refuses") and `b19183de` (2026-10-16, "state-dir custody requires a protected, inheriting
DACL"). Both reached `main` in `c7acab73`, the merge of #619 (2026-10-23).

EG-2's run on 2026-10-25 passed its stock tests, with their TempDirs under
`C:\Users\Public\proxenos-emudhra-s3\tmp` (`results/transcripts/EmudhraGuest/hcs/hcs-stock.log:665-666`).
Its recorded head is `68161e46` (#718's branch, committed 2026-10-21).
`git merge-base --is-ancestor` reports that neither `43f8566f` nor `b19183de` is an ancestor of
`68161e46`. Its `hcs-stock.log:5` shows `proxenos_hcs_helper::server: helper listening for
VM-lifecycle requests`, so that run used the HCS helper.

## What closes it

A run at the release head that boots the Windows guest on HCS and passes custody.

INFERRED, not tested: `native_windows_vm` appears to create its state directory with a plain
`TempDir`, which inherits its parent's DACL. If so, the stock tests cannot pass on any host until
the test creates a custody-compliant state directory (a protected DACL, the owner plus SYSTEM).
