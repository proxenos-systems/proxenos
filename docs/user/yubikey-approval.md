# The YubiKey approval runbook: approving a sandbox's SSH signatures with a YubiKey (Linux and macOS)

**Generate the key ONCE, then run `enroll` at each seat; `enroll` only reads
the key.** The key lives in the YubiKey's PIV slot 9c, and `ykman piv keys
generate` makes it. If you run `ykman piv keys generate` again, on any
machine, the slot gets a NEW key. Every seat that enrolled the old one then
refuses each ask with `key_invalidated` until you enroll the key again at that
seat. Proxenos never generates a key; `enroll` only proves the existing one
and writes this seat's record of it.

This guide is for the operator of a Linux or Mac seat. A YubiKey does the same
job as Touch ID in the [Touch ID runbook](touch-id-approval.md): a sandbox asks
you to approve one SSH signature, with a key that only an **allowance** covers.
Here you approve with the YubiKey's PIN and a touch on the key. Writing an
allowance, what the agent inside the sandbox sees, and the enforcement
postures are the same for every factor, so read them in the Touch ID runbook:
[Write an allowance](touch-id-approval.md#write-an-allowance),
[What the agent sees](touch-id-approval.md#what-the-agent-sees) and
[Postures](touch-id-approval.md#postures).

## What an ask looks like

With grant enforcement at `on`, when a sandbox that may ask needs a key that
only an allowance covers, proxd starts the YubiKey helper. If the helper
finds the key ready, you see:

1. **A desktop notification naming the request.** On a Mac it is titled
   "Proxenos" and shows Script Editor's icon (macOS posts it through
   `osascript`).
2. **A PIN prompt.** On Linux it is the desktop's askpass or pinentry window,
   and it shows proxd's whole approval line (in an askpass, ending
   `— YubiKey PIN:`). On a Mac
   it is Apple's own smart-card PIN dialog.
3. **The key blinks: touch it.** One touch signs once.

- **Cancel refuses** the request with `approval_declined`.
- **No answer refuses.** If nothing completes within the timeout, the request
  is refused with `approval_timeout`. The YubiKey itself waits about 14.5
  seconds for the touch (measured), and the PIN has to be typed inside the
  same timeout, so **keep `[approval] timeout_secs` at 30 or more on a
  YubiKey seat** (the default is 30).
- **Each ask spends one use of a finite allowance, answered or not**, once the
  helper has found the key ready. Before that, nothing is spent: an absent or
  busy key, a locked screen or a blocked PIN fail the ask with nothing spent.
- **Only this seat's own sandboxes ask.** A YubiKey approves for the seat it
  is enrolled at, never for another seat's requests, even when the same key is
  enrolled at several seats.

## Before you start

1. **A YubiKey with PIV and firmware 5.3 or newer** (a YubiKey 5 series key).
   Older firmware cannot report the slot's policy, and `enroll` refuses it.
2. **`ykman`, the YubiKey Manager CLI**, on the machine where you generate the
   key. Proxenos itself never runs it.
3. **A Proxenos build that ships the helper beside proxd:** `proxenos-factor`
   on Linux, `proxenos-approval` on a Mac. With selfhost, `selfhost status`
   prints a line `approval      : helper present (builds/<sha>/<helper>)`.
   The Linux app
   installs it as `<state_dir>/bin/proxenos-factor`.
4. **On Linux, the seat must provide** `pcscd` (the smart-card service) and
   the PC/SC client library (`libpcsclite1` on Debian and Ubuntu,
   `pcsc-lite-libs` on Fedora), plus `systemd-logind`. See
   [Linux: pcscd and polkit](#linux-pcscd-and-polkit).
5. **On Linux, a PIN prompt program.** The helper uses the first of these that
   exists, in this order, and never one found through `PATH`, an environment
   variable or a setting:
   `/usr/libexec/openssh/ssh-askpass`, `/usr/lib/ssh/ssh-askpass`,
   `/usr/bin/ssh-askpass`, `/usr/bin/ksshaskpass`,
   `/usr/libexec/seahorse/ssh-askpass`, `/usr/bin/pinentry-gnome3`,
   `/usr/bin/pinentry-qt`.
6. **Arm the grant plane and let a sandbox ask**, exactly as steps 5 and 6 of
   the Touch ID runbook's [Before you start](touch-id-approval.md#before-you-start)
   describe.

## Change the PIN and the PUK first

A new YubiKey ships with the factory PIN `123456` and PUK `12345678`. Change
both before you enroll:

```sh
ykman --device <serial> piv access change-pin
ykman --device <serial> piv access change-puk
```

`--device <serial>` makes sure the command reaches the key you mean; the
serial is printed by `ykman list --serials`. A PIV PIN is 6 to 8 characters.

The **management key may stay at its default.** Whoever holds it can
regenerate slot 9c, but nothing more that matters here: a regenerated slot is
a new key, which every seat refuses with `key_invalidated`, and it can never
sign as the key you enrolled.

## Generate the key (once per YubiKey)

```sh
ykman --device <serial> piv keys generate -a ECCP256 \
  --pin-policy ALWAYS --touch-policy ALWAYS 9c pub-9c.pem
ykman --device <serial> piv certificates generate \
  -s "CN=proxenos approval" 9c pub-9c.pem
```

- **The policies are required.** `enroll` and every ask refuse a slot that
  does not need the PIN AND a touch for every signature, and a key that was
  imported instead of generated on the YubiKey.
- **The second command asks for the PIN and a touch.** It writes a
  self-signed certificate into slot 9c, which lets macOS find the key. The
  name after `CN=` is yours to choose.
- **Run this once.** To enroll the same key at another seat, go straight to
  [Enroll at each seat](#enroll-at-each-seat).

## Linux: pcscd and polkit

proxd runs as a systemd user service, so the helper reaches the YubiKey
through `pcscd`, and `pcscd` asks polkit whether that user may use the card.

- **What is measured:** on a Fedora Atomic (Aurora) image, the image's own
  `/usr/share/polkit-1/rules.d/99-pcscd.rules` grants both pcsc-lite actions
  (`org.debian.pcsc-lite.access_pcsc` and `org.debian.pcsc-lite.access_card`)
  to the `wheel` group. With the operator in `wheel`, a user service reached
  the card whether the desktop was logged in, locked or logged out, and over
  SSH alone.
- **What is not measured:** a seat whose image ships no such grant, where
  pcsc-lite's own policy allows only an active local session. Whether a user
  service reaches the card there has not been tried. If `enroll` reports that
  the smart-card service cannot be reached while `pcscd` is running, check
  the polkit rules first.
- **What Proxenos checks:** the build is checked in CI (the "PC/SC link
  library is reachable" step in `.github/workflows/ci.yml`), and at run time
  the helper itself refuses typed when the seat lacks a piece:
  `smartcard_unavailable` when `pcscd` cannot be reached, `pin_required` when
  logind reports no desktop session at the seat (a seat without
  systemd-logind reads the same way), all before anything is spent.

## Enroll at each seat

Run `enroll` **at the seat, at its unlocked desktop**, with the YubiKey
plugged in. It asks for the PIN once and for one touch, signs a fresh
challenge to prove the slot's key, and only then writes
`<state_dir>/approval/factors/yubikey_piv-<serial>-9c.json`. proxd reads the
factors directory on every ask, so no restart is needed.

**Linux.** The helper reads the attestation from the YubiKey itself. proxd
creates the factors directory, owner-only, when it starts, and only then: a
directory removed while proxd runs comes back at its next start. If it is
missing (an older proxd, or removed while proxd runs), create both levels
yourself. `enroll` refuses a factors directory
that group or others can write to, so `chmod 700` one that already exists
that way.

```sh
# Only if approval/factors is missing:
mkdir -p -m 700 ~/.proxenos/selfhost/state/approval ~/.proxenos/selfhost/state/approval/factors
~/.proxenos/selfhost/bin/builds/<sha>/proxenos-factor enroll \
  ~/.proxenos/selfhost/state/approval/factors --serial <serial>
# enrolled …/approval/factors/yubikey_piv-<serial>-9c.json
```

With the Linux app, the helper is `<state_dir>/bin/proxenos-factor` and the
state directory is `~/.local/share/proxenos` (`$XDG_DATA_HOME/proxenos`).

**macOS.** Export the two attestation files with `ykman` first, in DER form:

```sh
ykman --device <serial> piv keys attest -F DER 9c leaf.der
ykman --device <serial> piv certificates export -F DER f9 f9.der
~/.proxenos/selfhost/bin/builds/<sha>/proxenos-approval enroll \
  --kind yubikey_piv ~/.proxenos/selfhost/state/approval/factors \
  --serial <serial> --attestation leaf.der --attestation-issuer f9.der
# proxenos-approval/1
# ok …/approval/factors/yubikey_piv-<serial>-9c.json sha256:<factor fingerprint>
```

(Outside selfhost: `proxenos-approval enroll --kind yubikey_piv
<state_dir>/approval/factors …`.)

`enroll` refuses, and writes nothing, when:

- the slot is empty, holds a key imported from outside, or lacks PIN ALWAYS
  and touch ALWAYS;
- the firmware is older than 5.3;
- the YubiKey and its attestation disagree, or the serial is not `--serial`;
- an enrollment for that key already exists (pass `--replace` to replace it);
- Linux: the factors directory is missing (proxd creates it when it
  starts), is not owned by this user, or its group or others can write to
  it;
- no PIN prompt is in reach (Linux: run it at the seat's unlocked desktop);
- the PIN is blocked, or not 6 to 8 characters;
- Linux: the PIN is wrong (one retry spent; macOS's dialog asks again in
  place instead);
- Linux: nobody touches the key within 30 seconds (the PIN was accepted, so
  no retry is spent); macOS: `touch_timeout`, after the key's own touch
  window of about 14.5 seconds.

Every refusal names its reason on the terminal.

## Which factor asks first: `prefer_factor`

A seat may have more than one factor enrolled: Touch ID and a YubiKey on a
Mac, or two YubiKeys. By default an ask tries the Mac's Touch ID first, then
YubiKeys in file-name order. To lead with a YubiKey instead, set,
in `<state_dir>/config.toml`:

```toml
[approval]
prefer_factor = "yubikey_piv"   # or "macos_secure_enclave"; anything else refuses startup
```

- **The next factor is tried only if one fails before its prompt appears**
  (for example, the YubiKey is unplugged), and only inside the same timeout.
  Once a factor is ready and has asked, its answer stands: a cancelled PIN
  prompt is never followed by Touch ID.
- **The record names the factor that answered.**
- **proxd's startup line says which order applies.**

**Rolling back below 0.30.0: remove the `prefer_factor` line first.** An older
proxd refuses to start on a key it does not know. An older proxd also cannot
read a YubiKey enrollment; on a Mac it keeps using Touch ID.

## Two keys at a seat, one key at many seats

- **Two YubiKeys at one seat:** enroll each, with its own serial. They are
  tried in file-name order; a key that is not plugged in fails before its
  prompt, so the next one asks.
- **One YubiKey at many seats:** generate once, then run `enroll` at each
  seat. Each seat keeps its own record of the same key, and each still
  approves only its own sandboxes. Never run `ykman piv keys generate` at the
  second seat: that replaces the key on the YubiKey and breaks every other
  seat's enrollment (`key_invalidated`).

## When another program holds the YubiKey

Only one program at a time can use the YubiKey's smart-card interface. When
another one holds it, typically GnuPG's `scdaemon` or `yubikey-agent`, the
ask fails `token_busy` before any prompt, with nothing spent (measured on
Linux with `scdaemon`). Stop the program holding it (for `scdaemon`,
`gpgconf --kill scdaemon`) and the next ask works.

After an ask that was cut off while the key was waiting for a touch, the key
stays busy until its touch window runs out (up to about 14.5 seconds,
measured on Linux and macOS); the next ask may wait that long, then works.

## Never enable APDU tracing

**Never turn on `pcscd`'s APDU logging (`pcscd --apdu`) or libccid's debug
logging on a YubiKey seat.** The PIN travels to the YubiKey through `pcscd`,
so with tracing on, the PIN is written to the system journal.

## If you mistype the PIN

- **Linux: one PIN entry per ask.** A wrong PIN ends that ask
  (`approval_failed`), spends one use of a finite allowance, and uses one of
  the YubiKey's PIN retries; the prompt is not shown again. The next ask asks
  again. A PIN that is not 6 to 8 characters is never sent to the YubiKey, so
  it uses no retry, but the ask still ends and spends.
- **macOS: Apple's dialog asks again in place** ("2 tries left", "1 try
  left"), so ONE ask can use every remaining try, and three wrong entries
  block the PIN.
- **A blocked PIN fails every ask before its prompt**, with nothing spent,
  until you unblock it (below).

A YubiKey allows three PIN tries by default; `ykman --device <serial> piv
info` shows how many are left.

## Recovery

- **A blocked PIN:** unblock it with the PUK, with `ykman`, never through
  Proxenos:

  ```sh
  ykman --device <serial> piv access unblock-pin
  ```

  The key and every seat's enrollment stay valid. If the PUK is blocked too,
  the only way back is `ykman piv reset`, which erases every PIV slot and
  restores the factory PIN and PUK: change them, generate a new key and
  enroll it again at every seat.
- **A lost YubiKey:** remove its `yubikey_piv-<serial>-9c.json` from each
  seat's `<state_dir>/approval/factors/`. A second enrolled factor (Touch ID,
  or a second YubiKey) keeps approving; otherwise enroll a new key.
- **Stop all asks without a ceremony:** remove EVERY file in
  `<state_dir>/approval/factors/`. Every ask from then on is refused
  `prompt_unavailable`.
- **Linux app: the daemon won't start after switching builds.** Remove
  `<state_dir>/bin/proxd`, then turn launch-at-login off and on again in the
  app. The app installs a daemon only when none is installed, so this makes
  the next toggle install the app's own build again (`proxd`,
  `proxenos-factor` and the rest of the set).

## Linux: "the hard core-file limit is 0"

proxd on Linux may log this warning, once, at startup or at the first ask
that finds a YubiKey enrolled:

```
WARN approval: the hard core-file limit is 0, so a crash in the PIN prompt can leave PIN digits in a crash report (e.g. Apport). Set the hard core limit to 1 for the user proxd runs as (still no core files); the YubiKey approval runbook says how to apply it.
```

It appears only where a PIN prompt can actually run: enforcement `on`, a
YubiKey enrolled, and proxd's own hard core-file limit at 0. `enroll` prints
its own line when ITS limit is 0, since a terminal's limit can differ from
proxd's:

```
approval: the hard core-file limit is 0 for this enroll, so a crash in its PIN prompt can leave PIN digits in a crash report (e.g. Apport). Set the hard core limit to 1 for this user (still no core files); proxd warns separately if its own limit is 0.
```

**Why 1 is safer than 0 here.** The helper lowers its core limit to 1 byte
before anything else, and the PIN prompt it starts inherits that. At 1 byte the kernel abandons a crash dump before
any crash handler sees it (measured). But no program may raise a hard limit,
so where the hard limit is 0 the helper has to stay at 0. It still tells the
kernel to dump none of its memory, so no core holds the prompt's heap or
stack. A crash handler that ignores the limit, such as Apport (per its
source), still receives the crashed program's registers, which may hold PIN
digits. systemd-coredump honours the limit and keeps nothing.

**Units.** `limits.conf` counts the core limit in KiB: `hard core 1` is 1,024
bytes. That is still below the 4,096-byte minimum for a core file, so the
user still gets no core files. It does not stop crash handlers for that
user's other programs; only the helper's own 1-byte limit does that.

**How to set it, for proxd's user only.** Leave a `* hard core 0` line alone
(security baselines such as the CIS benchmarks check for exactly that line):

1. As root, add a line for the user proxd runs as, either in
   `/etc/security/limits.conf` or in a file under `/etc/security/limits.d/`:

   ```
   <user>  hard  core  1
   ```

   A line naming the user wins over `*`, whichever comes first, in the same
   file or in different files (measured both ways).
2. **Restart that user's systemd user manager.** proxd is a systemd user
   service, and every user service takes its limits from the user manager,
   which reads them only when it starts. So restarting proxd alone keeps the
   old limit: a user service started before the manager restarts still gets
   it (measured with a new user service, not proxd itself). Either:
   - without lingering: log out completely, leaving no session at all (SSH
     sessions included), then log in again (measured, with lingering
     switched back on standing in for the login); or
   - if the user has lingering on (`loginctl show-user <user> -p Linger`),
     run `sudo systemctl restart user@$(id -u <user>).service` (measured), or
     reboot. Restarting the user manager stops every service that user runs.
3. Check that proxd has it:

   ```sh
   # proxd.service for the app, proxenos-dogfood.service for selfhost
   grep 'Max core file size' /proc/$(systemctl --user show -p MainPID --value proxd.service)/limits
   # Max core file size        1024                 1024                 bytes
   ```

   proxd no longer warns from its next start.

**Not `LimitCORE=1`.** Under `* hard core 0`, `LimitCORE=1` on proxd's user
service has no effect: the service still starts, still runs at 0, and nothing
says so (measured).

The other way out is to turn Apport off on that machine.

**A GNOME desktop with Apport (for example Ubuntu): install an askpass.**
Install `ssh-askpass-gnome` (Debian and Ubuntu), which provides
`/usr/bin/ssh-askpass` (checked on Debian 13 and Ubuntu 24.04), so the
helper finds that prompt before `pinentry-gnome3`. `pinentry-gnome3` hands
the PIN to a separate GNOME prompter process that the helper does not start,
so the helper's core-limit protection does not cover it.

## Why does the YubiKey never ask?

Check these in order.

1. **On Linux, is there an unlocked desktop session?** The helper asks only
   where you are at the seat's desktop:

   ```sh
   loginctl list-sessions
   loginctl show-session <id> -p Type -p State -p LockedHint -p Remote -p Seat
   ```

   It needs exactly one local graphical session of yours at a seat
   (`Type=wayland` or `x11`, `Remote=no`, a `Seat`, not closing), and that
   one must be `State=active` with `LockedHint=no`; two such sessions also
   fail `pin_required`. A locked screen
   fails the ask `session_locked`; no desktop session (logged out, or only
   SSH) fails it `pin_required`; both before anything is spent.
   On a Mac, a locked screen, or a session switched away from with fast user
   switching, fails the ask `session_locked`, before anything is spent.
2. **On Linux, is there a PIN prompt program?** One of the paths in
   [Before you start](#before-you-start), item 5, must exist and be
   executable; otherwise the ask fails `pin_required`.
3. **Read proxd's log.** On Linux:

   ```sh
   journalctl --user --since "-10min" | grep approval
   ```

   On a Mac, look for `approval` in `~/Library/Logs/Proxenos/proxd.log`.
   [The daemon's log on a Mac](daemon-log-on-a-mac.md) says what to do if that
   folder isn't there.

   proxd names a factor file it cannot use and why (`an approval enrollment
   entry is not usable; asks skip it until it is fixed`). When a factor fails
   before its prompt and another enrolled factor is tried next, proxd logs
   the failure (`an approval factor failed before ready; …`, with
   `factor_failure=…`). The last factor's failure, or the only one's, is not
   logged: it is in that ask's audit row, as `factor_failure` beside
   `approval_failed` (`token_absent`, `token_busy`, `smartcard_unavailable`,
   `session_locked`, `pin_required`, `pin_blocked` or `key_invalidated`).
   `helper_unavailable` before the prompt means proxd could not run the
   helper or got no proper answer from it (the helper is missing beside
   proxd, crashed, or could not lower its own core limit), or the YubiKey
   answered something the helper does not expect. Check that the helper is
   there (`selfhost status`, or `<state_dir>/bin/proxenos-factor` for the
   Linux app), then unplug and replug the key.
4. **Is enforcement `on`, and may the sandbox ask?** See the Touch ID
   runbook's [Postures](touch-id-approval.md#postures).
