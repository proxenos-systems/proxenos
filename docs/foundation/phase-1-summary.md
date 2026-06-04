# Phase 1 — Identity, sessions, daemon foundation, audit, IPC (shipped)

> **Status:** Shipped. Close commit: `6d8be5c` (milestone 1.8, doc pass + Phase 1 close-out).
> **Source of truth:** `docs/foundation/phase-1-identity-and-foundation.md` in the code repo.
> **Crates introduced:** `proxenos-types`, `proxenos-store`, `proxenos-audit`, `proxenos-ipc`, `proxenos-identity`, `proxenos-proto`, `proxenos-kernel`, `proxenos-daemon`, `proxenos-test-client`.
> *Metrics note: LOC / file / test counts in this summary are a snapshot at the close commit — not maintained (later cross-cutting work grows these crates). `tokei` + `git log` are authoritative.*

## What ships

The Phase 1 foundation. The daemon runs as the user, binds a Unix domain socket (macOS and Linux) or named pipe (Windows reserved), verifies connecting peers via `SO_PEERCRED` / `LOCAL_PEERCRED`, opens sessions tagged with the resolved OS user, and writes every consequential event to a hash-chained audit log.

**Concrete capabilities at close:**

- `proxenos-daemon` — binary that boots the store, audit log, identity store, IPC listener; handles per-connection lifecycle with graceful shutdown on SIGINT/SIGTERM (30s drain timeout, then abort).
- UDS / named-pipe IPC with peer-credential verification. No TCP listener exists, by structural enforcement (no code path in `proxenos-ipc::Listener` accepts a TCP bind address).
- Identity model: users, auth methods, sessions, roles, role bindings. Single user in v1 (resolved from peer UID) with the schema designed for multi-user expansion without migration.
- Hash-chained audit log with documented permanent byte layout (`proxenos-audit::compute_entry_hash`). Genesis row embedded as hex literal in migration `0002` (squashed into `0001` at the 0.0.1 → 0.0.2 boundary). Startup verifies the entire chain (or just the genesis hash with `--fast-start`).
- Six APPEND-ONLY wire error codes (`unauthenticated`, `bad_request`, `session_expired`, `not_found`, `unavailable`, `internal`); Phase 2 added `permission_denied` and `revoked` for 8 total.
- `proxenos-test-client` — CLI harness for hand-driving every IPC operation against the daemon.

## Normative invariants that landed

- **The hash format in `crates/proxenos-audit/src/hash.rs` is permanent.** Any change invalidates every existing chain. If a new format is ever needed, introduce `audit_entries_v2` rather than modifying `compute_entry_hash`.
- **`GENESIS_HASH` and the hex literal in migration 0002 stay in lockstep.** Build-time unit test `genesis_hash_matches_computation` enforces it; runtime startup check in `SqliteAuditLog::open` panics on mismatch.
- **IPC error code strings are append-only.** Never rename one after it ships.
- **`auth_methods.parameters` is canonical JSON serialized from a `BTreeMap<&str, &str>`** for byte-stable `UNIQUE(kind, parameters)` matching.

## Divergences from the original PRD

None significant. The PRD shipped as written. The 1.3 milestone was split into 1.3a (SQLite store + migration 0001) and 1.3b (hash-chained audit log + migration 0002) because the audit chain piece is uniquely load-bearing.

## Concurrency story

- Audit `append` uses both `tokio::sync::Mutex` (per-instance) and SQLite `BEGIN IMMEDIATE` transaction (per-write). Belt-and-suspenders: in-process mutex prevents two tasks racing inside the daemon, `BEGIN IMMEDIATE` would protect against multi-process writes that v1 doesn't have but the discipline is right.
- The `UNIQUE(sequence)` constraint on `audit_entries` provides a final safety net.

## Testing

- 3 integration test files in `proxenos-daemon/tests/` (1,634 lines total).
- 5 integration test files in `proxenos-ipc/tests/` (316 lines).
- Unit tests in each crate.

## What's *not* in Phase 1

- Capabilities (Phase 2).
- Credentials (Phase 3).
- Sandboxes (Phase 4).
- LLM inference (no phase consumes this yet; v1.0 routing engine will).
- Multi-user runtime (schema supports it; runtime is single-user).
