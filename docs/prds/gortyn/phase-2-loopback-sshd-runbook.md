# Runbook — the loopback-only sshd flip (gortyn/2.4, P2-16)

> Normative for the per-seat flip that P2-16 performs and G2 gates. Scripts:
> [`tools/gortyn-m24/loopback-sshd-linux.sh`](../../../tools/gortyn-m24/loopback-sshd-linux.sh)
> and [`loopback-sshd-macos.sh`](../../../tools/gortyn-m24/loopback-sshd-macos.sh).
> Gate: [`tools/fleet/scan-ssh-exposure.sh`](../../../tools/fleet/scan-ssh-exposure.sh)
> `--expect-loopback`. PRD: [`phase-2-ssh-stream-bridge.md`](phase-2-ssh-stream-bridge.md)
> §Increments and gates, **G2**.

## §0 The contract

**What the flip claims.** After it, a seat's `sshd` listens on `127.0.0.1`
and `::1` only. The single remaining way in is `ProxyCommand proxenos-ssh
dial <uuid>.mesh` — an envelope-gated mesh connection, admitted by a
factor-signed `ssh-admission` grant, spliced to `127.0.0.1:22` on the target.
The port stops answering from anywhere else, so a stolen password, a
CVE-2024-6387-class pre-auth bug, or an internet-wide scan reaches nothing.

**What it does not claim.** The flip is not the authorization boundary — the
grant is. A seat whose grant set admits the wrong dialer is exactly as
reachable as before, over the mesh. And it does not defend a
root-compromised target: the target reads its own host key, so the pinning
dividend holds against a compromised `proxd`, not against root on the box
(threat model N8).

**Five rules.**

1. **Per BOX, one at a time.** A flip is a local change to one machine; there
   is no fleet-wide switch, and there must not be. The order is **odin →
   thor → fulla → frigg**: least-costly-to-recover first (odin has an
   out-of-band KVM), frigg last (its only recovery is physical, and it is
   the box with a wedge history).
2. **The bridge is proven on that seat BEFORE its sshd moves** (§2). A flip
   on a seat whose bridge does not work is a stranded box.
3. **The dead-man is armed before `arm`, never after** (§5).
4. **The GATE is off-box.** `verify` on the box is the local half; only
   `scan-ssh-exposure.sh --expect-loopback` from another machine can prove
   the port does not answer, and it fails closed on any inconclusive leg.
5. **Reversible at every point** (§7). Both scripts record what they changed
   and can put the box back.

Windows seats (mjolnir, baldur) are the stated carve-out: the Windows TARGET
is deferred until OV signing, so their sshd keeps its existing flow and the
scanner reports them `n/a-windows`.

## §1 Preconditions (per seat)

- The seat is a fleet member at the current epoch and its grant set admits
  the intended dialers for `ssh` (`grant.set_installed` seq N on that seat).
- `[mesh] serve_ssh = true` in the seat's `config.toml`, daemon restarted,
  and the `proxenos/ssh/1` ALPN bound in its startup log.
- The seat has host keys. A box that has never run sshd has none, and every
  dialer refuses pre-splice on an empty `.pub` set — `arm` runs `ssh-keygen
  -A` for exactly this reason (thor's case).
- Every intended dialer's public key is in the TARGET's `authorized_keys`.
  The phase mediates transport, never credentials (decision 1; phase 3 owns
  keys): a stream the grant admits still faces OpenSSH's publickey layer, and
  at gortyn/2.4 S5 fulla and frigg carried only thor's key, so odin-dev's
  dial was admitted by the bridge and refused by sshd. On an Ignition-managed
  box (frigg) the file is `~/.ssh/authorized_keys.d/ignition`, not
  `~/.ssh/authorized_keys` — check which one sshd reads before adding a key.
- `PerSourcePenaltyExemptList 127.0.0.0/8,::1` in an `sshd_config.d` drop-in.
  The splice collapses every mesh peer onto loopback, so OpenSSH ≥ 9.8's
  default per-source penalties count all of them as ONE source: ~20 rapid
  no-auth dials (the pre-flip proof's banner probes) tripped the penalty and
  blocked the whole bridge on odin at dial #24. A persistent `sshd -D`
  listener (thor's launchd-run loopback listener) re-reads its config only on
  `kill -HUP`; a socket-activated or `systemctl restart`ed one picks the
  drop-in up on restart.
- An out-of-band path to the box is OPEN and TESTED, not merely believed to
  exist: odin's KVM console logged in, fulla's Screen Sharing connected,
  frigg physically reachable. "I can ssh in" is not an out-of-band path.
- A LAN session is HELD in `tmux` on the box, and a second terminal is free.
- `tools/gortyn-m24/loopback-sshd-<os>.sh --self-test` passes on the seat.

## §2 The pre-flip bridge proof

While the seat's LAN sshd is still reachable — the splice always targets
`127.0.0.1:<ssh_target_port>` on the target, so this works before the flip:

```sh
ssh -o BatchMode=yes <seat-mesh-alias> true          # from every intended dialer
proxenos-ssh --state-dir <state> known-hosts <uuid>.mesh   # the pin is recorded
```

Then read the paired rows — the dialer's `direction: dialed` and the
target's `direction: served` — and check `path_kind`, and that the first dial
is `cold` and the next `warm`.

Failure map (the exit is 255 in every case; the reason is in stderr):

| symptom | cause |
|---|---|
| `no_grant_set` / not admitted | the grant set did not install on the TARGET |
| "no pins" | `ssh_host_keys_dir` is empty — §1's host keys |
| `unavailable` | socket discovery: `enable` was run without `--state-dir` on a selfhost seat |
| `Permission denied (publickey)` AFTER the bridge line | the grant admitted the stream; the dialer's key is not in the target's `authorized_keys` (§1) — a credential gap, not a grant gap |
| no banner, after ~20 rapid dials that did get one | OpenSSH per-source penalties on the collapsed loopback source — the `PerSourcePenaltyExemptList` drop-in (§1), then `kill -HUP` a persistent `-D` listener |

Only after this passes on that seat does anything below run.

## §3 Fedora / systemd seats (odin, frigg)

**Find out who owns the bind first.** Under plain `sshd.service`,
`ListenAddress` in `sshd_config` decides. Under socket activation
(`sshd.socket`, or `ssh.socket` on Debian-family), **systemd owns the
listening socket and `sshd_config`'s `ListenAddress` is ignored entirely** —
the drop-in has to be on the socket unit's `ListenStream`, and it must
CLEAR the vendor unit's value before setting its own, or the wildcard bind
survives underneath. Arming the wrong one leaves the box wide open while
every on-box check reads "loopback".

```sh
systemctl is-active sshd.service sshd.socket ssh.socket   # who is active?
sudo tools/gortyn-m24/loopback-sshd-linux.sh status       # the script's own answer
```

(Run the script from the checkout. It copies ITSELF into `/run` and
re-executes from there — bash reads its input by byte offset, so an
in-flight edit would corrupt the run — but that copy is transient and is
never the path you invoke.)

The script detects this and records what it decided in
`/etc/ssh/sshd_config.d/.loopback-state`; `--owner service|socket` overrides.

```sh
sudo ./loopback-sshd-linux.sh deadman --deadman-minutes 15   # FIRST (§5)
sudo ./loopback-sshd-linux.sh arm
```

`arm` writes `/etc/ssh/sshd_config.d/10-proxenos-loopback.conf`
(`ListenAddress 127.0.0.1` + `::1`), runs `restorecon -F` on it (SELinux is
enforcing on both seats and an unlabelled drop-in is silently unread), checks
`sshd -t`, and restarts the owning unit. Under socket ownership it writes
`/etc/systemd/system/<unit>.d/10-proxenos-loopback.conf` instead, with an
empty `ListenStream=` before the two loopback values.

```sh
ss -ltnH 'sport = :22'                     # loopback rows only
sudo ./loopback-sshd-linux.sh verify       # marks + cancels the dead-man
```

From ANOTHER box, in a NEW terminal (never the held session):

```sh
nc -z <seat-lan-addr> 22 && echo STILL OPEN || echo refused
ssh <seat-mesh-alias> true                 # must still work
```

## §4 macOS seats (thor, fulla)

macOS starts `sshd` from an inetd-style listening socket that **launchd**
owns, so `ListenAddress` in `/etc/ssh/sshd_config` binds nothing: Remote
Login is on the wildcard address, or it is off. The flip replaces the system
service rather than reconfiguring it — Remote Login off, and a daemon-mode
`sshd` of our own:

```
/usr/sbin/sshd -D -e -f /etc/ssh/sshd_config \
  -o ListenAddress=127.0.0.1 -o ListenAddress=::1 -p 22
```

under `/Library/LaunchDaemons/systems.proxenos.sshd-loopback.plist`
(`RunAtLoad`, `KeepAlive`).

```sh
sudo ./loopback-sshd-macos.sh deadman --deadman-minutes 15   # FIRST (§5)
sudo ./loopback-sshd-macos.sh arm
sudo ./loopback-sshd-macos.sh verify
```

`arm` records whether Remote Login was **on** (fulla) or **off** (thor)
before it ran, because `revert` has to put the box back the way it was: a
revert that guesses either strands a seat or re-opens one that was always
closed. It refuses outright if it cannot read that state.

**fulla is the dangerous one.** `launchctl bootout system/com.openssh.sshd`
kills in-flight sessions — LAN and mesh alike — so fulla's flip is ONE
detached run with the dead-man already armed, driven from Screen Sharing or
a `nohup`'d invocation, never from the ssh session it is about to kill.

**Verify with `netstat`, never `lsof`.** An unprivileged `lsof -iTCP:22
-sTCP:LISTEN` cannot see the listener launchd holds: during the M2.3
collection fulla answered `open` from off the box while `lsof` printed
nothing and `netstat -an -p tcp` showed `*.22`.

```sh
netstat -an -p tcp | awk '$NF == "LISTEN" && $4 ~ /[.]22$/'
systemsetup -getremotelogin        # must read Off afterwards
```

**Known limitation, recorded not fixed:** a daemon-mode `sshd` started this
way does not inherit Remote Login's TCC grant, so `scp`/`rsync` into
TCC-protected directories (Desktop, Documents, Downloads) may be refused
until `/usr/sbin/sshd` is given Full Disk Access by hand. Record it as a
finding on the seat; do not grant it as part of the flip.

## §5 The dead-man

`arm` without a dead-man is how a seat is stranded. `deadman` arms **two
independent revert paths**, both gated on the verified marker, so a
successfully verified seat survives either firing:

| path | fires when | Fedora | macOS |
|---|---|---|---|
| timer | the operator loses the session | `systemd-run --on-active=15min` | a detached `nohup sh -c 'sleep 900; …'` |
| boot | the box reboots while flipped (which cancels the timer) | `proxenos-loopback-deadman-boot.service` | `systems.proxenos.sshd-loopback-deadman` LaunchDaemon |

The marker is `/etc/ssh/sshd_config.d/.loopback-verified` (Fedora) or
`/var/db/proxenos-loopback-sshd/.loopback-verified` (macOS). Only a `verify`
whose listening set is actually loopback-only writes it, and writing it
cancels both paths. A `verify` that finds a wildcard listener exits nonzero
and leaves the dead-man armed — deliberately.

Both paths execute a DURABLE copy the `deadman` verb installs at
`/usr/local/sbin/proxenos-loopback-sshd`, which the scripts print and
`cancel` removes. That is deliberate and load-bearing: the copy each script
makes of itself to run from (`/run/proxenos-loopback-sshd.*` or `$TMPDIR/…`
— bash reads its input by byte offset, so it must not run from a file that
could be edited under it) is deleted when that invocation exits, and `/run`
is a tmpfs the reboot the boot path exists for would empty anyway. A
dead-man pointing there does nothing at all.

Escalation when a dead-man does not fire: odin's KVM, fulla's Screen
Sharing, frigg's keyboard. Every one of them was TESTED in §1.

## §6 The gate

Off-box, over the whole fleet, after the last seat is flipped:

```sh
tools/fleet/scan-ssh-exposure.sh --expect-loopback --json \
  | tee docs/prds/gortyn/results/transcripts/M2.4-g2-scan-gate.json
tools/fleet/scan-ssh-exposure.sh --expect-loopback \
  > docs/prds/gortyn/results/transcripts/M2.4-g2-scan-gate.txt
```

Exit 0 iff every non-Windows seat classifies `loopback` AND no seat's
external leg is `open`. An **inconclusive** leg (`unresolved`, `error`)
FAILS: "could not tell" must never read as "not exposed".

Two preconditions the scanner cannot fix for you:

- **A DROP firewall reads `error`, not `closed`** (macOS stealth mode,
  firewalld's `reject`): only a refused connection proves closed. Turn
  stealth mode off on thor and fulla for the gate run. Fix the posture,
  never the tool.
- **After a flip, one `target` cannot serve both legs.** The external leg
  must probe the seat's LAN address (that is the address whose :22 must be
  closed), while the on-node leg can no longer ssh there. Give the seat a
  `via=<mesh-alias>` marker in `fleet.env` so the on-node leg rides the mesh:

  ```
  odin  linux  dustin@odin.idealsolenoid.com  via=odin-dev
  ```

  A seat whose `target` is a `<uuid>.mesh` alias with no `via=` reads
  `unresolved` and fails the gate closed — by design.

  **The seat NAME must be the box's short hostname — for every remote seat,
  not only a `via` one.** Each on-node session identifies itself
  (`hostname`) and a mismatch classifies `error`, failing the gate closed.
  Two reasons, and both bite:

  - `via=` is an operator-supplied alias with nothing else tying it to the
    seat the row is about, so a `fleet.env` slip (`frigg … via=fulla-mesh`)
    or an alias whose uuid went stale after a re-enrollment would commit
    another box's listening table under this seat's name. The external leg
    cannot catch that: it probes the real target, so it sees an open-to-LAN
    port but not a wildcard bind behind a closed firewall — which is exactly
    what the on-node leg is for.
  - The scanner runs ONE remote ladder for both paths, so every remote leg
    consumes a leading line. On a box that prints no hostname, an
    unvalidated first line would eat the first `ss` row instead — and since
    `ss` does not sort by class, a wildcard bind on that row would simply
    disappear, leaving a later loopback row to classify the seat
    `loopback`. Behind a firewall that reads `closed`, that is a GREEN gate
    on an exposed seat.

  A seat whose box cannot print its own name is therefore inconclusive by
  construction, and reads `error`.

## §7 Rollback

```sh
sudo ./loopback-sshd-<os>.sh revert
```

removes every artifact of the flip (the drop-in or the plist, the marker,
the state file), restores the previous service state, restarts sshd, and
cancels the dead-man. It is idempotent and safe to run on a box that was
never armed. Run it from the held LAN session, the KVM, or Screen Sharing —
whichever still answers.

If the script itself is gone (a wiped `/run`, a botched copy), the flip is
four files and two commands; undo it by hand:

```sh
# Fedora
sudo rm -f /etc/ssh/sshd_config.d/10-proxenos-loopback.conf \
           /etc/systemd/system/*.socket.d/10-proxenos-loopback.conf
sudo systemctl daemon-reload && sudo systemctl restart sshd.service
# macOS
sudo launchctl bootout system/systems.proxenos.sshd-loopback
sudo rm -f /Library/LaunchDaemons/systems.proxenos.sshd-loopback.plist
sudo launchctl enable system/com.openssh.sshd     # ONLY if it was on before
sudo launchctl bootstrap system /System/Library/LaunchDaemons/ssh.plist
```

## §8 Client appendix

**`enable` writes the daemon flags it was invoked with.** On a selfhost seat
the state dir is not the default, so:

```sh
proxenos-ssh --state-dir ~/.proxenos/selfhost/state enable
```

A seat whose include predates gortyn/2.4 carries no flags, so its content
differs from the current golden and `enable` bails; add `--force` there. A
forced regenerate prints a warning naming any daemon-flag CHANGE — a bare
`enable --force` on a selfhost seat would otherwise rewrite the hooks to the
default state dir and every later dial would refuse `unavailable`. The flags
are also required to be absolute and tilde-free: ssh runs the hooks with the
user's current directory as cwd and does not expand `~` inside their quotes,
so a relative value would make the include work from one directory only.

Both hook lines (`ProxyCommand … dial "%h"` and `KnownHostsCommand … known-hosts`)
then carry `--state-dir`. Without it they resolve `proxenos_store::default_state_dir()`
and every dial refuses `unavailable` — the gortyn/2.4 C2 change exists
because the 2.2 live run string-rewrote the include by hand instead.

**Aliases** keep the uuid out of muscle memory (`~/.ssh/config`):

```
Host odin-dev
    HostName c41d6486-5f89-4b3e-9e51-357baef8e1da.mesh
Host frigg-mesh
    HostName 6060a0f4-f377-446e-bf5f-0258acbb48f4.mesh
    User core
```

Keep the LAN aliases too: the scanner's external leg needs the box's LAN
identity, and `via=` (§6) is what splits the two.

**ControlMaster is RECOMMENDED** — this discharges the PRD's open decision
of that name. A multiplexed session amortizes the dial and the stream-open
across every later `ssh`, `scp` and `rsync` to that seat, which is exactly
the overhead G5 measures:

```
Host *.mesh odin-dev frigg-mesh fulla-mesh mac-dev
    ControlMaster auto
    ControlPath ~/.ssh/cm-%r@%h:%p
    ControlPersist 10m
```

Two consequences to know. The daemon sees ONE `ssh.stream_closed` row for
the whole multiplexed session, not one per command — an accounting change,
not an authorization one; admission is still checked at ALPN accept, and the
sweep still tears the connection down on revocation. And **a ControlMaster
must not be open to the peer during a G5 or G6 collection**: both collectors
join samples to audit rows by order, and the extra row refuses the run
(`ssh -O check <alias>`, `ssh -O exit <alias>`).

## §9 Not covered here

- **The Windows seats.** mjolnir and baldur keep their existing sshd; the
  Windows target is deferred until OV signing (PRD §Deferred).
- **Arming grant enforcement.** `[grants].enforce` stays `off` fleet-wide
  through 2.4; that is
  [`phase-1-grant-arming-runbook.md`](phase-1-grant-arming-runbook.md) and a
  post-close step. `serve_ssh` is inert-by-refusal, not inert-by-absence:
  the door exists and refuses without a grant.
- **The ceremonies.** [`phase-1-grant-ceremony-runbook.md`](phase-1-grant-ceremony-runbook.md)
  is normative for both epoch-20 and epoch-21.
- **Non-22 ports, jump hosts, bastions.** The flip assumes one sshd on one
  port per seat, which is what the fleet runs.
- **Making this permanent.** The flip is an operator action on a house
  fleet, not a product feature: nothing in `proxd` performs, requires, or
  checks it. The G2 gate is evidence about this fleet's posture.
