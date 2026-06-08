# Milestone 1.6 — `proxenos-test-client` pool/backend subcommands

> **Status:** **SHIPPED 2026-06-08** (PR #21 → `f07762c`). Expands milestone 1.6 of [`phase-1-pool-registry.md`](phase-1-pool-registry.md). Consumes the 1.5 as-built IPC surface (ten RPCs at tags 70–79, all `PoolManage`-gated).
> **Target executor:** Claude Code (Opus 4.8, xhigh; no max-reasoning turns — this is mechanical against the `sandbox`/`network` command precedent).
> **Estimated effort:** 1–1.5 days.
> **Sequencing:** After 1.5 (`710c2b9`), before 1.7 (phase close). Workspace version stays `0.0.4`; audit kinds stay 36; no proto, migration, or capability changes.

## Scope

1. **`backend` and `pool` command groups** in `proxenos-test-client`, covering all ten 1.5 RPCs.
2. **Scripted integration coverage** through a live daemon, including pool-row paths via WAL-enabled direct seeding (see §"Integration test").
3. **The denial-loop rider** from the 1.5 review: a ten-arm wrong-grant test in `pools_e2e.rs` so a dropped `gate_pool_*` call in any handler fails CI.

**Not in 1.6:** the `0.1.0` bump, `docs/architecture/pool-registry.md`, and the PRD SHIPPED pass (all 1.7); any probe (phase-2). No new trait methods, RPCs, or audit kinds — if a command seems to need one, stop and surface it.

## Pattern grounding

Follow the existing flat layout: subcommand enums in `cli.rs`, `*_dispatch` functions in `main.rs` (the `sandbox_dispatch`/`network_dispatch` precedent). Capability supply, session handling, frame send/receive, and error rendering all follow whatever the sandbox commands do — read them first; do not invent a parallel convention. Output formatting matches the existing human-readable style (summary lines for `list`, full descriptor dumps for `get`).

## Command surface

| Command | RPC (tag) | Notes |
|---|---|---|
| `backend register` | `register_backend` (70) | One flag per `BackendConfigProto` field. **No `--node` flag** — the daemon stamps its pinned identity; the response prints the assigned backend id and the daemon's node. |
| `backend remove <id>` | `remove_backend` (71) | |
| `backend list` | `list_backends` (72) | Summary line: id, kind, paging policy, reachability, endpoint. |
| `backend get <id>` | `get_backend` (73) | Full descriptor. |
| `pool list [--include-disabled]` | `list_pools` (74) | Summary line: id, model, serving-variant, residency, enabled, backend id. |
| `pool get <id>` | `get_pool` (75) | Full descriptor incl. facts/acceleration/cost/throughput. |
| `pool routable [--model <m>] [--node <n>]` | `list_routable_pools` (76) | The canonical routable view; flags map to the inline filter (`""` = unset). |
| `pool enable <id>` / `pool disable <id>` | `set_pool_enablement` (77) | Two subcommands over one RPC reads better than a bool flag. |
| `pool class get <model>` | `get_class_override` (78) | Prints the class or "no override". |
| `pool class set <model> <class>` / `pool class clear <model>` | `set_class_override` (79) | `set` sends `clear=false` + class; `clear` sends `clear=true` + `UNSPECIFIED` — the wire invariants from 1.5. |

**CLI enum vocabulary = the stored vocabulary.** Every enum-valued flag uses clap `ValueEnum` with values matching the append-only string discriminants exactly: `--kind` ∈ {mlx, lemonade, vllm, openai-compatible, anthropic, openai, google}; `--paging-policy` ∈ {pinned, demand-paged, fronted}; `<class>` ∈ {small, mid, large, frontier}; likewise `--sovereignty`, `--isolation`, `--management`, `--batch-behavior` from their proto names lowercased. (Clap renders variants kebab-case; map to the snake_case discriminants in the conversion — what the user types and what the audit log records must name the same thing.) `--concurrency-profile` ∈ {concurrent-ok, serializes-strict, queue} with `--queue-depth <n>` required iff `queue` (mirrors the oneof).

Sensible flag defaults for the v1 register ergonomics (operator registers a local oMLX without typing eight flags): default `--sovereignty local`, `--isolation shared`, `--management external`, `--batch-behavior neutral`; `--kind`, `--paging-policy`, `--endpoint`, `--concurrency-budget`, `--concurrency-profile` required. Document the defaults in the help text.

## Integration test

`Store` runs WAL with `synchronous = NORMAL`, so a second process can open the daemon's database safely. The scripted test (in the test-client crate's integration tests or `pools_e2e.rs` — executor's call, follow where the harness lives):

1. Spawn the live daemon; register a backend through `backend register`; verify via `backend list`/`get` (node = the daemon's pinned name).
2. **Seed a pool row directly**: open a `SqlitePoolRegistry` on the daemon's DB file from the test process and drive `upsert_pool_from_probe` + `set_backend_reachability(Reachable)` — exactly what phase-2 will do, just from the harness. This unlocks the pool-row client paths pre-probe.
3. Exercise through the client: `pool list`, `pool get`, `pool routable` (present), `pool disable` → absent from `routable`, present under `--include-disabled`; `pool class set/get/clear`.
4. `backend remove` → cascade verified via `pool list` empty.

If the cross-process seeding proves flaky in CI despite WAL (lock contention with the daemon's writes), fall back to backend+override+empty-list coverage and note the deferral — pool-row client coverage then arrives free with phase-2's probe. Record which path was taken.

## Denial-loop rider (`pools_e2e.rs`)

Extend `pool_rpcs_require_pool_manage`: loop **all ten** request bodies (tags 70–79), each sent with the wrong-grant (`sandbox_lifecycle`) capability, asserting `permission_denied` per arm. This is the regression net for "a handler silently drops its gate call" — currently only `register_backend`'s denial is pinned. Keep the existing unknown-cap → `not_found` case.

## Acceptance criteria

1. All ten commands work end-to-end against a live daemon per the table, with the CLI vocabulary matching the string discriminants exactly.
2. `backend register` offers no `--node` flag and the output shows the daemon-stamped node.
3. The scripted integration test passes, covering pool-row paths via WAL seeding (or the documented fallback).
4. The ten-arm denial loop is in and green; removing any handler's gate call now fails CI (spot-verify by inspection, not by actually removing one).
5. Help text (`--help`) is coherent for every command; enum flags list their values.
6. Standard gate green; version `0.0.4`; kinds 36; no proto/migration/capability diffs.

## Stop-and-ask

- The sandbox commands' capability-supply convention turns out to be incompatible with ten gated RPCs (e.g. it hardcodes a grant kind somewhere) — surface before working around it.
- Cross-process WAL seeding corrupts or deadlocks anything — take the fallback and note it; don't fight SQLite.
