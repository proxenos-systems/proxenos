# tools/gortyn-m46 — the M4.6 instrument (gortyn/4.6)

The evidence tooling for the gortyn/phase-4 close on the REAL fleet: the G5
overhead bracket and the non-requester refusal (P4-55), G6 revocation in both
orderings (P4-56, omission and device detach), the first counted budget spent
live (P4-57), the joint demo (P4-58), and the Checkpoint's scheduled N across
both dialing tiers (P4-59). Every driver COLLECTS; none computes a verdict.
`validate-m46-evidence.mjs` re-derives the numbers and the row-level
assertions from the committed transcripts, and `tools/evidence` indexes the
PRD close texts into the record's `criteria[]` (the referenced-record split,
the inverse of gortyn/phase-3's).

Zero-dependency `.mjs` (node ≥ 18 — the Linux seats have node, not bun) and
`bash`. Every script takes `--self-test` and runs it hermetically (shimmed
`ssh`/`ping`/`query-audit`/`ifconfig`, canned rows, fake logs); panoptest
`m46-selftest` runs all of them. **Run the self-tests on the seat before
pointing a collector at the fleet.** Each file's header carries its full
CLI; the table below is the map.

The seats: **R** = mac-dev (dials), **K** = odin-dev (holds the keys),
**T** = frigg (the `.mesh` target), **X** = `odin`, the scratch member no
seq-5 record names (the non-requester, then the detach subject). Every
driver that dials T through a door uses the literal `<uuid>.mesh` name; the
Checkpoint's sandboxes reach frigg's LAN sshd instead (ruling 1).

**One-shot legs** (the budget, both G6 legs, the Checkpoint's container
tier) write their record before any assertion, flush it as they go (marked
unfinished until done), and trap SIGINT/SIGTERM/SIGHUP so a ^C or a dropped
session is RECORDED, never lost. Run them inside tmux anyway: a hangup
still ends the leg. (A demo take is recoverable by a retake, 4 uses each.)

**2026-12-27 (ADR 0039):** the Checkpoint can no longer run: the Linux container
tier is gone, and `recipe register` takes no `--tier`. The recorded evidence, its
validator and the self-tests stand.

| File | Role | Writes |
|---|---|---|
| `m46-common.mjs` | The shared layer: the fleet facts (`loadFleetFacts` re-reads the seat uuids, endpoint hexes, the seq-5 records and frigg's three host keys from the committed `M4-ops-*` files and refuses a drift from the constants); µs timestamps (`isoUs`, `nowIsoUs`); the mesh-log readers (`windowLines`, `connEvents`, `pathReports`, `streamOpens`, `attributedCloses`) and `fileTail`; the stream grouping (`streamsOf`, `streamShape`), the `(correlation_id, request_index)` join, the same-requester verdict pairing; `PATH_LOOKBACK_US` + `icmpCrossCheck` (shared by the G5 pilot and the validator); the paged chain-tail read; the sidecar/partition/content-root checks; `isMain` (symlink-safe — Fedora `/home` → `/var/home`). Import-only. | — |
| `g5-fleet.mjs` | G5 on R (P4-55a): `pilot` is H5's go/no-go (below); the main run refuses before sample 1 unless tag 98 names R (uuid and endpoint) with K `up`/`direct`, no ControlMaster is live at the configured path, and both views are logging: a `path_report` for K in R's log and one for R in K's journal (`--peer-ssh`), each under 30 s old and direct; then N `ssh … true` through R's door, each stamped, beside a ping series; then K's journal over the same window. `nonrequester` (on X, P4-55b) records `ssh-add -l` through X's door, then asserts exit 1 **and** `agent refused operation` (an empty list also exits 1). | `M4.6-g5-driver.json`, `-g5-ping.txt`, `-g5-mesh-log-mac-dev.txt`, `-g5-mesh-log-odin-dev.txt`; `-g5-nonrequester.json` |
| `budget-fleet.mjs` | The counted budget on R (P4-57). The budget and the counted record come from the committed seq-5 facts (20), never flags. Before any spend: tag 98, K's upstream agent (`--peer-agent-sock`, read over ssh) lists the counted AND control keys, and the virgin-ledger read on K (a full 10 000-row page refuses — it cannot prove absence). Then `budget` counted signs served, exactly one more refused with `agent refused operation`, then the control series on the same connection. The series stops at the first departure; a timed-out or signal-killed sign is recorded, never lost. | `M4.6-budget-driver.json`, `-budget-mesh-log-mac-dev.txt` |
| `checkpoint-fleet.mjs` | The Checkpoint (P4-59), one tier per invocation on its dialing seat (`--tier avf` on mac-dev → K; `--tier container` on odin-dev → mac-dev). H1's precheck first: `ssh-keyscan` of frigg's LAN sshd must return exactly the three host keys every seq-5 record binds, and the trust the sandbox derives (the daemon user's `~/.ssh/known_hosts` + `/etc/ssh/ssh_known_hosts`, plus a `/workspace/` `UserKnownHostsFile` given by `--ssh-opt`) must hold one of them and no other key. Then `recipe register`, a check of the realized descriptor, `recipe launch <server id>` with N exec steps and a host path for each mount role the recipe declares (`--workspace`, and `--harness`: the registered claude-code recipe declares a harness role, and launch refuses without it — an empty scratch dir serves). A launch that fails to run is recorded before it is reported. | `M4.6-checkpoint-<tier>-driver.json` |
| `g6-fleet.mjs` | G6 (P4-56). `hold` (K) refuses before arming unless `--state-dir` is K's (tag 98) and `--target` is in its `mesh/` (X's state dir on the same box has the same file names). It then arms, waits for the in-flight sign, refuses unless the prompt names the leg key (nothing installed), installs the staged set/snapshot by same-filesystem rename, holds a gap, releases without blocking, and records which instrument held (`askpass`\|`proxy`). `dial` (R for omission, X for detach) refuses before the spawn if the log or out-dir is unusable, tails only what the dialer's log gains for the attributed `peer_closed(code=2, reason=…)`, writes the record and THEN the slice, and asserts ssh exit 255 with an agent refusal. `twin`: omission = a publickey denial, `Permission denied (…publickey…)` in the server's method list (K withholds the key) plus an optional control sign; detach = X's `ssh-add -l` refused. | `M4.6-g6-<leg>-{hold,dial,twin}.json`, `-g6-<leg>-mesh-log-<dialer>.txt` |
| `hold-agent.sh` + `hold-askpass.sh` | The held upstream on K: a dedicated `ssh-agent -D` with every key PLAIN through window 1; `confirm` re-adds the leg key `-c` before G6, and the askpass stamps `entered.stamp` and blocks on `release.fifo`. `validate` (S7c, the real key on K) proves a sign parks and releases a valid signature, and records the mechanism. Run `start` inside tmux or `systemd-run --user --scope`, never a plain transient service (systemd would stop the agent and its socket when `start` returns). | `validate --out FILE` |
| `hold-proxy.mjs` | The fallback held upstream if H2 fails on K: a relay in front of the stock agent that parks only a `SIGN_REQUEST` for the leg key, only while `release.fifo` exists, and disarms after the release (the fifo AND its own pid file). Same stamp/fifo contract, so `g6-fleet.mjs hold` is unchanged. | — |
| `run-m46.sh` | The collection runner: `bookmark` (a seat's paged chain tail), `harvest --seat --window w1\|w2` (one per seat per window, `harvest-m34.mjs` verbatim, the tools revision observed, refuses to overwrite), `frigg-flip` (the operator's tmux capture + exit, or `-- CMD` which it runs, tees and stamps), `ceremonies`. | `M4.6-<seat>-<window>-audit.jsonl` + `-run.json`; `M4.6-frigg-flip-<phase>.txt`; `M4.6-ceremony-<which>-*` + `M4.6-ceremonies-<which>-run.json` |
| `demo.sh` + `demo-extract.mjs` | The joint demo (P4-58): `preflight` → `record` → `extract` (below); `demo-extract.mjs judge` renders the three survival reads, `render-typescript` turns the cast into text without `asciinema cat`. | the demo files (below) |
| `validate-m46-evidence.mjs` + `m46-selftest.mjs` | Default: `results/M4.6.jsonl`'s `derivation` re-derives from the transcripts, `JSON.stringify`-equal per key. `--assemble` prints `{derivation, verdict}` for the stub. `--self-test`: a synthetic set in the real row shapes derives PASS and FINDINGS, then 164 mutations are refused, each by the assertion it aims at (the count is a literal). | — |

## The layout the validator reads

Transcripts live in `docs/prds/gortyn/results/transcripts/` under `M4.6-`.
**One harvest per seat per window**, each with its sidecar
(`M4.6-<seat>-<w1|w2>-audit.jsonl` + `-run.json`): `mac-dev`, `odin-dev`,
`x` in both windows, `frigg` in w1. Every structured payload is claimed by
exactly one sidecar (passed to `harvest` as `--evidence`):

| Sidecar | Claims |
|---|---|
| `mac-dev-w1` | `g5-driver`, `budget-driver`, `checkpoint-avf-driver` |
| `odin-dev-w1` | `checkpoint-container-driver` |
| `x-w1` | `g5-nonrequester` |
| `frigg-w1` | the three `frigg-flip-*` transcripts |
| `mac-dev-w2` | `g6-omission-dial`, `g6-omission-twin` |
| `odin-dev-w2` | `g6-omission-hold`, `g6-detach-hold` (and the hold validation, if committed) |
| `x-w2` | `g6-detach-dial`, `g6-detach-twin` |
| `demo` | `demo-context`, `demo-audit-{mac-dev,odin-dev,frigg}`, `demo-rows` |
| `ceremonies-a` / `-b` | `ceremony-<which>-*` (+ `ceremonies-tools.txt` in A) |

The WITNESS files stand outside the partition, claimed by no sidecar (passed
as `--witness`): every `*-mesh-log-*.txt` slice, `M4.6-g5-ping.txt`, and the
demo's `.cast`, `-typescript.txt`, `-probe.json`, `-samples.jsonl`,
`-phases.jsonl`, `-marks.jsonl`. A sidecar that claims a witness refuses. The
`M4-ops-*` files are the fleet-ops window's record (epoch 23 / seq 5): the
validator lifts their sidecar's `leg_block` into `derivation.fleet_ops` and
reads the seat facts from them, and they are not part of the partition.

Every seat sidecar must name the same fielded head, and its
`sequence_range` must match its harvest row for row (a hand-removed row
shows as a count short of the range).

## Collection order (the operator's notes)

The plan is `.claude/plan-gortyn-4.6.md`; the per-session steps are the
S7b/S7c kickoffs. What the tools assume:

- **Bookmark before, harvest after.** `run-m46.sh bookmark` before a
  window's first leg gives each seat's `--since`; harvest each seat ONCE,
  after the window's LAST leg, with a fresh bookmark as `--until` (every
  read appends rows of its own, so "to the end" is a moving target).
  Harvest before any restart, and harvest X before stopping it.
- **Window 1 (S7b):**
  1. `g5-fleet.mjs pilot` on R: GO/NO-GO, nothing written.
  2. G5, with `g5-fleet.mjs nonrequester` on X inside the bracket.
  3. The budget.
  4. frigg `revert` (`frigg-flip --phase revert`), the Checkpoint's two
     tiers, `rearm`, the off-box scan (`frigg-flip --phase scan -- …`).
  5. The demo.
- **Window 2 (S7c):**
  1. On K: `hold-agent.sh confirm` for the omission's leg key (the demo
     key) and for the detach key (generated on K), then `hold-agent.sh
     validate` for each (one `--out` file per key).
  2. Ceremony A; the omission (`hold` on K, `dial` on R, then `twin`);
     install A everywhere.
  3. Ceremony B; the detach (`hold` on K, `dial` on X, `twin` on X);
     install B.
  4. Cleanup.
- **G5's cold sample.** The first forwarded stream after R's restart dials
  the tenant connection. The door checks before G5 (`ssh-add -l` through the
  door) usually take it, so G5 records `cold` 0. The validator accepts 0 or
  1 and refuses a re-dial mid-bracket.
- **A demo take** spends 4 of the demo record's uses: preflight's warm-up
  plus three signs. Preflight reads the uses from K's chain and refuses above
  `--uses-cap` (44, so a take leaves G6 omission its held sign). `record`
  refuses a context older than 15 minutes or one that is not all-PASS.
- **Logs.** R's is `~/.proxenos/selfhost/logs/proxd.out.log`. X runs as a
  plain process, so its `dial --log` is the file its stdout goes to (the
  S7b kickoff's `~/m46/x-proxd.log`), never `journalctl` output.

### The G5 pilot (H5)

`g5-fleet.mjs pilot --peer-ssh odin-dev --peer-hex R's-hex --ping-host
odin` keeps a ping series while K's journal gains
`--samples` (10) `path_report`s for R — the view the bracket's path term
now reads (`--log FILE` reads a local log instead). It then prints the
report count, the cadence (median and max gap), both medians, the
tolerance and the largest deviation, and exits 0 GO / 1 NO-GO.

GO needs four things:
- every report is direct;
- no gap between reports is longer than the validator's 15 s per-sample
  lookback;
- the path median agrees with the ping median within max(1 ms, 25 %);
- every report lies within that same tolerance of the path median (no
  jump in the smoothed RTT).

proxd reports once per presence connection per `keepalive_interval_secs`,
10 s by default. The plan's "~5 s" is the hypothesis the cadence line
measures. The pilot dials nothing, so it spends no sign.

### The demo

1. `demo.sh preflight` runs every check (key, door from `ssh -G`, no tunnel,
   Wi-Fi and tether up, no ControlMaster, the door lists exactly the three
   seq-5 keys, K's agent holds the demo key, fresh `path_report`s for K and
   T, uses under the cap, whitespace-free paths, `--k-ssh`/`--t-ssh` not
   signing through the door, the rtt-probe self-test). Only if every check
   passes does it spend the warm-up sign, take the bookmarks, and write
   `M4.6-demo-context.json`.

   Preflight's reads of K and T ride R's mesh and leave session rows of
   their own. The remote reads come first and R's bookmark last. T's tail is
   read twice, so exactly one R→T session closes after T's bookmark; the
   context records it and the judge drops it by order. R's rows are bounded
   by the session marks, which are on R's own clock.
2. `demo.sh record` runs `asciinema rec` of the session. The rtt-probe's own
   `ssh … cat` session is sign 1 and lives across the flip; sign 2 is on the
   tether at flip + 30 s; sign 3 comes after the probe. The session writes
   marks to `M4.6-demo-marks.jsonl` and renders the typescript from the cast.
3. `demo.sh extract --head --proxd-current` harvests R/K/T over the
   bookmarks, windows R's log, and runs `judge`: exit 0 clean, 1 findings,
   2 a problem.

## The rules that decide whether a run is evidence

- **Every collection after a CI-green push.** The fielded head H0 is the
  reviewed, merged, CI-accepted head. Nothing moves `crates/`, `proto/`,
  `Cargo.*` or `assets/` after fielding, or every fleet leg re-collects.
- **A stream is read by message type.** OpenSSH sends `session-bind` first,
  so a clean forwarded stream is bind (index 0) → identities (1) → sign (2),
  closing `eof` with `requests: 3`. A stream is one `correlation_id`.
  Cross-chain joins are on `(correlation_id, request_index)`, never a wall
  clock. A driver's stamps are compared only with its own seat's rows and
  log.
- **The G5 bracket is over WARM signs only.** It needs N ≥ 30 on a DIRECT
  path. For each sample, the path term is K's `path_report` for R nearest
  at-or-before K's served sign row, at most 15 s old (same seat, same
  clock: K's journal and K's rows). That report is the presence
  connection's, a per-peer proxy, and is disclosed as `rtt_model`. The ICMP
  median must agree with the median of every report the bracket read, within
  max(1 ms, 25 %), and every one of those reports must lie within the same
  tolerance of that median. Each of these is an INSTRUMENT FAULT (a red),
  never a ruling:
  - a non-direct report;
  - a warm cohort under 30;
  - an unmatched twin;
  - an ICMP disagreement;
  - a jumped report (a median check alone misses a jump covering under half
    the samples, and a jumped term lowers `net` in the gate's favour);
  - a plane change on K inside the bracket.

  R's own reports for K over the bracket are recorded
  (`r_own_path_report_us`), never gated.

  A met bracket RATIFIES `p95(added − path RTT) ≤ 5 ms`. An unmet one is
  RETAINED with the number, and the verdict is FINDINGS, never FAIL.
- **The counted ledger must be virgin.** Exhaustion is one-shot. The driver
  reads K's chain and stops on any `grant.allowed{…-counted}`, and the
  validator requires exactly `budget` counted allows in K's w1 harvest.
  Connection survival is read from the stream opens after the exhaustion:
  every one must be `reused=true`, and K has no close row for R other than
  `eof` up to the leg's last close row (`mesh_closed` if K closed the
  connection, `io` if it died).
- **The G6 in-flight ordering is the discriminating one.** The sign is held
  past the verdict. The revocation installs, the sweep closes the connection,
  and no signature is released. On K there is NO sign row for the held
  request, and its close is `mesh_closed` (the sweep is the seat's own
  close, and the supervisor attributes it before the streams can fail) with
  `requests` = rows + 1.
  The dialer's held-sign row is `refused stream_lost` and names the held
  key. Its log carries the ATTRIBUTED `peer_closed(code=2,
  reason="grant-revoked"|"revoked")`, read by its exact bytes: exactly one
  for omission, at least one (one of them we_dialed) for detach, since the
  membership sweep drops presence connections too. Other closes in the
  window are recorded, except this seat's own bare `revoked` teardown of K,
  which refuses.
- **The omission twin** is publickey-denied with no sign row on either
  seat, and K's identities answer to it is exactly one key fewer than to
  the held stream.
- **`conn_registered`/`conn_closed` name no connection kind**, so their
  counts are recorded, never gated. Survival is read from the dialer's
  stream opens.
- **No set is installed mid-leg** (`future/0111`).
- **A harvest read by a pre-4.6 test-client is unusable.** The two agent
  kinds must carry `presenting_endpoint_id` (C-a1), and `requireDecoded`
  refuses a harvest without it.
- **The budget** must equal the counted record's `use_count` (20), with
  exactly one sign past it.
- **B's cert deadline** is read from K's `grant.set_aging{seq 7}` row and
  must be B's `issued_at` + 30 d; it is never typed.
- **The content root** covers the payloads, the sidecars AND the
  witnesses.
- **The verdict is three-valued:** any evidence refusal is FAIL; a RETAINED
  G5 or a failing demo read is FINDINGS; otherwise PASS.

## Where the tools depart from the plan (the plan text was wrong)

- **Stream shape.** The plan read a stream as identities → sign. On the
  fleet OpenSSH binds first (bind 0 / identities 1 / sign 2,
  `requests: 3`). The dialer's held-sign row is `refused stream_lost`, and
  K's close counts rows + 1.
- **Detach closes.** There is at least one attributed close, in either
  direction, not exactly one.
- **`conn_*` counts** are recorded, not gated. Survival is read from the
  `reused=true` opens.
- **The G5 path term** is per sample, as the plan specified. The telemetry
  median is only the ICMP cross-check.
- **The G5 path term is K's view, not R's** (S7b, 2026-09-23). The plan read
  R's `path_report` for K. On the fleet, R's estimate of K's presence
  connection took intermittent multi-second RTT samples: its EWMA jumped
  4 → 849 ms four times in ten minutes, each 3 s after one of R's `:16`
  fleet-view pulls, and each took ~3 minutes to decay. K's estimate of the
  SAME connection held at 3.7–4.5 ms, and R's reports for frigg, fulla and
  X stayed clean. The pilot read NO-GO twice (medians 70.5 and 504.5 ms
  against a 3.3 ms ping). The term moved to K's journal (a second slice,
  `-g5-mesh-log-odin-dev.txt`), and the jump refusal was added because the
  median check alone would have let a late jump through.
- **`path_report` cadence** is `keepalive_interval_secs` (default 10 s),
  not ~5 s. The pilot measures it.
- **K's held-sign close** is `mesh_closed` (F-03): the supervisor cancels
  the connection's token before it closes, so the held stream cannot read
  `io`; the validator refuses any other reason.
- **K's install row and close row are not ordered by sequence.** The plan
  asserted verdict < install < close on K's chain. H0 guarantees only the
  first two orderings (verdict < install, verdict < close — both causal):
  the grant poller wakes the sweep before it appends the install row, the
  snapshot row goes through the audit pump, and the close row has its own
  writer. So the close is placed against the hold's rename on K's clock
  (`t_install ≤` the close row's timestamp) instead.
- **`CRITERIA`** holds 14 ids; the plan says 15.
- **R's dialed bridge `clean`** is recorded, not read. The plan listed it
  among R's survival reads, but OpenSSH tears its ProxyCommand down when a
  session ends, so a real session's dialed row reads `clean = false` —
  recorded at gortyn/2.3 (`M2.3-baselines.md`, "recorded, required
  nowhere"). T's served twin is the read (`clean`, and a duration spanning
  the flip).
- **X** is a member at epoch 23 whose uuid is a recorded input (the P4-55b
  record), checked against the dump.

panoptest: `m46-selftest` is registered and in no gate. `m46-evidence`
(`node tools/gortyn-m46/validate-m46-evidence.mjs`) joins `[gate.evidence]`
in the commit that lands the record (S7e).
