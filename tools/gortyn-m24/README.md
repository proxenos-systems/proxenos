# `tools/gortyn-m24` — the real-fleet collectors (gortyn/2.4, P2-17)

2.3 measured the ssh bridge at loopback and in-process and left every
real-fleet number bracketed. These scripts collect those numbers on the live
fleet, and the last two turn the transcripts into
[`docs/prds/gortyn/results/M2.4.jsonl`](../../docs/prds/gortyn/results/M2.4.jsonl)
and check that it still says what the files say.

Zero-dependency `.mjs`, node ≥ 18 (the `tools/gortyn-m23` floor — the Linux
seats have node, not bun). Every script takes `--self-test` and runs it
hermetically: shimmed clients, canned audit rows, a fake log. **Run the
self-test on the seat before pointing a collector at the fleet.**

| script | what it does |
|---|---|
| `common.mjs` | option parsing, one-line probes, nearest-rank stats, `runArgv` — shared by the five below |
| `harvest-audit-rows.mjs` | one audit kind's rows off a seat into JSONL, locally or over `ssh`; REFUSES a `raw_payload_bytes` stub, malformed timestamp or non-advancing page (a pre-C1 test-client cannot read this evidence) |
| `fleet-sidecar.mjs` | one fleet session's provenance: each seat's kernel / OpenSSH / `proxd` build / node, PROBED not typed, plus the tools' tree identity |
| `g5-real-pair.mjs` | G5 — cold and warm dials on the real pair, per proxd boot; joins each sample to its audit row AND its `dial_us` tracing line |
| `g1-client-matrix.mjs` | G1 — `ssh true`, `ssh cat`, `scp`, `sftp`, `rsync`, then cleanup through the bridge; transfer bytes checked by sha256 at both ends and the matrix's dial-side audit rows required |
| `g6-real-pair.mjs` | G6 — keystroke RTT + the fixed/marginal byte model, direct and through fsn1; the TARGET's served row is the path proof; target audit prefers the origin-bound a2a read and retains SSH as a fallback |
| `m24-evidence.mjs` | the ONE derivation: reads the transcripts, recomputes every number, builds the record |
| `assemble-m24-record.mjs` | collection time — writes `M2.4.jsonl` + a digest from that derivation |
| `validate-m24-evidence.mjs` | standing — re-derives and compares to the committed record, field by field |
| `loopback-sshd-{linux,macos}.sh` | P2-16 — arm / verify / revert the loopback-only sshd flip, with a two-path dead-man ([runbook](../../docs/prds/gortyn/phase-2-loopback-sshd-runbook.md)) |
| `loopback-sshd-windows.ps1` | gortyn/8.4 P8-25 — the Windows twin: one SYSTEM task with two triggers as the dead-man, `self-test` against fakes; UNEXECUTED on a box until P8-27 ([runbook §4b](../../docs/prds/gortyn/phase-2-loopback-sshd-runbook.md)) |

## Collection order

The legs are ordered by what each needs from the two phone ceremonies. A leg
run out of order measures a fleet that is not the one the record describes.

1. **Ceremony 1 — epoch 20 / grant seq 2** (validity refresh, fulla joins,
   the three ssh-admission records). Everything below needs its grants.
   Harvest per seat: `grant.set_installed` and `mesh.snapshot_installed`
   into `M2.4-e20-{set,snapshot}-installed-<seat>.jsonl`, plus the tag-98
   reads before and after.
2. **Session S3 — the LAN legs** (`M2.4-s3-run.json`): `serve_ssh` on, the
   per-seat bridge proofs, thor's and odin's loopback flips, then
   `g1-client-matrix.mjs` (LAN) and `g5-real-pair.mjs` /
   `g6-real-pair.mjs --expect-path direct`.
3. **Session S4 — the tethered window** (`M2.4-s4-run.json`): the CGNAT G1
   leg, G3 mechanisms A and B (`../gortyn-m23/g3-flip.md` is normative), the
   relay G5 cohort and `g6-real-pair.mjs --expect-path relay`. One
   uninterrupted operator window; nothing else runs.
4. **Ceremony 2 — epoch 21 / grant seq 3** (the steady-state set; the
   omission of `ssh-mac-dev-from-odin-dev` IS G4). Then fulla's and frigg's
   flips and the fleet-wide G2 gate scan (`M2.4-s5-run.json`).
5. **Assemble and validate** (PR-4b), on a committed tree.

## Rules that decide whether a run is evidence

- **One sidecar per fleet SESSION**, not per leg: `fleet-sidecar.mjs
  --leg s3-lan --evidence-files '<every file that session produced>'`.
  The validator requires every transcript it reads to appear in **exactly
  one** sidecar's `evidence_files` — a file in none is unaccounted-for
  evidence, a file in two is an ambiguous provenance claim.
- **The tools tree must be clean and one HEAD** across all three sessions
  (`write-run-sidecar.mjs --capture-tree` answers that; `--allow-dirty`
  exists only for scratch collections outside every git work tree).
  `docs/prds/gortyn/results/transcripts/` is tracked, so a previous run's
  uncommitted output IS a dirty tree — commit or check out between
  collections.
- **The tunnel-down rule** (byzantion/1 M1.4): before every measured window
  on the Mac, `wg show` must be empty and the tunnel app off. A homelab
  WireGuard route masks the CGNAT leg entirely. Each G3 context file records
  `tunnel_down_verified`, and the derivation refuses a run without it.
- **No other session to the peer during a G5 or G6 run.** Both collectors
  join samples to audit rows by ORDER; an open shell or a ControlMaster adds
  a row and the join refuses the run rather than shifting it. Check
  `ssh -O check <alias>` and close anything held.
- **G6 target audit prefers `--target-peer-audit`.** It runs `peer audit
  --device <peer-uuid>` through the dialing seat's local test client and
  refuses unless both the response and every row name that target as their
  origin. This path does not create an SSH stream merely to read the target's
  SSH rows. It is hermetically covered but **unexecuted on the fleet** in this
  round: outbound peer audit refuses `NoCapabilityKey` unless the dialing
  daemon loaded its private capability key (and the local session must hold
  `SystemMetadata`), and the committed G6 sessions did not prove that key
  prerequisite. The fleet-proven fallback remains
  `--target-ssh TARGET --target-test-client PATH --target-state-dir DIR`.
  When that alias itself uses the bridge, it must be an already-held
  ControlPersist master kept open through the final harvest (or be an
  out-of-band path); otherwise the pre-run audit read creates a third
  `ssh.stream_closed` row and the exact-two join refuses. Both committed G6
  legs used this older path, now retired as the primary transport but retained
  as the fallback. The relay leg's held harvest master warmed the SSH cache,
  which is why its control row is `warm`.
- **The dialing seat's log must carry the tracing line.** `dial_us` rides
  `ssh_stream_closed_dialed` on stdout, never the audit row:
  - macOS (`tracing_subscriber::fmt()` writes stdout, the LaunchAgent
    captures it): `--log ~/.proxenos/selfhost/logs/proxd.out.log`
  - Linux: `--log-cmd 'journalctl --user -u proxenos-dogfood -o cat --since "2026-09-01T18:00:00Z"'`
    — an ABSOLUTE stamp taken once before the run, never a relative window:
    the collector snapshots the matching lines before each attempt and
    requires that prefix unchanged afterwards, so a sliding `"1 hour ago"`
    that ages an old line out mid-run refuses at matching line 1.
  Zero matching lines is a refusal — the path or the log level is wrong.
  Verify one line exists BEFORE the first cohort; a whole cohort collected
  against the wrong log is an hour lost.
- **A restart is the only way to get a cold dial.** iroh heartbeats every
  cached QUIC connection and the supervisor never idle-closes the ssh
  connection, so no idle gap yields `cold`; `--restart-cmd` is the seat's own
  verb (`launchctl kickstart -k gui/$(id -u)/systems.proxenos.dogfood` /
  `systemctl --user restart proxenos-dogfood`). The gap series is recorded to
  document exactly that.
- **The settle after a restart waits for the cohort's path, not just
  presence.** Tag 98 reports the peer `up` while the fresh connection is still
  on the relay and upgrades to direct some 11–15 s later; `settleOnTag98`
  keeps waiting until `path_kind` equals `--expect-path`, so the recorded
  `settle_ms` includes that upgrade (the S3 sessions wrapped every restart in
  an external `up direct` wait instead, and their `settle_ms` is the residual).
- **G1 is a closed six-step contract:** `ssh true`, the `ssh cat` byte round
  trip, `scp` up/down, `sftp` put/get, `rsync` up/down, then remote cleanup,
  in exactly that order. The four transfer steps move the declared payload
  size; every exercised step must exit zero. An absent rsync is retained as
  `skipped`, but the evaluated G1 row is unmet and the collector exits 1 — a
  missing required client is not a successful matrix.
- **Every new G1 collection requires its audit read-back:** `--test-client`,
  `--state-dir` and the target's canonical `--peer-uuid`. An empty matching
  harvest is a refusal. The derivation validates every retained raw row and
  recomputes the count, path/dial-kind summaries and byte totals; a completed
  passing matrix has exactly eight dialed rows. The immutable
  `M2.4-g1-frigg-odin` artifact is the sole M2.4-only `audit: null`
  grandfather and is disclosed as such in the record and narrative; it is
  not a permitted shape for a future run.
- **VS Code Remote-SSH is the manual fifth client**, not a collector leg.
  The LAN and CGNAT directions require `<tag>-vscode.txt` to contain
  `Authenticated to <uuid>.mesh (via proxy)`: OpenSSH prints that only when
  the ProxyCommand carried the authenticated connection. The derivation
  requires one unique UUID in those proof lines and binds it to the unique
  peer UUID in the matrix's audit rows. A literal `ProxyCommand` debug line
  is not required (Remote-SSH may elide it). VS Code on the optional frigg
  directions remains `not run` when no proof file exists; an optional file,
  when present, must satisfy the same binding.

## Assembling and checking the record

```sh
out=docs/prds/gortyn/results/transcripts
node tools/gortyn-m24/assemble-m24-record.mjs --usage-profile sessions=40,keystrokes=20000
node tools/gortyn-m24/validate-m24-evidence.mjs
```

The assembler prints a digest (one line per number) — the narrative
`M2.4-real-fleet.md` and the PRD's dated close annotations are written by
hand from it. The record carries a `derivation` block naming the ratified
brackets, the declared usage profile and any deferrals, so the validator
re-derives under exactly the parameters the record was written with. Moving a
bracket is a visible edit to that block, to the criterion's `expected` prose
**and** to the standing literal in `validate-m24-evidence.mjs`
(`STANDING_RECORD`, which wins on disagreement) — three edits, a human
ratification at the close, never a silent rerun.

`--defer 'ID=reason'` is the honest escape for a criterion the milestone did
not evaluate: its reader is not invoked, the row keeps its real `expected`
text, and `pass` is `null` with `status: "deferred (reason)"`. A file shared
with an evaluated criterion can still be read. The close expects **zero**
deferred rows. E21's raw member and grant-header continuity depends on E20,
so deferring E20 also requires deferring E21; the derivation refuses an
E20-only deferral before reading evidence. G4 separately shares E21's
mac-dev `grant.set_installed` row, so excluding every E20/E21-prefixed file
also requires deferring G4.

An **assert** and a **failed criterion** are different things:

- a shape that does not recompute from its own raw rows, a run whose tunnel
  was up, a held client that exited cleanly — the derivation REFUSES. There
  is no evidence to record.
- a gate's own predicate over the measured number is `pass`. A red is a
  FINDING carried in the row, never a re-collection trigger — `g3-flip.md`'s
  rule that a red number is still the number.

`survived` and `echoes_lost` therefore ride the pass predicate rather than
the asserts: a flip command that failed leaves a *small* inter-echo gap, and
a gap-only predicate would read that as a pass.

Both scripts are registered as panoptest `generic` suites (`m24-evidence`,
beside 2.3's `m23-evidence`) so "did it run" is recorded; neither is in
`scripts/gate.sh` or CI, because node is not a gate prerequisite.
