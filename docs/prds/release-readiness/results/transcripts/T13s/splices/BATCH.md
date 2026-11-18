# T13s: the splice batch the close texts cite

Every splice is a patch file against main `024850cb` (`024850cbf1668655c44e17f4d3e847180e78a39b`),
the head every fix here was already on. `runner/run_batch.py` ran each arm in a clean detached tree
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

The proxenos-cf session files the staging gap as its own owed item, outside this PR.
