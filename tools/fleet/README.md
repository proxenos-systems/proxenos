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
   rest. When the devbox role moves (Aurora → Bazzite), flip that one line.

2. **SSH.** Add the host to `~/.ssh/config` (auth via your existing agent; keep
   `ForwardAgent no`). Off-network, the Mac's WireGuard→Unifi tunnel + Technitium
   DNS make `bazzite.idealsolenoid.com` resolve and route unchanged.

3. **Remote toolchain.** On the atomic-Fedora devbox, get `cargo`/`rustc`/`protoc`/
   `libz3`/`libseccomp`/`cargo-nextest` on a host shell **without rpm-ostree
   layering**:
   - **Homebrew-on-host** (recommended for the privileged-test path — no container
     nesting): `brew install rust protobuf z3 cargo-nextest`, then put
     `eval "$(/home/linuxbrew/.linuxbrew/bin/brew shellenv)"` in the file named by
     `FLEET_TOOLCHAIN_ENV`.
   - **Debian-Trixie distrobox** (CI-exact libc): install the toolchain inside and
     `distrobox-export` the binaries; leave `FLEET_TOOLCHAIN_ENV` empty.

4. **GNU rsync on the Mac.** `brew install rsync` — macOS ships BSD `openrsync`,
   which mishandles the `--filter=':- .gitignore'` rule. `remote-gate` auto-prefers
   a Homebrew rsync and warns otherwise.

## Usage

```sh
tools/fleet/remote-gate          # full gate, host-native, on FLEET_LINUX_HOST
tools/fleet/remote-gate fast     # inner-loop (fmt, clippy, nextest)
tools/fleet/remote-sh            # sync + an interactive shell to debug a failure
tools/fleet/remote-sh --no-sync  # just connect
```

## How it's wired (and why)

- **Dirty tree, not commits.** rsync sends exactly what's on disk (honoring
  `.gitignore`), so you can gate uncommitted work. Incremental syncs are sub-second.
- **No target-dir aliasing.** The tree lands in `FLEET_LINUX_DIR` (its own dir, not
  a native checkout) and builds into `FLEET_REMOTE_TARGET` (outside the synced tree,
  so `--delete` never wipes the cache and a Bazzite-native session's `./target`
  stays independent). Reusing the same target across runs keeps rebuilds warm.
- **Where each gate class runs:** the full gate runs on the **host shell**
  (rootless, no sudo — cgroup-v2 + unprivileged userns are on by default on
  Fedora/Atomic), because rootless youki doesn't nest cleanly inside a default
  rootless distrobox. fmt/clippy/doc can run in a distrobox; the base-image rebuild
  needs the host + podman.
- **Don't run two full gates on the same box at once** — the rootless user-manager
  serializes poorly. The nextest `serial-sandboxes` group already serializes the
  container tests *within* a run.

## Not yet built

A `--git` reproducible mode (push the branch to a bare fleet remote on the box and
check it out, for exact-commit repro or driving the gate *from* Windows where CRLF
makes rsync fussy) is a clean future addition. The rsync path above is the daily
driver; add `--git` if/when you actually drive gates from the Windows box.
