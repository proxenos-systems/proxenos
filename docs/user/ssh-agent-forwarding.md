# SSH-agent forwarding over the mesh (the host agent door)

This guide is for the seat you sit at. It replaces `ForwardAgent yes`: instead
of copying your agent's socket onto a remote host and trusting everything that
runs there, this seat opens its OWN agent socket — the **host agent door** —
and every request that arrives at it is carried over the mesh to a seat that
holds the keys, which decides what it will sign. Nothing about your keys moves;
this seat never had them.

Three seats, named the way the rest of this page names them:

| | Role |
|---|---|
| **R** | This seat — the one you run `ssh` from. It holds no keys. It runs the host agent door. |
| **K** | The **key-holding** seat: it holds the private keys, serves `proxenos/ssh-agent/1` (`[mesh] serve_ssh_agent = true`), and its signed grant decides what R may use. |
| **T** | The **target** you are logging in to: a `<device-uuid>.mesh` host, reached through the fleet-SSH bridge. |

K's answer is the control. R's door adds no authority of its own: it forwards,
and K's `ssh-signing` grant record — which names R as a requester, and names
the keys — decides. That verdict is enforced at every grant posture K runs in.

## Read this first: who can use the door

The door's only admission check is the **uid**. It is a Unix socket beside the
daemon's own IPC socket, in the daemon's runtime directory, and it admits any
peer running as the user proxd runs as.

So, while the door is open:

- **Every process at this uid that can reach the daemon's runtime directory
  can ask K to sign**, and its requests are indistinguishable from the ones
  you make by hand. An un-sandboxed harness you started is in that set.
- **A process at this uid can turn the door ON** without you: it can write the
  launch default, restart the daemon, and arm the pair through the owner's IPC
  authority it already shares. "I hand-edited the config file" is a control
  against the app and against IPC callers — not against a process running as
  you.
- **A sandbox is NOT in that set**, unless you bind the daemon's runtime
  directory into it yourself. proxd WARNs at sandbox create when a bind covers
  the daemon's state or runtime directory, read-only binds included.
- The controls that stand OUTSIDE this uid are **K's requester row** — the
  grant record that names R and the keys — and an **organization ceiling**.
  Those are the ones that still hold if this machine is not what you think
  it is.
- **K's approver cannot see whether R's door is on.** Approving a grant that
  names R as a requester authorizes everything at R's uid, for the life of
  that record's window.

The daemon says the same thing at startup, once, at WARN:

```
the host agent door is OPEN: every process at this uid can ask the named seat
to sign, under the owner's capabilities, and its requests are
indistinguishable from the operator's own
```

Default off. Turn it on when the trade above is one you mean to make.

## Where the door's socket is

It is the daemon IPC socket's **sibling** in the daemon's runtime directory —
`<dir>/proxenos-<uid>.sock` gives `<dir>/proxenos-<uid>-agent.sock`. Configuring
the door refuses startup if the runtime directory is lexically at or under
the state directory, which sandboxes routinely receive. An explicit bind
exposing the runtime directory is still permitted after N12 warns, read-only
included. It gives that sandbox access to the owner listeners, and its host-door
requests carry the same absent attestation slot as your own. The key-holding
seat cannot use that slot to distinguish it from your shell; see
[`future/0125`](../future/0125-kernel-assisted-peer-namespace-check-on-the-owner-authority-listeners.md).

- Linux: `/run/user/<uid>/proxenos-<uid>-agent.sock`
- macOS: under the per-user temporary directory,
  `/var/folders/…/T/proxenos-<uid>-agent.sock`

Three ways to learn the exact path on a seat:

1. The startup WARN above carries it as `path=…`.
2. From the daemon's own discovery file:

   ```sh
   sed 's/\.sock$/-agent.sock/' "$STATE_DIR/socket-path"
   ```

3. `proxenos-ssh enable --identity-agent` prints the path it wrote.

Why there, measured on a Linux seat: with the door under the state directory,
a probe inside a container-tier sandbox holding a READ-ONLY bind of that
directory reached the door and was admitted; with the door in the runtime
directory, the same probe finds no door through that bind. The observation is
in
[`docs/prds/gortyn/results/M4.4-door-location.md`](../prds/gortyn/results/M4.4-door-location.md).

## Turning it on

In this order. Step 5 refuses unless step 2 has already happened.

### 1. On K — the seat with the keys

K serves the tenant (`[mesh] serve_ssh_agent = true`, with a resolvable
`ssh_agent_socket`), and an installed `ssh-signing` grant record names **R's
device uuid** as a requester and names the keys R may use. Composing,
approving and installing that record is the grant ceremony; reviewing it before
serving is
[`docs/prds/gortyn/phase-1-grant-arming-runbook.md`](../prds/gortyn/phase-1-grant-arming-runbook.md)
§4a. Nothing you do on R can widen it.

### 2. On R — name the seat, and restart

`ssh_agent_forward_seat` names K. It is a **top-level** key in
`<state_dir>/config.toml`:

```toml
ssh_agent_forward_seat = "6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b"

[mesh]
# … the rest of your mesh table
```

**Put it above every `[…]` table.** A top-level key written after a table
header belongs to that table in TOML, and the daemon refuses to start on an
unknown key inside `[mesh]`.

The flag `--ssh-agent-forward-seat` and the environment variable
`PROXENOS_SSH_AGENT_FORWARD_SEAT` set the same thing and win over the file.
The uuid must be canonical — lowercase, hyphenated, 36 characters, exactly as
`proxenos-test-client fleet view` spells it. It is refused rather than
rewritten.

Restart proxd. It refuses to start, naming the key and where the value came
from, when:

- the value is not a canonical device uuid;
- there is no `[mesh]` table;
- the value names **this** seat;
- (Windows) the door's pipe name — the `-agent` twin of proxd's own pipe — is
  already held: by a proxd that has not finished exiting (if you just
  restarted it, start it again once the old one is gone), by a second proxd
  (perhaps another user's), or by something squatting the name;
- (Windows) proxd's pipe name is one Windows rewrites when it opens it (a
  `/`, or a trailing dot or space), so the door's name could not be checked
  as written. The default `\\.\pipe\proxenos` never is; `proxenos-ssh
  enable --identity-agent` refuses the same names given with `--pipe`;
- (Unix) the runtime directory is not a real directory, owned by this user, at
  mode 0700 — which is what you get with neither `XDG_RUNTIME_DIR` nor `TMPDIR` set
  (a systemd system unit, `sudo`, `cron`), because the path then falls back to
  `/tmp`. The refusal names the remedy;
- the runtime directory is at or under `--state-dir`. Point `XDG_RUNTIME_DIR`
  at a private directory outside `--state-dir`. This check compares path
  components, including relative paths and `..`, without resolving symlinks;
  avoid aliases that put the runtime directory inside state. A state directory
  below the runtime directory is allowed: its bind cannot expose the sockets
  above it.

When setting `XDG_RUNTIME_DIR`, choose an existing private directory whose
ancestors other users cannot replace. The daemon and `enable` check the runtime
directory itself, not the ancestor chain. `IdentityAgent` freezes the socket
path at enable time; keeping that path trustworthy afterwards requires the
directory and everything above it to remain protected from other users'
writes and renames. A shared writable ancestor needs sticky-bit protection,
as `/tmp` has. A private child of a shared directory without that protection
is insufficient: another user could rename the child and put their own agent
at the frozen path. The deferred startup check is recorded in
[`future/0127`](../future/0127-runtime-directory-ancestor-check-is-a-misconfiguration-fail-fast.md).

A successful start logs the OPEN warning above. The door exists now, and
refuses every request until the next step.

### 3. On R — arm the door

The key declares the socket; **the pair supplies the authority.** Arming issues
two ordinary owner capabilities, which is also why disarming is an ordinary
revoke:

```sh
proxenos-test-client cap arm-agent-forward <SEAT_UUID>
```

`<SEAT_UUID>` is K's device uuid — the same value you put in the config.
The command issues the `agent_forward` half covering that one seat, then the
`agent_brokering` half, both User-bound, both with the label
`ssh-agent-forward:<seat>`, neither with an expiry. It prints JSON:

```json
{
  "seat": "6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b",
  "label": "ssh-agent-forward:6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b",
  "agent_forward": { "capability_id": "…", "state": "issued" },
  "agent_brokering": { "capability_id": "…", "state": "issued" }
}
```

Each half is judged on its own. `"state": "reused"` means a live half already
qualified and a second was not issued — the `agent_brokering` half carries no
seat, so one of them serves every seat you arm. When **both** halves are
already live, the command refuses and names every qualifying id with its
revoke command. Manual issuance or concurrent arms can leave duplicate grants;
a surviving pair still arms the door. It also refuses to reuse a half that
carries an expiry, rather than guess whether the expiry is still in the future.

If the second issue fails, the first one stands: the message names the id that
landed, and re-running the command completes the pair.

### 4. Check the door before you point ssh at it

```sh
SSH_AUTH_SOCK=<door path> ssh-add -l
```

MEASURED with Apple OpenSSH_10.3p1 (LibreSSL 3.3.6), and rechecked with
isolated reply fixtures on 2026-09-20: the client's words distinguish a failure
reply from an empty identities reply. They do not identify a unique cause.

| What `ssh-add -l` prints | What the reply establishes |
|---|---|
| `error fetching identities: agent refused operation` (exit 1) | The identities request failed. An unarmed door is one cause; forwarding, policy, or upstream failures can also produce this reply. Check R's refusal reason and, when contacted, K's audit before re-arming or changing grants. |
| `The agent has no identities.` | A successful identities reply listed zero keys. K's upstream may be empty or locked, or coverage and prompt rules may withhold its keys. Check K's agent and the recorded coverage before changing a grant. |
| One or more key lines | Armed, and those are the keys K will offer you. |

### 5. On R — point ssh at the door

```sh
proxenos-ssh enable --identity-agent
```

This adds the line `IdentityAgent "<door>"` to BOTH `Match` blocks of
`~/.ssh/config.d/proxenos` (and swaps the "not set" comment for one saying the
line is live), so that for hosts named `*.mesh` ssh asks the door instead of
your own agent. If
you already have that include, add `--force`; a forced regenerate says out loud
which way the `IdentityAgent` line flipped, in both directions.

`enable` refuses, before it touches `~/.ssh`, when:

- (Windows) the door's pipe does not exist — checked by listing the pipe
  namespace, never by opening the pipe;
- it cannot read `<state_dir>/socket-path` (proxd is not running with that
  state dir);
- the door's socket does not exist at the derived path;
- the socket is there but is not proxd's: it is not yours at mode `0600`, or
  the directory holding it is not a real directory of yours with no group or
  other access. proxd refuses to open the door anywhere else, so a socket in a
  directory other users can write (`/tmp`, when neither `XDG_RUNTIME_DIR` nor
  `TMPDIR` is set) is one anybody could have put there — and pointing ssh at
  it would hand them your `.mesh` agent traffic.

Those checks are `lstat`s — `enable` never connects. Two things it
therefore cannot see: a socket file left behind by a proxd that **crashed**,
and whether the door is **armed**. It prints the arm command on success for
that reason.

The path is **frozen** into the file at `enable` time, unlike the two hook
lines, which re-read the daemon's socket path on every dial. If proxd's socket
path ever changes — a different `XDG_RUNTIME_DIR`, a different state dir — re-run
`proxenos-ssh enable --force --identity-agent`. When the runtime directory is
what moved (the hooks still find proxd through the same state dir), every `.mesh`
connection prints a `proxenos-ssh: warning:` line naming the old and the new
door and that command while they differ — or, if you no longer want the line,
`enable --force` without `--identity-agent`, which drops it.

## Which hosts the line actually wins

ssh keeps the **first** value it obtains for a keyword, and it evaluates
`Match final` blocks only on a second pass. So the honest statement is: *a live
line replaces your agent for hosts named `*.mesh`, and it loses to any
`IdentityAgent` ssh obtained earlier.* A short alias — `Host odin` with
`HostName <uuid>.mesh` — is not a `*.mesh` name on the first pass, which is
where a `Host *` of yours is read.

MEASURED 2026-09-19 with `ssh -G` on Apple OpenSSH_10.3p1 (LibreSSL 3.3.6),
and pinned as a regression by
`openssh_identity_agent_precedence_direct_name_versus_short_alias`
(`crates/proxenos-ssh/src/enable.rs`), which re-runs these rows against
the ssh on the machine running the test suite (row 10 was added 2026-09-23):

| # | You ask ssh for | Your `~/.ssh/config` | ssh uses |
|---|---|---|---|
| 1 | `<uuid>.mesh` | the Include above your `Host * IdentityAgent` | **the door** |
| 2 | a short alias | the alias, then your `Host * IdentityAgent` | your agent |
| 3 | a short alias | the alias block carries the door's line, above your `Host *` | **the door** |
| 4 | a short alias | the alias block carries the door's line, below your `Host *` | your agent |
| 5 | `<uuid>.mesh` | your `Host * IdentityAgent` above the Include | your agent |
| 6 | `<uuid>.mesh` | the door's line only in the `Match final` block | your agent |
| 7 | a host that is not `*.mesh` | the Include and your `Host * IdentityAgent` | your agent |
| 8 | a short alias | the Include, and no `IdentityAgent` of your own anywhere | **the door** |
| 9 | a host that is not `*.mesh` | the Include, and no `IdentityAgent` of your own | no `IdentityAgent` at all |
| 10 | `<uuid>.mesh` | a top-level `IdentityAgent` of yours above the Include | your agent |

Rows 1, 3, 6, 7, 8 and 9 are about what `enable` writes — the include's body
goes into BOTH blocks (row 6 is the variant that would lose), and `enable`
hoists the `Include` line above your first `Host`/`Match` block and above any
top-level directive (which is what wins row 1 and prevents rows 5 and 10).
Rows 2, 4, 5 and 10 are OpenSSH's own rule.

**The alias workaround (row 3).** If you reach K's targets through a short
alias and you have a `Host *  IdentityAgent` of your own, put the door's line
in the alias's own block, above that `Host *`:

```
Host tunnel
    HostName 6f2a1c3e-9b4d-4e8f-8a1b-2c3d4e5f6a7b.mesh
    IdentityAgent "/run/user/1000/proxenos-1000-agent.sock"

Host *
    IdentityAgent /my/own/agent.sock
```

That block is yours: `enable` never writes to `~/.ssh/config` beyond the
`Include` line, so it will not maintain the path for you. If proxd's socket
path changes, this copy is one more place to fix.

## What you get through the door

`ssh-add -l` through the door lists **only the keys K's grant covers** for this
seat. Two things are deliberately missing from that list:

- keys K holds that R's requester row does not name;
- keys covered only by a **prompt-marked** record — a record that asks a human
  to approve each use. Cross-seat prompting does not exist yet, so such a key
  is withheld from the list rather than offered and then refused.

And a listed key still has to be one **T** accepts. If T's `authorized_keys`
names a key K will not offer, you get `Permission denied (publickey)` with
nothing wrong at either end of the mesh.

MEASURED (2026-09-20, Apple OpenSSH_10.3p1 on mac-dev and OpenSSH_10.2p1 on
odin-dev, on a recording relay —
[`M4.4-probes.md`](../prds/gortyn/results/M4.4-probes.md), probe 1): a stock
client does **not** ask the agent to sign with a key the agent did not list.
It reaches the agent, offers the key T would accept, and then fails with no
sign request on the wire at all — for a plain key and for a certificate
identity alike. (A certificate changes nothing the door sees: the sign request
carries the plain key, never the certificate.) That is an observation about
two OpenSSH builds, not a control. K's verdict is the control: an unlisted key
is one K refuses to sign with, whatever a client asks.

## ControlMaster and revocation

A multiplexed session does **no new user authentication**. So revoking the
door's authority stops the *next* request — including on a connection that is
already open — but it does not close a session that is already up, and it does
not close a `ControlMaster` that later sessions are riding.

Close the master yourself:

```sh
ssh -O exit <host>
```

The include's commented `ControlMaster` recommendation is unchanged by any of
this.

## Turning it off

**The order matters.** Rewrite the ssh config BEFORE you unset the key, or the
`IdentityAgent` line points at a socket that no longer exists — on Windows, at
a pipe name another local account can then hold ([Windows](#windows)).

1. **Disarm.** Remove every live `agent_forward` grant covering this seat,
   or every live `agent_brokering` grant. With only one pair, revoking either
   half suffices. List the current user-bound rows:

   ```sh
   proxenos-test-client cap list --scope user:live
   ```

   For a complete disarm across all seats, use every id whose `grant_kind` is
   `agent_brokering`. For seat-specific forward grants, use the qualifying ids
   from the already-armed refusal or inspect their grant content; labels alone
   do not establish coverage. Revoke each qualifying id in the chosen family:

   ```sh
   proxenos-test-client cap revoke <capability_id>
   ```

   A surviving pair keeps the door armed. Revoking `agent_brokering` affects
   every armed seat; a forward grant can also cover more than one seat. Once
   either family has no live member, the next request through the door is
   refused, including on an open connection. A request admitted before the
   revoke may finish; owner-capability revocation does not close an idle host
   connection by itself. A revoked row stays revoked across restarts and is
   never re-minted automatically. Re-arming is explicit and reuses a qualifying
   half that is still live (`"state": "reused"`).

2. **Take the line out of your ssh config**, by regenerating without the flag:

   ```sh
   proxenos-ssh enable --force
   ```

3. **Then** unset `ssh_agent_forward_seat` and restart proxd. Stopping proxd
   unlinks the socket, and a leftover one is removed at the next startup with
   the key unset. On Windows a pipe leaves nothing to remove: its name goes
   with proxd, and any local account can take it.

A line left pointing at a door that is gone is the hazard this order avoids.
MEASURED (same two builds, probe 2): OpenSSH does **not** fall back from a
dangling `IdentityAgent` to `SSH_AUTH_SOCK`. With the line naming an absent
path, and with it naming a socket file nobody listens on, the login failed and
your own agent was never contacted at all — its keys are simply unavailable
for every `.mesh` host until you fix the file. When proxd removes a leftover
door socket at startup it now says so at WARN and names
`~/.ssh/config.d/proxenos`. If `.mesh` logins start failing after you unset
the key, this is the first thing to check.

On Windows a line left behind does not just point at nothing: the door's name
is open to every local account, and whoever holds it receives your `.mesh` ssh
clients' agent requests (below).

## When something is refused

| What you see | What it is | What to do |
|---|---|---|
| `ssh-add -l`: `error fetching identities: agent refused operation` | The identities request failed; the message does not say why. | Check R's refusal reason and K's audit if reached. Arm the pair if R reports it unarmed; otherwise address the reported forwarding, policy, or upstream failure. |
| `ssh-add -l`: `The agent has no identities.` | A successful reply listed zero keys. | Check whether K's upstream has usable keys, then its `ssh-signing` coverage for R and any prompt-only withholding. |
| proxd will not start, naming `ssh_agent_forward_seat` | A non-canonical uuid, no `[mesh]` table, the seat is this seat, the runtime directory is not a private directory this user owns (Unix), or the door's pipe name is already held (Windows). | The refusal names which one, where the value came from, and the remedy. |
| proxd will not start, naming a runtime directory at or under `--state-dir` | The configured door would be exposed by a state-directory bind. | Set `XDG_RUNTIME_DIR` to a private directory outside `--state-dir`. |
| proxd will not start, naming an unknown key in `[mesh]` | The TOML trap: `ssh_agent_forward_seat` was written after a table header. | Move it above every `[…]` table. |
| `enable`: `the host agent door's socket … does not exist` | No socket was found by the path check; a missing, inaccessible, or non-socket entry can produce this message. | Check the daemon's startup result and published IPC path, then inspect the derived door path. |
| `enable`: `… is not a private directory of this user` / `… exactly 600` | The path currently fails the owner, type, or permission checks; this does not establish who created it. | Check the daemon's startup result. Use a private `0700` runtime directory outside state with protected ancestors, and the daemon's own `0600` door socket. |
| `enable`: cannot read `<state_dir>/socket-path` | The selected state directory has no readable IPC path record. | Check the selected `--state-dir`, its file permissions, and whether proxd started successfully. |
| `enable` on Windows: `the host agent door's pipe … does not exist` | proxd is not running with `ssh_agent_forward_seat` set, or `--pipe` names a different daemon's pipe. | Check proxd's startup line (`the host agent door is OPEN … pipe=…`); a seat started by a logon task is down until you sign in. proxd also shuts down, exiting non-zero, if the door's accept loop ever ends while it runs (an ERROR: `the host agent door's accept loop ended without a shutdown …`); a task with no restart, such as `proxenos-hcs-helper install-daemon-task`'s, leaves it down until the next sign-in. |
| ssh to a `.mesh` host: `Permission denied (publickey)` | T does not accept any key K offered, or the key you expected is withheld. | Compare `ssh-add -l` through the door with T's `authorized_keys`. |
| Your own keys stop working for `.mesh` hosts | A live `IdentityAgent` line is in effect — this is what it does. | `proxenos-ssh enable --force` to remove the line, or use a non-`.mesh` name. |
| No keys at all are offered to `.mesh` hosts, and `ssh -G <host>.mesh` shows an `identityagent` path with nothing at it | The door moved: the line is frozen at `enable` time, and proxd's runtime directory changed between starts (a login session one boot, a system unit the next). ssh does NOT fall back to your own agent (measured). | ssh prints `proxenos-ssh: warning: … points IdentityAgent at <old>, but proxd's host agent door would now be at <new>`; run the command it names (`proxenos-ssh enable --force --identity-agent`, with your daemon flags). If that refuses because the new door does not exist, set `ssh_agent_forward_seat` and restart proxd, or drop the line with `enable --force` without `--identity-agent`. No warning but the same symptom: the include ssh read may not be `$HOME/.ssh/config.d/proxenos` (`docs/future/0139`) — compare the path with proxd's current door by hand. |
| proxd logs `the host agent door is configured but NOT ARMED` | The first refusal of a streak; it names the arm command. | Arm it, or unset the key if you did not mean to open the door. |

A denial at K's end is K's to explain: R's door runs no grant verdict of its
own and never reads its own seat's posture.

## Windows

Since gortyn/8.3 the host agent door exists on Windows too. It is a named
pipe, the `-agent` twin of proxd's own pipe — `\\.\pipe\proxenos-agent` for the
default `\\.\pipe\proxenos` — bound with that pipe's access list: your account
and `LocalSystem`. The door then admits only processes of YOUR account;
`LocalSystem` is refused at the door even though the access list lets it
open the pipe.

Pipe names are machine-wide, so the session is not a boundary: a process of
your account reaches the door from any session, an SSH login included.
Another account's open fails with `ERROR_ACCESS_DENIED`; `ERROR_FILE_NOT_FOUND`
only means the door is not there.

`proxenos-ssh enable --identity-agent` writes

    IdentityAgent "//./pipe/proxenos-agent"

with forward slashes, because Windows OpenSSH 9.5p2 folds `\\` to `\` even
inside quotes: the pipe's own `\\.\pipe\…` spelling reaches a path on the
current drive and no agent (measured). It checks that the pipe exists by
listing the pipe namespace. It never opens it, since an open would be a
request on your behalf. Without a handle there is no owner to read, so the
check proves only that a pipe of that name exists. proxd's own bind refuses
a name another process holds, so another process can hold the name while
proxd is down. It can also take it while proxd runs, in a brief gap: if
proxd cannot make the pipe's next instance (a resource failure) and no
other connection is open, proxd's last instance closes before a next one
exists. A name taken in that gap stays taken for the rest of proxd's run,
and proxd's next start refuses while it is held
([`future/0262`](../future/0262-a-windows-pipe-listener-can-lose-its-name-to-another-account.md)).
`enable` says on success that the door was found by name only and its owner
was not checked.

proxd holds the door's name only while `ssh_agent_forward_seat` is set. With
the key unset — a turn-off done in the wrong order, or `enable --identity-agent`
run while another process held the name — nothing holds it for you, so the
line names a pipe ANY local account can create. While one does, your `.mesh`
ssh clients send it their agent requests: the key list, and each sign request
with the data to sign. It holds none of your keys, so it cannot produce your
signatures; it can answer with keys of its own, or with nothing. A proxd
started with the key unset lists the name, and when another process holds it
WARNs, naming the remedy: `proxenos-ssh enable --force` (without the flag), or
remove the `IdentityAgent` line. It checks once, at startup.

A non-default `--pipe` goes into both hooks in the same `//./pipe/<name>`
form, since KnownHostsCommand's parser folds `\\` the same way, and
`proxenos-ssh` maps it back to the pipe. A `--pipe` that is not a local pipe
path (`\\.\pipe\<name>`) is refused, by `enable` and by both hooks, so a
file on a drive is never opened as proxd.

To use the door from PowerShell without `enable`:

    $env:SSH_AUTH_SOCK = '\\.\pipe\proxenos-agent'; ssh-add -l

A proxd started from an SSH session is not a supported seat: the OpenSSH
agent will not sign for a network logon (measured at gortyn/8.1). The HCS
sandbox tier still has no agent door.

## See also

- [`crates/proxenos-ssh/README.md`](../../crates/proxenos-ssh/README.md) — what
  `enable` writes, and what the include costs.
- [`docs/prds/gortyn/phase-1-grant-arming-runbook.md`](../prds/gortyn/phase-1-grant-arming-runbook.md)
  — K's side: reviewing the requester rows before serving, and the rollback
  tiers.
