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
- The journald drop-in from beta-2's runbook (`docs/beta/operator-runbook.md:480-499`, §B5):
  `Storage=volatile`, `MaxRetentionSec=7day`, `MaxFileSec=1day`.
- `events_jsonl` unset.

**fsn1's existing logs:** purge fsn1's old journal and its `events.jsonl`, but ONLY after checking
that no open owed item and no W2 or W3 step reads them. The purge is one-way; the transcripts
survive it.

**The PRD's data inventory:** the same change updates beta-2's data-inventory rows for the relay
(beta-2 `docs/prds/release-readiness/README.md:381-382`).

**Aggregate relay metrics, when built:**
- Counters and gauges only, with coarse labels (relay, region).
- No endpoint id, root hash or IP address.
- Collected over the private network.
- A stated retention.
- Their own data-inventory row before they ship.

## Bounds

- Building the metrics is not needed to fix this item; the constraints above are.
- A candidate to fold into the planned rebuild of fsn1 on iroh 1.4.1.
