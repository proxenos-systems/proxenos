# future/0034 — Storage architecture at the `ee/` and multi-tenant scale tier

> **Status:** Open
> **Kind:** design-input
> **Blocking:** Not blocking; `ee/`-tier & hosted-scale storage guidance —
> SQLite-everything correct at current scale
> **Note:** Deferred feature (`ee/` + hosted-scale tier). **Design guidance; no
> migration now.** SQLite-everything is correct at the current single-operator
> scale and there is no measured pressure. This note records the storage-regime
> split and the two scale decisions (transactional multi-tenancy; analytical
> observability) so a future session does not conflate them with the hot path
> or re-derive them — and so the one *cheap-now* move (a persistence
> abstraction) is not missed.
> **Related:** ADR [0010](../decisions/0010-coordinator-open-closed.md) (the
> `ee/` commercial tier and the zero-knowledge boundary this storage serves),
> [`future/0033`](0033-federation-routing-capability-performance.md) (the
> federation hot path this note is deliberately kept *out* of),
> [`future/0023`](0023-endpoint-snapshot-cache-and-dispatch-split.md) (the
> in-memory snapshot cache — the hot-path answer that is *not* a store swap),
> the `proxenos-audit` hash-chained SQLite log (the analytical-candidate
> dataset), the storage discussion threads.

---

## 1. The principle: two data regimes, matched to access pattern

proxd has two storage regimes that must **never share a store**, because their access
patterns are opposites:

- **Hot transactional config + routing state** — tiny, point-lookup, write-on-change,
  latency-critical (on or near the pre-first-byte path). → **SQLite** for durable config,
  **in-memory** caches and maps for the hot path (the `future/0033` affinity map, the
  `future/0023` snapshot cache). A columnar/analytical engine here is a *latency
  regression*: deserializing column chunks for a single-key lookup is the worst case for
  the format.
- **Cold analytical history** — large, append-only, scan-and-aggregate. → **SQLite
  today** (correct at single-operator scale), and a **columnar store** (§3) *if and when*
  the `ee/` observability tier needs fleet-scale analytics. Row-by-row SQLite scans over
  accumulated history is the *slow-dashboard* failure mode.

The two failure modes are symmetric: hot state in a columnar engine (catastrophic
hot-path latency) vs fleet analytics on row-by-row SQLite (slow reporting). The questions
below are both **scale/`ee/`-tier** decisions, properly deferred and properly separated
from the routing core.

## 2. Transactional persistence — SQLite, and when (and whether) Postgres enters

Three distinct cases; the answer is an *abstraction*, not a migration:

- **proxd core: SQLite forever.** It is a per-user, local-first, embedded daemon; a
  per-user Postgres server would violate the entire thesis. Not a question.
- **The self-hosted coordinator (AGPL base + self-hosted `ee/`): SQLite is the default
  and suffices.** It is single-box (the explicit "single Hetzner box beats managed AWS"
  cost-architecture goal), and the coordinator's write workload is *low-frequency*
  (pairing, periodic re-signing, revocation updates) — so SQLite's single-writer is a
  non-issue for one org even at size.
- **The commercial hosted multi-tenant coordinator at scale: Postgres becomes an
  *option*, not a requirement.** This is the only place SQLite's single-writer /
  single-machine model strains, and even here the choice is open:
  - **Postgres** — one shared multi-tenant DB; concurrency, HA, replication, mature ops
    tooling. The conventional answer.
  - **SQLite-per-tenant** (libSQL / Turso / Cloudflare-D1-style) — structural per-tenant
    data isolation, no shared-DB blast radius. **The sovereignty / zero-knowledge thesis
    leans this way** — per-tenant isolation is structural, where a shared Postgres relies
    on row-level security as the only divider.

**The cheap-now move: abstract the coordinator's persistence behind a repository trait,
default SQLite, keep both Postgres and SQLite-per-tenant swappable** (the
Bitwarden/GitLab pattern — the self-hoster picks SQLite; the hosted service picks whatever
scales). Defining the trait is cheap; retrofitting an abstraction onto raw SQLite calls
scattered through the coordinator is the expensive-later trap. The *which-backend*
decision is genuinely deferred — record the seam, not the choice.

## 3. Analytical / observability — columnar, and the Arrow-vs-Parquet placement

- **The candidate dataset:** audit/telemetry history — the hash-chained audit log (43
  kinds, append-only, accumulating) plus routing telemetry (`route.decided` events,
  throughput calibration, load over time). This is the one dataset that grows into
  millions of rows and wants scan-and-aggregate queries ("route decisions by backend over
  the last month," "throughput/cost/latency trends across the fleet," "which principals
  hit which backends").
- **The tier:** the `ee/` **observability layer** — off the hot path, read by dashboards
  and reporting, *not* by `decide()`. This is exactly the advanced multi-user
  audit/observability gated behind the commercial license (ADRs 0010/0012).
- **Arrow and Parquet are complementary, not alternatives** — they do different jobs at
  different layers:
  - **Parquet** — the **on-disk** columnar *storage* format: compressed, immutable,
    archival. This is where the **compression** concern lands (§4).
  - **Arrow** — the **in-memory** columnar format and interchange/wire protocol (**Arrow
    Flight**): what a query engine operates on and what telemetry is streamed over, *not*
    what is persisted. (Arrow IPC on disk trades away the compression that is the point.)
  - The idiomatic pipeline: per-node telemetry → **Arrow Flight** (wire) → central store
    as **Parquet** (disk, compressed) → **DataFusion** queries reading Parquet into Arrow
    batches (memory).
- **Engine:** **DataFusion** (Rust-native, Arrow-based, queries Parquet in-process) is the
  idiomatic embedded choice for this Rust codebase over DuckDB's C++ — if an in-process
  analytical layer is built at all.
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

## 5. Decisions captured here (deferred; abstraction-now)

- **proxd core is SQLite forever** (local-first, embedded, per-user).
- **The coordinator's transactional persistence goes behind a repository trait now**,
  default SQLite — so neither **Postgres** nor **SQLite-per-tenant** is foreclosed; the
  which-backend choice is deferred to the hosted-multi-tenant tier (the ZK/isolation
  thesis mildly favors **SQLite-per-tenant**).
- **Analytical/observability uses a columnar store off the hot path** — **Parquet** on
  disk (storage + compression), **Arrow**/**Arrow Flight** in memory and on the wire,
  **DataFusion** as the embedded engine — in the `ee/` observability tier, **deferred**
  until fleet-scale analytics is needed.
- **Two regimes, two stores, never shared.** Hot state never goes in a columnar engine;
  fleet analytics never runs on row-by-row SQLite scans.
