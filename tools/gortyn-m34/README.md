# tools/gortyn-m34 — the M3.4 instrument (gortyn/3.4)

The evidence tooling for the gortyn/phase-3 close: the fleet at grant seq 4,
mac-dev armed `off → on`, the dogfood push through the brokered SSH-agent
door on the AVF seat (`on`) and the container seat (`off`), the one
destination-shaped denial the plane refused, the G3 latency bracket at both
postures, G1 per backend, the pins, the Checkpoint's inputs.

| File | Role |
|---|---|
| `joins.mjs` | The chain-order join layer over a harvested audit log: exec brackets by `argv_hash`, a verdict row by adjacency to the sign it judged, egress chains by `event_id`, the close row's request count, boot boundaries. Import-only; `--self-test`. |
| `harvest-m34.mjs` | The paged, ALL-KINDS harvest of one seat over a contiguous sequence range through `proxenos-test-client query-audit` (locally or over `ssh`). Pages until a SHORT page (never an empty one — see below) over `--since`..`--until`; refuses a gap or a length-only stub. `--self-test`. |
| `validate-m34-evidence.mjs` | Default: the committed `docs/prds/gortyn/results/M3.4.jsonl` re-derives from its transcripts. `--assemble` prints the record line. `--self-test` runs `m34-selftest.mjs` (a synthetic transcript set for every leg + the mutation table, the count a literal). |
| `m34-selftest.mjs` | The validator's hermetic self-test (imports the validator; runnable on its own). |
| `run-m34.sh` | The collector: `g3` (the rig leg on odin, the m33 shape) and `seat --leg <thor|odin> …` (the harvest over a REQUIRED `--since`..`--until` window + the operator-supplied payloads + the seat sidecar, written last). A missing argument or an empty probe fails the run; success is a flag each leg sets on its last line, because macOS `/bin/bash` 3.2 hands the EXIT trap status 0 after a failed `${x:?}`. |

Transcripts live in `docs/prds/gortyn/results/transcripts/` under the `M3.4-`
prefix; the file set per leg is listed in the validator's header. Every
`M3.4-*` payload is claimed by exactly one of four named sidecars
(`M3.4-<leg>-run.json`, where leg is `thor`, `odin`, `g3` or `f1`).
`M3.4-pins.txt` stands outside the partition; sidecars cannot claim it,
another sidecar, or a file outside the hashed payload set. The record
carries a content root over the payloads and those four sidecars.

A seat leg is TWO launches of the same recipe: the first runs `ssh-add -l`,
the clone, the harness push, `git rev-parse HEAD` (and G4 on thor); the
host-side `git ls-remote` over HTTPS confirms the pushed sha; then a second
launch runs the one delete step (`M3.4-<host>-driver-delete.json`, named by
`facts.delete_driver`). `--exec` steps share one session, so a delete inside
the first launch would leave no point for the confirmation; the validator
proves the ordering from the chain (the first sandbox's `sandbox.destroyed`
precedes the second's `sandbox.created`, with no boot between).

The harvest for a seat leg, spelled out (the S9c collection runs it through
`run-m34.sh seat`, which also writes the sidecar):

```
node tools/gortyn-m34/harvest-m34.mjs \
  --test-client ~/.proxenos/selfhost/bin/test-client \
  --state-dir ~/.proxenos/selfhost/state \
  --since <the last sequence BEFORE the leg> \
  --until <the delete launch's sandbox.destroyed, or just past it> \
  --out M3.4-thor-audit.jsonl            # add --ssh odin-dev for the remote seat
```

Each page is `proxenos-test-client --state-dir D query-audit --kind "" --limit
10000 --since <last>`; the loop stops on a SHORT page, never an empty one:
every query opens a session that appends rows of its own (`session.opened`,
seven `capability.issued`, `capability.checked`, `session.closed`), so the tail
never empties and an empty-page rule would loop forever, inflating the log it
reads. `--max-pages` (default 1000) is the backstop; a leg's collection always
passes `--until` (the window around one sandbox).

panoptest: `m34-selftest` (the three self-tests) is registered and not in any
gate; `m34-evidence` joins the `evidence` gate in the commit that lands the
record (S9c), the way the earlier records did.
