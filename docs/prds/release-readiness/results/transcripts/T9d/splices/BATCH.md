# T9d: the splice batch the close text cites

The relay door build's proof batch (join-ceremony R2b, form 2b), re-run at the last code commit of #867's
first review round. Every splice is a patch in `splices/` against the code head
`5bee39fa8be85869771644f8c0b5c11210403f7a`, changing exactly one target file (`git apply --numstat -z` must
list only that file). Each was applied to a clean worktree at that head, with no offset or fuzz, and run once
with panoptest `discriminate-package` (cargo-nextest, profile `panoptest_isolated`, one test per splice row)
inside the mac-dev lock. It was then reverted, and the tree checked clean at the head again before the next
row. Patch hashes: `splices/PATCH-SHA256SUMS` (61 patches, `c13d99c4…`).

**The splice set.** The review round changed the code under every recorded splice but S1, so all 47 of the
previous batch's patches were cut again at this head:
- 32 keep their body (the lines they remove and add) byte for byte; only their line numbers moved.
- 6 keep their body at a site whose surrounding lines changed: N2, S17, S17c, S18, V9 and V10a.
- 9 write the same mutation for the changed code: S12, S14, S15, S23, V5, V7, V10b, V11 and V12.
- N1 is written for the door's absent default as the unit `CapSetting::Off`.
- S23 removes the due check alone, as before; the round added a live-connection check beside it, which S26
  removes on its own.

The round added 16 rows for its new pins:
- S25 to S37 and S39, each with its own patch.
- S33h, which runs S33's patch against a second test.
- S38, which runs V10a's patch (the same mutation) against the door's new unit test.

**Frozen before the run** and sent by hash before it: the predictions (`predictions/predictions-shared.json`
`48067c41…`, `predictions/predictions-quiet.json` `5ae0bb2d…`), the splice/test index
(`predictions/index-shared.json` `9890e3da…`, `predictions/index-quiet.json` `4855d315…`), the patch sums,
the rows files and the runner. The rows files and the runner name this machine's paths, so they are not in
the tree. Their hashes are `ee188682…` (shared rows), `ab4bb175…` (quiet rows) and `9f8f08a8…` (the runner,
unchanged since 2026-11-18). A predicted `first_issue` is the `panicked at` line in the SPLICED file.

**How the predictions were set.** For the carried rows, each `first_issue` line was mapped by content from the
previous head (33cf64d7) to this one, after removing the old patch's own shift of its file's lines. The new
patch's shift was then applied. Every mapped line's text is the old line's. The new rows were predicted by
reading their tests at this head. For S34 and S39 the prediction also says why the failure comes at that
assert: what a dropped endpoint handle and a dropped `JoinSet` do at the pinned versions. Before the run, every
patch was built alone at the head (`cargo check --tests`), and every predicted line was read in its spliced
file.

**A first attempt that is not cited.** A first run of these rows stopped at its 34th row, N1. Its patch had been
carried unchanged and named a type the round had removed, so it did not build. Its 33 earlier rows are not
cited here. One of them is S23's row, whose patch then removed the live-connection check as well. N1, S23 and S28
were cut again, every remaining patch was built, and the whole batch ran again from its first row. That run is
the one below.

**Polarity.** `discriminate`: the control (its package's pinned tests, a union filter) reads VIOLATED (every
test passes) and a splice reads MET (its one test fails). There is one control per package and features:
`proxenos-mesh-cert`, `proxenos-ipc --features mesh` and `proxenos-agora --features mesh`. The four rows whose
failure is a deadline or a polling timeout (S4, S4b, S15 and V10b) ran again in the QUIET class with their own
quiet controls.

**Checker.** `proof_table_check.py` v6.3 with `--pred`, `--index`, `--patch-dir` and `--not-before`:
`tables/check-shared.txt` and `tables/check-quiet.txt`. Shared: `TOTAL rows=67 ok=67 DIFF=0
skipped-checks=3 splice-rows-caught=64 of 64`; quiet: `TOTAL rows=6 ok=6 DIFF=0 skipped-checks=3
splice-rows-caught=4 of 4`. Each output names its skipped checks:
- `--applied-dir`;
- `--base-file/--target-path`, which cannot be used when the targets span several files;
- `--splice-log`.

For the first two, a separate check by the round's reviewer applied each row's frozen patch to its target at the
head with a strict applier. The resulting file's hash equals the table's `spliced_sha256` in 68 of 68 rows.

**S1p's seed file.** S1p's failing proptest writes its seed file beside its source. The runner expects that one
path for that one row: it records the file by hash (`42cbf1de…`), copies it out and removes it.

Runs were made by the building session on mac-dev (Darwin 27.2.0, arm64; panoptest 0.6.0-dev), 2026-11-28
05:15Z to 05:23Z (2026-11-27 23:15 to 23:23 CST). The head is not yet pushed: its CI run is named when it is.

**The previous batch** at 33cf64d7 (47 patches, the same runner) was the record until this one. Its tables
and predictions are replaced here and stay in git history.

## Shared class (the batch): `tables/table-shared.json`

| row | what the splice breaks | patch sha256 (16) | run id | verdict | run/passed/failed | first issue | predicted |
|---|---|---|---|---|---|---|---|
| control-cert | control: the unspliced head, a union of the package's pinned tests | — | `20261128-051541Z-8771-000000` | VIOLATED | 2/2/0 | — | matched |
| S1 | `verify_snapshot_root_signature` returns the payload without the signature check | `21fee176d57cbfcd` | `20261128-051544Z-8957-000000` | MET | 1/0/1 | `crates/proxenos-mesh-cert/tests/format_freeze_table.rs:3454` | matched |
| S1p | `verify_snapshot_root_signature` returns the payload without the signature check | `21fee176d57cbfcd` | `20261128-051548Z-9140-000000` | MET | 1/0/1 | `crates/proxenos-mesh-cert/tests/format_freeze_proptest.rs:1010` | matched |
| control-ipc | control: the unspliced head, a union of the package's pinned tests | — | `20261128-051551Z-9406-000000` | VIOLATED | 14/14/0 | — | matched |
| S2 | `gate()` never refuses a source over its share | `413b45ff8333cf66` | `20261128-051557Z-9618-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2445` | matched |
| S3 | an unvalidated source is taken as validated (no QUIC retry) | `a8067fc6a1451e9e` | `20261128-051600Z-9766-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2468` | matched |
| S4 | `SourceSlot::drop` does not decrement the source's count | `fbf30751c184d658` | `20261128-051602Z-9922-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2431` | matched |
| S4b | the share is released when the application's handle drops, not on the connection's close | `00e4ff23b2143dfa` | `20261128-051611Z-10139-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2431` | matched |
| S5 | share 0 (off) is read as share 1 | `ee54563be618a05f` | `20261128-051619Z-10349-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2512` | matched |
| S6 | `set_share` stores nothing | `f635d5818b1b1d97` | `20261128-051623Z-10531-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2528` | matched |
| S7 | `BindAddr::Exactly` keeps iroh's default sockets | `5edd0f556e8893c1` | `20261128-051625Z-10711-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2664` | matched |
| S8 | `source_of` keys an IPv6 source by its full address, not its /64 | `3e270ae32ddff2f8` | `20261128-051628Z-10859-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2685` | matched |
| control-agora | control: the unspliced head, a union of the package's pinned tests | — | `20261128-051631Z-11028-000000` | VIOLATED | 39/39/0 | — | matched |
| S9 | a relayed attempt is counted under a fixed address | `afd36542b71b0f8b` | `20261128-051645Z-11377-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:871` | matched |
| S10 | the SIGUSR1 arm also clears every epoch floor | `78ee9dc695a9538b` | `20261128-051653Z-11620-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/lib.rs:720` | matched |
| S11 | a failed re-read sets both shares to 0 | `6ffe663cdea042a0` | `20261128-051659Z-11801-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/lib.rs:789` | matched |
| S12 | `"OFF"` (any case) parses as off | `e524fb836f356dbc` | `20261128-051703Z-11963-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/config.rs:663` | matched |
| S13 | two refusal steps' event names swapped | `68e5a207fd51c0db` | `20261128-051707Z-12140-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/door.rs:655` | matched |
| S14 | the epoch check moved before the signature check | `6ae0127190a56ec7` | `20261128-051712Z-12370-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2404` | matched |
| S24 | a payload that does not decode is counted a signature refusal | `3a7423cfd1be1ef6` | `20261128-051716Z-12544-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2430` | matched |
| S15 | the answer's write and shutdown awaited with no deadline | `7700d28dbba47d1d` | `20261128-051721Z-12762-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:1253` | matched |
| S16 | `door_offer` ignores the reclaim mark | `5ce728df8fe5c83a` | `20261128-051736Z-13082-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2797` | matched |
| S16p | the publish path's early check ignores the reclaim mark | `5dcde0bb74008928` | `20261128-051741Z-13287-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2845` | matched |
| S23 | the reclaim mark refuses while the slot has no live connection, whether or not it is still due | `8f7d88bd88f4eac1` | `20261128-051745Z-13466-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2997` | matched |
| S17 | the refusal's event detail is the step's `{:?}` | `18fbf593eea2af23` | `20261128-051749Z-13646-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:1074` | matched |
| S17b | `door_already_current` not emitted | `53dd36703bfcaa9c` | `20261128-051754Z-13830-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:1074` | matched |
| S17c | the refusal's event names the source address | `560415df1e7a9132` | `20261128-051759Z-14024-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:1063` | matched |
| S18 | `door::start` binds with the cap off | `c8fa6e70028cb700` | `20261128-051803Z-14199-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:1117` | matched |
| S19 | the door-key-equals-coordinator-key check removed | `4931bc507670b19b` | `20261128-051808Z-14357-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:989` | matched |
| S20 | the sweep evicts every endpoint, member or not | `5016931310197c2b` | `20261128-051813Z-14548-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:1413` | matched |
| S21 | the rollback line logged under another name | `099f91b19599c205` | `20261128-051820Z-14749-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2548` | matched |
| S21b | the rollback line logged without `source=door` | `639bf478f75d1db1` | `20261128-051825Z-14907-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2549` | matched |
| S22 | the door's table present by default | `e16b27842c23414b` | `20261128-051829Z-15090-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/config.rs:631` | matched |
| N1 | the door's absent default is off, not 4 | `fcb6b8fdaefd2619` | `20261128-051834Z-15282-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/config.rs:683` | matched |
| N2 | `run_hosted` gives the door the coordinator's count | `05802f72c0a451fe` | `20261128-051838Z-15468-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/lib.rs:853` | matched |
| N3 | `BoxCaps::from_config` reads the coordinator's key into the door's count | `9b54c4769f8c8cee` | `20261128-051843Z-15657-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/lib.rs:809` | matched |
| N4 | the re-read sets the coordinator's share only | `1f3c49e0bfa8a74b` | `20261128-051848Z-15818-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/lib.rs:774` | matched |
| V1 | the door's candidate re-verified at a second clock | `7365db443b55443a` | `20261128-051852Z-15993-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2295` | matched |
| V2 | the door skips the filled-slot check at the decision | `6df66b73ffe7c5c9` | `20261128-051857Z-16170-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2464` | matched |
| V3 | an equal epoch is not refused at the decision | `602a8b3be9e1265a` | `20261128-051901Z-16349-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2595` | matched |
| V3b | the decision's epoch check removed | `830f8e455e988d6d` | `20261128-051906Z-16508-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2499` | matched |
| V4 | an identical install is not answered already current | `2a00bea80ae653e7` | `20261128-051910Z-16698-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2631` | matched |
| V5 | already current answered to a submitter the set does not name | `b578eba953cbbf24` | `20261128-051915Z-17172-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2672` | matched |
| V6 | a detached slot not refused before the decision | `8668a9bfa7ea137a` | `20261128-051919Z-17368-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2703` | matched |
| V7 | a detached slot not refused at the decision | `a46fa9f29f6bf2df` | `20261128-051924Z-17551-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2723` | matched |
| V8 | an unnamed submitter not refused at the decision | `8235e80b6d0fe612` | `20261128-051928Z-17734-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2343` | matched |
| V9 | a refusal's close reason names its step | `0fa505b925ef7314` | `20261128-051933Z-17911-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:627` | matched |
| V10a | a refused connection's permit is leaked | `d59ab2cef0fd406c` | `20261128-051938Z-18093-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:740` | matched |
| V10b | the request read awaited with no deadline | `9da32c054b8a4631` | `20261128-051959Z-18418-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:811` | matched |
| V11 | a connection that never opens a stream is counted Malformed, not Unread | `606127763e9e24a9` | `20261128-052019Z-18725-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:788` | matched |
| V12 | the empty-slot check before the detached check | `122e002d59aa828e` | `20261128-052025Z-18944-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2743` | matched |
| S25 | step 7 refuses an equal epoch again (`<=`), so a racing identical offer is refused as early | `a86d825563cf41e7` | `20261128-052030Z-19140-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2970` | matched |
| S26 | the intake's still-due read ignores the slot's live connections | `8b85f0ab9f0e84f8` | `20261128-052034Z-19313-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2994` | matched |
| S27 | the read deadline runs from the handler's first poll, not from the accept | `02a3ce0b12dc7d96` | `20261128-052039Z-19487-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/door.rs:621` | matched |
| S28 | the door starts after the coordinator serves | `e3fe91d539eca376` | `20261128-052045Z-19706-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/lib.rs:895` | matched |
| S29 | the signal listeners are registered after the relay spawns | `0d766b412f6bbd1f` | `20261128-052051Z-19932-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/lib.rs:895` | matched |
| S30 | an answer not delivered within its deadline is not closed as the refusal | `dc9595003c878066` | `20261128-052056Z-20114-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:1262` | matched |
| S31 | the door's endpoint keeps the library's default QUIC limits | `c8e9b861661bcccc` | `20261128-052104Z-20353-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2313` | matched |
| S32 | the door's endpoint keeps the port mapper on | `cb6ccaba65c49e84` | `20261128-052109Z-20564-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2330` | matched |
| S33 | a failed handshake keeps its source charged | `a01bfadb7f5c8c1a` | `20261128-052113Z-20817-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2437` | matched |
| S33h | a handshake the hook refuses keeps its source charged (S33's patch) | `a01bfadb7f5c8c1a` | `20261128-052122Z-21140-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2437` | matched |
| S34 | a rebind drops its predecessor without closing it | `56af64b55f6c127c` | `20261128-052131Z-21398-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2431` | matched |
| S35 | a closed connection removes its source's whole count | `c0f4c009852edd99` | `20261128-052141Z-21644-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2634` | matched |
| S36 | the read deadline covers only the stream's arrival | `3119ee7912632f05` | `20261128-052145Z-21802-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/door.rs:791` | matched |
| S37 | the read is not stopped at the cap plus one byte | `0f58ab9bcff4c743` | `20261128-052152Z-22140-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/door.rs:811` | matched |
| S38 | a refused connection's permit is leaked (V10a's patch, against the door's unit test) | `d59ab2cef0fd406c` | `20261128-052158Z-22483-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/door.rs:839` | matched |
| S39 | the shutdown returns without aborting and joining its handlers | `dd280d84bd26de61` | `20261128-052204Z-22681-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:1340` | matched |

## Quiet class (the timing rows, re-run): `tables/table-quiet.json`

| row | what the splice breaks | patch sha256 (16) | run id | verdict | run/passed/failed | first issue | predicted |
|---|---|---|---|---|---|---|---|
| control-ipc-quiet | control: the unspliced head, a union of the package's pinned tests | — | `20261128-052210Z-23020-000000` | VIOLATED | 2/2/0 | — | matched |
| S4-quiet | `SourceSlot::drop` does not decrement the source's count | `fbf30751c184d658` | `20261128-052215Z-23313-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2431` | matched |
| S4b-quiet | the share is released when the application's handle drops, not on the connection's close | `00e4ff23b2143dfa` | `20261128-052224Z-23682-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2431` | matched |
| control-agora-quiet | control: the unspliced head, a union of the package's pinned tests | — | `20261128-052233Z-24124-000000` | VIOLATED | 2/2/0 | — | matched |
| S15-quiet | the answer's write and shutdown awaited with no deadline | `7700d28dbba47d1d` | `20261128-052241Z-24625-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:1253` | matched |
| V10b-quiet | the request read awaited with no deadline | `9da32c054b8a4631` | `20261128-052257Z-25222-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:811` | matched |
