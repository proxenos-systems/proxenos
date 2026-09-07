# future/0034 — Storage architecture at the `ee/` and multi-tenant scale tier

> **Status:** Open
> **Kind:** design-input
> **Blocking:** Not blocking; `ee/`-tier & hosted-scale storage guidance —
> SQLite-everything correct at current scale
> **Note:** Deferred feature (`ee/` + hosted-scale tier). **Design guidance; no
> migration now.** SQLite-everything is correct at the current single-operator
> scale and there is no measured pressure. This note records storage choices for
> durable enterprise services and analytical observability. Its earlier
> coordinator-persistence recommendation is withdrawn: ADR 0020 keeps the base
> coordinator RAM-only, and draft ADR 0033 assigns evidence custody to a separate
> receiver role. No speculative persistence abstraction is requested.
> **Related:** ADR [0010](../decisions/0010-coordinator-open-closed.md) (the
> `ee/` commercial tier and the zero-knowledge boundary this storage serves),
> [`future/0033`](0033-federation-routing-capability-performance.md) (the
> federation hot path this note is deliberately kept *out* of),
> [`future/0023`](0023-endpoint-snapshot-cache-and-dispatch-split.md) (the
> in-memory snapshot cache — the hot-path answer that is *not* a store swap),
> the `proxenos-audit` hash-chained SQLite log (the analytical-candidate
> dataset), [ADR 0033](../decisions/0033-off-box-audit-attestation.md) (the
> separate receiver), and
> [future/0104](0104-policy-scoped-audit-compliance-record.md) (evidence
> guarantees, retention, governance and the minimum Postgres-index proposal).

---

## 1. The principle: two data regimes, matched to access pattern

Local operational state and fleet analytics have different access patterns.
Keep fleet scans off the routing/authorization path; this does not require
splitting the current local SQLite database merely because it also holds audit
rows.

- **Hot transactional config + routing state** — tiny, point-lookup, write-on-change,
  latency-critical (on or near the pre-first-byte path). → **SQLite** for durable config,
  **in-memory** caches and maps for the hot path (the `future/0033` affinity map, the
  `future/0023` snapshot cache). A columnar/analytical engine here is a *latency
  regression*: deserializing column chunks for a single-key lookup is the worst case for
  the format.
- **Analytical history** — append-heavy, scanned and aggregated by dashboards.
  SQLite serves local history today. A receiver can start with SQLite or a
  Postgres index; a columnar store (§3) becomes an option when measurements show
  the need. Cryptographic evidence is retained separately from the rebuildable
  analytical projection under future/0104.

The relevant failures are a slow dashboard or analytical work delaying routing
and authorization. Neither justifies a speculative migration in the daemon.

## 2. Transactional persistence — SQLite, and when (and whether) Postgres enters

Keep component responsibilities explicit:

- **proxd core: SQLite forever.** It is a per-user, local-first, embedded daemon; a
  per-user Postgres server would violate the entire thesis. Not a question.
- **Base coordinator, hosted or self-hosted: no durable served state.**
  `proxenos-agora` remains RAM-only and ZDR under
  [ADR 0020](../decisions/0020-embedded-coordinator-serving-in-proxd.md).
  Do not add a persistence trait or an audit table to it. Embedding its serving
  half in a proxd seat does not give that half access to the seat's store.
- **Dedicated evidence receiver:** draft ADR 0033 proposes a config-gated proxd
  role storing received evidence separately from the seat's own chain. SQLite
  can serve a small receiver. The enterprise profile in future/0104 adds a
  retention-protected evidence store with a rebuildable query index; Postgres is
  a reasonable first central index and is not needed on every sending seat.
- **Durable enterprise services at multi-tenant scale:** Postgres or isolated
  per-tenant databases remain deployment choices. Both require scoped service
  credentials, correct tenant authorization, backups and retention controls.
  A separate database file alone does not isolate tenants from a shared process
  or administrator. These services live above the open verification boundary;
  they do not turn the base coordinator into a database service.

Choose a backend when a concrete service needs it. Introduce a persistence
abstraction when there is a second implementation to support, following the
repository's existing rule. Evidence verification must not depend on that
backend or the dashboard's stored verdict.

## 3. Analytical / observability — columnar, and the Arrow-vs-Parquet placement

- **The candidate dataset:** collected audit history, including `route.decided`,
  with separately collected operational metrics where needed. Audit events do
  not currently provide complete token/cost/latency or load time series; such
  reports require their own instrumentation. This dataset can grow into
  millions of rows and wants scan-and-aggregate queries ("route decisions by backend over
  the last month," "throughput/cost/latency trends across the fleet," "which principals
  hit which backends").
- **The tier:** the `ee/` **observability layer** — off the hot path, read by dashboards
  and reporting, *not* by `decide()`. This is exactly the advanced multi-user
  audit/observability gated behind the commercial license (ADRs 0010/0012).
- **Arrow and Parquet are complementary, not alternatives** — they do different jobs at
  different layers:
  - **Parquet** — a columnar *storage* format suitable for compressed analytical
    projections. It does not itself prevent deletion or modification, supply a
    signature, or replace retention-protected canonical evidence.
  - **Arrow** — the **in-memory** columnar format used by query engines;
    **Arrow Flight** can transport analytical batches. Neither defines audit
    custody or retention policy.
  - A possible later analytical pipeline is: verified evidence → decoded
    projections → **Parquet** → a query engine reading **Arrow** batches.
    Arrow Flight is optional analytical transport; it does not replace ADR
    0033's capability-gated delivery or content verification.
- **Engine:** **DataFusion** remains a candidate if an embedded Rust analytical
  layer is needed. Measure the actual workload before choosing it or replacing
  a working Postgres index.
- **Deferred:** no measured pressure at single-operator scale; the audit log is small and
  local. Build this when the `ee/` observability tier needs fleet-scale analytics, not
  before.

## 4. Compression

- **Irrelevant for the hot/small regime** — there is nothing to compress in a tiny hot map
  (the affinity state) or a few hundred config rows (the snapshot). SQLite's lack of
  transparent compression is a non-issue there.
- **Transparent and genuinely valuable for the analytical regime at scale** — append-only
  audit/telemetry history compresses well columnar, and Parquet provides it transparently
  (dictionary/RLE/zstd per column). This is a Parquet strength SQLite does not match
  transparently (it is not columnar-compressed without bolting on an extension or
  hand-compressing BLOBs). So the compression intuition, like the columnar question, lands
  in the analytical layer — not the hot path.

## 5. Decisions captured here (deferred)

- **proxd core is SQLite forever** (local-first, embedded, per-user).
- **The base coordinator stays RAM-only/ZDR.** Durable evidence belongs to the
  separate receiver; tenant administration belongs to the enterprise service.
- **Canonical evidence and query indexes have different jobs.** Signed
  artifacts, continuity, external anchors and retention establish the bounded
  guarantees in future/0104. SQL or Parquet projections are rebuildable views.
- **Start with the storage the service needs.** SQLite or Postgres can serve
  early receivers; columnar projections, Arrow and DataFusion remain optional
  scale work supported by measurements.
- **Keep fleet analytical load off routing and authorization paths.** No
  speculative database split, coordinator persistence trait or new transport is
  required to record this guidance.
