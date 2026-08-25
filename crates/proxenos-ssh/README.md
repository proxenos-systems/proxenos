# proxenos-ssh

The OpenSSH `ProxyCommand` / `KnownHostsCommand` client for the Proxenos
fleet-SSH bridge (gortyn/2.2, P2-10). One binary, three subcommands, one
per hook:

| Subcommand | Hook | What it does |
|---|---|---|
| `dial <host>` | `ProxyCommand … dial "%h"` | Opens a session on the local `proxd`, mints a per-dial `SshDial` capability for that one seat, asks the daemon to dial the fleet-SSH bridge (IPC tag 102), then relays ssh's **own** transport bytes over stdin/stdout until the target closes. `proxd` never terminates SSH. |
| `known-hosts <host>` | `KnownHostsCommand … known-hosts "%h"` | Prints the seat's pinned host keys (tag 103) as invocation-local wildcard `known_hosts` lines. The daemon query is still bound to this one UUID; the wildcard lets the returned pin match an alias, `HostKeyAlias`, or non-default port without interpolating OpenSSH's unescaped `%H` into a shell command. |
| `enable [--force]` | — | Writes `~/.ssh/config.d/proxenos` (a `Match final host "*.mesh"` block naming this executable) and makes sure `~/.ssh/config` reaches it with a global `Include` — moving a buried one above the first `Host`/`Match` block, every other byte preserved. The final pass lets the block see `HostName` from aliases declared after the Include. Never connects. |

`<host>` is normally the quoted `%h` token: `<device-uuid>.mesh` or a bare
uuid. Direct invocation also accepts `%H`'s `[<device-uuid>.mesh]:port` form.
The daemon resolves **only** device uuids —
a human alias lives in the operator's `~/.ssh/config`:

```
Host odin
    HostName 6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b.mesh
```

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
globals are accepted before or after the subcommand, so an include for a
second daemon reads `ProxyCommand "…/proxenos-ssh" --state-dir X dial "%h"`.
`proxenos-store` is linked for that one derivation; it brings sqlx along.

## Host-key pins

Pins live in `<state_dir>/ssh/host-pins` (OpenSSH `known_hosts` format).
A mismatch is refused by the daemon **before** any bytes flow, naming the
seat; the remedy is stock `ssh-keygen -R <uuid>.mesh -f <that file>`.
