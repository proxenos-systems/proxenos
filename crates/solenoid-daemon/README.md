# `solenoid-daemon`

The Solenoid daemon binary. Boots the persistence layer and identity
subsystem, binds a Unix-domain-socket IPC listener, accepts
peer-credential-verified client connections, and dispatches
`OpenSession` → request loop → `CloseSession` per connection.

This crate is the only binary in Phase 1; every other crate is a
library it composes.

## Running

```
cargo run -p solenoid-daemon -- [--state-dir <PATH>] [--log-level <FILTER>] [--fast-start]
```

| Flag           | Default                              | Effect                                                                 |
| -------------- | ------------------------------------ | ---------------------------------------------------------------------- |
| `--state-dir`  | `solenoid_store::default_state_dir()` | Where the SQLite database, lockfile, and discovery file live.          |
| `--log-level`  | `info`                               | `tracing_subscriber::EnvFilter` directive.                             |
| `--fast-start` | off                                  | Verify only the tail of the audit chain on startup (~1000 entries).    |

The default state directory is platform-specific:
- **macOS**: `$HOME/Library/Application Support/solenoid`
- **Linux**: `$XDG_DATA_HOME/solenoid` or `$HOME/.local/share/solenoid`

The state directory and database file are created mode `0o700` /
`0o600` on Unix; the daemon refuses to run without exclusive
`flock(2)` on `<state_dir>/daemon.lock`.

## IPC discovery

The daemon binds a UDS at the per-UID default path
(`${XDG_RUNTIME_DIR:-${TMPDIR:-/tmp}}/solenoid-${uid}.sock`, mode
`0o600`) and writes the absolute path into `<state_dir>/socket-path`.
Clients read that file to find the socket. Both the socket and the
discovery file are unlinked on graceful shutdown.

See [`solenoid-test-client`][test-client] for a worked client example.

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
`crates/solenoid-daemon/tests/e2e.rs` exercises this end-to-end:
spawn, drive a session, send `SIGTERM`, assert exit `0`, and
re-verify the audit chain in the post-shutdown state directory.

## Specs

- `docs/foundation/phase-1-identity-and-foundation.md` — normative PRD.
- `docs/architecture/identity.md` — cross-crate identity architecture.
- `proto/ipc.proto`, `proto/audit_events.proto` — wire schemas.

[test-client]: ../solenoid-test-client
