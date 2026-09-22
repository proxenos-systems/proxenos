# tools/gortyn-m46 — the M4.6 instrument (gortyn/4.6)

The evidence tooling for the gortyn/phase-4 close on the REAL fleet: the G5
overhead bracket and the non-requester refusal (P4-55), G6 revocation in both
orderings (P4-56, omission and device detach), the first counted budget spent
live (P4-57), the joint demo (P4-58), and the Checkpoint's scheduled N across
both dialing tiers (P4-59). Every driver COLLECTS; none computes a verdict —
`validate-m46-evidence.mjs` re-derives the numbers and the row-level
assertions from the committed transcripts, and `tools/evidence` indexes the
PRD close texts into the record's `criteria[]` (the referenced-record split,
the inverse of phase 3's).

Zero-dependency `.mjs` (node ≥ 18 — the Linux seats have node, not bun) and
POSIX `bash`. Every script takes `--self-test` and runs it hermetically
(shimmed `ssh`/`ping`/`query-audit`, canned rows, fake logs). **Run the
self-test on the seat before pointing a collector at the fleet.**

| File | Role |
|---|---|
| `m46-common.mjs` | The shared layer: the seat uuids / endpoint hexes / seq-5 key fingerprints (`loadFleetFacts`, cross-checked against the committed `M4-ops-*` dump + sidecar so a drift reds); the mesh-log readers (`connEvents`, `pathReports`, `streamOpens`, `attributedCloses` — the `peer_closed(code=…, reason="…")` Display read off the raw line, since the generic key=value splitter mangles it); the `(correlation_id, request_index)` `joinRK` (decision 8) and the `labelFor` rule restated from `g5.rs:1586-1596`; the `requireDecoded` guard (a pre-4.6 test-client omits `presenting_endpoint_id`); and the `M4.6-` sidecar/content-root/partition checks (re-implemented, because the m34 validator hard-codes `M3\.4`). Import-only; `--self-test`. |
| `g5-fleet.mjs` | The G5 driver on R (P4-55a): refuses before sample 1 unless the fleet is settled (tag 98 `up`/`direct`, no live ControlMaster, a fresh `path_report` proving `mesh=debug`), spends N warm forwarded signs through R's door to K, and keeps an independent ICMP RTT series. Writes `M4.6-g5-driver.json`, `M4.6-g5-ping.txt`, `M4.6-g5-mesh-log-mac-dev.txt`. |
| `budget-fleet.mjs` | The counted-budget driver on R (P4-57): a virgin-ledger precheck (a spent ledger refuses from request 1 and proves nothing), N counted signs (`budget` served, the next refused `budget_exhausted`), then a control series through an uncounted record on the same connection. Writes `M4.6-budget-driver.json` + the log slice. |
| `checkpoint-fleet.mjs` | The Checkpoint driver (P4-59), one tier per invocation (`--tier avf\|container`): registers a forwarding recipe and launches N identical `--exec 'ssh … core@<frigg-lan> true'` steps (the m34 `ExecDriver` shape). Writes `M4.6-checkpoint-<tier>-driver.json`. |
| `hold-agent.sh` + `hold-askpass.sh` | The held upstream on K (P4-56): a dedicated `ssh-agent -D` whose leg key is `-c` (confirm), behind an askpass that stamps the request reached the agent then BLOCKS on a fifo. `--self-test` proves a `-c` key blocks a headless agent and releases on the fifo — the OQ2/H2 answer on the running box. |
| `hold-proxy.mjs` | The FALLBACK held upstream, used only if `SSH_ASKPASS_REQUIRE=force` does not block a headless agent on the leg's OS: a UDS relay in front of the stock agent that parks the first `SSH_AGENTC_SIGN_REQUEST` until the fifo is written. Same `entered.stamp` / `release.fifo` contract, so `g6-fleet.mjs` is unchanged. `--self-test`. |
| `g6-fleet.mjs` | The G6 leg orchestrator (P4-56), `hold` (K) · `dial` (R for omission, X for detach) · `twin` (revoke-then-request): the hold arms the in-flight sign, installs the staged revocation and releases the fifo; the dial tails the dialer's log for the attributed `peer_closed(code=2, reason=…)` close and asserts ssh exit 255 with an agent-refusal stderr; the twin records the post-release refusal. Cross-host stamps recorded, never differenced. |
| `demo.sh` + `demo-extract.mjs` | The joint demo (P4-58): `preflight \| record \| extract` (the gortyn capstone, shared with phases 2 and 3). Authored as C-a4. |
| `run-m46.sh` | The collection runner (the run-m34.sh mould): `harvest --seat …` (reusing `harvest-m34.mjs` verbatim — paged, all kinds, contiguous — with the seat sidecar `M4.6-<seat>-run.json` written last and the mesh-log witness slices kept OUTSIDE the partition), `frigg-flip`, `ceremonies`. `--self-test`. |
| `validate-m46-evidence.mjs` | Default: the committed `docs/prds/gortyn/results/M4.6.jsonl`'s `derivation` re-derives from its transcripts (every re-derived key `JSON.stringify`-equal, the m34 :824 rule; other `derivation` keys pass through). `--assemble` prints the `{derivation}` line for the record stub (integer µs, byte-stable). `--self-test` runs `m46-selftest.mjs`. |
| `m46-selftest.mjs` | The validator's hermetic self-test: a synthetic transcript set per leg assembles and re-derives PASS, FINDINGS on a RETAINED G5 bracket, then a mutation table with a LITERAL count (`EXPECTED_MUTATIONS`), one mutation per assertion. Imports the validator; runnable on its own. |

Transcripts live in `docs/prds/gortyn/results/transcripts/` under the `M4.6-`
prefix. The `M4-ops-*` files are the fleet-ops window's record (epoch 22 → 23,
grant seq 4 → 5); `validate-m46-evidence.mjs` LIFTS their sidecar's
`leg_block` into `derivation.fleet_ops` (the way F1's rode `M3.4.jsonl`) and
otherwise leaves them alone — they are not part of the `M4.6` partition.

## The partition (what a sidecar claims)

Every `M4.6-*` file that is a structured payload (a driver record, a seat
harvest, a g6 stamp record, a ceremony artifact) is claimed by exactly one
`M4.6-<leg>-run.json` sidecar (`mac-dev`, `odin-dev`, `x`, `frigg`, `demo`,
`ceremonies-a`, `ceremonies-b`). The record carries a content root over the
payloads + sidecars. The WITNESS files stand outside the partition, claimed by
no sidecar: the windowed `*-mesh-log-*.txt` slices, `M4.6-g5-ping.txt`, and the
demo's raw recordings (`M4.6-demo.cast`, `-typescript.txt`, `-probe.json`,
`-samples.jsonl`, `-phases.jsonl`, `-marks.jsonl`). This is the m34
`M3.4-pins.txt` idea generalised — a witness is read directly by the record,
never owned by a partition entry.

## Collection order

The legs are ordered by what each needs from the two phone ceremonies (a leg
run out of order measures a fleet that is not the one the record describes).
The full plan is `.claude/plan-gortyn-4.6.md`; the short form:

1. **Prep** — frigg refreshed to the phase-4 bundle + its §10 flip rehearsal
   (a separate attended session at the box, before window 1).
2. **Window 1** (S7b): field H0 on the seats; G5 + X's refusal; the budget;
   frigg `revert` → the Checkpoint's two tiers → `deadman → arm → verify` → the
   off-box G2 scan; the demo.
3. **Window 2** (S7c): compose/sign/verify ceremony A; G6 omission (in-flight,
   then the twin); install A; ceremony B; G6 detach; install B; cleanup.
4. **Harvest** every seat with `run-m46.sh harvest` BEFORE any restart, then
   `validate-m46-evidence.mjs --assemble` dry (S7b/c), and the record + gate at
   S7e.

## The rules that decide whether a run is evidence

- **Every collection after a CI-green push.** The fielded head H0 is the
  reviewed, merged, CI-accepted head; nothing moves `crates/`, `proto/`,
  `Cargo.*` or `assets/` after fielding, or every fleet leg re-collects.
- **The G5 bracket is over WARM samples only** (`accepted`, request_index > 0),
  N ≥ 30, on a DIRECT path. A relay/mixed/unknown `path_report` in the
  bracket, a warm cohort under 30, a `request_index 0` in the warm set, an
  unmatched cross-chain twin, or an RTT disagreement with the independent ICMP
  median beyond `max(1.0 ms, 0.25 × median(ping))` is an INSTRUMENT FAULT
  (a red), never a ruling. A met bracket RATIFIES `p95(added − path RTT) ≤
  5 ms`; an unmet one is RETAINED with the number and the verdict is FINDINGS,
  never FAIL (the phase-2 house rule).
- **The RTT term is the median `path_report` over the bracket**, cross-checked
  against the ICMP series — a per-sample nearest-at-or-before join is NOT sound
  across two chains whose wall clocks differ, so the honest subtrahend is the
  telemetry median (recorded as `rtt_model`).
- **The counted ledger must be virgin.** Exhaustion is one-shot; a leg run
  against a spent ledger refuses from request 1. The precheck reads K's chain
  and STOPs on any `grant.allowed{…-counted}`.
- **The G6 in-flight ordering is the discriminating one.** The signature is
  held past the verdict and the key record; the revocation installs; the sweep
  closes the connection; and no signature is released. The dialer's ATTRIBUTED
  close (`peer_closed(code=2, reason="grant-revoked"|"revoked")`) is the gate,
  read by its exact bytes; ssh must exit 255 with an agent-refusal stderr, not
  a timeout/banner. Cross-host stamps are recorded, never differenced.
- **No set is installed mid-leg** (`future/0111`): a plane change inside a
  measured bracket voids it.
- **A harvest read by a pre-4.6 test-client is unusable** — the two agent
  kinds must carry `presenting_endpoint_id` (gortyn/4.6 C-a1), which is the
  served close row's only authenticated attribution. `requireDecoded` refuses
  a harvest that lacks the key.

panoptest: `m46-selftest` (every script's `--self-test`) is registered and in
no gate; `m46-evidence` (`node tools/gortyn-m46/validate-m46-evidence.mjs`)
joins `[gate.evidence]` in the commit that lands the record (S7e), the way the
earlier records did.
