# owed/release-readiness/t9/79 — the release head's Windows guest has not booted on HCS

> **Status:** Owed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** cost
> **Blocking:** Gate RELEASE (rr-bun-bump-mjolnir-2): before a release, the release head's Windows
> guest boots on HCS in a run that passes the state directory's custody check, either under an
> unelevated token or with tests that create account-owned state directories.
> **Filed:** 2026-11-19 — PR #869 (the Bun 1.4.4 bump), from its mjolnir runs of `ad9a6a9a`, on the
> arbiter's terms (rr-bun-bump-mjolnir-2, rr-bun-bump-mjolnir-console-5); number assigned by
> proxenos-cf

## Where it stands (2026-12-27)

A Windows guest with Bun 1.4.4 has booted on HCS, and the live tests pass the custody check. At
`797c20397e85c1d9036668fd05feabfd30c20ca6` (PR #1092), on Windows 11 and with admin rights, all
eleven `native_windows_vm` tests passed and none skipped itself: run
`20261226-192303Z-2644-000000`, VIOLATED, 11/0. It is a `discriminate-package` run, which expects a
failing test, so it reads VIOLATED when all of them pass. The guest's build log says
`guest-trust-check: ok (node 24.24.0, bun 1.4.4)`.

That was no release head, so the gate stays open. What is left is the same test file, once, at the
release head and on the guest that the release's own build made. That run comes last, after every
change to the Windows guest that the release takes in.

Since 2026-12-27 the backend's unit tests open their store in a new folder inside the TempDir, as the
live tests do since #996. So do the four other test files of that crate that run on Windows and opened
theirs on the bare TempDir. By the code none of them needs a temp folder under the account's own
profile any more.

Two of these tests showed it on Windows on that day, at `62eff1c338227ebe1728c87f91c849d1a30f548d` and
without admin rights: `create_refuses_more_than_max_shares_before_any_hcs_call` of the backend and
`store::get_unknown_sandbox_returns_none`, each once per state as a `discriminate-package` run:

- With the new line, and the temp folder in one that also grants `INTERACTIVE`, `SERVICE` and `BATCH`,
  both passed: `20261227-224301Z-11312-000000`, `20261227-224302Z-19368-000000`, VIOLATED, 1/0 each.
- With the old line put back, in the same folder, both were refused where they open the store, "its
  DACL grants NT AUTHORITY\BATCH (S-1-5-3)": `20261227-224304Z-32824-000000`,
  `20261227-224312Z-29088-000000`, MET, 0/1 each.
- With the old line, and a temp folder without those three entries, both passed:
  `20261227-224314Z-34068-000000`, `20261227-224315Z-18632-000000`, VIOLATED, 1/0 each.

The folder was made for these runs; it was not the Public user folder itself. The other tests of the
five files did not run there, and nothing ran with admin rights.

The sections below stand as they were written.

## The gap

#869 moves the Windows guest's Bun donor to 1.4.4. That image built on odin
(`guest-trust-check: ok (node 24.22.1, bun 1.4.4)`), but it has not booted on HCS. EmudhraGuest's
EG-2 boot was of the 1.4.2 image.

At `ad9a6a9a`, mjolnir's stock `native_windows_vm` tests failed 9 of 9 twice. Each test's state
directory was its `TempDir` at that head
(`crates/proxenos-sandbox/tests/integration/native_windows_vm.rs:115-140` there), and
`Store::open`'s custody check refused it (logs in `results/transcripts/BunBump/mjolnir/`):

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

**Corrected 2026-12-21** (this paragraph used to infer that the stock tests could not pass on any
host). `Store::open` adopts an existing folder that is empty, is owned by the daemon's account,
SYSTEM or `BUILTIN\Administrators`, and grants only those and `CREATOR OWNER`
(`state_dir_adoptable`, `crates/proxenos-ipc/src/dir_custody.rs`). Both failing runs had their
TempDirs under the Public user folder, whose folders also grant `INTERACTIVE`, `SERVICE` and `BATCH`
(`diag-acl.txt`, `diag-acl-console.txt`), so none could be adopted. The refusal names the first
thing that breaks the strict rule, which is why it named `BUILTIN\Administrators` and not those
three.

A TempDir under the account's own profile is adopted. On 2026-12-21, on mjolnir at
`f312e4f144784df0c20c8c14f3d36cca469d4c22` (PR #989), with the temp folder under
the account's own profile and a token without Administrators, the backend's `native_windows_vm` unit tests
passed 22 of 22; those that build the test rig open their store on the bare TempDir (log
`box-run-v3.log`, sha256 `d8dc10bd60db589d366d5e2a82783cf2217120fae772b1c1a57bbe8a53d9d37d`). Not
covered by that run: an elevated token, and the live tests, which create VMs.

PR #996 changed the live tests to open their store in a new folder inside the TempDir, which
`Store::open` creates in custody wherever the TempDir sits. They have not run with it yet. The
unit-test rig (`test_env_inner`, `crates/proxenos-sandbox/src/backend/native_windows_vm.rs`) still
opens its store on the bare TempDir, so by the code it is refused the same way under a shared
parent.
