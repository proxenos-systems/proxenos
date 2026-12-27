# owed/release-readiness/t13/65 — public-relay logging and metrics

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** **Gate BETA, outside distribution**: before the first distribution outside the
> PBC (external TestFlight, outside beta bundles).
> **Filed:** 2026-11-09 — the rr-owed-filing builder, from the operator's decisions of 2026-11-08 (relay logging, and aggregate relay metrics); number assigned by proxenos-cf

## What is owed

**Logging on each public relay:**
- A build of agora that includes the `future/0188` fix.
- The journald drop-in from the runbook's §B5 (`docs/beta/operator-runbook.md`):
  `Storage=volatile`, `MaxRetentionSec=7day`, `MaxFileSec=1day`.
- `events_jsonl` unset.

**fsn1's existing logs:** purge fsn1's old journal and its `events.jsonl`, but ONLY after checking
that no open owed item and no W2 or W3 step reads them. The purge is one-way; the transcripts
survive it.

**The PRD's data inventory:** the same change updates the relay rows of the PRD's §Data inventory
(`docs/prds/release-readiness/README.md`).

**Aggregate relay metrics, when built:**
- Counters and gauges only, with coarse labels (relay, region).
- No endpoint id, root hash or IP address.
- Collected over the private network.
- A stated retention.
- Their own data-inventory row before they ship.

## Bounds

- Building the metrics is not needed to fix this item; the constraints above are.
- A candidate to fold into the planned rebuild of fsn1 on the workspace's iroh (1.7.0 since the iroh 1.7.0 move; 1.5.0 from #876).

## Progress (2026-12-12)

The beta relay has the logging part, as recorded: read-only reads on 2026-11-12 measured its `info`
lines to hold no client IP, no seat's endpoint id and no root hash (rr-w2-docs-3), and its journal
is configured memory-only for about eight days with the events file unset (the PRD's §Data
inventory, the beta relay journal row; H14). No host read of that setting is recorded (the beta
runbook's Part D). The production relay's part remains: its drop-in, `events_jsonl` unset, and the
purge of its old logs. The item stays Owed.

## Progress (2026-12-26)

The beta relay's logging part is now read on the host, in one read-only look on 2026-12-26: the three
journald settings are in force (`Storage=volatile`, `MaxRetentionSec=7day`, `MaxFileSec=1day`), no
journal file is on disk, `events_jsonl` is unset, and no syslog service runs. The relay runs a build
that includes the `future/0188` fix. So the beta half is done; what remains is the production relay's
part, as listed above. The item stays Owed.
