# tools/fleet — run the real Linux gate from a non-Linux host

On macOS the privileged sandbox tests (youki/`libcontainer`, landlock, cgroup-v2,
seccomp) **cfg-out and false-pass** — a green `scripts/gate.sh` on the Mac does
*not* mean the Linux substrate is green. `remote-gate` closes that gap: it rsyncs
your working tree (uncommitted changes included) to a native-Linux devbox and runs
`scripts/gate.sh` there, host-native, streaming the output back.

It's plain `rsync` + `ssh` + the existing `scripts/gate.sh`. No daemon, no agent —
delete `tools/fleet/` and nothing else breaks.

## Setup

1. **Config.** Copy the example and edit it (the copy is gitignored):
   ```sh
   cp tools/fleet/fleet.env.example tools/fleet/fleet.env
   ```
   Set `FLEET_LINUX_HOST` to the devbox's SSH alias / DNS name. Defaults cover the
   rest. When the devbox role moves to another box, flip that one line.

2. **SSH.** Add the host to `~/.ssh/config` (auth via your existing agent; keep
   `ForwardAgent no`). Off-network, the Mac's WireGuard→Unifi tunnel + Technitium
   DNS make `odin.idealsolenoid.com` resolve and route unchanged.

3. **Remote toolchain.** On the atomic-Fedora devbox, get the toolchain + build deps
   on the host shell **without rpm-ostree layering** — Homebrew-on-host (recommended;
   the privileged-test path runs host-native, no container nesting):
   ```sh
   brew install rust cargo-nextest protobuf z3 libseccomp dbus
   ```
   Then write the file named by `FLEET_TOOLCHAIN_ENV` (e.g. `~/.fleet-toolchain-env`).
   remote-gate sources it over a NON-interactive ssh, which doesn't load the login
   profile — so put everything the build needs here (note `dbus` is **keg-only**, so
   its `dbus-1.pc` is under `opt/dbus`, not the main pkgconfig dir):
   ```sh
   . "$HOME/.cargo/env"
   eval "$(/home/linuxbrew/.linuxbrew/bin/brew shellenv)"
   export PKG_CONFIG_PATH="/home/linuxbrew/.linuxbrew/lib/pkgconfig:/home/linuxbrew/.linuxbrew/opt/dbus/lib/pkgconfig${PKG_CONFIG_PATH:+:$PKG_CONFIG_PATH}"
   export LD_LIBRARY_PATH="/home/linuxbrew/.linuxbrew/lib:/home/linuxbrew/.linuxbrew/opt/dbus/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
   ```
   (A Debian-Trixie distrobox with `distrobox-export`ed binaries is the CI-exact-libc
   alternative; leave `FLEET_TOOLCHAIN_ENV` empty then.)

4. **GNU rsync on the Mac.** `brew install rsync` — macOS ships BSD `openrsync`,
   which mishandles the `--filter=':- .gitignore'` rule. `remote-gate` auto-prefers
   a Homebrew rsync and warns otherwise.

## Usage

```sh
tools/fleet/remote-gate          # full gate, host-native, on FLEET_LINUX_HOST
tools/fleet/remote-gate fast     # inner-loop (fmt, clippy, nextest)
tools/fleet/remote-sh            # sync + an interactive shell to debug a failure
tools/fleet/remote-sh --no-sync  # just connect

FLEET_LOCK=0 tools/fleet/remote-gate     # skip the box lock (you know it's yours)
tools/fleet/fleet-lock.sh --self-test    # prove the lock still engages
```

## How it's wired (and why)

- **Dirty tree, not commits.** rsync sends exactly what's on disk (honoring
  `.gitignore`), so you can gate uncommitted work. Each `remote-gate` invocation
  uploads to a unique staging tree; only after it owns the fleet lock does it
  promote that snapshot into `FLEET_LINUX_DIR` and run the gate. A queued upload therefore
  cannot rewrite sources under the gate already running. Staging is removed on
  success, gate failure, or lock refusal. `test-remote-gate.sh` proves the
  queued/refused cases hermetically with fake SSH and a real local rsync.
  `remote-sh` uses its own disposable scratch tree unless `--no-sync` is given,
  so an interactive sync cannot rewrite the stable gate sources either.
- **No target-dir aliasing, no override.** The tree lands in `FLEET_LINUX_DIR` (its
  own dir, distinct from any native checkout), so its **in-tree `target/`** is already
  isolated. remote-gate sets **no `CARGO_TARGET_DIR` override** — one would redirect
  fixture builds (the musl `seccomp-probe`) away from the in-tree path the tests look
  for, silently skipping the landlock/seccomp/memory enforcement tests. rsync excludes
  `target/`, so `--delete` never wipes it and rebuilds stay warm.
- **Privileged container tests need a rootfs.** The youki create/exec/landlock/seccomp
  tests self-skip without a base image. Set `FLEET_BASE_IMAGE` (passed through as
  `PROXENOS_PREBUILT_BASE_IMAGE`) to a **current** one on the devbox — stale → false
  results; rebuild (`assets/base-image/build.sh`, needs podman) when unsure.
- **Where each gate class runs:** the full gate runs on the **host shell**
  (rootless, no sudo — cgroup-v2 + unprivileged userns are on by default on
  Fedora/Atomic), because rootless youki doesn't nest cleanly inside a default
  rootless distrobox. fmt/clippy/doc can run in a distrobox; the base-image rebuild
  needs the host + podman.
- **Two full gates on the same box at once is now refused, not just discouraged.**
  `remote-gate` wraps itself in [`fleet-lock.sh`](#fleet-locksh--serialize-heavy-work-on-a-shared-box);
  the second gate waits for the first instead of contending. The rootless
  user-manager serializes poorly, and the nextest `serial-sandboxes` group only
  serializes the container tests *within* a run — nothing serialized *across*
  runs until the lock existed.

## fleet-lock.sh — serialize heavy work on a shared box

On 2026-08-19 a `cargo mutants` sweep was started on odin beside two running
gates. Its build script runs a podman image build in **every** mutant tree; the
box reached load 109, `sshd` could not fork, and it was unreachable for ~35
minutes. The README said "don't run two full gates at once". Prose is not a
mechanism.

```sh
tools/fleet/fleet-lock.sh [--wait SEC] [--eta MIN] [--name NAME] -- CMD...
```

A cooperative, advisory lock — one atomic `mkdir` of `/tmp/proxenos-fleet.lock.d`
on the **remote** box, with the holder's identity written into it immediately
after. A second heavy command waits (default 1 h) and prints who it is waiting
for; if the wait expires it **refuses with exit 75** rather than piling on.
75 is `EX_TEMPFAIL`, deliberately distinct from `gate.sh`'s 1, so "the box was
busy" never reads as "the gate is red".

**You decide what is heavy.** Never wrap `ls`, `grep`, `git status`, or tailing
a log — making light commands queue behind a 40-minute gate is worse than the
contention it avoids. Wrap what saturates the box: a full gate, a cargo build, a
podman image build, a mutation sweep, an FC live arm.

- `remote-gate` **wraps itself by default** — it is the one caller that never has
  to make the judgement. `FLEET_LOCK=0` opts out.
- `remote-sh` does **not**, because an interactive shell is usually light. Take
  the lock by hand once you are on the box and about to do something heavy:
  ```sh
  tools/fleet/fleet-lock.sh --name 'cargo build' --eta 20 -- cargo build --workspace
  ```
- **Degraded, never failing** — an unusable lock root warns loudly and runs the
  command anyway; a broken lock must not become a broken fleet. Contention is
  *not* degradation: a genuinely held lock refuses.
- Abandoned locks are broken automatically (the wrapper AND its published child
  are gone, or the lock predates the last reboot). A `kill -9`'d wrapper leaves
  its still-running heavy child authoritative; the lock becomes stale only after
  that child exits.
- `--self-test` runs the whole check set, including a **positive control** — a
  lock that silently never engages would otherwise print the same PASS as one
  that works. It prints its own count; this file deliberately does not restate
  it (`docs/future/0079` — a literal count in prose is drift waiting to happen).
  Run it on any box whose shell or coreutils flavor is new.

The lock is keyed to the **box**, not to `FLEET_LINUX_DIR`: two different synced
trees on one machine contend with each other, which is the point.

## win-pwsh — run PowerShell on a Windows fleet box (Mjolnir)

The Windows fleet box (Mjolnir — the native-Windows Claude Code host + Windows-Proxenos
/ Lemonade dev host; **not** a Linux gate) is driven from the Mac the same way: over SSH.
But PowerShell-over-SSH has sharp edges — `powershell -Command -` reading a piped script
trips PSReadLine ("Specified method is not supported") on every line over a TTY-less
session and truncates output; nested quoting is fragile; CLIXML progress noise pollutes
stderr; and a big inline command hits the ~8 KB Windows command-line limit. `win-pwsh`
hides all of that:

```sh
tools/fleet/win-pwsh -c 'hostname; whoami'      # inline command
tools/fleet/win-pwsh -f setup.ps1               # run a local .ps1
tools/fleet/win-pwsh < setup.ps1                # script on stdin
tools/fleet/win-pwsh --host other-win -c '...'  # override the default host
```

It base64(UTF-16LE)-encodes the script into `powershell -EncodedCommand` (no stdin, no
PSReadLine), **auto-falls-back to `scp` + `-File`** when the script is too long for the
command line, silences the CLIXML stream, and passes the **remote exit code** straight
through. Host = `$FLEET_WIN_HOST` (fleet.env), else the `mjolnir` ssh alias. For files,
plain `scp` is already reliable: `scp x 'mjolnir:C:/Users/dustin/...'`. Background on the
gotchas (the gh-token DPAPI trap, the memory directory-junction) is in the
`project_mjolnir_setup` fleet-memory fact.

## win-custody-probe.ps1 — Credential Manager custody probe (Mjolnir)

`win-custody-probe.ps1` probes the Windows Credential Manager exactly the way
keyring 3's `windows-native` store uses it (`CRED_TYPE_GENERIC`,
`CRED_PERSIST_ENTERPRISE`, target `{account}.{service}`), so its PASS/FAIL in a
given session type predicts what proxd's `KeyringBackend` will see there. Born
for byzantion/7.2's two evidence jobs:

- **The DPAPI session-type matrix**: key-based SSH logons can't unlock the
  user's DPAPI master key (the recorded gh-CLI trap), so vault ops may fail in
  exactly the session type the dev loop uses. Run `-Mode probe` (a put→get→
  delete round-trip plus session context) in each session type and record it:
  ```sh
  tools/fleet/win-pwsh -c 'powershell -NoProfile -NonInteractive -ExecutionPolicy Bypass -File <repo>\tools\fleet\win-custody-probe.ps1 -Mode probe'
  ```
- **The per-user custody proof** (`future/0036` item 3): `-Mode write|read|delete
  -Target <name>` single ops, run as a second local user / SYSTEM via
  `schtasks`, against a credential the per-user daemon enrolled — the reads
  MUST fail (per-user vault isolation). A read never prints secret bytes
  (length + SHA-256 prefix only).

Parameters need a real `-File` invocation (`win-pwsh -f` inlines the script
body and cannot pass them — use `-c` with the synced-tree path as above).
Scripts here are ASCII-only: `-EncodedCommand` re-encodes to UTF-16LE and
non-ASCII has burned us in transit before.

## Not yet built

A `--git` reproducible mode (push the branch to a bare fleet remote on the box and
check it out, for exact-commit repro or driving the gate *from* Windows where CRLF
makes rsync fussy) is a clean future addition. The rsync path above is the daily
driver; add `--git` if/when you actually drive gates from the Windows box.
