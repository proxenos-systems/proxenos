# T9d: the splice batch the close text cites

The relay door build's proof batch (join-ceremony R2b, form 2b). Every splice is a patch in
`splices/` against the code head `0191b79474251565171a399edb2c6feb4d629ce3`, changing exactly one
target file (`git apply --numstat -z` must list only that file). Each was applied to a clean
worktree at that head, run once with panoptest `discriminate-package` (cargo-nextest, profile
`panoptest_isolated`, one test per splice row) inside the mac-dev lock, then reverted, and the tree
checked clean at the head again before the next row. Patch hashes: `splices/PATCH-SHA256SUMS`
(44 patches, `c475c719…`).

**Frozen before the first run** and sent by hash before it: the predictions
(`predictions/predictions-shared.json` `0f523519…`, `predictions/predictions-quiet.json`
`ac9b1bc8…`), the splice/test index (`predictions/index-shared.json` `44874af1…`,
`predictions/index-quiet.json` `fad12cf6…`), the patch sums, the rows files and the runner. The
rows files and the runner name this machine's paths, so they are not in the tree; their hashes are
`d1d5a1ec…` (shared rows), `2ca03185…` (quiet rows) and `9f8f08a8…` (the runner). A predicted
`first_issue` is the `panicked at` line in the SPLICED file; every splice keeps its target's line
count except S22, whose pin is in the same file below the splice and is predicted at its spliced
line.

**Polarity.** `discriminate`: the control (its package's pinned tests, a union filter) reads
VIOLATED (every test passes) and a splice reads MET (its one test fails). One control per
package and features: `proxenos-mesh-cert`, `proxenos-ipc --features mesh`,
`proxenos-agora --features mesh`. The four rows whose failure is a deadline or a polling timeout
(S4, S4b, S15, V10b) ran again in the QUIET class with their own quiet controls.

**Checker.** `proof_table_check.py` v6.3 with `--pred`, `--index`, `--patch-dir` and `--not-before`:
`tables/check-shared.txt` and `tables/check-quiet.txt`. Shared: `TOTAL rows=48 ok=46 DIFF=2
skipped-checks=3 splice-rows-caught=45 of 45`; quiet: `TOTAL rows=6 ok=6 DIFF=0 skipped-checks=3
splice-rows-caught=4 of 4`. The skipped checks are named in each output (`--applied-dir`,
`--base-file/--target-path`, which cannot be used when the targets span several files, and
`--splice-log`).

**The two DIFFs are prediction misses, not survivors** (frozen predictions are not re-cut):
- **S1p** was predicted as a failure text, on the reading that a proptest panics inside
  proptest's own source; the panic is located at the `proptest!` line of the test's own file
  (`format_freeze_proptest.rs:1010`), so the checker requires a `first_issue`. Its failure is the
  predicted one by its text ("a mutated snapshot passed the root's signature").
- **V1** failed at `slots.rs:2269`, the `assert_eq!` on the door's decision, one assertion before
  the predicted `:2276` (the membership check after it): the spliced re-verification returned a
  decision that removed a member.

**The batch's history.** A first attempt (runner `7120fd8f`) stopped at its first fault after
three runs: S1p's failing proptest wrote its seed file beside its source, and the runner's
clean-tree check refused to go on. Those runs (`20261118-022359Z-26773-000000`,
`20261118-022400Z-26935-000000`, `20261118-022402Z-27171-000000`) stand as records. The runner was
changed for that one row only (`9f8f08a8`: a row may name one expected untracked path, recorded by
hash, copied out, and removed; anything else is still a fault), and the batch restarted from its
first row. In the restart, S1p's seed file (`20e074c9…`) was handled that way.

Runs were made by the building session on mac-dev (Darwin 27.2.0, arm64), 2026-11-18 02:30Z to
02:36Z (2026-11-17 18:30 to 18:36 PST).

## Shared class (the batch): `tables/table-shared.json`

| row | what the splice breaks | patch sha256 (16) | run id | verdict | run/passed/failed | first issue (or text) | predicted |
|---|---|---|---|---|---|---|---|
| control-cert | control: the unspliced head, a union of the package's pinned tests | — | `20261118-023048Z-99232-000000` | VIOLATED | 2/2/0 | — | matched |
| S1 | `verify_snapshot_root_signature` returns the payload without the signature check | `ad3f158509713fbe` | `20261118-023051Z-99957-000000` | MET | 1/0/1 | `crates/proxenos-mesh-cert/tests/format_freeze_table.rs:3454` | matched |
| S1p | `verify_snapshot_root_signature` returns the payload without the signature check | `ad3f158509713fbe` | `20261118-023053Z-2226-000000` | MET | 1/0/1 | `text: a mutated snapshot passed the root's signature` | matched |
| control-ipc | control: the unspliced head, a union of the package's pinned tests | — | `20261118-023054Z-3184-000000` | VIOLATED | 8/8/0 | — | matched |
| S2 | `gate()` never refuses a source over its share | `44ccd54157df7bbb` | `20261118-023058Z-4092-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2141` | matched |
| S3 | an unvalidated source is taken as validated (no QUIC retry) | `4e78a00670c97ab2` | `20261118-023100Z-4815-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2164` | matched |
| S4 | `SourceSlot::drop` does not decrement the source's count | `e4aada7a5a6026ab` | `20261118-023102Z-5725-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2127` | matched |
| S4b | the share is released when the application's handle drops, not on the connection's close | `c1ed638a7c715130` | `20261118-023110Z-9587-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2127` | matched |
| S5 | share 0 (off) is read as share 1 | `b16eeabcd01b9d80` | `20261118-023118Z-11374-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2208` | matched |
| S6 | `set_share` stores nothing | `506fdf06b4306743` | `20261118-023121Z-12370-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2224` | matched |
| S7 | `BindAddr::Exactly` keeps iroh's default sockets | `19eb701a6bba43ce` | `20261118-023124Z-13009-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2255` | matched |
| S8 | `source_of` keys an IPv6 source by its full address, not its /64 | `5780d67a620f0c29` | `20261118-023126Z-13823-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2276` | matched |
| control-agora | control: the unspliced head, a union of the package's pinned tests | — | `20261118-023129Z-15621-000000` | VIOLATED | 28/28/0 | — | matched |
| S9 | a relayed attempt is counted under a fixed address | `133165eece8f2533` | `20261118-023143Z-18171-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:875` | matched |
| S10 | the SIGUSR1 arm also clears every epoch floor | `2d060b11611556af` | `20261118-023151Z-20183-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/lib.rs:697` | matched |
| S11 | a failed re-read sets both shares to 0 | `e550056b8488a3b4` | `20261118-023157Z-23054-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/lib.rs:766` | matched |
| S12 | `"OFF"` (any case) parses as off | `745545b561978a88` | `20261118-023200Z-23663-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/config.rs:632` | matched |
| S13 | two refusal steps' event names swapped | `244d27a4e09e0d52` | `20261118-023204Z-24086-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/door.rs:551` | matched |
| S14 | the epoch check moved before the signature check | `dd5c6f96c3a8f6df` | `20261118-023207Z-24575-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2378` | matched |
| S15 | the answer's write and shutdown awaited with no deadline | `48dec933ee92cbc2` | `20261118-023211Z-24964-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:1248` | matched |
| S16 | `door_offer` ignores the prune-pending mark | `3b068f30e2bd9c48` | `20261118-023226Z-26886-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2747` | matched |
| S17 | the refusal's event detail is the step's `{:?}` | `7b69bccf813a1a7b` | `20261118-023232Z-27509-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:1078` | matched |
| S17b | `door_already_current` not emitted | `594e257702c390f4` | `20261118-023237Z-29250-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:1078` | matched |
| S17c | the refusal's event names the source address | `d3f02ab4b8910750` | `20261118-023241Z-31282-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:1067` | matched |
| S18 | `door::start` binds with the cap off | `1f3efbc10d7e53e5` | `20261118-023245Z-33168-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:1118` | matched |
| S19 | the door-key-equals-coordinator-key check removed | `ba696e7d129afe0e` | `20261118-023249Z-36275-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:993` | matched |
| S20 | the sweep evicts every endpoint, member or not | `319fbe7b5b6dd176` | `20261118-023253Z-38955-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:1320` | matched |
| S21 | the rollback line logged under another name | `d2f55e957a26992d` | `20261118-023301Z-42925-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2498` | matched |
| S21b | the rollback line logged without `source=door` | `193d97b05d4a5750` | `20261118-023305Z-46455-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2499` | matched |
| S22 | the door's table present by default | `39eeab0709020ee7` | `20261118-023308Z-47970-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/config.rs:600` | matched |
| N1 | the door's absent default is off, not 4 | `96ffb1ec0c10441e` | `20261118-023312Z-48680-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/config.rs:652` | matched |
| N2 | `run_hosted` gives the door the coordinator's count | `bbc5f1dab6188ebd` | `20261118-023316Z-49187-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/lib.rs:830` | matched |
| N3 | `BoxCaps::from_config` reads the coordinator's key into the door's count | `a277ad028b4f48ff` | `20261118-023319Z-49512-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/lib.rs:786` | matched |
| N4 | the re-read sets the coordinator's share only | `5be37ca266d87e8c` | `20261118-023323Z-49849-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/lib.rs:751` | matched |
| V1 | the door's candidate re-verified at a second clock | `bac53f4ff1c6bce5` | `20261118-023326Z-50290-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2269` | MISSED (predicted `crates/proxenos-agora/src/slots.rs:2276`) |
| V2 | the door skips the filled-slot check at the decision | `da8dd081deffd631` | `20261118-023330Z-50489-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2414` | matched |
| V3 | an equal epoch is not refused at the decision | `6b61ab3bdfafe534` | `20261118-023334Z-50771-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2545` | matched |
| V3b | the decision's epoch check removed | `796b884ff17e9b74` | `20261118-023338Z-51046-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2449` | matched |
| V4 | an identical install is not answered already current | `fc9c7e5f7c1e1cd6` | `20261118-023341Z-51279-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2581` | matched |
| V5 | already current answered to a submitter the set does not name | `460ba55a3eda21a1` | `20261118-023344Z-51556-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2622` | matched |
| V6 | a detached slot not refused before the decision | `e390ebd2a008f150` | `20261118-023348Z-51792-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2653` | matched |
| V7 | a detached slot not refused at the decision | `742f59aa41a13b62` | `20261118-023351Z-52008-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2673` | matched |
| V8 | an unnamed submitter not refused at the decision | `d5c9f57eb1552e62` | `20261118-023355Z-52263-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2317` | matched |
| V9 | a refusal's close reason names its step | `e8c045336ac4e247` | `20261118-023358Z-52485-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:631` | matched |
| V10a | a refused connection's permit is leaked | `c301c018e830a731` | `20261118-023402Z-52694-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:744` | matched |
| V10b | the request read awaited with no deadline | `1cfc8844924298d4` | `20261118-023422Z-53858-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:815` | matched |
| V11 | a connection that never opens a stream is counted Malformed, not Unread | `e8452fc72c1900e7` | `20261118-023442Z-54611-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:792` | matched |
| V12 | the empty-slot check before the detached check | `4103c71a9bec3e60` | `20261118-023446Z-55515-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2693` | matched |

## Quiet class (the timing rows, re-run): `tables/table-quiet.json`

| row | what the splice breaks | patch sha256 (16) | run id | verdict | run/passed/failed | first issue (or text) | predicted |
|---|---|---|---|---|---|---|---|
| control-ipc-quiet | control: the unspliced head, a union of the package's pinned tests | — | `20261118-023501Z-60265-000000` | VIOLATED | 2/2/0 | — | matched |
| S4-quiet | `SourceSlot::drop` does not decrement the source's count | `e4aada7a5a6026ab` | `20261118-023503Z-60501-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2127` | matched |
| S4b-quiet | the share is released when the application's handle drops, not on the connection's close | `c1ed638a7c715130` | `20261118-023511Z-60940-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2127` | matched |
| control-agora-quiet | control: the unspliced head, a union of the package's pinned tests | — | `20261118-023520Z-61293-000000` | VIOLATED | 2/2/0 | — | matched |
| S15-quiet | the answer's write and shutdown awaited with no deadline | `48dec933ee92cbc2` | `20261118-023527Z-61830-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:1248` | matched |
| V10b-quiet | the request read awaited with no deadline | `1cfc8844924298d4` | `20261118-023541Z-62585-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:815` | matched |
