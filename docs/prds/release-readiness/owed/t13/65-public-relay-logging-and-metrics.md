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
- A candidate to fold into the planned rebuild of fsn1 on iroh 1.4.1.

## Progress (2026-12-12)

The beta relay has the logging part: its journal is set memory-only for about eight days and the
relay writes no events file (the PRD's §Data inventory, the beta relay journal row; H14), and its
`info` lines were measured on 2026-11-12 at W2 to hold no client IP, no seat's endpoint id and no
root hash. The production relay's part remains: its drop-in, `events_jsonl` unset, and the purge
of its old logs. The item stays Owed.
