# proxenos-ssh

The OpenSSH `ProxyCommand` / `KnownHostsCommand` client for the Proxenos
fleet-SSH bridge (gortyn/2.2, P2-10). One binary, three subcommands, one
per hook:

| Subcommand | Hook | What it does |
|---|---|---|
| `dial <host>` | `ProxyCommand … dial "%h"` | Opens a session on the local `proxd`, mints a per-dial `SshDial` capability for that one seat, asks the daemon to dial the fleet-SSH bridge (IPC tag 102), then relays ssh's **own** transport bytes over stdin/stdout until the target closes. `proxd` never terminates SSH. |
| `known-hosts <host>` | `KnownHostsCommand … known-hosts "%h"` | Prints the seat's pinned host keys (tag 103) as invocation-local wildcard `known_hosts` lines. The daemon query is still bound to this one UUID. `%h` rather than `%H` is a FUNCTIONAL choice: `%h` is always the resolved `<uuid>.mesh`, while `%H` is the lookup key — a `HostKeyAlias` or `[host]:port` — the client cannot map to a uuid, so `StrictHostKeyChecking yes` failed. The `*` pattern is safe because OpenSSH feeds the command's stdout only into the in-memory key list for the host currently being verified — nothing is written to any `known_hosts` file. |
| `enable [--force]` | — | Writes `~/.ssh/config.d/proxenos` — two blocks with one body, a first-pass ``Match host "*.mesh,!*$*,!*`*,!*\"*"`` and the same pattern as `Match final host`, each naming this executable in both hooks plus `StrictHostKeyChecking yes` / `UpdateHostKeys no` — and makes sure `~/.ssh/config` reaches it with a global `Include`, moving a buried one above the first `Host`/`Match` block, every other byte preserved. The first-pass block wins the transport for a direct `<uuid>.mesh` target; the final pass lets the block see `HostName` from aliases declared after the Include. Never connects. |

**Requirements:** OpenSSH ≥ 8.5 on the client (`KnownHostsCommand` landed in
8.5, `Match final` in 8.0). An older ssh treats an unknown keyword as a
FATAL error for the whole config — every host, not only `.mesh` — so do not
run `enable` on such a box (`ssh -V` tells; the crate's `ssh -G` tests skip
below the floor for the same reason).

`<host>` is normally the quoted `%h` token: `<device-uuid>.mesh` or a bare
uuid. Direct invocation also accepts `%H`'s `[<device-uuid>.mesh]:port` form.
The daemon resolves **only** device uuids —
a human alias lives in the operator's `~/.ssh/config`:

```
Host odin
    HostName 6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b.mesh
```

## What the include costs

Two blocks, one body. ssh_config keeps the FIRST value it obtains for a
keyword and evaluates `Match final` blocks only on a second pass, which
buys two things and costs two (measured with `ssh -G` on OpenSSH 10.3):

1. The first-pass `Match host` block wins the transport for a direct
   `<uuid>.mesh` target over a later operator `Host *` / `ProxyCommand`
   (or `ProxyJump`). A SHORT alias is still a pass-1 name that `Host *`
   wins — inherent, nothing beats `Host *` on pass one — and the final-pass
   block cannot take it back: such an alias keeps our pins and host-key
   policy but the operator's transport.
2. A globally included `Match final` makes OpenSSH run a second config
   pass for EVERY host, not only `.mesh`, so an operator `Match exec` body
   runs twice per ssh.

The Match exclusions (`!*$*`, `` !*`* ``, `!*\"*`) exist for `ProxyCommand`
alone: OpenSSH runs it through `$SHELL -c`, where those stay active inside
the double-quoted `"%h"`. `KnownHostsCommand` is exec'd directly
(`argv_split` → `subprocess`/`execve`, no shell) and needs none of them.

Host-key policy rides in both blocks: `StrictHostKeyChecking yes` and
`UpdateHostKeys no`, scoped to `*.mesh`. proxd is the host-key authority —
it pins on first connect and refuses a mismatch BEFORE any bytes cross, and
`known-hosts` answers from that pin — so ssh's own trust-on-first-use
prompt has nothing to add, and `UpdateHostKeys` would copy mesh keys into
the operator's real `known_hosts`.

## Exit codes and stderr

- `0` — the target closed cleanly (`closed{eof}`); for `known-hosts`,
  also "no pin yet" (empty output is a state, never an error) and a token
  that is not ours (OpenSSH may ask for names this hook does not own; a
  non-zero exit would terminate the connection).
- `255` — anything ssh should read as "the proxy failed": a refused or
  failed dial, a relay fault, an unreachable daemon (deliberately loud for
  `known-hosts` too — a silent empty answer would degrade the pin to
  trust-on-first-use).
- `2` — clap usage. `1` — a refused `enable` (an existing
  `config.d/proxenos` with other content; `--force` overwrites it and
  never applies to `config`).

Every failure is one stderr line, `proxenos-ssh: <code>: <message>` for a
daemon refusal. ssh inherits the ProxyCommand's stderr, so that line is
what the operator sees when a dial is refused.

## Not a netcat

`dial` keeps relaying after local stdin EOF: the wire has no half-close
frame, so dropping on EOF would discard the target's last bytes. Under
OpenSSH the ProxyCommand's lifetime is signal-terminated at session end,
so nothing lingers; a manual `proxenos-ssh dial … < file` does not exit
on its own.

## Daemon discovery

The test-client's: `--socket` ▸ `--state-dir` ▸
`proxenos_store::default_state_dir()`, then `<state_dir>/socket-path`
(Unix); `--pipe` ▸ `proxenos_ipc::default_pipe_name()` (Windows). The
globals are accepted before or after the subcommand, and `enable` writes
the ones it was invoked with into BOTH hook lines, so
`proxenos-ssh --state-dir /absolute/X enable` yields an include that reads
`ProxyCommand "…/proxenos-ssh" --state-dir "/absolute/X" dial "%h"` — the selfhost
seats (state under `~/.proxenos/selfhost/state`) need exactly this, and
regenerating with `--force` must repeat the same flags.
`proxenos-store` is linked for that one derivation; it brings sqlx along.

## Host-key pins

Pins live in `<state_dir>/ssh/host-pins` (OpenSSH `known_hosts` format).
A mismatch is refused by the daemon **before** any bytes flow, naming the
seat; the remedy is stock `ssh-keygen -R <uuid>.mesh -f <that file>`.
