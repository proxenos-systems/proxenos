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
`[mesh]` table in `<state_dir>/config.toml` or the settings file that
`proxd join` writes beside it, `join.toml` (the presence of either = mesh on).
`cargo build -p proxenos-daemon --no-default-features` builds an iroh-free
proxd, which refuses either rather than silently
ignoring it (the ci.yml no-mesh check keeps that build compiling and tested).

| Flag           | Default                              | Effect                                                                 |
| -------------- | ------------------------------------ | ---------------------------------------------------------------------- |
| `--state-dir`  | `proxenos_store::default_state_dir()` | Where the SQLite database, lockfile, and discovery file live.          |
| `--log-level`  | `info`                               | `tracing_subscriber::EnvFilter` directive.                             |
| `--fast-start` | off                                  | Verify only the tail of the audit chain on startup (~1000 entries).    |
| `--log-file`   | none: the log goes to stdout         | Keep the log in this file, 25 MiB at most, with 25 MiB of older lines in `<FILE>.1` and the last error that stopped the daemon, or kept this file from opening, in `<name>.last-error.log`. A longer file that is already there is moved aside whole. On Windows, not inside a state directory that does not exist yet or is still empty: proxd would then refuse that directory and not start. New files get mode `0o600` on Unix, the folder's access list on Windows. Also `PROXENOS_LOG_FILE`; not a config-file key. |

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
http_listen_require_key = true   # ask every caller for the key in <state_dir>/http-listen.key
pool_probe_interval_secs = 30
route_policy = "prefer_local"    # prefer_local|prefer_fastest|prefer_cheapest|prefer_largest_model
log_level = "info"
backend = "keyring"              # keyring|memory
ssh_agent_socket = "/absolute/path/to/agent.sock"   # upstream SSH agent for brokered sandboxes (gortyn/3.2)
```

## Sandbox SSH agent (gortyn/3.2)

Set `ssh_agent_socket = "/absolute/path/to/agent.sock"` in the config file,
then restart proxd. Precedence is `--ssh-agent-socket` →
`PROXENOS_SSH_AGENT_SOCKET` → config file → the daemon's `SSH_AUTH_SOCK`.
A service may not inherit the operator shell's environment, so the explicit
setting is the reliable choice. With no upstream configured, an opted-in
launch answers `unavailable`; an unreachable or failed upstream refuses the
request. Private keys remain in the operator's agent.

Enable **Allow SSH-agent brokering** on a recipe, or register one with
`proxenos-test-client recipe register --name my-agent --agent-brokering`.
This adds a presence capability and a private per-sandbox socket, exposed as
`SSH_AUTH_SOCK=/run/proxenos/agent.sock` on Linux (Firecracker)
and macOS (gortyn/3.3, over the per-VM agent port 52007). Windows (HCS)
refuses it typed. Existing recipes do not opt in automatically.

The existing grant posture applies: `off` bypasses grant evaluation, `audit`
records and permits grant denials, and `on` enforces them. Protocol
restrictions apply in every posture. Identities are filtered by signing-key
coverage under `on`, and every comment is replaced by the key's fingerprint.
Since gortyn/phase-6, at `on` the sandbox door also lists the keys a
human-in-loop allowance covers, in three tiers (standing only, mixed,
allowance only), and such a key's comment carries a fixed pointer after the
fingerprint (`proxenos: some uses may need human approval; why:
/run/proxenos/agent-refusal`, or "… may not be available to this sandbox"
where the sandbox cannot ask); a request only an allowance covers can raise
a Touch ID sheet on a Mac (the `prompt` approval axis, a factor enrolled),
each ask spending one use. Every other key the sandbox door lists, and every
key at `off` and `audit` (in upstream order), carries the "… may not be
available to this sandbox" pointer, because protocol restrictions refuse at
every posture: OpenSSH prints the comment in its signing-failure line, so the
agent learns where to look. The forwarding door and the fleet tenant keep
plain fingerprints.
Every signature passes the shared signing verifier, with any destination
established from the hostbound request or a verified session bind.
Forwarding is refused: `ssh -A` cannot re-export this socket.

Do not mount an operator SSH config with `IdentityAgent` if you expect
`SSH_AUTH_SOCK` to select this broker: OpenSSH reads the user config before
the system config and gives that setting precedence over the environment.
Create warns on a `.ssh` bind into an agent-brokered sandbox, read-only
binds included (ADR 0037). The recipe's network policy still governs
destination connectivity; an agent socket supplies signing access and does
not grant network access.

Git over SSH leaves a `DnsAllowList` sandbox through the same CONNECT proxy
as HTTPS, under a destination the recipe declares with the `Ssh` protocol
(ADR 0037; Linux sandboxes at gortyn/3.2, the VM backends at 3.3). proxd
injects the client side: a system ssh_config stanza
(`/run/proxenos/ssh_config`, included from the image's
`/etc/ssh/ssh_config.d/proxenos.conf`) whose `ProxyCommand` is
`proxenos-agent-entrypoint --egress-connect %h %p`, with
`StrictHostKeyChecking yes` and `IdentityAgent /run/proxenos/agent.sock` when
the socket is present; and a read-only `/run/proxenos/known_hosts`. **The
daemon reads your `~/.ssh/known_hosts` and `/etc/ssh/ssh_known_hosts` at
sandbox create** and copies only the lines for the recipe's declared
`(host, port)`s, including the single terminal-dot spelling accepted by
policy. Applicable wildcard revocations and per-port negations are retained;
unmatched positive aliases are trimmed. Hashed `|1|` lines match declared
exact names. An opaque hashed `@revoked` line suppresses wildcard provisioning
and logs a warning: declare exact recipe destinations to retain matching
trust and revocations. A matching-budget warning likewise leaves the whole
derived store empty; simplify the patterns or declare exact destinations.
If nothing matches, `ssh` inside
the sandbox fails with "Host key verification failed": fix it on the host —
connect once yourself, or `ssh-keyscan` the destination into your own
known_hosts — never by loosening `StrictHostKeyChecking`. **A declared fleet
seat (`<uuid>.mesh`, gortyn/phase-5) is the exception:** its keys come only
from proxd's own host-key pin store (`<state_dir>/ssh/host-pins`). Your
known_hosts can still revoke a key for a seat, but no line of yours vouches
for one: a trusting line of yours (`@cert-authority` included) that would
match a seat is copied with a `!<uuid>.mesh,!<uuid>.mesh.` guard for every
declared seat appended, so it keeps working for everything else, and a
hashed trusting line naming a seat is dropped. To trust a seat, `ssh <uuid>.mesh` once from the
host (that first contact pins it), then relaunch the sandbox; `ssh-keyscan` cannot help. An
unpinned seat is also refused at the proxy (`mesh_seat_unpinned`). The stanza is
convenience, not a control: even if a sandbox overrode it, that
would change nothing about what the proxy admits or what the broker will sign.

`agent.request` records parsed context, grant references, posture and timing;
its `client_capability` describes whether a parsed userauth request established
a destination (`destination_bound` or `destination_unbound`), and is empty for
other message classes. This is observed protocol behavior, not a client-version
guess. The separate `presence_capability` identifies the listener's local
permission. `agent.connection_closed` records termination and request counts. Host-key
pin lookup adds a derived device UUID only for a unique match and never
changes authorization. The canonical recipe content hash is stored in the
sandbox spec and the sandbox-created/recipe-launched audit events.

## IPC discovery

The daemon binds a UDS at the per-UID default path
(`${XDG_RUNTIME_DIR:-${TMPDIR:-/tmp}}/proxenos-${uid}.sock`, mode
`0o600`) and writes the absolute path into `<state_dir>/socket-path`.
Clients read that file to find the socket. Both the socket and the
discovery file are unlinked on graceful shutdown.

A socket that a killed daemon left there is replaced. If a program still
answers on it, the daemon refuses to start and leaves it: most likely that
is a daemon with another state directory. A file, a folder or a link at the
path is refused too, and never deleted.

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
