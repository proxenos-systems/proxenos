# `proxenos-daemon`

The Proxenos daemon binary. Boots the persistence layer and identity
subsystem, binds a Unix-domain-socket IPC listener, accepts
peer-credential-verified client connections, and dispatches
`OpenSession` → request loop → `CloseSession` per connection.

This crate is the only binary in Phase 1; every other crate is a
library it composes.

## Running

```
cargo run -p proxenos-daemon -- [--state-dir <PATH>] [--log-level <FILTER>] [--fast-start]
```

The `mesh` feature is ON by default (since 2026-08-07 — the ADR 0015
addendum), so a plain build is fleet-capable; runtime enablement is the
`[mesh]` table in `<state_dir>/config.toml` (table presence = mesh on).
`cargo build -p proxenos-daemon --no-default-features` builds an iroh-free
proxd, which refuses a config carrying a `[mesh]` table rather than silently
ignoring it (the ci.yml no-mesh check keeps that build compiling and tested).

| Flag           | Default                              | Effect                                                                 |
| -------------- | ------------------------------------ | ---------------------------------------------------------------------- |
| `--state-dir`  | `proxenos_store::default_state_dir()` | Where the SQLite database, lockfile, and discovery file live.          |
| `--log-level`  | `info`                               | `tracing_subscriber::EnvFilter` directive.                             |
| `--fast-start` | off                                  | Verify only the tail of the audit chain on startup (~1000 entries).    |

The default state directory is platform-specific:
- **macOS**: `$HOME/Library/Application Support/proxenos`
- **Linux**: `$XDG_DATA_HOME/proxenos` or `$HOME/.local/share/proxenos`

The state directory and database file are created mode `0o700` /
`0o600` on Unix; the daemon refuses to run without exclusive
`flock(2)` on `<state_dir>/daemon.lock`.

## Launch-defaults config file (v1.0/8.6)

Launch settings also read from an optional **`<state_dir>/config.toml`**,
so the bundled launchd helper's signed plist can run a bare `proxd` and
still enable the inference endpoint (`--http-listen` must be on for the
app/CLI to reach it) without hardcoding flags into a system file. The
file lives beside the rest of the daemon's state — it honours
`--state-dir` and keeps daemon config with daemon state. (The app's own
UI preferences are separate and stay client-side; the state-dir override
can't live in a state-dir file.)

Precedence is **flag ▸ env ▸ config file ▸ built-in default**: the file
only supplies a setting that neither a CLI flag nor an environment
variable set, so a dev loop driven by flags + `PROXENOS_*` env is
unchanged. An absent file is the ordinary case; a malformed file (or an
unknown key) is a startup error.

```toml
# <state_dir>/config.toml — every key optional
http_listen = "127.0.0.1:8645"   # inference endpoint (loopback-only)
pool_probe_interval_secs = 30
route_policy = "prefer_local"    # prefer_local|prefer_fastest|prefer_cheapest|prefer_largest_model
log_level = "info"
backend = "keyring"              # keyring|memory
```

## IPC discovery

The daemon binds a UDS at the per-UID default path
(`${XDG_RUNTIME_DIR:-${TMPDIR:-/tmp}}/proxenos-${uid}.sock`, mode
`0o600`) and writes the absolute path into `<state_dir>/socket-path`.
Clients read that file to find the socket. Both the socket and the
discovery file are unlinked on graceful shutdown.

See [`proxenos-test-client`][test-client] for a worked client example.

## Shutdown contract

The daemon installs handlers for `SIGINT` and `SIGTERM`. On either
signal it:

1. Stops accepting new connections (drops the listener, which
   unlinks the socket and discovery file).
2. Cancels a per-connection `CancellationToken`; any in-flight
   handler that's idle in its dispatch loop sends an
   `Error { code: "unavailable" }` frame and exits.
3. Drains the handler `JoinSet` with a 30-second deadline. Tasks
   that don't finish in time are aborted.
4. Closes the SQLite pool (flushing the WAL) and releases the
   state-directory lockfile.

Exit code is `0` on a clean drain. The bundled
`crates/proxenos-daemon/tests/e2e.rs` exercises this end-to-end:
spawn, drive a session, send `SIGTERM`, assert exit `0`, and
re-verify the audit chain in the post-shutdown state directory.

## Specs

- `docs/foundation/phase-1-identity-and-foundation.md` — normative PRD.
- `docs/architecture/identity.md` — cross-crate identity architecture.
- `proto/ipc.proto`, `proto/audit_events.proto` — wire schemas.

[test-client]: ../proxenos-test-client
