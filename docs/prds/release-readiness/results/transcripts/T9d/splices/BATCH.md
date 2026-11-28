# T9d: the splice batch the close text cites

The relay door build's proof batch (join-ceremony R2b, form 2b). Every splice is a patch in
`splices/` against the code head `33cf64d7a80e3733731d57eeb0e6f52bcedc17e1`, #867's merge of main
at b557b947, changing exactly one target file (`git apply --numstat -z` must list only that file).
Each was applied to a clean worktree at that head, run once with panoptest `discriminate-package`
(cargo-nextest, profile `panoptest_isolated`, one test per splice row) inside the mac-dev lock, then
reverted, and the tree checked clean at the head again before the next row. Patch hashes:
`splices/PATCH-SHA256SUMS` (47 patches, `eac7f08c…`).

**The splice set.** 41 patches are the 2026-11-18 batch's, unchanged. Three were re-cut because
the code at their site changed after that batch, and the old patches no longer apply: N1 (the
door's absent default, now written `CapSetting::Off`), S14 (re-cut to the decode-first door
decision) and S16 (re-cut after the reclaim mark's change). Three are new:
- S16p: the publish path's read of the reclaim mark.
- S23: the mark refusing only while the slot is still due.
- S24: an undecodable payload counted as a decode refusal.

**Frozen before the first run** and sent by hash before it: the predictions
(`predictions/predictions-shared.json` `bd78c5a1…`, `predictions/predictions-quiet.json`
`73db26c9…`), the splice/test index (`predictions/index-shared.json` `71a570a3…`,
`predictions/index-quiet.json` `4855d315…`), the patch sums, the rows files and the runner. The
rows files and the runner name this machine's paths, so they are not in the tree; their hashes are
`e635fd0c…` (shared rows), `34637911…` (quiet rows) and `9f8f08a8…` (the runner, unchanged since
2026-11-18). A predicted `first_issue` is the `panicked at` line in the SPLICED file. Every splice
keeps its target's line count except S22, whose pin is in the same file below the splice and is
predicted at its spliced line, and S14, whose pin is in another file.

**How the predictions were set.** For the 2026-11-18 rows, each `first_issue` line was mapped by
content from that batch's head (0191b794) to this one; every mapped line's text is the old line's.
Two of that batch's misses were predicted at the lines they failed at then: S1p at its `proptest!`
line, with no failure text, and V1 at the decision's `assert_eq!`. The re-cut and new rows were
predicted by reading their tests at this head.

**Polarity.** `discriminate`: the control (its package's pinned tests, a union filter) reads
VIOLATED (every test passes) and a splice reads MET (its one test fails). One control per
package and features: `proxenos-mesh-cert`, `proxenos-ipc --features mesh`,
`proxenos-agora --features mesh`. The four rows whose failure is a deadline or a polling timeout
(S4, S4b, S15, V10b) ran again in the QUIET class with their own quiet controls.

**Checker.** `proof_table_check.py` v6.3 with `--pred`, `--index`, `--patch-dir` and `--not-before`:
`tables/check-shared.txt` and `tables/check-quiet.txt`. Shared: `TOTAL rows=51 ok=51 DIFF=0
skipped-checks=3 splice-rows-caught=48 of 48`; quiet: `TOTAL rows=6 ok=6 DIFF=0 skipped-checks=3
splice-rows-caught=4 of 4`. The skipped checks are named in each output (`--applied-dir`,
`--base-file/--target-path`, which cannot be used when the targets span several files, and
`--splice-log`). The checker's first pass on these tables read DIFF on every splice row, all for
one reason: the patch sums file was not inside the `--patch-dir` folder. The same file, copied
there, gave the outputs above; no run, prediction or patch changed.

**S1p's seed file.** S1p's failing proptest writes its seed file beside its source. The runner
expects that one path for that one row: it records the file by hash (`671606a9…`), copies it out
and removes it.

Runs were made by the building session on mac-dev (Darwin 27.2.0, arm64; panoptest 0.6.0-dev),
2026-11-27 23:25Z to 23:35Z (17:25 to 17:35 CST). The head's CI run, green: 46082527067.

**The 2026-11-18 batch** at 0191b794 (44 patches, the same runner) was the record until this one.
Its tables and predictions are replaced here and stay in git history.

**The prose sweep.** The batch changed the head, every run id and count, the publish path's
pin and two line numbers that the texts cite. The tree was searched for the 2026-11-18 batch's
head, its run ids, its checker lines and "not separately pinned", wrapped phrases included. Every
hit is classified:
- the T9d close text in the release-readiness README: corrected;
- owed t9/47's `Fixed:` line and its row in the t9 index: corrected (the index regenerated);
- `slots.rs`'s doc comment on the publish-path pin: true as written, unchanged;
- the `20261118-` run ids in T13s's record and close text: that item's own runs, not this batch's,
  unchanged;
- PR #867's description: corrected in its next body, not a tree text.

## Shared class (the batch): `tables/table-shared.json`

| row | what the splice breaks | patch sha256 (16) | run id | verdict | run/passed/failed | first issue | predicted |
|---|---|---|---|---|---|---|---|
| control-cert | control: the unspliced head, a union of the package's pinned tests | — | `20261127-232554Z-48447-000000` | VIOLATED | 2/2/0 | — | matched |
| S1 | `verify_snapshot_root_signature` returns the payload without the signature check | `ad3f158509713fbe` | `20261127-232601Z-51471-000000` | MET | 1/0/1 | `crates/proxenos-mesh-cert/tests/format_freeze_table.rs:3454` | matched |
| S1p | `verify_snapshot_root_signature` returns the payload without the signature check | `ad3f158509713fbe` | `20261127-232605Z-54551-000000` | MET | 1/0/1 | `crates/proxenos-mesh-cert/tests/format_freeze_proptest.rs:1010` | matched |
| control-ipc | control: the unspliced head, a union of the package's pinned tests | — | `20261127-232608Z-57268-000000` | VIOLATED | 8/8/0 | — | matched |
| S2 | `gate()` never refuses a source over its share | `44ccd54157df7bbb` | `20261127-232630Z-67382-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2281` | matched |
| S3 | an unvalidated source is taken as validated (no QUIC retry) | `4e78a00670c97ab2` | `20261127-232634Z-69546-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2304` | matched |
| S4 | `SourceSlot::drop` does not decrement the source's count | `e4aada7a5a6026ab` | `20261127-232637Z-70532-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2267` | matched |
| S4b | the share is released when the application's handle drops, not on the connection's close | `c1ed638a7c715130` | `20261127-232645Z-72127-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2267` | matched |
| S5 | share 0 (off) is read as share 1 | `b16eeabcd01b9d80` | `20261127-232654Z-73955-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2348` | matched |
| S6 | `set_share` stores nothing | `506fdf06b4306743` | `20261127-232658Z-74447-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2364` | matched |
| S7 | `BindAddr::Exactly` keeps iroh's default sockets | `19eb701a6bba43ce` | `20261127-232700Z-75165-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2395` | matched |
| S8 | `source_of` keys an IPv6 source by its full address, not its /64 | `5780d67a620f0c29` | `20261127-232704Z-75588-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2416` | matched |
| control-agora | control: the unspliced head, a union of the package's pinned tests | — | `20261127-232707Z-75856-000000` | VIOLATED | 31/31/0 | — | matched |
| S9 | a relayed attempt is counted under a fixed address | `133165eece8f2533` | `20261127-232750Z-95788-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:871` | matched |
| S10 | the SIGUSR1 arm also clears every epoch floor | `2d060b11611556af` | `20261127-232759Z-96609-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/lib.rs:708` | matched |
| S11 | a failed re-read sets both shares to 0 | `e550056b8488a3b4` | `20261127-232804Z-96925-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/lib.rs:777` | matched |
| S12 | `"OFF"` (any case) parses as off | `745545b561978a88` | `20261127-232808Z-97117-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/config.rs:637` | matched |
| S13 | two refusal steps' event names swapped | `244d27a4e09e0d52` | `20261127-232812Z-97341-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/door.rs:551` | matched |
| S14 | the epoch check moved before the signature check | `dcd6d7852c5924b4` | `20261127-232816Z-97592-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2397` | matched |
| S24 | a payload that does not decode is counted a signature refusal | `c92f39ad2a8e0ac0` | `20261127-232820Z-97809-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2423` | matched |
| S15 | the answer's write and shutdown awaited with no deadline | `48dec933ee92cbc2` | `20261127-232824Z-98126-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:1253` | matched |
| S16 | `door_offer` ignores the reclaim mark | `336b846f7a52b07a` | `20261127-232838Z-99907-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2790` | matched |
| S16p | the publish path's early check ignores the reclaim mark | `b72ac8d8bc328790` | `20261127-232843Z-898-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2838` | matched |
| S23 | the reclaim mark refuses on its own, whether or not the slot is still due | `54e20dff26fc3e5b` | `20261127-232847Z-2050-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2940` | matched |
| S17 | the refusal's event detail is the step's `{:?}` | `7b69bccf813a1a7b` | `20261127-232852Z-2510-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:1074` | matched |
| S17b | `door_already_current` not emitted | `594e257702c390f4` | `20261127-232858Z-3271-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:1074` | matched |
| S17c | the refusal's event names the source address | `d3f02ab4b8910750` | `20261127-232903Z-5476-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:1063` | matched |
| S18 | `door::start` binds with the cap off | `1f3efbc10d7e53e5` | `20261127-232908Z-7398-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:1117` | matched |
| S19 | the door-key-equals-coordinator-key check removed | `ba696e7d129afe0e` | `20261127-232913Z-9656-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:989` | matched |
| S20 | the sweep evicts every endpoint, member or not | `319fbe7b5b6dd176` | `20261127-232919Z-12445-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:1325` | matched |
| S21 | the rollback line logged under another name | `d2f55e957a26992d` | `20261127-232928Z-15457-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2541` | matched |
| S21b | the rollback line logged without `source=door` | `193d97b05d4a5750` | `20261127-232933Z-18161-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2542` | matched |
| S22 | the door's table present by default | `39eeab0709020ee7` | `20261127-232937Z-19505-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/config.rs:605` | matched |
| N1 | the door's absent default is off, not 4 | `1465b975bac30e96` | `20261127-232941Z-20911-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/config.rs:657` | matched |
| N2 | `run_hosted` gives the door the coordinator's count | `bbc5f1dab6188ebd` | `20261127-232946Z-22945-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/lib.rs:841` | matched |
| N3 | `BoxCaps::from_config` reads the coordinator's key into the door's count | `a277ad028b4f48ff` | `20261127-232950Z-24729-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/lib.rs:797` | matched |
| N4 | the re-read sets the coordinator's share only | `5be37ca266d87e8c` | `20261127-232954Z-25442-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/lib.rs:762` | matched |
| V1 | the door's candidate re-verified at a second clock | `bac53f4ff1c6bce5` | `20261127-232957Z-25704-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2288` | matched |
| V2 | the door skips the filled-slot check at the decision | `da8dd081deffd631` | `20261127-233001Z-25895-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2457` | matched |
| V3 | an equal epoch is not refused at the decision | `6b61ab3bdfafe534` | `20261127-233005Z-26186-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2588` | matched |
| V3b | the decision's epoch check removed | `796b884ff17e9b74` | `20261127-233008Z-26560-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2492` | matched |
| V4 | an identical install is not answered already current | `fc9c7e5f7c1e1cd6` | `20261127-233014Z-27749-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2624` | matched |
| V5 | already current answered to a submitter the set does not name | `460ba55a3eda21a1` | `20261127-233020Z-29495-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2665` | matched |
| V6 | a detached slot not refused before the decision | `e390ebd2a008f150` | `20261127-233027Z-31002-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2696` | matched |
| V7 | a detached slot not refused at the decision | `742f59aa41a13b62` | `20261127-233033Z-31614-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2716` | matched |
| V8 | an unnamed submitter not refused at the decision | `d5c9f57eb1552e62` | `20261127-233037Z-31909-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2336` | matched |
| V9 | a refusal's close reason names its step | `e8c045336ac4e247` | `20261127-233041Z-32088-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:627` | matched |
| V10a | a refused connection's permit is leaked | `c301c018e830a731` | `20261127-233045Z-32278-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:740` | matched |
| V10b | the request read awaited with no deadline | `1cfc8844924298d4` | `20261127-233107Z-33267-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:811` | matched |
| V11 | a connection that never opens a stream is counted Malformed, not Unread | `e8452fc72c1900e7` | `20261127-233127Z-33873-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:788` | matched |
| V12 | the empty-slot check before the detached check | `4103c71a9bec3e60` | `20261127-233132Z-34138-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2736` | matched |

## Quiet class (the timing rows, re-run): `tables/table-quiet.json`

| row | what the splice breaks | patch sha256 (16) | run id | verdict | run/passed/failed | first issue | predicted |
|---|---|---|---|---|---|---|---|
| control-ipc-quiet | control: the unspliced head, a union of the package's pinned tests | — | `20261127-233203Z-35483-000000` | VIOLATED | 2/2/0 | — | matched |
| S4-quiet | `SourceSlot::drop` does not decrement the source's count | `e4aada7a5a6026ab` | `20261127-233206Z-35871-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2267` | matched |
| S4b-quiet | the share is released when the application's handle drops, not on the connection's close | `c1ed638a7c715130` | `20261127-233214Z-37783-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2267` | matched |
| control-agora-quiet | control: the unspliced head, a union of the package's pinned tests | — | `20261127-233439Z-64775-000000` | VIOLATED | 2/2/0 | — | matched |
| S15-quiet | the answer's write and shutdown awaited with no deadline | `48dec933ee92cbc2` | `20261127-233447Z-65125-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:1253` | matched |
| V10b-quiet | the request read awaited with no deadline | `1cfc8844924298d4` | `20261127-233502Z-65557-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:811` | matched |
