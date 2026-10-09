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
3. **The dead-man is armed before `arm`, never after** (§5). The scripts
   enforce this ordering: `deadman` publishes a completed generation and
   `arm` refuses unless that exact generation is ready.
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
  dialer refuses pre-splice on an empty `.pub` set. The macOS `arm` runs
  `ssh-keygen -A` for exactly this reason (thor's case); verify the keys on a
  Linux seat as a precondition because its `arm` reuses the system sshd.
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
An empty, unknown, transitional, or transport-error answer from `systemctl
is-active` is inconclusive and the script refuses before publishing flip
state. A unit that does not *exist* is different: systemd prints `inactive`
and exits 4 (LSB code 4, "no such unit" in `systemctl(1)`'s table), and the
script reads that as inactive — Fedora has no `ssh.socket`, Debian no
`sshd.socket`, and a cancelled legacy dead-man is gone. (gortyn/3.4 F1
finding D1, 2026-09-14: the 2.4 close-review hardening read code 4 as
inconclusive, so `status`, `arm`, `deadman` and the legacy `revert` all
refused on the four 2.4-flipped seats; the self-test now holds the premise
against a live systemd wherever one answers.) `--owner` is an explicit
operator override after inspecting the unit; it is not an automatic fallback
from a failed systemd query.

```sh
sudo ./loopback-sshd-linux.sh deadman --deadman-minutes 15   # FIRST (§5)
sudo ./loopback-sshd-linux.sh arm
```

`deadman` and `arm` are a transaction. `deadman` creates a fresh generation;
`arm` copies it into `.loopback-state` before changing the listener. A second
`deadman` or `arm` refuses while any earlier flip state remains — use `revert`
first. A partially cleaned legacy boot unit, transient timer, or unsuffixed
durable copy (on macOS also the fixed PID file) blocks a new generation. This prevents an old
legacy marker, timer, or boot unit from authorizing or rolling back a later
flip.

`arm` writes `/etc/ssh/sshd_config.d/10-proxenos-loopback.conf`
(`ListenAddress 127.0.0.1` + `::1`), runs `restorecon -F` on it (SELinux is
enforcing on both seats and an unlabelled drop-in is silently unread), checks
`sshd -t`, and restarts the owning unit. Under socket ownership it writes
`/etc/systemd/system/<unit>.d/10-proxenos-loopback.conf` instead, with an
empty `ListenStream=` before the two loopback values.

From ANOTHER box, in a NEW terminal (never the held LAN session), enter
through the mesh alias and run `verify` inside that connection:

```sh
ssh -t <seat-mesh-alias> \
  'cd /absolute/path/to/proxenos && ss -ltnH "sport = :22"; sudo --preserve-env=SSH_CONNECTION tools/gortyn-m24/loopback-sshd-linux.sh verify'
nc -z <seat-lan-addr> 22 && echo STILL OPEN || echo refused
```

`-t` because odin's sudo prompts for a password (frigg's `core` is NOPASSWD);
`sudo -n` cannot be used there. `--preserve-env` is permitted under `%wheel
ALL=(ALL) ALL` (an `ALL` command implies SETENV).

`verify` requires its `SSH_CONNECTION` server address to be loopback before
it cancels the dead-man. That excludes cancellation from the still-held LAN
session, but it is **not proof of mesh transport**: a console user can also
run `ssh 127.0.0.1` and produce the same value. The off-box mesh dial above
and the fleet scanner in §6 remain the mesh and exposure proofs.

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
ssh <seat-mesh-alias> \
  'cd /absolute/path/to/proxenos && sudo --preserve-env=SSH_CONNECTION tools/gortyn-m24/loopback-sshd-macos.sh verify'
```

`deadman` and `arm` use the same generation transaction as Linux. `arm`
records whether Remote Login was **on** (fulla) or **off** (thor)
before it ran, because `revert` has to put the box back the way it was: a
revert that guesses either strands a seat or re-opens one that was always
closed. It refuses outright if it cannot read that state.

On rollback of an originally-on seat, `enable` must succeed, the persistent
launchd disabled map must show `com.openssh.sshd => enabled` (macOS 13+;
`=> false` on 12 and earlier) — checked AFTER the listener is bootstrapped, so
a wording the script does not know keeps the guards but never withholds
sshd — and the system
job must be loaded before state or dead-man guards are cleared. `bootstrap`
may fail only when an independent `launchctl print` proves the EALREADY
end-state. A failure after the loopback job has been removed can leave the
seat without network SSH but with all recovery guards intact; use Screen
Sharing rather than deleting those guards.

**`launchctl bootout` returns before the job is gone.** It returns once the
job's process has been signalled; `launchctl print system/<label>` keeps
answering (exit 0) for the whole teardown. The script's absence proof after a
bootout therefore POLLS, bounded (`JOB_ABSENT_POLLS` × `JOB_ABSENT_POLL_SECONDS`),
and prints `launchd job <label> unloaded after N polls` so every real revert
records what launchd took. gortyn/3.4 F1 finding D2 (thor, 2026-09-15): the
first real-box `revert` on the revised script read the loopback job as loaded
on the very next `print` and refused with the listener already removed and
the state + marker guards kept — recoverable for an operator (a second
`revert` completes), but a dead-man callback runs `revert` once and never
retries, so on a `remote_login_was=on` seat the callback would have stopped
BEFORE `restore_system_sshd`: no sshd at all, the stranding the dead-man
exists to prevent. The 2.4 script never proved absence; the proof was added in
the 2.4 close review against fixtures that answer not-found on the first
`print`. The same rehearsal's re-run hit the second half of D2: the legacy
process scan reads `ps` through a command substitution, and that forked
subshell is listed under its own pid with the script's argv (the temp
self-copy path + `revert`), so excluding `$$` alone made every real-box
legacy `revert` read its own fork as a surviving legacy callback ("legacy
dead-man callback process N is still live; keeping its guards"). The scan
now also skips any row naming THIS invocation's self-copy path; an older
callback runs from a different mktemp name and is still caught.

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

`arm` without a dead-man is how a seat is stranded, so both scripts now
refuse it. `deadman` arms **two independent revert paths** for one fresh
generation. Both callbacks carry that generation and consult its atomic
decision, so a successfully verified seat survives either firing and a late
callback from an older flip is a successful no-op:

| path | fires when | Fedora | macOS |
|---|---|---|---|
| timer | the operator loses the session | `systemd-run --on-active=15min` with a generation-suffixed unit | a detached `nohup sh -c 'sleep 900; …'` with a generation-specific PID file |
| boot | the box reboots while flipped (which cancels the timer) | a generation-suffixed `proxenos-loopback-deadman-boot-*.service` | a generation-suffixed `systems.proxenos.sshd-loopback-deadman.*` LaunchDaemon |

The macOS boot plist is installed but deliberately **not** bootstrapped in
the current boot: it is `RunAtLoad`, so bootstrapping it during `deadman`
would fire rollback immediately, before `arm`. Launchd discovers it on the
next boot. Timer and boot callbacks identify their source; the boot callback
removes its plist without booting its own running job out halfway through
cleanup.

For a new generation, the verification/revert arbiter is an atomic decision
file at
`/etc/ssh/sshd_config.d/.loopback-decisions/<generation>` (Fedora) or
`/var/db/proxenos-loopback-sshd/decisions/<generation>` (macOS). `verify`
and the revert callback each prepare a complete file and race one atomic
hard link into that absent path; exactly one outcome, `verified` or
`reverting`, wins. The decision survives a process crash. A later callback
resumes `reverting` or honors `verified`, and the small tombstone remains so
a verifier paused before the decision cannot wake after rollback and mark a
removed flip verified. The old `.loopback-verified` path is read only for
rollback compatibility with the four already-flipped seats.

`arm` first races callbacks for a separate, immutable
`.arming-<generation>` ownership path containing its process ID, a nonce,
the current boot identity, and that PID's process-start identity.
A callback that wins before `arm` records `reverting` there; otherwise it
waits while the arm owner is alive, so it cannot restore the old listener
while `arm` later installs a new one. After the listener transition, `arm`
publishes a separate immutable `.armed-<generation>` completion marker. It
never unlinks and reuses the ownership pathname: doing so would let a callback
act on a stale `arming` observation and remove a terminal `verified` decision
published at that pathname in the meantime. If `arm` crashes, a callback
detects the dead owner, leaves its ownership record intact, and claims
`reverting` at the terminal path to resume rollback. A reboot or a reused PID
does not count as the old owner: both the boot and process-start identities
must still match before a callback waits. The owner, completion, and terminal
files are small audit tombstones;
active dead-man and flip artifacts are still removed by cancellation/revert.

The read-only absence check before `deadman` is followed by an atomic
generation creation claim. Thus two concurrent `deadman` processes cannot
each orphan their own timer and boot callback. READY is published only after
the durable copy and both rollback paths are revalidated. `arm` repeats that
validation immediately before it owns or mutates the flip: Linux requires an
active generation timer and enabled boot unit; macOS requires the boot plist
and a live timer whose generation handshake, PID, boot identity, and
process-start identity all match. Removing any one path makes `arm` refuse.

Only a `verify` whose listening set is loopback-only, whose state generation
matches the completed dead-man generation, and whose own SSH connection
terminates at that loopback listener may claim `verified`; it then cancels
that generation's two paths. A wildcard listener, a direct shell, mismatched
state, or a `reverting` winner exits nonzero and leaves rollback in control.
Requiring cancellation through the loopback listener is not the off-box mesh
proof (§6).

Both paths execute a DURABLE copy the `deadman` verb installs at a
generation-suffixed `/usr/local/sbin/proxenos-loopback-sshd-*` path, which
the scripts print and generation-matched cancellation removes. The suffix is
load-bearing: a surviving timer from the pre-generation scripts invokes the
old unsuffixed path with plain `revert`; reusing that path would let it run
the new script without a generation and roll back a later flip. The copy each
script makes of itself to run from (`/run/proxenos-loopback-sshd.*` or
`$TMPDIR/…` — bash reads its input by byte offset, so it must not run from a
file that could be edited under it) is also unsuitable: it is deleted when
that invocation exits, and `/run` is a tmpfs the boot path's reboot would
empty. A dead-man pointing there does nothing at all.

All command overrides and concurrency barriers in the scripts are hermetic
self-test controls, not operator interfaces. They are accepted only together
with `--dry-run` and a canonical dedicated child of `/tmp`; every barrier
path must remain inside that child. Prefixed dry runs intentionally write
fixtures, so `/`, relative paths, `..`, and symlink escapes are refused.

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

Exit 0 iff every non-Windows seat classifies `loopback` AND no non-Windows seat's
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

removes every active artifact of the flip (the drop-in or the plist, the
state file, and the dead-man resources), restores the previous service
state, restarts sshd, and cancels the dead-man. It retains only the immutable
generation ownership, completion, and decision tombstones which close the
transaction races. It is idempotent and safe to run on a box that was never
armed. Run it from the
held LAN session, the KVM, or Screen Sharing — whichever still answers.

The four seats flipped by gortyn/2.4 first carried the pre-generation state
layout. Linux has `owner=`, `socket_unit=`, `service_unit=`, and `port=` in
`.loopback-state`; macOS has `remote_login_was=`, `port=`, and `armed=` in
`state.env`, plus the fixed `deadman.pid` and fixed dead-man unit/plist paths.
`revert` intentionally recognizes and cleans exactly that legacy layout, so
updating the script did not take rollback away from odin, frigg, thor, or
fulla. New `arm`/`verify` operations require the generation layout. **All four
now run a generation** — odin, thor and fulla since their §10 rehearsals
(2026-09-15), frigg since its refresh at gortyn/4.6 (2026-09-23, below) — so
no fleet seat carries the legacy layout today.

**Retired 2026-09-23: the emergency legacy revert.** Until a seat had left the
legacy layout, an EMERGENCY revert there used the pre-generation script that
actually flipped it, which reads that layout natively:

```sh
git show 1fa31ac:tools/gortyn-m24/loopback-sshd-linux.sh > /tmp/loopback-sshd-linux.sh   # or -macos.sh
sudo bash /tmp/loopback-sshd-linux.sh revert
```

That copy is valid only while the seat still carries the legacy layout — once
a generation has been armed there, only the current script understands it.
frigg, the last legacy seat, used it deliberately at gortyn/4.6 to leave that
layout: the `1fa31ac` `revert` removed the drop-in, `.loopback-verified` and
`.loopback-state`, the current script's `status` then read
`legacy-or-none`, and `deadman → arm → verify` on the current script put frigg
on generation `20260923T173936Z-…`, with the off-box scan after
(`results/transcripts/M4.6-frigg-refresh-*`). Keep the copy for a seat restored
from a pre-generation backup; the fleet no longer needs it.

This path was USED on odin at gortyn/3.4 F1 (2026-09-14, finding D1 in §3):
the revised script's legacy `revert` restored the listener and then kept the
marker and state guards, the `1fa31ac` `revert` cleared them, and the
`1fa31ac` `deadman → arm → verify` re-flipped odin to its 2.4 posture for
the pause. The classification is fixed in gortyn/3.4 (`62e2ed56`), and
odin's §10 rehearsal ran on the fixed script the same day, so this note no
longer applies to odin.

The macOS twin surfaced at the same rehearsal (thor, 2026-09-15, finding D2
in §4): the revised script's legacy `revert` removed the loopback job and
plist, then refused at the absence proof and kept the guards. The `1fa31ac`
path was NOT needed — the check is idempotent and a second `revert`
completed the cleanup — but a dead-man callback would not have had a second
run. Fixed in gortyn/3.4 (`4b0a4c71`; the proof polls — §4's `launchctl
bootout` paragraph); thor's and fulla's rehearsals ran on the fixed script on
2026-09-15 (fulla's included the `remote_login_was=on` rollback across a real
reboot), so the note stood for **frigg only** until frigg left the legacy
layout at gortyn/4.6 (above).

**Worked example — a planned reopen and re-close on a generation seat
(gortyn/4.6, frigg, 2026-09-23).** The Checkpoint needed frigg's sshd on the
LAN for 8 m 39 s: a sandbox's ssh leaves through egress CONNECT, never the
`.mesh` door, while every forwarding record binds frigg's host keys.

1. `status` first — generation `20260923T173936Z-…`, `verified: yes`,
   `dead-man: absent`, on-node class `loopback`.
2. `sudo ./loopback-sshd-linux.sh revert` from the operator's session on frigg
   (18:59:56Z): `REMOVED` the drop-in and `.loopback-state`, `REVERTED (the
   LAN listener is back)`, exit 0; `status` after — drop-in absent, generation
   `legacy-or-none`, on-node class `wildcard`. Its two `Failed to stop …` /
   `Failed to reset failed state … not loaded` lines are expected here:
   `verify` had already removed that generation's dead-man units, and the next
   line reads `dead-man cancelled`.
3. The window's work, over the LAN.
4. The re-close from a fresh `ssh frigg-mesh` (it lands on the loopback
   listener, so `verify` sees `SSH_CONNECTION=127.0.0.1 …`):
   `deadman --deadman-minutes 15` → `arm` → `sudo
   --preserve-env=SSH_CONNECTION … verify` (19:08:35Z, `VERIFIED
   loopback-only; the dead-man is cancelled`) — a NEW generation,
   `20260923T190825Z-…`.
5. §6's gate: the off-box `tools/fleet/scan-ssh-exposure.sh --expect-loopback`
   exited 0 at 19:09:00Z — G2 re-ratified.

Transcripts: `results/transcripts/M4.6-frigg-flip-{revert,rearm,scan}.txt`.

Legacy callbacks have no generation decision. Their marker and state are
therefore retained until cancellation is proved: Linux stops and observes
both the old timer and an already-fired service as non-active; macOS stops
the recorded PID, observes the old launchd job as absent, and proves the
process table contains neither the fixed durable command nor its plain-revert
temporary self-copy. A live PID whose command no longer matches is ambiguous,
not assumed to be harmless reuse. An inconclusive or failed cancellation keeps
every legacy guard and blocks a new generation.

If the checkout script is unavailable, treat emergency listener restoration
and transaction cleanup as separate operations. First read the state file;
do not source it. Restore only the listener, using the recorded owner and unit:

```sh
# Fedora: inspect owner=, socket_unit=, and service_unit= first.
sudo sed -n '/^owner=/p;/^socket_unit=/p;/^service_unit=/p' \
  /etc/ssh/sshd_config.d/.loopback-state
# owner=service:
sudo rm -f /etc/ssh/sshd_config.d/10-proxenos-loopback.conf
sudo sshd -t && sudo systemctl restart RECORDED_SERVICE_UNIT
# owner=socket:
sudo rm -f /etc/systemd/system/RECORDED_SOCKET_UNIT.d/10-proxenos-loopback.conf
sudo systemctl daemon-reload && sudo systemctl restart RECORDED_SOCKET_UNIT

# macOS: inspect remote_login_was= first.
sudo sed -n '/^remote_login_was=/p' /var/db/proxenos-loopback-sshd/state.env
sudo launchctl bootout system/systems.proxenos.sshd-loopback
sudo rm -f /Library/LaunchDaemons/systems.proxenos.sshd-loopback.plist
# ONLY when the recorded value was on:
sudo launchctl enable system/com.openssh.sshd
sudo launchctl bootstrap system /System/Library/LaunchDaemons/ssh.plist
sudo launchctl print-disabled system
sudo launchctl print system/com.openssh.sshd
```

`RECORDED_*` means the literal validated value printed above. Once access is
restored, recover the checkout and run its `revert` to arbitrate and remove
the generation timer, boot unit/plist, durable copy, readiness/creation
state, and legacy resources. Do not wildcard those transaction artifacts
away: an unproved callback may already be running, and the retained
ownership/completion/decision tombstones are not active listener artifacts.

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

Both hook lines (`ProxyCommand … dial -- '%h'` and `KnownHostsCommand …
known-hosts -- '%h'`; an include written by 0.27.0–0.29.0 still shows
`dial "%h"`, and a plain `enable` upgrades it — `crates/proxenos-ssh/README.md`
§Quoting `%h`) then carry `--state-dir`. Without it they resolve `proxenos_store::default_state_dir()`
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

## §10 Phase-3 kickoff handoff

The fail-safe scripts were revised during the gortyn/2.4 close review using
only their hermetic self-tests. **No real box or live-fleet operation ran in
that review round.** Before the next flip, phase-3 kickoff must rehearse the
modified scripts on fulla, including generation-bound `deadman` → `arm` →
loopback-session `verify`, a stale-callback no-op, and rollback of fulla's
legacy `remote_login_was=on` state. Keep Screen Sharing connected throughout;
the rehearsal does not replace §6's off-box gate. Rehearse odin too: the
Linux callback path has never been observed firing on a Fedora seat (both
real timers were cancelled within seconds and no boot unit ever ran, so the
durable copy's execution under SELinux enforcing is untested); odin's KVM is
the safety net. Until both rehearsals, §7's emergency-revert note applies.

*Rehearsed 2026-09-15 (gortyn/3.4 F1, P3-25), each on the fixed script with
both findings (D1 §3, D2 §4) fixed first: odin — gen A timer, gen B boot unit
across a real reboot under SELinux enforcing, gen C verify, stale-callback
no-op; thor — gen A timer fired at 180 s, gen B verified by password over
`ssh 127.0.0.1` with the host keys pre-pinned; fulla — legacy `revert` with
the `remote_login_was=on` rollback, gen B boot plist across a real reboot,
gen C verified over the mesh. frigg has not rehearsed; §7's emergency-revert
note applies to frigg only.*

*frigg, 2026-09-23 (gortyn/4.6 prep, `results/transcripts/M4.6-frigg-refresh-*`):
the legacy layout reverted with the `1fa31ac` copy, then generation
`20260923T173936Z-…` by `deadman → arm → verify` on the current script over a
loopback session, and the off-box scan; the Checkpoint's reopen and re-close
the same day is §7's worked example. §7's emergency-revert note is retired.
Not exercised on frigg: a dead-man callback FIRING (timer or boot unit) — both
were cancelled by `verify` each time.*
