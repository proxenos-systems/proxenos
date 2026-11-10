# proxenos-ssh

The OpenSSH `ProxyCommand` / `KnownHostsCommand` client for the Proxenos
fleet-SSH bridge (gortyn/2.2, P2-10). One binary, three subcommands, one
per hook:

| Subcommand | Hook | What it does |
|---|---|---|
| `dial <host>` | `ProxyCommand … dial -- '%h'` | Opens a session on the local `proxd`, mints a per-dial `SshDial` capability for that one seat, asks the daemon to dial the fleet-SSH bridge (IPC tag 102), then relays ssh's **own** transport bytes over stdin/stdout until the target closes. `proxd` never terminates SSH. |
| `known-hosts <host>` | `KnownHostsCommand … known-hosts -- '%h'` | Prints the seat's pinned host keys (tag 103) as invocation-local wildcard `known_hosts` lines. The daemon query is still bound to this one UUID. `%h` rather than `%H` is a FUNCTIONAL choice: `%h` is always the resolved `<uuid>.mesh`, while `%H` is the lookup key — a `HostKeyAlias` or `[host]:port` — the client cannot map to a uuid, so `StrictHostKeyChecking yes` failed. The `*` pattern is safe because OpenSSH feeds the command's stdout only into the in-memory key list for the host currently being verified — nothing is written to any `known_hosts` file. |
| `enable [--force] [--identity-agent]` | — | Writes `~/.ssh/config.d/proxenos` — two blocks with one body, a first-pass ``Match host "*.mesh,!*$*,!*`*,!*'*"`` and the same pattern as `Match final host`, each naming this executable in both hooks with `%h` after `--` (Windows: `"%h"` and ``!*\"*`` in place of `'%h'` and `!*'*`, below) plus `StrictHostKeyChecking yes` / `UpdateHostKeys no` — and makes sure `~/.ssh/config` reaches it with a global `Include`, moving a buried one — below a `Host`/`Match` block or ANY top-level directive, since ssh keeps the first value it obtains — to the top, every other byte preserved (a glob or multi-pattern Include stays put and gets the exact line on top instead). The first-pass block wins the transport for a direct `<uuid>.mesh` target; the final pass lets the block see `HostName` from aliases declared after the Include. `--identity-agent` adds the live `IdentityAgent` line (below). Never connects: filesystem work on `~/.ssh`, plus — under `--identity-agent` — a read of the daemon's discovery file and an `lstat` each of the door's socket and its directory (on Windows, a listing of the pipe namespace for the door's pipe). |

**Requirements:** OpenSSH ≥ 8.5 on the client (`KnownHostsCommand` landed in
8.5, `Match final` in 8.0). An older ssh treats an unknown keyword as a
FATAL error for the whole config — every host, not only `.mesh` — so do not
run `enable` on such a box (`ssh -V` tells; the crate's `ssh -G` tests skip
below the floor for the same reason).

`<host>` is normally the quoted `%h` token, after `--`: `<device-uuid>.mesh`
or a bare uuid. Direct invocation also accepts `%H`'s
`[<device-uuid>.mesh]:port` form, with or without the `--`. Both doors refuse
(exit 255, before any daemon contact) a host argument that is not a plain
hostname — anything but ASCII letters, digits, `.`, `-`, `_`, `:`, `[` and
`]`, whitespace anywhere included — and clap refuses a second one (exit 2);
after `--` that includes anything shaped like an option. Every such token is
refused, never answered "not ours": it names no seat (a seat's `%h` is
`<device-uuid>.mesh`), and on Windows a "not ours" answer could let the two
doors disagree about the same name. Under a broader Match of your own that
wires `known-hosts` to other hosts, a name that is not plain (an IPv6
literal with a zone id, an IDN) gets 255 too, which ends that connection.
That check judges only what reaches proxenos-ssh's argv: on Unix,
`ProxyCommand`'s shell runs BEFORE proxenos-ssh, so for `dial` it cannot
stop a shell breakout — the include's Match line is the only Unix boundary
there. It bounds what a split that involves no shell delivers:
`KnownHostsCommand`, and both hooks on Windows.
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

Host-key policy rides in both blocks: `StrictHostKeyChecking yes` and
`UpdateHostKeys no`, scoped to `*.mesh`. proxd is the host-key authority —
it pins on first connect and refuses a mismatch BEFORE any bytes cross, and
`known-hosts` answers from that pin — so ssh's own trust-on-first-use
prompt has nothing to add, and `UpdateHostKeys` would copy mesh keys into
the operator's real `known_hosts`.

## Quoting `%h`

ssh substitutes `%h` without escaping it, so the quoting around `%h` and the
Match line decide what a hostname can do to the hooks. The trust boundary:

- **The Match line filters the name ssh is GIVEN** — on the command line or
  with `-o HostName=`. MEASURED: every client measured refuses `"`, `'` and
  a space in a command-line hostname ("hostname contains invalid
  characters", exit 255; OpenSSH 8.9p1, 9.2p1, 9.6p1, 10.0p2, 10.3p1 and
  Windows 9.5p2), and the `-o` parser strips quotes
  (`-o 'HostName=x"|true|".mesh'` resolves to `x|true|.mesh`). That is the
  CVE-2023-51385 check, upstream since 9.6p1; the Ubuntu 22.04 8.9p1 and
  Debian 12 9.2p1 builds carry it as distro backports, while vanilla
  8.5–9.5 and Windows OpenSSH before 9.5 accept those characters on the
  command line. On Unix the `!*'*` exclusion still holds there; on Windows
  a command-line `"` can split `"%h"` on such a client, and `--` is the
  defence (below).
- **A `HostName` line in your own ssh config is trusted like a
  `ProxyCommand` you wrote.** A hostile byte reaches `%h` only that way.
  Pass one matches a `.mesh` ALIAS by its name, before a `HostName` declared
  below the Include is read, so under `Host box.mesh` a hostile `HostName`
  reaches `%h` unfiltered (the final pass, which hooks a short alias, does
  see the `HostName`). Do not paste untrusted hostnames into `HostName`.

Both forms put `--` before `%h`, so nothing a hostname holds is ever read as
an option.

- **Unix: `'%h'`, excluding `!*'*`.** OpenSSH runs `ProxyCommand` through
  `$SHELL -c`; inside single quotes POSIX sh reads `$`, backticks, `"`, `\`
  and spaces literally, and only a `'` ends them — so the Match line keeps
  any hostname holding `'` away from both hooks, and keeps `!*$*` and
  `` !*`* `` as defense in depth. `KnownHostsCommand` is exec'd directly:
  OpenSSH's own `argv_split` strips the quotes and expands `%h` per argument
  afterwards. MEASURED (OpenSSH 8.9p1, 9.2p1, 9.6p1, 10.0p2; ProxyCommand
  also on 10.3p1), for short aliases hooked on the final pass: `a'b.mesh`
  gets no hook; `a"b.mesh` and `a b.mesh` reach both hooks as ONE literal
  argument. There is deliberately no `"` exclusion: the Match parser of
  OpenSSH 8.5–9.8 truncates the pattern list at an escaped `\"`, which would
  silently drop the `'` exclusion after it.
- **Windows: `"%h"`, the pre-fix Match line.** Windows OpenSSH starts
  `ProxyCommand` directly, with no shell (MEASURED, 9.5p2: an injected `&`
  command did not run), and a single quote is not a quote to Windows
  argument parsing. Its ``!*\"*`` exclusion is dead on 9.5p2 as on every
  8.5–9.8 parser, so a `"` in a HostName splits the arguments proxenos-ssh
  receives — and clap reads a global flag after the subcommand. MEASURED on
  Windows OpenSSH 9.5p2 with the 0.29.0 client: a HostName ending
  `.mesh" --state-dir=C:/probe-nx.mesh` had `dial "%h"` accept the appended
  flag after a valid uuid (a `--pipe=` would redirect the dial); under
  `dial -- "%h"` the same HostName is a usage error ("unexpected argument",
  exit 2), and a plain HostName dials as before. In general, after `--` a
  split HostName either becomes a second argument (refused, exit 2) or —
  Windows argument parsing joins adjacent quoted runs, so paired quotes
  vanish — loses its quotes and stays one argument; it is never read as an
  option.
- **An include written by proxenos-ssh 0.27.0 through 0.29.0** (the template
  those releases share) double-quoted `%h` with no `--` on both platforms,
  and on Unix relied on the ``!*\"*`` exclusion OpenSSH 8.5–9.8 ignores —
  there a HostName such as `x"|cmd|".mesh` ran `cmd` in a shell. While
  `~/.ssh/config.d/proxenos` has a ProxyCommand hook line in that form
  (judged from the hook line, so a hand-edited old include counts too),
  every `dial` prints ONE stderr line — worded "if your ssh config includes
  it", since `dial` cannot tell — naming the command to run: the include's
  own daemon flags, `--identity-agent` if it has a live line (not on
  Windows), and `--force` when it can tell a plain update will not apply (a
  hand edit, a door line on Windows, a `dial` run from another executable).
  It cannot see which `proxenos-ssh` your PATH runs (a moved door adds
  `--force`, and has its own line below); a plain `enable` that cannot apply
  asks for `--force` itself. Best effort: it never
  fails a dial, and `known-hosts` stays silent.
  Re-running `proxenos-ssh enable` from the same executable path, with the
  SAME daemon flags (and `--identity-agent` if the include has the line),
  upgrades it without `--force`, with a one-line notice naming the risk the
  update closed. With any other difference — another executable path (a
  versioned install path such as a Homebrew Cellar or nix store path changes
  on every upgrade), other flags, another door — it still needs `--force`,
  which reads the file as one of its own: it names the flag or door change
  AND the closed risk. A hand-edited file, or an include written by 0.26.0
  or earlier (an older template), needs `--force` too, and is replaced under
  the neutral "did not write" notice.

## `--identity-agent`: the host agent door (gortyn/4.4)

`enable --identity-agent` appends a fifth directive, `IdentityAgent "<door>"`,
to the ONE body both blocks share, so for hosts named `*.mesh` ssh asks this
seat's **host agent door** instead of your own agent. The door forwards each
request over the mesh to the key-holding seat named by the daemon's
`ssh_agent_forward_seat`, under that seat's grant verdict — it is the
`ForwardAgent yes` replacement. The full guide, with the trust statement, the
turn-on and turn-off order and the measured precedence table, is
[`docs/user/ssh-agent-forwarding.md`](../../docs/user/ssh-agent-forwarding.md).
What `enable` itself does and does not do:

- **The door is the daemon socket's sibling**, `<dir>/<stem>-agent.sock`, from
  the one derivation the daemon binds by (`proxenos_ipc::agent_door_socket_path`)
  over the socket path `enable` already resolves — `--socket`, else what the
  daemon WROTE into `<state_dir>/socket-path`. It is never re-derived from this
  process's environment: a launchd-started daemon and a login shell see
  different `TMPDIR`s.
- **It refuses unless that socket exists AND is proxd's** — two `lstat`s, held
  to the standard the daemon binds the door by: a socket (a regular file, a
  directory and a symlink all refuse), owned by you at exactly `0600`, inside a
  real directory that is yours with no group or other bits — before `~/.ssh`
  is touched. "A socket is there" is not "proxd put it there": where the
  daemon's socket fell back to a world-writable directory (`/tmp`, with
  neither `XDG_RUNTIME_DIR` nor `TMPDIR` set) another local user could place
  that socket, and ssh would hand them your `.mesh` agent traffic. proxd opens
  the door only while the forward seat is set, so this covers the flag, env and
  file legs alike and fails closed when the key is written but proxd has not
  restarted. A dangling line is the hazard: ssh does NOT fall back to your own
  agent, so your keys vanish for every `.mesh` host. What an `lstat` cannot see
  is a socket file a CRASHED proxd left behind — telling that from a live door
  means connecting.
- **It cannot tell whether the door is ARMED.** Arming is a separate capability
  step (`proxenos-test-client cap arm-agent-forward <SEAT_UUID>`); `enable`
  prints the command. An unarmed door answers `agent refused operation`.
- **The path is FROZEN at `enable` time**, unlike the two hooks, which re-read
  the daemon's socket path on every dial. If proxd's socket path changes (a
  different `XDG_RUNTIME_DIR`), re-run `enable --force --identity-agent`.
  `dial` says so: on Unix, while the include's live line names a door other
  than the one the daemon's CURRENT socket path derives (compared as paths,
  never resolved), every `dial` prints ONE stderr line naming both paths and
  that command, with the hook's daemon flags, and the alternative of
  `enable --force` without the flag, which drops the line (the new door may
  not exist yet, and `dial` does not look). Best effort, like the
  stale-template line: never a failure or an exit-code change, `known-hosts`
  stays silent, and it reads the `HOME` include, which may not be the one ssh
  read (`docs/future/0139`); it cannot see an earlier `IdentityAgent` of yours
  that wins, or a door at the same path that proxd closed, and it says nothing
  for an include whose hook line it cannot read or whose `IdentityAgent` value
  is not an absolute path (`none`, `SSH_AUTH_SOCK`: your own choice). A `dial`
  run by hand with daemon flags other than the include's compares against
  that other daemon's door and can warn falsely. An
  absolute path you set by hand to another agent does warn, and its command
  would replace that agent with the door.
- **Switching variants needs `--force`**, and a forced regenerate NAMES the
  flip in both directions: a bare `enable --force` — the documented upgrade
  step — would otherwise drop a live line in silence.
- **It loses to an `IdentityAgent` ssh obtained earlier** (first value wins): a
  direct `<uuid>.mesh` name gets the door; a short alias under a `Host *`
  `IdentityAgent` of yours keeps your agent unless the alias's own block
  carries the line above that `Host *`. Pinned against real OpenSSH by
  `openssh_identity_agent_precedence_direct_name_versus_short_alias`. A
  TOP-LEVEL `IdentityAgent` in `~/.ssh/config` does not win: `enable` puts its
  Include above every directive (`openssh_enable_takes_the_door_back_from_a_top_level_identity_agent`);
  one set inside another file you `Include` first is outside its view.
- The value takes the same refusals as the flag paths — absolute, no leading
  `~`, none of `% $ " \` or a newline — because `IdentityAgent` expands
  `%h`-style tokens, `${VAR}` and `~` (measured).
- **On Windows** (gortyn/8.3) the door is the `-agent` twin of proxd's pipe
  (`--pipe`, else `\\.\pipe\proxenos`). It is checked by LISTING the pipe
  namespace, never by opening the pipe, and written as `IdentityAgent
  "//./pipe/<name>-agent"`. Measured on Windows OpenSSH 9.5p2: its config
  parser folds `\\` to `\` even inside quotes, so the pipe's own spelling
  never reaches the pipe, while forward slashes do. The check proves only
  that a pipe of that name exists: without a handle there is no owner to read
  (the gortyn/phase-8 PRD's Q-2).

## Exit codes and stderr

- `0` — the target closed cleanly (`closed{eof}`); on Windows, also the
  end of the driver's input, EOF or a stdin read error ("Not a netcat";
  2026-11-10: that end can instead exit 255 with one `stdout:` line,
  `owed/release-readiness/t13/82`);
  for `known-hosts`,
  also "no pin yet" (empty output is a state, never an error) and a plain
  token that is not ours (OpenSSH may ask for names this hook does not own;
  a non-zero exit would terminate the connection).
- `255` — anything ssh should read as "the proxy failed": a refused or
  failed dial, a relay fault, an unreachable daemon (deliberately loud for
  `known-hosts` too — a silent empty answer would degrade the pin to
  trust-on-first-use), and on both doors a host argument that is not a
  plain hostname; on Unix, also the silent end of a relay whose stdout pipe
  has lost its reader, the usual end of an OpenSSH session, whose status
  ssh no longer reads ("Not a netcat").
- `2` — clap usage, a second host argument included (after `--`, an appended
  `--pipe=…` is one). `1` — a refused `enable` (an existing
  `config.d/proxenos` with other content; `--force` overwrites it and
  never applies to `config`).

Every failure but a clap usage error (exit 2) and that silent end is one
stderr line (after `dial`'s stale-include warning, if any),
`proxenos-ssh: <code>: <message>` for a daemon refusal. ssh inherits the
ProxyCommand's stderr, so that line is what the operator sees when a dial
is refused.

## Not a netcat

On Unix, `dial` keeps relaying after local stdin EOF: the wire has no
half-close frame, so dropping on EOF would discard the target's last
bytes. `dial` ends, silently with exit 255, once no process holds the read
end of its stdout pipe, whichever process held it (ssh, or under
ControlPersist its mux master; the parent is not consulted). That is how a
session usually ends, since OpenSSH closes the pipe before it signals its
ProxyCommand, and it also ends the dial of an ssh that was killed or
crashed and signals nothing.
A manual `proxenos-ssh dial … < file` still does not exit when its input
ends; on the local side only a stdout pipe losing its reader ends it
(`docs/future/0146`).

On Windows (since 2026-10-26, owed/gortyn/phase-8/04) local stdin EOF
ends the relay, exit 0. No signal reaches a ProxyCommand whose ssh.exe
died, so EOF is the only notice the dial gets; Win32-OpenSSH closes the
ProxyCommand's stdin only when ssh.exe is exiting or dead. A piped manual
driver there loses whatever the target sends after its input ends, and
the exit is still 0: on Windows exit 0 means the input ended, not that
the reply is complete. Any end of the driver's input counts, EOF and a
stdin read error alike.
(2026-11-10: when the driver also closes the dial's stdout and a write of
the target's bytes fails, the dial can instead print one `stdout:` line and
exit 255; measured with a stub driver, not with Win32-OpenSSH:
`owed/release-readiness/t13/82`.)

## Daemon discovery

The test-client's: `--socket` ▸ `--state-dir` ▸
`proxenos_store::default_state_dir()`, then `<state_dir>/socket-path`
(Unix); `--pipe` ▸ `proxenos_ipc::default_pipe_name()` (Windows). The
globals are accepted before or after the subcommand, and `enable` writes
the ones it was invoked with into BOTH hook lines, so
`proxenos-ssh --state-dir /absolute/X enable` yields an include that reads
`ProxyCommand "…/proxenos-ssh" --state-dir "/absolute/X" dial -- '%h'` — the selfhost
seats (state under `~/.proxenos/selfhost/state`) need exactly this, and
regenerating with `--force` must repeat the same flags.
`proxenos-store` is linked for that one derivation; it brings sqlx along.

## Host-key pins

Pins live in `<state_dir>/ssh/host-pins` (OpenSSH `known_hosts` format).
A mismatch is refused by the daemon **before** any bytes flow, naming the
seat; the remedy is stock `ssh-keygen -R <uuid>.mesh -f <that file>`.
