# T9d: the splice batch the close text cites

The relay door build's proof batch (join-ceremony R2b, form 2b), re-run at a code commit of #867's second
review round. Every splice is a patch in `splices/` against the code head
`a8efbe2ed8d5434f228da1fe72092f0c3824a86f`, changing exactly one target file (`git apply --numstat -z` must
list only that file). Each was applied to a clean worktree at that head and run once with panoptest
`discriminate-package` (cargo-nextest, profile `panoptest_isolated`, one test per splice row). It was then
reverted, and the tree checked clean at the head again before the next row. Each row's `spliced_sha256` in
the tables is the hash of its spliced file. Patch hashes: `splices/PATCH-SHA256SUMS` (119 patches,
`7ea33f70…`). Fourteen of the patches the rows at a8efbe2e name were cut again at e33910e4 and replace their
files (the section at e33910e4); those rows' patch hashes are of the files as committed at d6dda27a. Nine more were cut again at 0a7a09ce and replace their files, and four were re-lined there (the section after
it); the rows at e33910e4 that name them cite the patches as committed at 8d41046a. Ten more were
cut again at 65246aa3 and replace their files, and seven were re-lined there (the first section at 65246aa3);
the rows at 0a7a09ce that name them cite the patches as committed at 9fa7963e, KT3b's and S29's rows at
e33910e4 as committed at 8d41046a, and S28's and S41's rows at a8efbe2e as committed at d6dda27a. Fifty-three
more were re-lined at 65246aa3 for batch D and eight for batch E (the last two sections) and replace their
files; the earlier sections' rows that name them cite the patches as committed at d6dda27a, 8d41046a or
9fa7963e.

**The head and CI.** Every run of this batch was made at `a8efbe2ed8d5434f228da1fe72092f0c3824a86f`, except
the three re-run at 51fae5b4, the forty run at e33910e4, the twenty-three run at 0a7a09ce, the fifty-six
run at 65246aa3, and batch D's seventy-six and batch E's fifteen, also at 65246aa3 (the last six sections);
each run's `meta.json`
names its head. The commits after
a8efbe2e on this branch change these paths outside `docs/` and
`changelog.d/`: `crates/proxenos-audit/src/lib.rs` (cb97b4cf), `tools/evidence/README.md` and
`tools/evidence/evidence.mjs` (740c0d75, the merge of main), `crates/proxenos-mesh/README.md` (d6dda27a, a
prose correction), and `crates/proxenos-ipc/src/transport.rs` (51fae5b4: the order of X1's and X2's test and
one doc line's wrap; X1 and X2 are re-run at it), and, after #867's second outside round,
`crates/proxenos-agora/src/door.rs`, `crates/proxenos-agora/src/lib.rs`, `crates/proxenos-agora/src/slots.rs`,
`crates/proxenos-agora/src/store.rs`, `crates/proxenos-agora/tests/coord/door.rs` and
`crates/proxenos-ipc/src/transport.rs` (3ca9bcf6, 7b761322, d7ca891b, 5709867d and e33910e4; the rows they
touch are re-run at e33910e4, in its section). After #867's third outside round, `crates/proxenos-agora/src/door.rs`, `crates/proxenos-agora/src/lib.rs`,
`crates/proxenos-agora/tests/coord/door.rs` and `crates/proxenos-ipc/src/transport.rs` change again (092a7c53,
and 0a7a09ce in comments only); the rows they touch are re-run at 0a7a09ce (its section). After it, the
merge of main at 2a156a69 changes `.claude/rules/mesh.md`, `crates/proxenos-kernel/src/dispatch/ssh.rs`,
`crates/proxenos-kernel/tests/integration/ssh.rs` and `proto/ipc.proto`, and #867's fourth to eighth outside
rounds and its second security review change `crates/proxenos-agora/README.md`,
`crates/proxenos-agora/src/config.rs`, `crates/proxenos-agora/src/door.rs`, `crates/proxenos-agora/src/lib.rs`,
`crates/proxenos-agora/src/slots.rs`, `crates/proxenos-agora/tests/coord/door.rs`,
`crates/proxenos-ipc/src/transport.rs` and `crates/proxenos-mesh/src/keyfile.rs` (b6a0cd95, 9a792b32,
e3d92617, 8432b5ac, 5a0f21f0, dfce96db, b2681639, a382d2cd, 0374fd2f and 65246aa3); the rows whose patch
they move or whose test they change are re-run at 65246aa3 (the first section at 65246aa3), and batches D and
E re-ran there the rows whose cited runs were pruned and the rows still cited at an older head (the last two
sections). The CI run of the pushed
head is named in the record, which is rebuilt after the push.

**The splice set.** #867's merge of main at 8943b618 (#887) and its second review round moved the code under
the previous batch's patches, so all 61 were cut again at the new code:
- 56 mechanically: each patch applied at the new code and its diff taken, with its removed and added lines
  byte for byte the old patch's, at the line its old site maps to by content.
- 5 by hand, each the same mutation at code that moved: N2 and S28 (`door::start` became `door::bind` and
  `serve`), S33 (the failed handshake now inside #887's deadline), and S36 and V10a (the door's read now
  returns the stream with the body).

The batch adds 11 patches and 12 rows:
- S40 (the journal's re-read line), S41 (the door serves only after the relay and the coordinator are up),
  S45a and S45b (the port-0 refusal at its two sites) and S46 (a refusal closes the connection before its
  stream drops), in the shared class.
- S42, S43 and S44 (the bound door and the door's receive windows) and X1 and X2 (the handshake deadline's
  release of a source's share, #887's merge), in the quiet class only, each with a time bound in its test.
- T1 (owed t9/103's owner check), with its package's own control, `control-mesh`.

The round-1 batch ran neither of the two splices that 7fc942a8's message names, though the message said it
would; this batch runs S40 for `the_cap_re_read_line_prints_both_shares`, and S45a and S45b for
`a_door_bind_at_port_0_is_refused_at_load_and_at_the_hosted_start`, the test that replaced
`a_door_bind_at_port_0_is_refused_at_load`.

**Frozen before the run** and sent by hash before it: the predictions (`predictions/predictions-shared.json`
`43991b03…`, `predictions/predictions-quiet.json` `92c166fb…`), the splice/test index
(`predictions/index-shared.json` `4545e181…`, `predictions/index-quiet.json` `d6fde75d…`), the patch sums,
the rows files and the runner. The rows files and the runner name this machine's paths, so they are not in
the tree. Their hashes are `d5f25afc…` (shared rows), `39b5a967…` (quiet rows) and `9f8f08a8…` (the runner,
unchanged since 2026-11-18). A predicted `first_issue` is the `panicked at` line in the SPLICED file.

**How the predictions were set.** For the carried rows, each `first_issue` line was mapped by content from the
previous head (5bee39fa) to the new code, after removing the old patch's own shift of its file's lines. The new
patch's shift was then applied, and the line was read in its spliced file. The new rows were predicted by
reading their tests at this head, each with the mechanism that makes its test fail. X1's prediction was
corrected before the run: its first frozen form named `transport.rs:2517`, the line in the unspliced file;
X1's patch adds 6 lines above it, so its line is 2523.

**Polarity.** `discriminate`: the control (its package's pinned tests, a union filter) reads VIOLATED (every
test passes) and a splice reads MET (its one test fails). There is one control per package and features:
`proxenos-mesh-cert`, `proxenos-ipc --features mesh`, `proxenos-agora --features mesh` and
`proxenos-mesh --features mesh`. The four rows whose failure is a deadline or a polling timeout (S4, S4b, S15
and V10b) ran again in the QUIET class, and the five quiet-only rows ran there, with their own quiet controls.

**Checker.** `proof_table_check.py` v6.3 with `--pred`, `--index`, `--patch-dir` and `--not-before`:
`tables/check-shared.txt` and `tables/check-quiet.txt`. Shared: `TOTAL rows=74 ok=73 DIFF=1
skipped-checks=3 splice-rows-caught=70 of 70 (rows declared uncaught: 0)`; quiet: `TOTAL rows=11 ok=11
DIFF=0 skipped-checks=3 splice-rows-caught=9 of 9 (rows declared uncaught: 0)`. Each output names its skipped
checks:
- `--applied-dir`;
- `--base-file/--target-path`, which cannot be used when the targets span several files;
- `--splice-log`.

**The deviation.** Deviation from the predictions: one. The control `control-ipc` (run
`20261129-011607Z-50400-000000`) selected 14 tests and all 14 passed, as predicted. nextest marked one of
them leaky, `transport::tests::a_source_is_an_ipv4_address_or_an_ipv6_slash_64`, and the prediction stated
no leaky test, so the checker prints `ok=73 DIFF=1` for the shared table. No other run of the 85 carries a
leak mark. The cause was not measured.

**S1p's seed file.** S1p's failing proptest writes its seed file beside its source. The runner expects that one
path for that one row: it records the file by hash (`01e7e66c…`), copies it out and removes it.

Runs were made by the building session on mac-dev, 2026-11-29 01:15Z to 01:26Z
(2026-11-28 19:15 to 19:26 CST).

**The previous batch** at 5bee39fa (61 patches, the same runner) was the record until this one. Its tables
and predictions are replaced here and stay in git history.

**The prose sweep.** The batch changed the head, every run id and count, and added rows. The tree was
searched for the previous batch's head, its `20261128-05` run ids, its checker lines and its input hashes,
wrapped phrases included. Every hit is classified:
- the T9d close text in the release-readiness README: corrected;
- owed t9/47's `Fixed:` line and its row in the t9 index: corrected (the index regenerated);
- `results/T9d.jsonl` and `results/transcripts/T9d/evidence/verdicts.jsonl`: the record, rebuilt after the
  push, unchanged here;
- PR #867's description: corrected in its next body, not a tree text.

The fix for owed t9/103 changed the mesh key file's custody rule (the owner, after the mode), so every
tracked file was also searched for statements of that rule (group or world access in its spellings,
"readable beyond", "beyond its owner" and "beyond the owner", the refusal's name), and `docs/` and the
READMEs for `0600`, wrapped phrases included:
- `crates/proxenos-mesh/README.md`, the transport key's custody: stated as the mode only; corrected;
- `docs/architecture/invariants.md`, the mesh paragraph's transport key and the capability key's custody:
  normative; the owner clause is added in this commit, in wording approved by name;
- `crates/proxenos-mesh/src/keyfile.rs` (the fix's commit a8efbe2e states the owner rule in its module doc
  and in `check_unix`'s doc; the custody-equivalence sentence, and its copy in
  `crates/proxenos-ipc/src/file_acl.rs`, pair the mode's check with the Windows DACL's and do not name the
  owner), with the refusal's code and tests, and `crates/proxenos-daemon/src/grants.rs`'s note on the
  loader's checks: unchanged;
- `docs/prds/byzantion/phase-1-mesh-transport.md`, the transport key's refusal, and
  `docs/prds/byzantion/phase-3-cross-machine-identity.md`, the capability key's: a closed phase's design
  text as of its milestone; history, unchanged;
- owed t9/103's problem statement: that item's own text of the gap, unchanged; its header gains the
  `Fixed:` line;
- `crates/proxenos-agora/README.md`, the door key's example (`0600`), ADR 0033's storage row,
  `docs/prds/repo-correctness-hardening.md`'s two key rows, `docs/future/0075` and `docs/future/0056`'s
  minted keys, and the invariants' custody at creation: the file's mode, not the rule; true as written;
- `docs/future/0036`, `docs/prds/byzantion/phase-7-windows-seat.md`, `docs/future/0307` and the follow-ups'
  `future/0036` entry: the Windows arm; unchanged;
- `docs/release-engineering-followups.md`, the entitlement service's App Store key, and the entitlement
  service's own key loader (its `signer.rs`, `main.rs`, `appstore/client.rs`, README and compose file under
  `ee/crates/proxenos-entitlementd/`; its keys in ADRs 0028 and 0036,
  `docs/prds/byzantion/phase-10-billing-and-subscription.md`, `docs/prds/release-readiness/t8-free-relay-tier.md`,
  `docs/future/0190` and the release-readiness README's custody rows and beta steps): another loader;
  unchanged;
- the approval factor files (`crates/proxenos-factor/src/sign_tests.rs`, gortyn phase-6 and phase-7,
  `macos/proxenos-approval/README.md`, `spikes/piv-approval/README.md`, gortyn's owed phase-7/01), the SSH
  host door's private files (`crates/proxenos-ssh`) and the device key of `docs/future/0098`: other files,
  each with its own rule; unchanged;
- `spikes/iroh-mesh/src/m74.rs`: a spike's reading of the refusal's text; unchanged;
- every other hit names another file's mode or a public file: sockets and their directories, the state
  directory and its database, harness images, mounts, the sandbox's control directory, CI logs and runner
  credentials, ceremony installs, `sed -i`'s temporary file, a recipe's login proxy and a generated profile;
  not this rule, unchanged;
- the records under `results/`: records as run; unchanged;
- the ledger fragment's section rr-867-t9-103-plan-1: the ledger; unchanged (this commit adds the close's
  section, rr-867-t9-103-close-1).

## Shared class (the batch): `tables/table-shared.json`

| row | what the splice breaks | patch sha256 (16) | run id | verdict | run/passed/failed | first issue | predicted |
|---|---|---|---|---|---|---|---|
| control-cert | control: the unspliced head, a union of the package's pinned tests | — | `20261129-011551Z-49708-000000` | VIOLATED | 2/2/0 | — | matched |
| S1 | `verify_snapshot_root_signature` returns the payload without the signature check | `21fee176d57cbfcd` | `20261129-011558Z-50015-000000` | MET | 1/0/1 | `crates/proxenos-mesh-cert/tests/format_freeze_table.rs:3454` | matched |
| S1p | `verify_snapshot_root_signature` returns the payload without the signature check | `21fee176d57cbfcd` | `20261129-011603Z-50214-000000` | MET | 1/0/1 | `crates/proxenos-mesh-cert/tests/format_freeze_proptest.rs:1010` | matched |
| control-ipc | control: the unspliced head, a union of the package's pinned tests | — | `20261129-011607Z-50400-000000` | VIOLATED | 14/14/0 | — | DIFF: leaky 1 (see the deviation) |
| S2 | `gate()` never refuses a source over its share | `2147b8512c4341ed` | `20261129-011622Z-50739-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2531` | matched |
| S3 | an unvalidated source is taken as validated (no QUIC retry) | `c58dbc1062b0c7d2` | `20261129-011626Z-50878-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2554` | matched |
| S4 | `SourceSlot::drop` does not decrement the source's count | `da8526e6f9546453` | `20261129-011629Z-51030-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2517` | matched |
| S4b | the share is released when the application's handle drops, not on the connection's close | `edcbd07510647303` | `20261129-011638Z-51211-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2517` | matched |
| S5 | share 0 (off) is read as share 1 | `505e9f172bdd43dd` | `20261129-011647Z-51433-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2598` | matched |
| S6 | `set_share` stores nothing | `1f403bc5928d122d` | `20261129-011651Z-51578-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2614` | matched |
| S7 | `BindAddr::Exactly` keeps iroh's default sockets | `ca6c8a0a23ea7fd5` | `20261129-011654Z-51704-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2863` | matched |
| S8 | `source_of` keys an IPv6 source by its full address, not its /64 | `c8691031c9a4afbc` | `20261129-011658Z-51857-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2884` | matched |
| control-agora | control: the unspliced head, a union of the package's pinned tests | — | `20261129-011701Z-52031-000000` | VIOLATED | 42/42/0 | — | matched |
| S9 | a relayed attempt is counted under a fixed address | `5c17c06305dbd956` | `20261129-011728Z-52523-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:871` | matched |
| S10 | the SIGUSR1 arm also clears every epoch floor | `ff02b004c97fa8c6` | `20261129-011736Z-52737-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/lib.rs:726` | matched |
| S11 | a failed re-read sets both shares to 0 | `58fae201bde9f81d` | `20261129-011742Z-52901-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/lib.rs:795` | matched |
| S12 | `"OFF"` (any case) parses as off | `023b3ed39804e450` | `20261129-011747Z-53086-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/config.rs:694` | matched |
| S13 | two refusal steps' event names swapped | `e30892cf68b88c8a` | `20261129-011752Z-53248-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/door.rs:675` | matched |
| S14 | the epoch check moved before the signature check | `6ae0127190a56ec7` | `20261129-011757Z-53404-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2404` | matched |
| S24 | a payload that does not decode is counted a signature refusal | `3a7423cfd1be1ef6` | `20261129-011802Z-53585-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2430` | matched |
| S15 | the answer's write and shutdown awaited with no deadline | `654923621e759b8b` | `20261129-011807Z-53768-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:1396` | matched |
| S16 | `door_offer` ignores the reclaim mark | `5ce728df8fe5c83a` | `20261129-011822Z-54067-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2797` | matched |
| S16p | the publish path's early check ignores the reclaim mark | `5dcde0bb74008928` | `20261129-011827Z-54236-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2845` | matched |
| S23 | the reclaim mark refuses while the slot has no live connection, whether or not it is still due | `8f7d88bd88f4eac1` | `20261129-011831Z-54393-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2997` | matched |
| S17 | the refusal's event detail is the step's `{:?}` | `d14e72ff262d06d6` | `20261129-011836Z-54574-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:1217` | matched |
| S17b | `door_already_current` not emitted | `b64fb5d66b6e1e91` | `20261129-011842Z-54821-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:1217` | matched |
| S17c | the refusal's event names the source address | `8ddbaa4bded9f43d` | `20261129-011847Z-55074-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:1206` | matched |
| S18 | `door::bind` binds with the cap off | `439ee17a5537cb4c` | `20261129-011852Z-55242-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:1260` | matched |
| S19 | the door-key-equals-coordinator-key check removed | `5a0edefa8e195c05` | `20261129-011857Z-55391-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:997` | matched |
| S20 | the sweep evicts every endpoint, member or not | `5016931310197c2b` | `20261129-011902Z-55567-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:1556` | matched |
| S21 | the rollback line logged under another name | `099f91b19599c205` | `20261129-011910Z-55811-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2548` | matched |
| S21b | the rollback line logged without `source=door` | `639bf478f75d1db1` | `20261129-011915Z-56003-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2549` | matched |
| S22 | the door's table present by default | `a223e9e0f5ae4a65` | `20261129-011919Z-56172-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/config.rs:662` | matched |
| N1 | the door's absent default is off, not 4 | `c9320012b113e4cf` | `20261129-011924Z-56349-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/config.rs:714` | matched |
| N2 | `run_hosted` gives the door the coordinator's count | `502f1a436c3dcedc` | `20261129-011929Z-56501-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/lib.rs:859` | matched |
| N3 | `BoxCaps::from_config` reads the coordinator's key into the door's count | `43e7b5060fc42a18` | `20261129-011934Z-56692-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/lib.rs:815` | matched |
| N4 | the re-read sets the coordinator's share only | `cf6660eac4103e88` | `20261129-011939Z-56861-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/lib.rs:780` | matched |
| V1 | the door's candidate re-verified at a second clock | `7365db443b55443a` | `20261129-011945Z-57043-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2295` | matched |
| V2 | the door skips the filled-slot check at the decision | `6df66b73ffe7c5c9` | `20261129-011950Z-57219-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2464` | matched |
| V3 | an equal epoch is not refused at the decision | `602a8b3be9e1265a` | `20261129-011955Z-57375-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2595` | matched |
| V3b | the decision's epoch check removed | `830f8e455e988d6d` | `20261129-011959Z-57577-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2499` | matched |
| V4 | an identical install is not answered already current | `2a00bea80ae653e7` | `20261129-012004Z-57751-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2631` | matched |
| V5 | already current answered to a submitter the set does not name | `b578eba953cbbf24` | `20261129-012009Z-57908-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2672` | matched |
| V6 | a detached slot not refused before the decision | `8668a9bfa7ea137a` | `20261129-012014Z-58097-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2703` | matched |
| V7 | a detached slot not refused at the decision | `a46fa9f29f6bf2df` | `20261129-012019Z-58327-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2723` | matched |
| V8 | an unnamed submitter not refused at the decision | `8235e80b6d0fe612` | `20261129-012024Z-58512-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2343` | matched |
| V9 | a refusal's close reason names its step | `cba3acd1513c8abf` | `20261129-012029Z-58693-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:627` | matched |
| V10a | a refused connection's permit is leaked | `b983c9371e512d52` | `20261129-012034Z-58861-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:740` | matched |
| V10b | the request read awaited with no deadline | `2f2e3a011813c695` | `20261129-012055Z-59196-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:811` | matched |
| V11 | a connection that never opens a stream is counted Malformed, not Unread | `37ebf575a2d454c3` | `20261129-012116Z-59516-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:788` | matched |
| V12 | the empty-slot check before the detached check | `122e002d59aa828e` | `20261129-012122Z-59740-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2743` | matched |
| S25 | step 7 refuses an equal epoch again (`<=`), so a racing identical offer is refused as early | `a86d825563cf41e7` | `20261129-012127Z-59916-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2970` | matched |
| S26 | the intake's still-due read ignores the slot's live connections | `8b85f0ab9f0e84f8` | `20261129-012132Z-60095-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2994` | matched |
| S27 | the read deadline runs from the handler's first poll, not from the accept | `7f9b16e973d344a4` | `20261129-012138Z-60260-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/door.rs:641` | matched |
| S28 | the door binds after the coordinator's endpoint is spawned | `2fc5a24f97d06c94` | `20261129-012144Z-60440-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/lib.rs:902` | matched |
| S29 | the signal listeners are registered after the relay spawns | `e7f644304a462337` | `20261129-012150Z-60629-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/lib.rs:902` | matched |
| S30 | an answer not delivered within its deadline is not closed as the refusal | `79675359476d9c9e` | `20261129-012155Z-60821-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:1405` | matched |
| S31 | the door's endpoint keeps the library's default QUIC limits | `b9142d17aefbd723` | `20261129-012204Z-61040-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2399` | matched |
| S32 | the door's endpoint keeps the port mapper on | `331c9600d8148fdd` | `20261129-012209Z-61201-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2416` | matched |
| S33 | a failed handshake keeps its source charged | `a6e6c23aaf010c12` | `20261129-012213Z-61359-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2523` | matched |
| S33h | a handshake the hook refuses keeps its source charged (S33's patch) | `a6e6c23aaf010c12` | `20261129-012224Z-61579-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2523` | matched |
| S34 | a rebind drops its predecessor without closing it | `ba965aa8e261dc47` | `20261129-012233Z-61831-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2517` | matched |
| S35 | a closed connection removes its source's whole count | `5f4e5cb3eb8eff35` | `20261129-012243Z-62074-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2833` | matched |
| S36 | the read deadline covers only the stream's arrival | `184e332643134a0a` | `20261129-012248Z-62249-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/door.rs:868` | matched |
| S37 | the read is not stopped at the cap plus one byte | `b67228cdf5a8c9fc` | `20261129-012255Z-62451-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/door.rs:888` | matched |
| S38 | a refused connection's permit is leaked (V10a's patch, against the door's unit test) | `b983c9371e512d52` | `20261129-012302Z-62641-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/door.rs:951` | matched |
| S39 | the shutdown returns without aborting and joining its handlers | `42f061131ea91c9b` | `20261129-012309Z-62838-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:1483` | matched |
| S40 | the journal's allow-list drops `door_per_source_live_conns` | `a9d2f12c1c1f21bd` | `20261129-012315Z-62998-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/logging.rs:377` | matched |
| S41 | the door serves right after its bind, before the relay and the coordinator are up | `4b2f62af6c343e04` | `20261129-012321Z-63187-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/lib.rs:907` | matched |
| S45a | `Config::load` no longer refuses a door bind at port 0 | `aacab090f1f12c7c` | `20261129-012327Z-63368-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/config.rs:643` | matched |
| S45b | the hosted start no longer refuses a door bind at port 0 | `bb415cc4633a4372` | `20261129-012332Z-63554-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/config.rs:652` | matched |
| S46 | the held stream drops before a refusal closes the connection | `fc2d082424e4e711` | `20261129-012338Z-63726-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/door.rs:937` | matched |
| control-mesh | control: the unspliced head, a union of the package's pinned tests | — | `20261129-012344Z-63910-000000` | VIOLATED | 1/1/0 | — | matched |
| T1 | `check_unix` no longer refuses a key file owned by another user | `340e642e70de33f6` | `20261129-012412Z-64433-000000` | MET | 1/0/1 | `crates/proxenos-mesh/src/keyfile.rs:655` | matched |

## Quiet class (the timing rows): `tables/table-quiet.json`

| row | what the splice breaks | patch sha256 (16) | run id | verdict | run/passed/failed | first issue | predicted |
|---|---|---|---|---|---|---|---|
| control-ipc-quiet | control: the unspliced head, a union of the package's pinned tests | — | `20261129-012419Z-64713-000000` | VIOLATED | 3/3/0 | — | matched |
| S4-quiet | `SourceSlot::drop` does not decrement the source's count | `da8526e6f9546453` | `20261129-012424Z-64970-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2517` | matched |
| S4b-quiet | the share is released when the application's handle drops, not on the connection's close | `edcbd07510647303` | `20261129-012434Z-65292-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2517` | matched |
| control-agora-quiet | control: the unspliced head, a union of the package's pinned tests | — | `20261129-012444Z-65616-000000` | VIOLATED | 5/5/0 | — | matched |
| S15-quiet | the answer's write and shutdown awaited with no deadline | `654923621e759b8b` | `20261129-012455Z-65946-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:1396` | matched |
| V10b-quiet | the request read awaited with no deadline | `2f2e3a011813c695` | `20261129-012511Z-66322-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:811` | matched |
| S42 | `door::bind` starts serving at once | `56737af14d9adcb5` | `20261129-012533Z-66759-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:1027` | matched |
| S43 | `door::bind` keeps an extra handle on its endpoint, so a dropped unserved door keeps its address | `49a8b23619dd4fe2` | `20261129-012539Z-67047-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:1077` | matched |
| S44 | the door's QUIC receive windows are 0 | `c63e9b8f6e875cde` | `20261129-012550Z-67447-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:1118` | matched |
| X1 | a handshake the deadline ends keeps its source's share | `cc76b1e8ff0a89e6` | `20261129-012608Z-67862-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2523` | matched |
| X2 | the test's handshake deadline is the production 30 s | `e3d77fea1436bedb` | `20261129-012619Z-68170-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2517` | matched |

## Re-run at 51fae5b4 (quiet class): `tables/table-quiet-51fae5b4.json`

51fae5b4cd1515487c05954a361acf9c3b197151, the fix of #867's second delta review, changes the test X1 and X2
pin: it cuts the stalled dialer's path once its handshake starts, then reads the counts after the deadline. X1
and X2 were run again at it, with the quiet control that selects that test, by the same procedure but for the
restore (each splice restored from a backup checked against the head's blob). Their patches are the ones above,
unchanged; `git apply --check -v` reported no offset. The predictions were frozen before the run;
`predictions/predictions-quiet-51fae5b4.json`, beside the table, holds them in the tree's form, written after
the run from the frozen text. The checker (`proof_table_check.py` v6.3), run on that pair without an index,
prints `TOTAL rows=3 ok=3 DIFF=0 skipped-checks=4 splice-rows-caught=2 of 2`
(`tables/check-quiet-51fae5b4.txt`). No run carries a leak mark. The rows at a8efbe2e above stay as run.

| row | what the splice breaks | patch sha256 (16) | run id | verdict | run/passed/failed | first issue | predicted |
|---|---|---|---|---|---|---|---|
| control-ipc-quiet | control: the unspliced head, a union of the package's pinned tests | — | `20261129-075249Z-48801-000000` | VIOLATED | 3/3/0 | — | matched |
| X1 | a handshake the deadline ends keeps its source's share | `cc76b1e8ff0a89e6` | `20261129-075211Z-40679-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2523` | matched |
| X2 | the test's handshake deadline is the production 30 s | `e3d77fea1436bedb` | `20261129-075238Z-43659-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2517` | matched |

## Re-run at e33910e4 (shared and quiet classes): `tables/table-shared-e33910e4.json`, `tables/table-quiet-e33910e4.json`

e33910e411288d3b5aed91ff23dcb9af8bc15c6f is #867's last code commit after its second outside round
(3ca9bcf6, 7b761322, d7ca891b, 5709867d, e33910e4). Those commits move the code under 14 of the patches above,
which `git apply --check` refused at e33910e4: S15, S23, S26, S27, S29, S30, S36, S37, S39, S44, S46, V9,
V10a and V10b. Each was cut again at e33910e4 as the same mutation and replaces its file in `splices/`. S30 is
cut as it first was, the undelivered branch deleted, which the door's linger left closing with the refusal
code, so only the answer-deadline test as e33910e4 has it catches it; a code-0 close of that answer is the new
S30b. The batch adds 14 patches: K1, K2a, K3, K3o, K5, K8b, K11d, K11t, KT1, KT2, KT3a and KT3b for the pins
3ca9bcf6 and 7b761322 add, L1 for e33910e4's (the answer linger read as a fixed 2 s), and S30b. Every row
whose patch changed was run again, with S35 (its test tightened at 3ca9bcf6) and X1 and X2 with their quiet
control, by the same procedure, each splice restored from a backup checked against the head's blob. The other
patches above apply at e33910e4 with a line offset only, and the tests they pin did not change; their rows at
a8efbe2e stand. The predictions and index were frozen before the run
(`predictions/predictions-shared-e33910e4.json`, `predictions/predictions-quiet-e33910e4.json`,
`predictions/index-shared-e33910e4.json`, `predictions/index-quiet-e33910e4.json`). The checker
(`proof_table_check.py` v6.3) prints `TOTAL rows=30 ok=30 DIFF=0 skipped-checks=3 splice-rows-caught=28 of 28`
for the shared table and `TOTAL rows=10 ok=10 DIFF=0 skipped-checks=3 splice-rows-caught=8 of 8` for the quiet
(`tables/check-shared-e33910e4.txt`, `tables/check-quiet-e33910e4.txt`). No run carries a leak mark.

| row | what the splice breaks | patch sha256 (16) | run id | verdict | run/passed/failed | first issue | predicted |
|---|---|---|---|---|---|---|---|
| control-ipc | control: the unspliced head, a union of the package's pinned tests | — | `20261129-235627Z-5966-000000` | VIOLATED | 15/15/0 | — | matched |
| control-agora | control: the unspliced head, a union of the package's pinned tests | — | `20261129-235651Z-7219-000000` | VIOLATED | 50/50/0 | — | matched |
| S15 | the answer's write and shutdown awaited with no deadline | `703fde4219990d3e` | `20261129-235721Z-8021-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:1402` | matched |
| S23 | the reclaim mark refuses while the slot has no live connection, whether or not it is still due | `53db34e1a2884be2` | `20261129-235743Z-8747-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:3076` | matched |
| S26 | the intake's still-due read ignores the slot's live connections | `c9ec80c526654ded` | `20261129-235749Z-8938-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:3076` | matched |
| S27 | the read deadline runs from the handler's first poll, not from the accept | `a3e36be8f2248bce` | `20261129-235755Z-9106-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/door.rs:722` | matched |
| S29 | the signal listeners are registered after the relay spawns | `29ecbff7350c40a9` | `20261129-235802Z-9388-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/lib.rs:910` | matched |
| S30 | an answer not delivered within its deadline falls into the linger | `49d9959acb7b2e2b` | `20261129-235809Z-9702-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:1402` | matched |
| S30b | an answer not delivered within its deadline closes with code 0 | `726d31438eec41de` | `20261129-235831Z-10182-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:1413` | matched |
| S35 | a closed connection removes its source's whole count | `5f4e5cb3eb8eff35` | `20261129-235838Z-10534-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2843` | matched |
| S36 | the read deadline covers only the stream's arrival | `c571bbf4accee6b6` | `20261129-235844Z-10725-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/door.rs:949` | matched |
| S37 | the read is not stopped at the cap plus one byte | `4e5587047549f1a3` | `20261129-235853Z-10948-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/door.rs:969` | matched |
| S38 | a refused connection's permit is leaked (V10a's patch, against the door's unit test) | `34ddfdebef3423af` | `20261129-235900Z-11323-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/door.rs:1033` | matched |
| S39 | the shutdown returns without aborting and joining its handlers | `62bc9aca02fca717` | `20261129-235908Z-11531-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:1493` | matched |
| S46 | the held stream drops before a refusal closes the connection | `73bd4a3fef82f3e9` | `20261129-235916Z-11729-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/door.rs:1014` | matched |
| V9 | a refusal's close reason names its step | `c894b10cfc3a2ddb` | `20261129-235923Z-12036-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:627` | matched |
| V10a | a refused connection's permit is leaked | `34ddfdebef3423af` | `20261129-235930Z-12339-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:740` | matched |
| V10b | the request read awaited with no deadline | `59296e461b264454` | `20261129-235952Z-12947-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:811` | matched |
| K1 | after an answer's linger the door closes with code 0 | `458e2ae6bc7bc806` | `20261130-000015Z-13410-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:1550` | matched |
| K3 | the drop guard closes nothing | `9ca236be4d53b42c` | `20261130-000024Z-13699-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:1503` | matched |
| K3m | the drop guard closes nothing (K3's patch, against the mid-read unit test) | `9ca236be4d53b42c` | `20261130-000031Z-13903-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/door.rs:1088` | matched |
| K3o | the drop guard is declared before the held stream, so the stream drops first | `2f5b2c0512ba9955` | `20261130-000037Z-14100-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/door.rs:1091` | matched |
| KT3a | a refusal closes before it is counted | `b595ebd4ffa325e8` | `20261130-000044Z-14565-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/door.rs:1056` | matched |
| K11d | the door's read limit is the request cap plus one, unsaturated | `14a76d59f1edd3be` | `20261130-000051Z-14998-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/door.rs:491` | matched |
| K11t | the door endpoint's stream window is the request cap plus one, unsaturated | `8768a64aec95b037` | `20261130-000058Z-15245-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:703` | matched |
| K5 | the reclaim mark is read in two holds of the slot, not one | `8c01b6e4ec265528` | `20261130-000104Z-15448-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:3014` | matched |
| KT2 | a refused attempt is not counted | `58bc1c9b129b5683` | `20261130-000112Z-15755-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2851` | matched |
| K2a | the drop guard is built inside the handler, so an abort before its first poll closes with code 0 | `8e409bef812c0c85` | `20261130-000118Z-16025-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/door.rs:1119` | matched |
| K8b | a failed coordinator bind leaves the relay serving | `aa7944aeb521fe58` | `20261130-000126Z-16225-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/lib.rs:945` | matched |
| L1 | the answer linger is a fixed 2 s, not the configured one | `657c72122f2a7939` | `20261130-000134Z-16452-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:1604` | matched |

The quiet class:

| row | what the splice breaks | patch sha256 (16) | run id | verdict | run/passed/failed | first issue | predicted |
|---|---|---|---|---|---|---|---|
| control-ipc-quiet | control: the unspliced head, a union of the package's pinned tests | — | `20261130-000143Z-16943-000000` | VIOLATED | 3/3/0 | — | matched |
| control-agora-quiet | control: the unspliced head, a union of the package's pinned tests | — | `20261130-000150Z-17335-000000` | VIOLATED | 6/6/0 | — | matched |
| S15-quiet | the answer's write and shutdown awaited with no deadline | `703fde4219990d3e` | `20261130-000200Z-17771-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:1402` | matched |
| V10b-quiet | the request read awaited with no deadline | `59296e461b264454` | `20261130-000223Z-18514-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:811` | matched |
| S44 | the door's QUIC receive windows are 0 | `0386b02aa4bca5fc` | `20261130-000245Z-19366-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:1114` | matched |
| X1 | a handshake the deadline ends keeps its source's share | `cc76b1e8ff0a89e6` | `20261130-000305Z-20015-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2523` | matched |
| X2 | the test's handshake deadline is the production 30 s | `e3d77fea1436bedb` | `20261130-000316Z-20369-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2517` | matched |
| KT3b | the read loses its last byte | `28168625497135b0` | `20261130-000328Z-20800-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:1114` | matched |
| K5-quiet | the reclaim mark is read in two holds of the slot, not one | `8c01b6e4ec265528` | `20261130-000337Z-21202-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:3014` | matched |
| KT1 | a taken source slot is dropped at once | `b1efca5fd01716a5` | `20261130-000344Z-21511-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2755` | matched |

## Re-run at 0a7a09ce (shared and quiet classes): `tables/table-shared-0a7a09ce.json`, `tables/table-quiet-0a7a09ce.json`

0a7a09ce46ed623c3f41ad5c437e338d9e816d6b is #867's last code commit after its third outside round: 092a7c53
closes the door's endpoint when `serve` returns, computes the read deadline as the time left since the accept,
and tightens the shutdown, request-cap and handshake-deadline tests; 0a7a09ce changes comments only. Those
commits move the code under 9 of the patches above, which `git apply --check` refused at 0a7a09ce: K2a, K3o,
K8b, S15, S27, S36, S39, V10b and X2. Each was cut again at 0a7a09ce as the same mutation and replaces its file
in `splices/`; K2a, K3o, K8b, S15 and S39 change byte-identical lines, and S27, S36, V10b and X2 change
092a7c53's new lines the same way. K3, K11d, X1 and KT1, whose tests 092a7c53 changed, apply with a line offset
only and are re-lined, their changed lines identical. The batch adds 3 patches for 092a7c53's pins: LC (the
endpoint close removed), LD (the deadline summed again) and LW (the read's limit wrapping). LD's sum is a
checked add: the plain `+` that 092a7c53 removed panics inside the timer library's own source, outside the
repository, so the checked add overflows on the same sum and panics at the door's line. Every row whose patch
changed was run again, with K3m (K3's patch) and every row whose test changed, by the same procedure, each
splice restored from a backup checked against the head's blob. The other patches above apply at 0a7a09ce with
a line offset only, and the tests they pin did not change; their rows stand. That 092a7c53's two code changes
reach none of those rows is a reading, not a run: the only test that reads a client's close after `serve`
returns is the shutdown test, which is re-run here, and the time-left deadline equals the accept-plus-deadline
instant for every bound a recorded test sets, differing only where that sum overflows. Two rows fail by a
changed mechanism: with the endpoint now closed by `serve`, the submitter of K3 (the drop guard closes nothing)
and of S39 (the handlers are not aborted) sees the endpoint's close, code 0, and the test fails at its
refusal-code compare, not, for S39, at the permit check. The predictions and index were frozen before the run
(`predictions/predictions-shared-0a7a09ce.json`, `predictions/predictions-quiet-0a7a09ce.json`,
`predictions/index-shared-0a7a09ce.json`, `predictions/index-quiet-0a7a09ce.json`). The checker
(`proof_table_check.py` v6.3) prints `TOTAL rows=16 ok=16 DIFF=0 skipped-checks=3 splice-rows-caught=14 of 14`
for the shared table and `TOTAL rows=7 ok=7 DIFF=0 skipped-checks=3 splice-rows-caught=5 of 5` for the quiet
(`tables/check-shared-0a7a09ce.txt`, `tables/check-quiet-0a7a09ce.txt`). No run carries a leak mark.

| row | what the splice breaks | patch sha256 (16) | run id | verdict | run/passed/failed | first issue | predicted |
|---|---|---|---|---|---|---|---|
| control-ipc | control: the unspliced head, a union of the package's pinned tests | — | `20261130-075513Z-13956-000000` | VIOLATED | 15/15/0 | — | matched |
| control-agora | control: the unspliced head, a union of the package's pinned tests | — | `20261130-075540Z-14554-000000` | VIOLATED | 51/51/0 | — | matched |
| K2a | the drop guard is built inside the handler, so an abort before its first poll closes with code 0 | `034c33f26441e569` | `20261130-075611Z-15195-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/door.rs:1137` | matched |
| K3o | the drop guard is declared before the held stream, so the stream drops first | `679779ad7ea41b52` | `20261130-075619Z-15551-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/door.rs:1109` | matched |
| K8b | a failed coordinator bind leaves the relay serving | `a45bbc7f60b3f47a` | `20261130-075627Z-15785-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/lib.rs:948` | matched |
| S15 | the answer's write and shutdown awaited with no deadline | `0a93513d5cce4a86` | `20261130-075635Z-16032-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:1402` | matched |
| S27 | the read deadline runs from the handler's first poll, not from the accept | `2fc4f32d45df2c2b` | `20261130-075658Z-16676-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/door.rs:740` | matched |
| S36 | the read deadline covers only the stream's arrival | `591bf081c8a47d52` | `20261130-075705Z-16986-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/door.rs:967` | matched |
| V10b | the request read awaited with no deadline | `4336f0594dd8001d` | `20261130-075714Z-17587-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:811` | matched |
| K11d | the door's read limit is the request cap plus one, unsaturated | `129e005f0d2c9ace` | `20261130-075737Z-24758-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/door.rs:506` | matched |
| K3 | the drop guard closes nothing | `c9a293b774b8a8aa` | `20261130-075744Z-25005-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:1512` | matched |
| K3m | the drop guard closes nothing (K3's patch, against the mid-read unit test) | `c9a293b774b8a8aa` | `20261130-075752Z-25359-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/door.rs:1106` | matched |
| S39 | the shutdown returns without aborting and joining its handlers | `627f2afe2a323746` | `20261130-075759Z-25651-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:1512` | matched |
| LC | `serve` returns without closing the door's endpoint | `5336265a418633d4` | `20261130-075807Z-27677-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:1503` | matched |
| LD | the read deadline is the accept's instant plus the deadline again, which overflows at `Duration::MAX` | `523d0993c16bb14e` | `20261130-075816Z-31485-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/door.rs:497` | matched |
| LW | the read's limit, the request cap plus one, wraps to zero at `usize::MAX` | `c495a0f5aebfdec3` | `20261130-075825Z-33093-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/door.rs:1162` | matched |

The quiet class:

| row | what the splice breaks | patch sha256 (16) | run id | verdict | run/passed/failed | first issue | predicted |
|---|---|---|---|---|---|---|---|
| control-ipc-quiet | control: the unspliced head, a union of the package's pinned tests | — | `20261130-075836Z-33455-000000` | VIOLATED | 3/3/0 | — | matched |
| control-agora-quiet | control: the unspliced head, a union of the package's pinned tests | — | `20261130-075840Z-33703-000000` | VIOLATED | 6/6/0 | — | matched |
| S15-quiet | the answer's write and shutdown awaited with no deadline | `0a93513d5cce4a86` | `20261130-075851Z-34065-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:1402` | matched |
| V10b-quiet | the request read awaited with no deadline | `4336f0594dd8001d` | `20261130-075914Z-34924-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:811` | matched |
| X1 | a handshake the deadline ends keeps its source's share | `db720dac53d53e40` | `20261130-075938Z-37330-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2527` | matched |
| X2 | the test's handshake deadline is the production 30 s | `82fdc16e48268246` | `20261130-075952Z-37824-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2521` | matched |
| KT1 | a taken source slot is dropped at once | `735486ff4423425f` | `20261130-080005Z-38282-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2762` | matched |

## Re-run at 65246aa3 (shared and quiet classes): `tables/table-shared-65246aa3.json`, `tables/table-quiet-65246aa3.json`

65246aa387f0ac2e1c90eeca1294f4cd3ae7be7c is the commit this batch ran at, after #867's fourth outside round (b6a0cd95,
and 9a792b32 in comments only), its second security review (e3d92617) with the two local review rounds over it
(8432b5ac, 5a0f21f0), and its fifth outside round (dfce96db) with the local round over it (b2681639); its
sixth to eighth outside rounds (a382d2cd, 0374fd2f, 65246aa3) change comments and docs only. b6a0cd95 bounds
the door's read at one instant from the accept, with no read deadline where that sum overflows; e3d92617
bounds `serve`'s wait for its endpoint's close (`close_within`), stops both run loops on SIGTERM, and gives
the door's endpoint 8 NAT-traversal addresses; 8432b5ac gives SIGINT a listener of its own in both loops,
registers `run`'s signals before its relay spawns, and does not shut an ended relay down again; dfce96db polls
the relay-ended arm first in each loop's `biased;` select, and b2681639 pins that order. Those five commits
also add or tighten tests. Those commits move the code under 10 of the patches above, which `git apply
--check` refused at 65246aa3: K2a, K3o, LC, LD, S15, S27, S29, S36, V10b and X2. Each was cut again at
65246aa3 as the same mutation and replaces its file in `splices/`; K2a, K3o, S15, S29 and X2 change
byte-identical lines, and LC, LD, S27, S36 and V10b change the new lines the same way. LC also marks
`close_within` and `ENDPOINT_CLOSE_BOUND` `#[allow(dead_code)]`; LD is an `expect` on the checked sum in place
of its overflow arm. K11d, KT1, LW, S28, S41 and X1, whose tests changed, and KT3b, whose patch runs here as
KT3u against the `usize::MAX` cap test, apply with a line offset only and are re-lined, their changed lines
identical; KT3b's own row, whose test did not change, stands.

The batch adds 30 patches and 34 rows: NZ, NF and KT3u for b6a0cd95's new and tightened door tests, and NR
(quiet) for its tightened sampling test; CW, TMr, TMh, NT8, ST1, ST2, ST4 and ST7 for e3d92617's pins; SGr,
CIr-t, CIr-s, CIh-t, CIh-s, DC, RO, OKr and OKh for 8432b5ac's; Te (quiet), R10b, R11a, R12 and R12-quiet for
dfce96db's; EAr, EAh, ETr, ETh, EBr and EBh for b2681639's; and LP and R12s (quiet), added before the run so
that each assert dfce96db added to the linger test has a splice of its own. Every row whose patch changed or
whose test changed was run again, with every new row and the controls, by the same procedure, each splice
restored from a backup checked against the head's blob. The other
patches above apply at 65246aa3 cleanly or with a line offset only, and the tests they pin did not change;
their rows stand. The code under six of those rows moved (K8b, N2, N4, S10, S11 and S45b, on
`crates/proxenos-agora/src/lib.rs`'s signal and stop code), and T1's file changed in an error text; they were
not run again. The predictions and index were frozen before the run
(`predictions/predictions-shared-65246aa3.json`, `predictions/predictions-quiet-65246aa3.json`,
`predictions/index-shared-65246aa3.json`, `predictions/index-quiet-65246aa3.json`). The checker
(`proof_table_check.py` v6.3) prints `TOTAL rows=45 ok=44 DIFF=3 skipped-checks=3 splice-rows-caught=43 of 43`
for the shared table and `TOTAL rows=11 ok=10 DIFF=1 skipped-checks=3 splice-rows-caught=9 of 9` for the quiet
(`tables/check-shared-65246aa3.txt`, `tables/check-quiet-65246aa3.txt`). Its four DIFF lines are a shape
matter, not a mismatch: R12's first issue was not predicted, and one patch serves two rows (CIr's patch, and
CIh's). No run carries a leak mark.

| row | what the splice breaks | patch sha256 (16) | run id | verdict | run/passed/failed | first issue | predicted |
|---|---|---|---|---|---|---|---|
| control-ipc | control: the unspliced head, a union of the package's pinned tests | — | `20261130-233312Z-89630-000000` | VIOLATED | 17/17/0 | — | matched |
| control-agora | control: the unspliced head, a union of the package's pinned tests | — | `20261130-233341Z-90164-000000` | VIOLATED | 61/61/0 | — | matched |
| K2a | the drop guard is built inside the handler, so an abort before its first poll closes with code 0 | `d9bf1e8201707142` | `20261130-233415Z-90694-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/door.rs:1184` | matched |
| K3o | the drop guard is declared before the held stream, so the stream drops first | `fb0a1bcb165a02e3` | `20261130-233423Z-90878-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/door.rs:1156` | matched |
| S27 | the read deadline runs from the handler's first poll, not from the accept | `5f455badbba57980` | `20261130-233430Z-91098-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/door.rs:787` | matched |
| S36 | the read deadline covers only the stream's arrival | `6046ebbefaad40c8` | `20261130-233438Z-91294-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/door.rs:1014` | matched |
| V10b | the request read awaited with no deadline | `fcc224a721eceadb` | `20261130-233446Z-91485-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:811` | matched |
| K11d | the door's read limit is the request cap plus one, unsaturated | `b073cd753bb7ac01` | `20261130-233510Z-91825-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/door.rs:535` | matched |
| LW | the read's limit, the request cap plus one, wraps to zero at `usize::MAX` | `7cf7178a2f3f3454` | `20261130-233518Z-92039-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/door.rs:1212` | matched |
| LD | the read deadline's overflow arm is an `expect` on the sum, which panics at `Duration::MAX` | `8202c43150157a7b` | `20261130-233526Z-92235-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/door.rs:547` | matched |
| NZ | a read deadline past the clock's last instant is a zero deadline | `e9dbc5025024a0d7` | `20261130-233534Z-92433-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/door.rs:1265` | matched |
| NF | a read deadline past the clock's last instant is tokio's `timeout` with the read deadline | `98f9330c2b769500` | `20261130-233542Z-92609-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/door.rs:1265` | matched |
| KT3u | the read loses its last byte (KT3b's patch, against the `usize::MAX` cap test) | `97931ffdb9eb7d96` | `20261130-233550Z-92819-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/door.rs:1213` | matched |
| LC | `serve` returns without closing the door's endpoint | `8087ee51406cb045` | `20261130-233558Z-93018-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:1504` | matched |
| S15 | the answer's write and shutdown awaited with no deadline | `0321ab7900358658` | `20261130-233606Z-93237-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:1402` | matched |
| S29 | `run_hosted`'s SIGHUP and SIGUSR1 listeners are registered after the relay spawns | `77cf678265ad90ef` | `20261130-233630Z-93596-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/lib.rs:990` | matched |
| S28 | the door binds after the coordinator's endpoint is spawned | `e6dba5b915173af7` | `20261130-233638Z-93808-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/lib.rs:990` | matched |
| S41 | the door serves right after its bind, before the relay and the coordinator are up | `fd3404cc04f56185` | `20261130-233646Z-94010-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/lib.rs:995` | matched |
| CW | `close_within` awaits the endpoint's close with no bound | `d92816cdad87622c` | `20261130-233654Z-94203-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/door.rs:1287` | matched |
| TMr | `run`'s SIGTERM arm does not end its loop | `db8f586a0db1c028` | `20261130-233702Z-94416-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/lib.rs:1063` | matched |
| TMh | `run_hosted`'s SIGTERM arm does not end its loop | `e9b8c4c3633e0a2a` | `20261130-233711Z-94631-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/lib.rs:1063` | matched |
| NT8 | the door's endpoint keeps the library's default number of NAT-traversal addresses | `9c806311db1ddf63` | `20261130-233719Z-94841-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:3096` | matched |
| ST1 | `run_hosted`'s stop does not join the door's task | `76f2219031f32610` | `20261130-233725Z-94996-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/lib.rs:1094` | matched |
| ST2 | the handler disarms its drop guard before the answer's write | `e828d6beae87b7f6` | `20261130-233734Z-95221-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:1685` | matched |
| ST4 | a seat's endpoint is built with a source cap of 4, not off | `48725b828dbc5fe5` | `20261130-233743Z-95426-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2650` | matched |
| ST7 | the door's step 7 has no equal-epoch branch | `a652e069ec339796` | `20261130-233749Z-95612-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:3080` | matched |
| SGr | `run`'s three signal listeners are registered after the relay spawns | `ba07209a193c7521` | `20261130-233759Z-95836-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/lib.rs:1031` | matched |
| CIr-t | `run` has no interrupt listener; its loop makes a `ctrl_c()` (against the SIGTERM test) | `576af2d14af82441` | `20261130-233807Z-96031-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/lib.rs:1069` | matched |
| CIr-s | `run` has no interrupt listener; its loop makes a `ctrl_c()` (against the start-up order test) | `576af2d14af82441` | `20261130-233815Z-96233-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/lib.rs:1010` | matched |
| CIh-t | `run_hosted` has no interrupt listener; its loop makes a `ctrl_c()` (against the SIGTERM test) | `462b5866b0c18afa` | `20261130-233823Z-96449-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/lib.rs:1069` | matched |
| CIh-s | `run_hosted` has no interrupt listener; its loop makes a `ctrl_c()` (against the start-up order test) | `462b5866b0c18afa` | `20261130-233831Z-96632-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/lib.rs:963` | matched |
| DC | `serve` awaits its endpoint's close directly, without the bound | `6edecb1a9435f5a6` | `20261130-233839Z-96834-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/door.rs:1309` | matched |
| RO | `run` shuts its relay down before it joins its coordinator | `8ee2212a3e76bc74` | `20261130-233849Z-97046-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/lib.rs:1130` | matched |
| OKr | `run` returns success after its relay ended, not an error | `bfffab0b2f3a75d4` | `20261130-233858Z-97247-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/lib.rs:1213` | matched |
| OKh | `run_hosted` returns success after its relay ended, not an error | `7a11f489c2b900f0` | `20261130-233905Z-97424-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/lib.rs:1213` | matched |
| R10b | the gate's share-0 return comes after the validated check, so a share of 0 asks a Retry | `6127f1a4a0fa5e43` | `20261130-233914Z-97647-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2661` | matched |
| R11a | the door's step 8, the certificate pass, comes before step 7 | `efdc1233896f5d9e` | `20261130-233920Z-97790-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:3080` | matched |
| R12 | the answer linger is deleted, so a delivered answer is closed with the refusal code at once | `8ed5f9e43e71668c` | `20261130-233929Z-98002-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:1672` | first issue not predicted; observed at tests/coord/door.rs:1672 |
| EAr | `run`'s relay-ended arm comes below its interrupt and terminate arms | `5fe233cf799d2483` | `20261130-233938Z-98235-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/lib.rs:1205` | matched |
| EAh | `run_hosted`'s relay-ended arm comes below its interrupt and terminate arms | `d34ad4a338c93cc2` | `20261130-233948Z-98436-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/lib.rs:1205` | matched |
| ETr | `run`'s terminate arm comes above its relay-ended arm | `6d32fcc90030bbff` | `20261130-233956Z-98649-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/lib.rs:1205` | matched |
| ETh | `run_hosted`'s terminate arm comes above its relay-ended arm | `4dc72d64ed5420b9` | `20261130-234005Z-98854-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/lib.rs:1205` | matched |
| EBr | `run`'s select is not `biased;` | `6d000a64015aa68a` | `20261130-234014Z-99075-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/lib.rs:1196` | matched |
| EBh | `run_hosted`'s select is not `biased;` | `3b60c62a02772649` | `20261130-234023Z-99269-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/lib.rs:1196` | matched |
| LP | the permit is freed once the answer is delivered, while the linger holds the connection | `4dd7b95084e16457` | `20261130-234031Z-99484-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:1680` | matched |

The quiet class:

| row | what the splice breaks | patch sha256 (16) | run id | verdict | run/passed/failed | first issue | predicted |
|---|---|---|---|---|---|---|---|
| control-ipc-quiet | control: the unspliced head, a union of the package's pinned tests | — | `20261130-234042Z-99815-000000` | VIOLATED | 3/3/0 | — | matched |
| control-agora-quiet | control: the unspliced head, a union of the package's pinned tests | — | `20261130-234051Z-201-000000` | VIOLATED | 7/7/0 | — | matched |
| V10b-quiet | the request read awaited with no deadline | `fcc224a721eceadb` | `20261130-234103Z-529-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:811` | matched |
| S15-quiet | the answer's write and shutdown awaited with no deadline | `0321ab7900358658` | `20261130-234127Z-1505-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:1402` | matched |
| R12-quiet | the answer linger is deleted, so a delivered answer is closed with the refusal code at once | `8ed5f9e43e71668c` | `20261130-234151Z-2010-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:1672` | first issue not predicted; observed at tests/coord/door.rs:1672 |
| Te | the transport's handshake timeout is a third of the handshake deadline | `edb063c0c5f3951d` | `20261130-234200Z-2365-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2846` | matched |
| X1 | a handshake the deadline ends keeps its source's share | `95bf516b9db40d0d` | `20261130-234208Z-2676-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2556` | matched |
| X2 | the test's handshake deadline is the production 30 s | `0e1eb0476e7fb0c2` | `20261130-234223Z-3054-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2840` | matched |
| KT1 | a taken source slot is dropped at once | `079895969dcbb1e3` | `20261130-234241Z-3453-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2816` | matched |
| NR | a handshake still running after 2 s drops its source's share and finishes with none | `5c49660a2bb21da7` | `20261130-234247Z-3745-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2841` | matched |
| R12s | the answer linger is a fixed 100 ms | `cfe55fbe72c142ba` | `20261130-234256Z-4036-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:1676` | matched |

## Batch D, re-run at 65246aa3 (shared and quiet classes): `tables/table-shared-D-65246aa3.json`, `tables/table-quiet-D-65246aa3.json`

65246aa387f0ac2e1c90eeca1294f4cd3ae7be7c is the commit this batch ran at, as the section above did. The close texts cited 80
runs that were since pruned from the local run store: 65 of the batch at a8efbe2e, 13 of the section at e33910e4
(its two shared controls, S23, S26, S30, S30b, S35, S37, S38, S46, V9, V10a and K1) and T13z's P1 and its
control, which ran at cb97b4cf. S15-quiet's and V10b-quiet's patches as cut at a8efbe2e no longer apply at
65246aa3; the section above ran both, cut again, and the close text cites those runs. 53 of the patches the
other rows name apply at 65246aa3 with a line offset only and are re-lined, their changed lines identical, and
replace their files in `splices/`; N1, N3, P1, S1, S12, S22, S23, S26, S40, S45b and T1 apply cleanly and are
unchanged. P1's patch is `T13z/pairing/P1-swap-retired-rows.patch`.

Every other row was run again, with the controls, by the same procedure, each splice restored from a backup
checked against the head's blob. The predictions and index were frozen before the run
(`predictions/predictions-shared-D-65246aa3.json`, `predictions/predictions-quiet-D-65246aa3.json`,
`predictions/index-shared-D-65246aa3.json`, `predictions/index-quiet-D-65246aa3.json`). The checker
(`proof_table_check.py` v6.3) prints `TOTAL rows=70 ok=70 DIFF=3 skipped-checks=3 splice-rows-caught=65 of 65`
for the shared table and `TOTAL rows=6 ok=6 DIFF=0 skipped-checks=3 splice-rows-caught=4 of 4` for the quiet
(`tables/check-shared-D-65246aa3.txt`, `tables/check-quiet-D-65246aa3.txt`). Its three DIFF lines are a shape
matter, not a mismatch: one patch serves two rows (S1's patch, S33's, and V10a's). No run carries a leak mark.

| row | what the splice breaks | patch sha256 (16) | run id | verdict | run/passed/failed | first issue | predicted |
|---|---|---|---|---|---|---|---|
| control-cert | control: the unspliced head, a union of the package's pinned tests | — | `20261201-015423Z-55195-000000` | VIOLATED | 2/2/0 | — | matched |
| control-ipc | control: the unspliced head, a union of the package's pinned tests | — | `20261201-015439Z-55504-000000` | VIOLATED | 14/14/0 | — | matched |
| control-agora | control: the unspliced head, a union of the package's pinned tests | — | `20261201-015505Z-55858-000000` | VIOLATED | 39/39/0 | — | matched |
| control-mesh | control: the unspliced head, a union of the package's pinned tests | — | `20261201-015551Z-56452-000000` | VIOLATED | 1/1/0 | — | matched |
| control-audit | control: the unspliced head, the package's pinned test | — | `20261201-015607Z-56770-000000` | VIOLATED | 1/1/0 | — | matched |
| S1 | `verify_snapshot_root_signature` returns the payload without the signature check | `21fee176d57cbfcd` | `20261201-015646Z-57442-000000` | MET | 1/0/1 | `crates/proxenos-mesh-cert/tests/format_freeze_table.rs:3454` | matched |
| S1p | `verify_snapshot_root_signature` returns the payload without the signature check | `21fee176d57cbfcd` | `20261201-015654Z-57654-000000` | MET | 1/0/1 | `crates/proxenos-mesh-cert/tests/format_freeze_proptest.rs:1010` | matched |
| S2 | `gate()` never refuses a source over its share | `12ce698dfa73a2df` | `20261201-015703Z-57865-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2564` | matched |
| S3 | an unvalidated source is taken as validated (no QUIC retry) | `adda569c4e89c75b` | `20261201-015709Z-58033-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2587` | matched |
| S4 | `SourceSlot::drop` does not decrement the source's count | `65bbab2836d8a88f` | `20261201-015715Z-58217-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2550` | matched |
| S4b | the share is released when the application's handle drops, not on the connection's close | `6b014a49e2487ceb` | `20261201-015727Z-58477-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2550` | matched |
| S5 | share 0 (off) is read as share 1 | `c6ce9a38d1c13772` | `20261201-015739Z-58706-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2631` | matched |
| S6 | `set_share` stores nothing | `f3aaabefe45d703f` | `20261201-015745Z-58888-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2670` | matched |
| S7 | `BindAddr::Exactly` keeps iroh's default sockets | `fbb302d251878be8` | `20261201-015751Z-59064-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2960` | matched |
| S8 | `source_of` keys an IPv6 source by its full address, not its /64 | `50bd06949841dde2` | `20261201-015757Z-59234-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2981` | matched |
| S9 | a relayed attempt is counted under a fixed address | `ab9b9fa0f261a7cb` | `20261201-015804Z-59411-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:871` | matched |
| S10 | the SIGUSR1 arm also clears every epoch floor | `836c8743f0d0c712` | `20261201-015818Z-59691-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/lib.rs:806` | matched |
| S11 | a failed re-read sets both shares to 0 | `396b28f484bf5e22` | `20261201-015828Z-59919-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/lib.rs:875` | matched |
| S12 | `"OFF"` (any case) parses as off | `023b3ed39804e450` | `20261201-015837Z-60128-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/config.rs:696` | matched |
| S13 | two refusal steps' event names swapped | `d34ddc78a07e45fb` | `20261201-015846Z-60335-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/door.rs:821` | matched |
| S14 | the epoch check moved before the signature check | `eb7a7cfb963b8447` | `20261201-015855Z-60542-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2411` | matched |
| S24 | a payload that does not decode is counted a signature refusal | `33ec03ac0898db2a` | `20261201-015903Z-60736-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2437` | matched |
| S16 | `door_offer` ignores the reclaim mark | `ba55989f6f20ad2c` | `20261201-015913Z-60950-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2804` | matched |
| S16p | the publish path's early check ignores the reclaim mark | `1e7e00efffc8857e` | `20261201-015921Z-61169-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2852` | matched |
| S17 | the refusal's event detail is the step's `{:?}` | `63d3f01f04dadada` | `20261201-015930Z-61357-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:1215` | matched |
| S17b | `door_already_current` not emitted | `12bf39ddf23870f3` | `20261201-015939Z-61586-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:1215` | matched |
| S17c | the refusal's event names the source address | `015f447ceeedc964` | `20261201-015948Z-61805-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:1204` | matched |
| S18 | `door::bind` binds with the cap off | `d008d2ffe8e94567` | `20261201-015957Z-62004-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:1258` | matched |
| S19 | the door-key-equals-coordinator-key check removed | `be18053e61c2c5f5` | `20261201-020006Z-62232-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:997` | matched |
| S20 | the sweep evicts every endpoint, member or not | `3c46472f53525466` | `20261201-020016Z-62433-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:1760` | matched |
| S21 | the rollback line logged under another name | `72721f6cebe8b01d` | `20261201-020028Z-62687-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2555` | matched |
| S21b | the rollback line logged without `source=door` | `218b69db13a197ef` | `20261201-020037Z-62895-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2556` | matched |
| S22 | the door's table present by default | `a223e9e0f5ae4a65` | `20261201-020046Z-63099-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/config.rs:664` | matched |
| N1 | the door's absent default is off, not 4 | `c9320012b113e4cf` | `20261201-020055Z-63347-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/config.rs:716` | matched |
| N2 | `run_hosted` gives the door the coordinator's count | `0048ca313a7e3f65` | `20261201-020104Z-63549-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/lib.rs:939` | matched |
| N3 | `BoxCaps::from_config` reads the coordinator's key into the door's count | `43e7b5060fc42a18` | `20261201-020113Z-63766-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/lib.rs:895` | matched |
| N4 | the re-read sets the coordinator's share only | `268c0c95c9be7569` | `20261201-020122Z-64035-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/lib.rs:860` | matched |
| V1 | the door's candidate re-verified at a second clock | `a8047d8c71599df3` | `20261201-020131Z-64253-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2302` | matched |
| V2 | the door skips the filled-slot check at the decision | `6c8503570c933942` | `20261201-020140Z-64489-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2471` | matched |
| V3 | an equal epoch is not refused at the decision | `6130ec14f2ebcef0` | `20261201-020149Z-64693-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2602` | matched |
| V3b | the decision's epoch check removed | `09cbcc62815c21d1` | `20261201-020158Z-64897-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2506` | matched |
| V4 | an identical install is not answered already current | `ca933beccba0fd72` | `20261201-020207Z-65101-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2638` | matched |
| V5 | already current answered to a submitter the set does not name | `1bdf3d3b8ee2402b` | `20261201-020216Z-65319-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2679` | matched |
| V6 | a detached slot not refused before the decision | `e5bdb728d4eddd34` | `20261201-020225Z-65537-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2710` | matched |
| V7 | a detached slot not refused at the decision | `4a403dc356ce3d6e` | `20261201-020234Z-65746-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2730` | matched |
| V8 | an unnamed submitter not refused at the decision | `c3d38da2d5740890` | `20261201-020243Z-65947-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2350` | matched |
| V11 | a connection that never opens a stream is counted Malformed, not Unread | `28f70545dff5da31` | `20261201-020252Z-66151-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:788` | matched |
| V12 | the empty-slot check before the detached check | `3f582d3fdc62ffd9` | `20261201-020301Z-66358-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:2750` | matched |
| S25 | step 7 refuses an equal epoch again (`<=`), so a racing identical offer is refused as early | `ae2b20eaa7031908` | `20261201-020311Z-66578-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:3048` | matched |
| S31 | the door's endpoint keeps the library's default QUIC limits | `f42a93e4db06f2c1` | `20261201-020320Z-66771-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2408` | matched |
| S32 | the door's endpoint keeps the port mapper on | `52da1060209e6b3a` | `20261201-020327Z-66976-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2425` | matched |
| S33 | a failed handshake keeps its source charged | `1d290ab5d97827a7` | `20261201-020335Z-67161-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2556` | matched |
| S33h | a handshake the hook refuses keeps its source charged (S33's patch) | `1d290ab5d97827a7` | `20261201-020348Z-67420-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2556` | matched |
| S34 | a rebind drops its predecessor without closing it | `48bdb875a9ecc99c` | `20261201-020400Z-67649-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2550` | matched |
| S40 | the journal's allow-list drops `door_per_source_live_conns` | `a9d2f12c1c1f21bd` | `20261201-020413Z-67878-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/logging.rs:377` | matched |
| S45a | `Config::load` no longer refuses a door bind at port 0 | `1b4b5e57d512b2b1` | `20261201-020424Z-68102-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/config.rs:645` | matched |
| S45b | the hosted start no longer refuses a door bind at port 0 | `bb415cc4633a4372` | `20261201-020433Z-68322-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/config.rs:654` | matched |
| T1 | `check_unix` no longer refuses a key file owned by another user | `340e642e70de33f6` | `20261201-020443Z-68538-000000` | MET | 1/0/1 | `crates/proxenos-mesh/src/keyfile.rs:655` | matched |
| S23 | the reclaim mark refuses while the slot has no live connection, whether or not it is still due | `53db34e1a2884be2` | `20261201-020456Z-68806-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:3107` | matched |
| S26 | the intake's still-due read ignores the slot's live connections | `c9ec80c526654ded` | `20261201-020507Z-69037-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:3107` | matched |
| S30 | an answer not delivered within its deadline falls into the linger | `54d6df77234c4cdd` | `20261201-020516Z-69259-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:1402` | matched |
| S30b | an answer not delivered within its deadline closes with code 0 | `9391c94a0c837791` | `20261201-020541Z-69636-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:1413` | matched |
| S35 | a closed connection removes its source's whole count | `c0aa6d4c08ad7451` | `20261201-020552Z-69867-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2925` | matched |
| S37 | the read is not stopped at the cap plus one byte | `cc812124f37935cb` | `20261201-020600Z-70074-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/door.rs:1034` | matched |
| S38 | a refused connection's permit is leaked (V10a's patch, against the door's unit test) | `f695e4e87561189c` | `20261201-020613Z-70313-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/door.rs:1098` | matched |
| S46 | the held stream drops before a refusal closes the connection | `e0589331f1018548` | `20261201-020624Z-70554-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/door.rs:1079` | matched |
| V9 | a refusal's close reason names its step | `545cf6fc33eb1954` | `20261201-020634Z-70785-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:627` | matched |
| V10a | a refused connection's permit is leaked | `f695e4e87561189c` | `20261201-020645Z-71017-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:740` | matched |
| K1 | after an answer's linger the door closes with code 0 | `d8e0fe8021c15961` | `20261201-020711Z-71389-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:1560` | matched |
| P1 | the two `RETIRED_TYPES` rows swapped | `300e6c396d5103ca` | `20261201-020723Z-71642-000000` | MET | 1/0/1 | `crates/proxenos-audit/src/lib.rs:2333` | matched |

The quiet class:

| row | what the splice breaks | patch sha256 (16) | run id | verdict | run/passed/failed | first issue | predicted |
|---|---|---|---|---|---|---|---|
| control-ipc-quiet | control: the unspliced head, a union of the package's pinned tests | — | `20261201-020727Z-71874-000000` | VIOLATED | 2/2/0 | — | matched |
| control-agora-quiet | control: the unspliced head, a union of the package's pinned tests | — | `20261201-020734Z-72175-000000` | VIOLATED | 2/2/0 | — | matched |
| S4-quiet | `SourceSlot::drop` does not decrement the source's count | `65bbab2836d8a88f` | `20261201-020747Z-72502-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2550` | matched |
| S4b-quiet | the share is released when the application's handle drops, not on the connection's close | `6b014a49e2487ceb` | `20261201-020800Z-72833-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2550` | matched |
| S42 | `door::bind` starts serving at once | `9e85ab2298d3ffd5` | `20261201-020813Z-73184-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:1027` | matched |
| S43 | `door::bind` keeps an extra handle on its endpoint, so a dropped unserved door keeps its address | `16c42df0251c8e51` | `20261201-020825Z-73536-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:1077` | matched |

## Batch E, re-run at 65246aa3 (shared and quiet classes): `tables/table-shared-E-65246aa3.json`, `tables/table-quiet-E-65246aa3.json`

65246aa387f0ac2e1c90eeca1294f4cd3ae7be7c is the commit this batch ran at, as the two sections above did. It runs again the rows
the close text still cited at an older head: K8b, K3, K3m and S39 from the section at 0a7a09ce, and KT3a, L1,
K11t, KT2, K5, KT3b, S44 and K5-quiet from the section at e33910e4. 8 of the patches they name (K3, K8b, K11t,
KT2, KT3a, L1, S39 and S44) apply at 65246aa3 with a line offset only and are re-lined, their changed lines
identical, and replace their files in `splices/`; KT3b's was re-lined in the first section at 65246aa3, and
K5's applies cleanly; both are unchanged.

Every row was run again, with the controls, by the same procedure, each splice restored from a backup checked
against the head's blob. The predictions and index were frozen before the run
(`predictions/predictions-shared-E-65246aa3.json`, `predictions/predictions-quiet-E-65246aa3.json`,
`predictions/index-shared-E-65246aa3.json`, `predictions/index-quiet-E-65246aa3.json`). The checker
(`proof_table_check.py` v6.3) prints `TOTAL rows=11 ok=11 DIFF=1 skipped-checks=3 splice-rows-caught=9 of 9`
for the shared table and `TOTAL rows=4 ok=4 DIFF=0 skipped-checks=3 splice-rows-caught=3 of 3` for the quiet
(`tables/check-shared-E-65246aa3.txt`, `tables/check-quiet-E-65246aa3.txt`). Its DIFF line is a shape matter,
not a mismatch: one patch serves two rows (K3's patch, and K3m's). No run carries a leak mark.

| row | what the splice breaks | patch sha256 (16) | run id | verdict | run/passed/failed | first issue | predicted |
|---|---|---|---|---|---|---|---|
| control-ipc | control: the unspliced head, a union of the package's pinned tests | — | `20261201-024009Z-99512-000000` | VIOLATED | 2/2/0 | — | matched |
| control-agora | control: the unspliced head, a union of the package's pinned tests | — | `20261201-024022Z-99785-000000` | VIOLATED | 6/6/0 | — | matched |
| K8b | a failed coordinator bind leaves the relay serving | `81bd56827a389fdb` | `20261201-024053Z-322-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/lib.rs:1264` | matched |
| K3 | the drop guard closes nothing | `e901423cc3dab094` | `20261201-024102Z-521-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:1513` | matched |
| K3m | the drop guard closes nothing (K3's patch, against the mid-read unit test) | `e901423cc3dab094` | `20261201-024112Z-944-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/door.rs:1153` | matched |
| S39 | the shutdown returns without aborting and joining its handlers | `f2b7818d3551b126` | `20261201-024122Z-1488-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:1513` | matched |
| KT3a | a refusal closes before it is counted | `183302383b13f1d2` | `20261201-024132Z-1743-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/door.rs:1121` | matched |
| L1 | the answer linger is a fixed 2 s, not the configured one | `8bcb9b3a40d15670` | `20261201-024143Z-1991-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:1614` | matched |
| K11t | the door endpoint's stream window is the request cap plus one, unsaturated | `e06b399462176abf` | `20261201-024155Z-2262-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:707` | matched |
| KT2 | a refused attempt is not counted | `2ae4d96f033852e5` | `20261201-024202Z-2466-000000` | MET | 1/0/1 | `crates/proxenos-ipc/src/transport.rs:2933` | matched |
| K5 | the reclaim mark is read in two holds of the slot, not one | `8c01b6e4ec265528` | `20261201-024210Z-2692-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:3014` | matched |

The quiet class:

| row | what the splice breaks | patch sha256 (16) | run id | verdict | run/passed/failed | first issue | predicted |
|---|---|---|---|---|---|---|---|
| control-agora-quiet | control: the unspliced head, a union of the package's pinned tests | — | `20261201-024223Z-3055-000000` | VIOLATED | 2/2/0 | — | matched |
| KT3b | the read loses its last byte | `97931ffdb9eb7d96` | `20261201-024235Z-3370-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:1114` | matched |
| S44 | the door's QUIC receive windows are 0 | `d07b291a385fbaae` | `20261201-024246Z-3686-000000` | MET | 1/0/1 | `crates/proxenos-agora/tests/coord/door.rs:1114` | matched |
| K5-quiet | the reclaim mark is read in two holds of the slot, not one | `8c01b6e4ec265528` | `20261201-024309Z-4152-000000` | MET | 1/0/1 | `crates/proxenos-agora/src/slots.rs:3014` | matched |
