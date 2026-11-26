# T13s: the splice batch the close texts cite

Every splice is a patch file against main `024850cb` (`024850cbf1668655c44e17f4d3e847180e78a39b`),
the head every fix here was already on, except t13/99's: those are patches against the commit that
adds the rows they test (`7dd34bf3` in round 1, `5ff63cf7` in round 2), run in a clean detached
tree at that commit (the round sections below); t13/11's 11-G, 11-H and 11-I, which ran at
`c8bb1532`, this branch's head after #865's delta review, whose Rust is main's; and t13/11's round 4,
which ran at `7cc3d2ea`, which changes only `session_seal_table.rs` (the last two sections). `runner/run_batch.py` ran each arm in a clean detached tree
at that head: it applied the patch with `git apply`, required `git diff -- <target>` to equal the
patch byte for byte, recorded the spliced file's sha256, ran the panoptest suite, reversed the patch,
and required the target back at the head's bytes and a clean tree. One splice was in the tree at a
time. panoptest 0.6.0-dev on mac-dev, under `macdev-lock-v2.sh --class shared`. The two t13/03 rows,
whose first failure is a 5 s wait, were re-run under `--class quiet`.

The predictions were frozen before the first run, at 2026-11-17 15:54:56 PST (23:54:56Z), as
`../predictions/`: `predictions-nextest.json` (`7a8fc49a…`), `predictions-generic.json`
(`de368f8f…`), the batch spec `batch-nextest.json` (`f1d2ee5a…`) and the index `index-nextest.json`
(`a0bf785a…`). The patches' sums are in `PATCH-SHA256SUMS` (`d03d3fa4…`), and the runner was frozen
too (`d0774d9b…`). They were authored by the building session (rr-owed-verify).

## Nextest rows (`discriminate-package`)

A splice reads MET (its pin fails) and a control reads VIOLATED (its pins pass). `runner/build_tables.py`
renders `../tables/table-*.json` from the runner's `runs-nextest-shared.jsonl` and each run's raw
folder: `failing` comes from the FAIL lines, and `first_issue` from the first `panicked at`. No row is
typed by hand. `proof_table_check.py` v6.3 (`74aff04a…`) checks them against the frozen predictions:

- **The whole table** (`checker-whole.txt`): TOTAL rows=14 ok=14 DIFF=0, splice-rows-caught=11 of 11.
  Two checks are skipped. `--base-file` is skipped because there are five target files, one per base
  file, so it runs in the per-target tables. `--splice-log` is skipped because the checker refuses it
  for nextest tables.
- **One table per target with `--base-file`** (`checker-<target>.txt`): `shared.rs` 3/3,
  `proxenos-capabilities` `engine.rs` 7/7, `recipe_launch.rs` 3/3, `ssh.rs` 2/2, `supervisor.rs` 2/2.
  Each has DIFF=0, and `--splice-log` is its only skipped check. A per-target predictions file holds
  that table's rows from the frozen file, unchanged.
- **The quiet re-run of the two t13/03 rows** (`checker-quiet-t13-03.txt`): 3/3, DIFF=0.

| label | patch (sha256, 16) | run id | verdict | run / passed / failed | first_issue |
|---|---|---|---|---|---|
| ctl-kernel | — | `20261118-001529Z-16753-000000` | VIOLATED | 5 / 5 / 0 | — |
| ctl-caps | — | `20261118-001649Z-32809-000000` | VIOLATED | 3 / 3 / 0 | — |
| ctl-mesh (`--features mesh`) | — | `20261118-001720Z-38725-000000` | VIOLATED | 2 / 2 / 0 | — |
| t13-03-B.sandbox | `c91332d877578476` | `20261118-001759Z-47947-000000`; quiet `20261118-002139Z-72210-000000` | MET | 1 / 0 / 1 | `sandbox.rs:1512` |
| t13-03-B.setup | `c91332d877578476` | `20261118-001807Z-49841-000000`; quiet `20261118-002150Z-72568-000000` | MET | 1 / 0 / 1 | `recipe_dispatch.rs:716` |
| t13-11-A.window | `282b63a5a1a2dfc7` | `20261118-001815Z-51980-000000` | MET | 1 / 0 / 1 | `recipe_dispatch.rs:1020` |
| t13-11-A.table | `282b63a5a1a2dfc7` | `20261118-001822Z-53638-000000` | MET | 1 / 0 / 1 | `session_seal_table.rs:217` |
| t13-11-B.window | `6a17b87f63394c09` | `20261118-001825Z-53838-000000` | MET | 1 / 0 / 1 | `recipe_dispatch.rs:1020` |
| t13-22-A.kernel | `894135e36cc0ac29` | `20261118-001833Z-54952-000000` | MET | 1 / 0 / 1 | `recipe_launch.rs:3063` |
| t13-22-B.sync | `fb290b0ce43034e0` | `20261118-001849Z-58129-000000` | MET | 1 / 0 / 1 | `recipe_dispatch.rs:1209` |
| t13-15-A.row | `84116f8e62b6e729` | `20261118-001900Z-60255-000000` | MET | 1 / 0 / 1 | `engine.rs:888` (tests) |
| t13-15-B.walk | `3a6b0dc936a9800f` | `20261118-001906Z-61003-000000` | MET | 1 / 0 / 1 | `engine.rs:964` (tests) |
| t13-12-S2.silent | `a9bc0439415786a7` | `20261118-001909Z-61619-000000` | MET | 1 / 0 / 1 | `ssh.rs:2635` |
| t13-12-D2.sleep | `de0ff75936db0603` | `20261118-001917Z-62156-000000` | MET | 1 / 0 / 1 | `supervisor.rs:13775` |

The t13/15 rows prove that item's titled gap, which is fixed. That item stays Owed, so it is not one of
this record's criteria. Its own dated note cites these rows.

## Generic rows (`evidence-self-test`, `ci-gate-table`)

These suites expect a pass, so a splice reads VIOLATED (exit 1) and the control MET (exit 0). Their
parser is generic and stores no counts, and v6.3 does not read them. Each row was read from its raw
log against `predictions-generic.json` (`de368f8f…`), and every row matched.

| label | patch (sha256, 16) | run id | tool_exit | the line read |
|---|---|---|---|---|
| ctl-evidence | — | `20261118-001201Z-47178-000000` | 0 | `self-test: … 102 mutations are refused … touched decides 40 cases` |
| t13-50-E2.decode | `498c8a3f2940501b` | `20261118-001226Z-59711-000000` | 1 | `ERROR: the show object for 20260101-000000Z-1-000001 still holds the local path "/srv/r/wt" after shortening — nothing written` |
| t13-50-E3.varhome | `2212bed19ed061e8` | `20261118-001228Z-59993-000000` | 1 | `ERROR: self-test: a named home inside a longer path was not refused` |
| t13-50-E4.verbatim | `acd314e8342558e8` | `20261118-001229Z-60441-000000` | 1 | `ERROR: self-test: a Windows home behind the verbatim prefix was not refused` |
| ctl-cigate | — | `20261118-001231Z-61028-000000` | 0 | `ok: 0 failing row(s)` |
| t13-60-S1.macos | `38fd7df7ab57cd39` | `20261118-001305Z-69094-000000` | 1 | `FAIL  release-signer-sign-binds-version .github/workflows/release.yml`, `FAIL  release-signed-and-announced-version-is-VERSION`, `FAILED: 2 failing row(s)` |
| t13-60-S2.appimage | `08ec0b80701445d1` | `20261118-001331Z-76879-000000` | 1 | `FAIL  release-signer-sign-binds-version scripts/build-app-appimage-linux.sh`, `FAIL  release-signed-and-announced-version-is-VERSION`, `FAILED: 2 failing row(s)` |
| t13-60-S3.config | `f5e7bf3fd757748a` | `20261118-001353Z-84200-000000` | 1 | `FAIL  release-app-requires-signed-version`, `FAILED: 1 failing row(s)` |

## A first attempt, kept (instrument error)

The 14 nextest arms were first started with a relative `--root`. nextest refused panoptest's tool-config
path ("tool-config-file is not an absolute path") before any build, and all 14 runs read
`instrument_error` (`unparseable_output`): `20261118-001413Z-91972-000000` through
`20261118-001416Z-92979-000000`, listed in `runs-nextest-attempt1-relative-root.jsonl`. They were re-run
with an absolute root. No prediction, patch or runner changed.

## t13/99's two refusals (`../t13-99/`)

`scripts/build-app-dmg-macos.sh` at `21165f7b` was run in a scratch copy holding the script,
`.bun-version` and `app/{package.json,bun.lock,bunfig.toml}`, with no build, on 2026-11-17 at 15:55 PST:

- `check1.log`: a stub `bun` (`stub-bun.sh`, which prints 1.4.4) first on `PATH`. The script refused,
  exit 1. The scratch directory's path is replaced by `<scratch>` in this copy and nothing else changed.
  The unedited log is kept outside the tree, sha256 `5af3a276…`.
  The kept `stub-bun.sh` adds the SPDX and copyright comment lines (#865's review round). The stub as
  run had only `#!/bin/sh` and `echo 1.4.4`, sha256 `37e67e9c…`, kept outside the tree.
- `check2.log`: the pinned bun 1.4.2, with `marked` removed from the copy's `package.json`. bun refused
  the frozen lockfile, then the script printed its line, exit 1. `bun.lock` was byte-identical before
  and after (`af50f8cb…`), and no `node_modules` was created.

## t11/07 on odin (`../odin/`)

The pin is `cfg(target_os = "linux")`, so it ran on odin. `run_odin-v2.sh` staged the clean proof
tree at `024850cb` as `remote-gate` does: rsync with its excludes, then an mtime bump that skips
every `target/`. It then ran `odin_run.sh` inside odin's `tools/fleet/fleet-lock.sh`, with one
non-interactive ssh. That script ran the control, applied the patch, required the spliced sha
recorded on mac-dev (`61b09b0c…`), ran the splice, reversed the patch under a trap, and required the
base sha (`0ea02536…`) back. panoptest 0.6.0-dev.

The predictions (`predictions-nextest.json`, `1cd6ea64…`), the batch spec, the index, the patch's
sums and both scripts were frozen before the run. In this copy of `run_odin.sh` and
`run_odin-v2.sh` the local repository path is replaced by `<repo>`, and nothing else changed.

| label | patch (sha256, 16) | run id | verdict | run / passed / failed | first_issue |
|---|---|---|---|---|---|
| ctl-sandbox | — | `20261118-011016Z-2814289-000000` | VIOLATED | 1 / 1 / 0 | — |
| t11-07-A.rollback | `8181d91492bb35aa` | `20261118-011102Z-2828988-000000` | MET | 1 / 0 / 1 | `native_linux.rs:4958` |

`checker-odin.txt` reads DIFF=3, all from one cause. The staged tree has no `.git`, so neither
`meta.json` carries `context.git.head` or `dirty`, and the index pair's DIFF follows from that row.
The rows are read row by row, and every other field matches the frozen predictions.

**A first attempt is kept (instrument error):** `20261118-010805Z-2813512-000000` (control) and
`20261118-010805Z-2813528-000000` (splice) read `instrument_error` (`tool_missing`: "no such command:
`nextest`"). `run_odin.sh` had passed the toolchain env's path in single quotes, so the remote shell
never expanded it and the env was not sourced. No build ran. The splice still applied at the spliced
sha and reversed to the base. `run_odin-v2.sh` changes only that quoting (line 27), and it ran on
the arbiter's word. Its log is `runs-attempt1/run_odin.log`.

### The odin tree check (`../odin/treecheck/`)

The odin runs record no head (the staged tree has no `.git`). So after the batch, a read-only check
compared odin's staged tree with main `024850cb`. `odin_tree_check-v2.sh` made one non-interactive ssh
inside odin's fleet-lock, under proxenos-cf's token, and wrote nothing there. On odin it listed
every file and symlink outside `target/`, `.panoptest/` and `.owed-verify/` with its mode and
`git hash-object --no-filters` blob. On mac-dev it compared that list with `git ls-tree -r 024850cb`.
In this copy, line 32's local repository path is replaced by `<repo>`, and nothing else changed.

- **The dry run, before the odin run** (`dry-run/report.txt`, `221c65fd…`), 2026-11-17 17:30:55 PST.
  It ran the same odin-side listing and comparison over the clean mac-dev proof tree: 5605 tracked
  paths, MISSING 0, DIFFER 0, EXTRA 1. The extra is `.git`, the worktree's pointer file, which
  remote-gate's `--exclude '.git'` keeps off odin. The stated expectation for odin was therefore
  MATCH, 0 / 0 / 0.
- **The odin run** (`report.txt`, `754095d8…`; `odin-list.txt`, `fcbcf570…`; `odin-stderr.txt`,
  `2eec0360…`), 17:31:49 to 17:31:53 PST, exit 1. It read **MISMATCH**: MISSING 33, EXTRA 0,
  DIFFER 0. Odin listed 5572 paths outside the exclusions. The 33 missing are every tracked path
  under `.claude/` and `.codex/`, and odin holds nothing under either:
  - `.claude/hooks` 5, `.claude/rules` 7, `.claude/skills` 16, `.claude/settings.json` 1;
  - `.codex/hooks.json` 1, `.codex/hooks` 3.
- **What it shows:** the tree odin built and tested equals `024850cb` at every path outside
  `.claude/` and `.codex/`, by blob and mode. No Rust source, build script or manifest at that head
  reads those two folders. Their one reader is a panoptest hook self-test suite, which t11/07's
  run did not use.
- **The cause, found by reading and not measured:** `run_odin-v2.sh` stages with rsync's
  `--filter=':- .gitignore'`. `.gitignore` lines 46 to 57 exclude `.claude/*` and `/.codex/*`, then
  re-include some paths under them with `!`. Git honours those re-includes. How rsync reads them
  was not tested.
- **The kept script's header is the pre-run expectation.** Its exclusions comment says the staging's
  other excludes, the `.gitignore` filter among them, "remove no tracked file". That was measured
  against the git index before the run, and the odin run disproved it. The copy is left as run, so it
  stays tied to the frozen `4e42c492` by its one-line redaction.

The staging gap is owed/release-readiness/t9/64, filed in this PR.

## #865's review round 1 (`../round1/`)

The round's `/review medium opus` (review 5949833184, at `193f7115`) found that t13/11's close
claimed three mechanisms with two proved, and that t13/99 had no pinning test. Both are proved here,
with predictions frozen before any run and the arbiter's word before each batch.

### S8: t13/11's other mint paths and the teardown's stop (`round1/s8/`)

mac-dev, in the clean detached proof tree at `024850cb`, under `--class shared`, 2026-11-17 18:24:56
to 18:25:14 PST, with `runner/run_batch.py` (`d0774d9b`) unchanged. Predictions frozen at 18:21:42 PST
(`635c41ea…`; batch `9145cfc7…`, index `e064a1c5…`, sums `167eec7e…`).

| label | patch (sha256, 16) | run id | verdict | run / passed / failed | first_issue |
|---|---|---|---|---|---|
| ctl-caps-3 | — | `20261118-022456Z-34286-000000` | VIOLATED | 1 / 1 / 0 | — |
| ctl-kernel-3 | — | `20261118-022459Z-34470-000000` | VIOLATED | 1 / 1 / 0 | — |
| t13-11-C.table | `7f911ec46c1c521d` | `20261118-022506Z-34782-000000` | MET | 1 / 0 / 1 | `session_seal_table.rs:217` (row 6, IssueFromTemplate) |
| t13-11-D.table | `fca7d19b347094a9` | `20261118-022508Z-34926-000000` | MET | 1 / 0 / 1 | `session_seal_table.rs:217` (row 10, Attenuate) |
| t13-11-E.jobs | `05820ea3be94797f` | `20261118-022510Z-35105-000000` | MET | 1 / 0 / 1 | `jobs.rs:405` |

C and D fail at the same line on different rows of the table; each run's panic says which ("row 6
(IssueFromTemplate): refused NotAuthorized, got Ok(())", "row 10 (Attenuate): …").
`proof_table_check.py` v6.3: the whole table 5 / 5, DIFF=0, 3 of 3 caught; `engine.rs` 3 / 3 and
`jobs.rs` 2 / 2 with `--base-file`, DIFF=0.

Two tooling steps are disclosed:
- The first whole-table check, in a folder that also held S9's patches, read DIFF=2: "patch file
  without a sums line" for those two. It is kept as `checker-whole-first-attempt-shared-dir.txt`. The
  check above ran in a folder with S8's files alone, byte-identical copies.
- batch1's `build_tables.py` names its controls per package, so it stopped on the per-target tables.
  `runner/build_tables-s8.py` changes only that map, to this batch's control labels. It renders
  tables and runs nothing. The kept copy is the renderer as run, so its Usage comment still names
  `build_tables.py`, and its control labels and head are this batch's; it ran as
  `build_tables-s8.py`. Round 2 renders with `round2/runner/build_tables-v2.py`, which takes the
  head, the runs file and the control labels as arguments.

### S9: t13/99's two `ci-gate-table` rows (`round1/s9/`)

The rows are new in `7dd34bf3`, so they ran in a clean detached tree at that commit, under `--class
shared`, 18:26:43 to 18:27:52 PST. `runner/run_batch-v2.py` (`089949df…`) is `run_batch.py` with the
head taken from a required argument and checked as before; `run_batch-v2.diff` is its whole diff.
Predictions frozen first (`b3f17a3f…`; sums `7144f299…`). Read from the raw logs:

| label | patch (sha256, 16) | run id | tool_exit | the line read |
|---|---|---|---|---|
| ctl-cigate-6 | — | `20261118-022643Z-39341-000000` | 0 | `ok: 0 failing row(s)` |
| t13-99-Sa.gate | `819d03363ac172c2` | `20261118-022702Z-46916-000000` | 1 | `FAIL  local-dmg-refuses-an-unpinned-bun-before-any-bun-step`, `FAILED: 1 failing row(s)` |
| t13-99-Sb.frozen | `146c9ad362a65356` | `20261118-022725Z-55115-000000` | 1 | `FAIL  local-dmg-installs-only-from-the-frozen-lockfile`, `FAILED: 1 failing row(s)` |

### t13/99's new failure line, shown to fire (`../t13-99/`)

`7dd34bf3`'s script, in scratch copies with no build, 18:28:20 PST:
- `check2b.log`: the pinned bun 1.4.2, with `marked` removed from the copy's `package.json`. bun
  refused the frozen lockfile, and the script printed the new line; exit 1, `bun.lock`
  byte-identical (`af50f8cb…`).
- `check3.log`: a stub (`stub-bun-net.sh`) that reports 1.4.2 and fails its install as a network
  fault would. The version check passed, the new line printed with no lockfile claim; exit 1,
  `bun.lock` unchanged. The stub's path on line 2 is replaced by `<stubbin>` in this copy, and nothing
  else changed.

## #865's delta review 1 (`../round2/`)

The delta review (review 5950247758, at `3e49eb5f`) found that splice 11-E does not reach the
teardown's call to `drop_session`, and that t13/99's round-1 rows could be got round. Both are
proved here. Predictions were frozen before any run, and each batch and each new tool ran on the
arbiter's word.

### 11-F: the teardown's call (`round2/nextest/`)

mac-dev, in the clean detached proof tree at `024850cb`, with `runner/run_batch.py` (`d0774d9b`)
unchanged. Predictions frozen at 2026-11-17 19:15:56 PST (`7dbc4ea5…`; batch `3562d1e3…`, index
`13929b7d…`, sums `d7c7486e…`). The splice's first failure is a 5 s wait, so it was re-run once in the
quiet class.

| label | patch (sha256, 16) | run id | verdict | run / passed / failed | first_issue |
|---|---|---|---|---|---|
| ctl-kernel-4 | — | `20261118-031857Z-85656-000000` | VIOLATED | 1 / 1 / 0 | — |
| t13-11-F.async | `cf21949984a88e36` | `20261118-031901Z-85897-000000`; quiet `20261118-031909Z-86345-000000` | MET | 1 / 0 / 1 | `recipe_dispatch.rs:1068` ("the setup command's stop fired: Elapsed(())") |

The spliced `dispatch/mod.rs` hashed `4a92af2d…` in both runs, equal to the arbiter's re-apply.
`proof_table_check.py` v6.3, tables rendered by `round2/runner/build_tables-v2.py` (`00bb5279…`; its
whole diff is kept): `shared/` 2 / 2 and `quiet/` 2 / 2, whole and per target with `--base-file`,
DIFF=0.

### t13/99's known-lines rows (`round2/generic-v3/`)

The rows are new in `5ff63cf7`, so the splices ran in a clean detached tree at that commit, with
`round1/runner/run_batch-v2.py` (`089949df…`), 19:45:52 to 19:49:36 PST. Predictions frozen at 19:41:47 PST
(`ac192989…`; sums `9278ced3…`). Read from the raw logs. Row 1 is
`local-dmg-refuses-an-unpinned-bun-before-any-bun-step`, row 2
`local-dmg-reaches-the-package-manager-only-by-its-known-lines`, row 3
`local-dmg-a-failed-install-stops-the-build`.

| label | patch (sha256, 16) | run id | tool_exit | rows failing |
|---|---|---|---|---|
| ctl-cigate-9 | — | `20261118-034552Z-55363-000000` | 0 | none (`ok: 0 failing row(s)`) |
| t13-99-Sa.gate | `39276374ce1b7881` | `20261118-034610Z-63059-000000` | 1 | 1 |
| t13-99-Sb.bare | `3c58c12ba8e4c009` | `20261118-034639Z-74389-000000` | 1 | 2 |
| t13-99-Sc.arm | `3946409b58e74c90` | `20261118-034704Z-84971-000000` | 1 | 3 |
| t13-99-Sd.false | `94c63efa273ca621` | `20261118-034729Z-94361-000000` | 1 | 2 |
| t13-99-Se.bunx | `62f11fb104743b47` | `20261118-034750Z-3573-000000` | 1 | 1 and 2 |
| t13-99-Sf.short | `5d5d886739c914ae` | `20261118-034814Z-15294-000000` | 1 | 2 |
| t13-99-Sg.path | `b43aeb9a60da15d9` | `20261118-034837Z-32123-000000` | 1 | 2 |
| t13-99-Sh.var | `bcb36ea8bddc9339` | `20261118-034858Z-41032-000000` | 1 | 2 |
| t13-99-Si.update | `00abc85594faea53` | `20261118-034917Z-48718-000000` | 1 | 2 |

Two earlier prediction sets for these splices were frozen and superseded before any run, each when
the rows or the script changed under review. Neither ran, and both are kept outside the tree:
- `round2/generic/` (`4f6d6718…`), for pattern rows the arbiter found still open;
- `round2/generic-v2/` (`5a01d5fd…`), for the known-lines rows before the script gained its
  pointer comment, which changed its blob.

### Clause table: each close-text clause and what breaks it

**t13/11** (Fixed line):

| clause | broken by |
|---|---|
| the close seals the session before its snapshot | 11-A breaks the seal (the window test and the seal table; in round 4 the table names all 12 refused rows); the order, 11-J (round 4, the failed-snapshot test): proved for the failed-read case only, the one case where the order shows inside the close's write guard |
| every mint path refuses a sealed session: `issue` | 11-B (the window test) |
| … `issue_from_template` | 11-C (the seal table, row 6; in round 4, rows 6, 7 and 8) |
| … `attenuate` | 11-D (the seal table, row 10; in round 4, rows 10, 11, 12 and 14) |
| … `instantiate_session_capabilities` | 11-C in round 4 (the seal table, row 16), now that the table names every failing row |
| … under the same lock (check, insert and row held together) | in part: the hold lasting through the audit row, 11-G, 11-H and 11-I (the four hold tests); the check reading the same hold as the insert, read, not pinned, accepted by the operator for #865 (rr-owed-verify-seal-rows-1), the by-construction fix owed t9/71 |
| the teardown fires a running async job's stop: the registry's loop | 11-E (the jobs test) |
| … the teardown's call to it | 11-F (the async-launch test) |
| deviations (`NotAuthorized` reused; the sealed set never pruned, t13/17) and residuals | stated |

**t13/99** (Fixed line):

| clause | broken by |
|---|---|
| compares `bun --version` with `.bun-version` before any build and refuses a mismatch | row 1: S-a, S-e; shown to fire by `check1.log` |
| naming both versions and the fix | stated; shown in `check1.log`, not pinned by a row |
| installs with `bun install --frozen-lockfile`; the bare install is gone; nothing else reaches a package manager | row 2: S-b, S-d, S-e, S-f, S-g, S-h, S-i |
| a failed install stops the build | row 3: S-c |
| the failure line names bun's reason and the fix by case | shown to fire (`check2b.log`, `check3.log`), not pinned by a row |
| not seen: a package manager reached with no bun, manager or verb word in its line | stated limit |

## The seal's hold, after #865's delta review (`../round3/`)

The close text said every mint path refuses a sealed session under the same lock, and this record
had stated that without a run. Three splices now break the hold's extent, against the four existing
`session_seal_table::*_holds_the_seal_off_until_its_row` tests. Each test parks a mint inside its
audit append, starts the session's revoke, waits 200 ms and asserts the revoke is still waiting
(`session_seal_table.rs:358`).

mac-dev, in a clean detached tree at `c8bb1532` (`git diff 024850cb c8bb1532 -- crates` is empty),
with `round1/runner/run_batch-v2.py` (`089949df…`) unchanged, under `macdev-lock-v2.sh --class
quiet`, 00:15:27 to 00:15:48 PST on 2026-11-18. The whole batch ran in the quiet class because a
splice's MET needs the revoke to finish inside the 200 ms wait. Predictions were frozen at 00:11 PST
(`d68d5d4a…`; batch `49043ee7…`, index `c7c80e67…`, sums `8ad8a855…`, the reasons for each first
issue `predictions-reasons.md`, `d8c2f72f…`) and ran on the arbiter's word.

Each splice swaps two lines in `crates/proxenos-capabilities/src/engine.rs`, so the seal's read
guard drops after the store insert and before the audit row:
- 11-G: `issue`;
- 11-H: `issue_from_template`, which `instantiate_session_capabilities` mints through, so one patch
  serves two rows;
- 11-I: `attenuate`.

| label | patch (sha256, 16) | run id | verdict | run / passed / failed | first_issue |
|---|---|---|---|---|---|
| ctl-caps-5 | — | `20261118-081527Z-62468-000000` | VIOLATED | 4 / 4 / 0 | — |
| t13-11-G.issue | `5e5de722ab8484ca` | `20261118-081540Z-63465-000000` | MET | 1 / 0 / 1 | `session_seal_table.rs:358` |
| t13-11-H.template | `4cc5172fed9eb1ed` | `20261118-081542Z-63593-000000` | MET | 1 / 0 / 1 | `session_seal_table.rs:358` |
| t13-11-H.instantiate | `4cc5172fed9eb1ed` | `20261118-081544Z-63765-000000` | MET | 1 / 0 / 1 | `session_seal_table.rs:358` |
| t13-11-I.attenuate | `59716443f66a09ff` | `20261118-081546Z-63887-000000` | MET | 1 / 0 / 1 | `session_seal_table.rs:358` |

The spliced `engine.rs` hashed `3dcbb0e2…` (11-G), `13878ea8…` (11-H, both rows) and `fc473f3b…`
(11-I), equal to the arbiter's re-apply; each failing run recompiled `proxenos-capabilities` first.
`proof_table_check.py` v6.3, tables rendered by `round2/runner/build_tables-v2.py` (`00bb5279…`)
unchanged: 5 / 5, splice rows caught 4 of 4, whole and per target with `--base-file`, DIFF=0.

What these runs prove, and what they do not:
- Proved by the runs: on the four mint paths (`issue`, `issue_from_template`,
  `instantiate_session_capabilities` through it, and `attenuate`), the seal's hold lasts through
  the audit row.
- Inferred, not a run result: each splice releases the hold at its latest point, so a release
  anywhere earlier would also leave the row outside the hold.
- Read in the code, not pinned by a test: the seal check reads the same hold as the insert. A
  change that checked under one hold, or before taking it, and inserted under another would pass
  all four tests.
- So the "same lock" clause is proved for the hold's extent only, not whole.

## Instantiate's refusal and the seal before the snapshot, #865's round 4 (`../round4/`)

After round 3, three t13/11 clauses were still stated, not proved. The operator ruled on all three
(rr-owed-verify-seal-rows-1). Two are proved here, with test-only changes committed first, in
`7cc3d2ea`, which changes only `session_seal_table.rs`:
- `a_sealed_session_mints_nothing_on_any_path` now runs every row and fails once, naming each
  failing row (`session_seal_table.rs:240`). Before, the table stopped at its first failing row, so
  11-C never reached the Instantiate row (row 16).
- A new test, `a_close_whose_snapshot_read_fails_still_seals_its_session`, renames the
  `capabilities` table across a session close, so the close's snapshot read fails, then restores the
  name.
  - It asserts that the close's error is the snapshot read's: the session holds nothing, so that
    read is its only query on the table (`:274`).
  - It shows that a live session still mints, so the store answers again.
  - It then asserts that each mint path refuses the closed session (`:315`) and writes no row.

mac-dev, in a clean detached tree at `7cc3d2ea`, with `round1/runner/run_batch-v2.py` (`089949df…`)
unchanged, under `macdev-lock-v2.sh --class quiet`, 13:30:30 to 13:33:13 PST on 2026-11-18 (the
lock waited about 2.5 minutes for another session's hold). Predictions were frozen before any run
(`6171849d…`; batch `f871e225…`, index `d4564f64…`, sums `d2bd8afc…`, and the reasons for each first
issue, `predictions-reasons-v2.md`, `1d720efb…`). The batch ran on the arbiter's word.

11-A, 11-C and 11-D are the same patches as before, byte for byte. 11-J is new: it moves
`sealed.insert(session);` in `revoke_session_capabilities` from above the snapshot read
(`list_by_session`) to below it.

| label | patch (sha256, 16) | run id | verdict | run / passed / failed | first_issue | rows named |
|---|---|---|---|---|---|---|
| ctl-caps-table | — | `20261118-213251Z-97927-000000` | VIOLATED | 1 / 1 / 0 | — | — |
| ctl-caps-snapshot | — | `20261118-213303Z-98889-000000` | VIOLATED | 1 / 1 / 0 | — | — |
| t13-11-A.table | `282b63a5a1a2dfc7` | `20261118-213304Z-98949-000000` | MET | 1 / 0 / 1 | `session_seal_table.rs:240` | 0, 1, 2, 4, 6, 7, 8, 10, 11, 12, 14, 16 |
| t13-11-C.table | `7f911ec46c1c521d` | `20261118-213306Z-99048-000000` | MET | 1 / 0 / 1 | `session_seal_table.rs:240` | 6, 7, 8, 16 |
| t13-11-D.table | `fca7d19b347094a9` | `20261118-213309Z-99155-000000` | MET | 1 / 0 / 1 | `session_seal_table.rs:240` | 10, 11, 12, 14 |
| t13-11-J.snapshot | `0e0567ea214db609` | `20261118-213311Z-99252-000000` | MET | 1 / 0 / 1 | `session_seal_table.rs:315` | "Issue: the failed close left its session sealed, got Ok(())" |

- Each table row's named rows read "refused NotAuthorized, got Ok(())" in its run's `stderr.log`.
  A verifier read them there, because the checker compares only the failing test and the first
  issue.
- The spliced `engine.rs` hashed `c40b9a46…` (11-A), `13b0fdf4…` (11-C), `7831a7c8…` (11-D) and
  `708d0fda…` (11-J), on the base `19331300…`. A verifier compared each hash with the runs' lines.
- `proof_table_check.py` v6.3, on the table rendered by `round2/runner/build_tables-v2.py`
  (`00bb5279…`) unchanged, read 6 / 6, splice rows caught 4 of 4, DIFF=0 on the whole table.
- The per-target check was not run, because the table builder takes one control per package and this
  batch has two tests. The spliced files were compared by hash instead.
- A runner that would have run the tests uncommitted was frozen and never used. It is kept outside
  the tree.
- In this copy, `console.log`'s lock-wait lines that name the other session's host, user, process
  and paths are replaced by one line. Nothing else changed.

What these runs prove, and what they do not:
- Proved: `instantiate_session_capabilities` refuses a sealed session (11-C, row 16).
- Proved for the failed-read case only: the close seals before its snapshot. Inside the close's
  write guard the order is otherwise not observable.
- Read, not pinned: the seal check reads the same hold as the insert. The operator accepted it as
  checked by reading, for #865, and its by-construction fix is owed/release-readiness/t9/71.
