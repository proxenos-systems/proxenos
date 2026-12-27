# Linux packaging — the AppImage vehicle + the systemd-user-service lifecycle

> Subsystem deep-dive for v1.0/phase-10 (the Linux bring-up of the control-plane
> app). Companion to [`app.md`](app.md) (the app's architecture) and the locked
> decisions in [`../prds/v1.0/phase-10-design-notes.md`](../prds/v1.0/phase-10-design-notes.md).
> Normative one-liners live in [`invariants.md`](invariants.md); this file is the
> narrative.

## Why AppImage, and only AppImage

Proxenos is a **control plane for a daemon that creates rootless sandboxes**, and
that single fact decides the packaging:

- **Flatpak is structurally infeasible and is a recorded non-goal.** `proxd`
  creates youki containers (unprivileged user namespaces); a Flatpak runs under
  bubblewrap, where nested rootless userns is restricted — worse on the
  immutable/AppArmor configs in play. So `proxd`-with-youki cannot run inside a
  Flatpak. That would relegate Flatpak to GUI-only-plus-a-separately-installed
  host daemon — a two-step install whose sandbox buys little (the app reaches a
  host daemon that creates host sandboxes). Not worth the complexity.
- **AppImage is the honest fit:** unsandboxed and self-contained. It bundles
  `proxd` and the webkit2gtk-4.1 runtime, so the app installs/manages the daemon
  on the host and youki works normally. One download, runs.
- **Snap / AUR / `deb`-as-distribution / Windows** are out of scope. `deb` is
  built as a *convenience only* (it declares a webkit dependency rather than
  bundling it), never a distribution target.

## Immutable-distro fit (the design driver)

The target hosts are immutable (Bazzite / ublue-ucore and similar). Two
properties make the AppImage + user-service shape the right one, with **nothing
touching the base**:

- A self-contained AppImage needs no system package install — same-or-newer
  glibc is the only requirement, met by building on the **Ubuntu 22.04 glibc
  floor** (the Tauri-2 floor).
- The daemon lifecycle is a **systemd *user* service** under
  `~/.config/systemd/user/` (writable), not a system service or an
  `rpm-ostree` layer. Rootless youki already works on these kernels (the
  daemon CI's rootless-userns path).

## The bring-up shape: a `desktop` cargo feature, not a bare cfg flip

Every functional module of the app was `#[cfg(target_os = "macos")]` with a
"Linux fast-follow flips the cfg gates" note. The naive flip — `macos` →
`any(macos, linux)` — would break the existing `linux` CI job, which runs
`cargo {clippy,nextest,doc} --workspace` on the gnu host **with no
webkit2gtk**: the moment `tauri` becomes a Linux target-dependency that job must
link the gtk/webkit tree.

The mechanic (v1.0/10.2) is a **`desktop` cargo feature** (OFF by default):

- The Tauri runtime + daemon-IPC-client deps are `optional = true` in
  `[dependencies]`, gated by `desktop = ["dep:tauri", ...]`. The cheap
  `--workspace` build (feature off) compiles only the cross-platform `types`
  DTO half — no protoc/z3/webkit2gtk — exactly as before.
- `build.rs` calls `tauri_build::build()` iff `CARGO_FEATURE_DESKTOP` is set
  (build scripts read features via env, not cfg); `tauri-build` is the codegen
  crate (no gtk pull) so it stays an unconditional build-dep.
- The functional modules gate on `cfg(feature = "desktop")`. The one
  platform-specific module is the daemon-lifecycle helper — `launchd` (macOS) /
  `systemd` (Linux) — both under `desktop`, aliased to `daemon_lifecycle` so the
  Tauri handler list and the frontend's `ipc.ts` name a single path regardless
  of OS.

**macOS is not regressed:** it still compiles the full Tauri half, now via
`--features desktop` (the DMG build script + explicit `-p proxenos-app
--features desktop` clippy/test/doc steps in the `macos` CI job) rather than the
implicit macOS-target pull.

## The Linux daemon lifecycle (`systemd.rs`)

`systemd.rs` mirrors `launchd.rs` exactly — same `launch_agent_status` /
`launch_agent_set` Tauri commands, the same `LaunchAgentStatus` DTO (no binding
churn) — over a systemd **user** service:

- Writes `~/.config/systemd/user/proxd.service` (`Type=simple`,
  `Restart=on-failure`, `WantedBy=default.target`), then `systemctl --user
  daemon-reload` + `enable --now` / `disable --now` / `is-active` for
  install / remove / status.
- The unit runs a **bare `proxd`**; its launch settings (above all
  `--http-listen`, on for the loopback inference endpoint) come from
  `<state_dir>/config.toml`, so enabling also writes a default config (endpoint
  on) when none exists. An existing file is left untouched.

### Installed-then-bundled `proxd` resolution (decisions 2/3)

`resolve_proxd()` resolves the binary the service runs, in precedence order:

1. `PROXENOS_PROXD` (explicit operator/dev override),
2. a `proxd` on `PATH`, passing over one in the temporary folder of an
   AppImage's run: AppRun puts
   `$APPDIR/usr/bin` first on `PATH`, and the app that an update starts again
   inherits the `PATH` of the one before (`PROXENOS_PROXD` is held to the same;
   one in a folder that a person unpacked counts as installed, unless this app
   itself runs from it),
3. a known location (`/usr/local/bin/proxd`, `/usr/bin/proxd`),
4. the AppImage-bundled copy (`$APPDIR/usr/bin/proxd`, or a `usr/bin` sibling of
   the running exe — a `cargo run` dev build returns `None`, the Linux form of
   launchd.rs's "Contents/MacOS only" guard).

Every external source is marked **non-bundled**, so the app defers to it. This
single rule is the **split-out seam** ([`../future/0028`](../future/0028-standalone-proxd-distribution.md)):
a future standalone `proxd` distribution is picked up with no app change, because
the app is only a *client* of `proxd` (socket discovery, no in-process link).

### The stable bundled-`proxd` copy (the `$APPDIR` FUSE-mount fix)

macOS bundles `proxd` at `Contents/MacOS/proxd` — a path that persists after the
app exits, so the LaunchAgent can `ProgramArguments` it directly. The AppImage
equivalent (`$APPDIR/usr/bin/proxd`) is on a **FUSE mount that exists only while
the GUI runs**, so a unit `ExecStart`-ing it would point at a dead path the
moment the app closes — the "runs at login" service could never start headless.

So `deploy_unit` **copies a *bundled* `proxd` to a stable location** —
`<state_dir>/bin/proxd` (`<XDG_DATA_HOME>/proxenos/bin/proxd`) — and `ExecStart`s
that copy. The copy is staged via a temp file + atomic `rename` (so a refresh can
replace a `proxd` that is currently running — the live process keeps the old
inode; a direct copy onto a busy binary would `ETXTBSY`) and marked `0o755`. This
also makes the service robust to an **AppImage manager (e.g. Gear Lever)** moving
or replacing the `.AppImage`: the running daemon is the stable copy, independent
of where the AppImage currently lives. An **external** `proxd` is operator-managed
and already stable, so it is `ExecStart`'d in place and **never copied or
overwritten** (`future/0028` defer-to-external). `launch_agent_status.proxd_path`
reports the path the unit actually runs (the stable copy for a bundled proxd).
When an enabled unit's program is gone, as with a path in a mount that has ended
or a stable copy removed by hand, the status carries a notice with the way out:
turning the toggle off and on writes the unit afresh, and the stable copy when
there is none (one that is there is kept, below). systemd is asked for the
program over `busctl --json`.

**The launch-at-login toggle copies only on a first install** (#665, operator
ruling 2026-10-15): with a `proxd` already at the stable path, `enable()`
enables the installed set as it is — running or stopped — so an older
AppImage can never downgrade it; and it never rewrites the files or unit file
of a running unit. When it keeps an installed (or running) daemon it says so,
neutrally — the kept daemon may be newer, equal or older, and only the offer
compares: the status it returns carries the notice "Using the installed
daemon at `<path>`; Refresh updates it when the app offers a newer one."
(Settings renders it in a reserved two-line slot under the toggle, no-CLS.)
Replacing an installed
`proxd` is the refresh's alone (below). The strictly-newer rule is enforced
twice — by the offer (`proxd_refresh_status`) and again inside the
`proxd_refresh` command itself — and both compare the bundled
`proxd --version` with the CONNECTED daemon's `daemon_version`, never the
installed binary's (the command runs no installed binary). Both also act only
where the unit is the connected daemon: the unit runs, the app is connected to
the default state dir's daemon, and the unit starts the stable copy, this app's
own bundled `proxd`, one in the temporary folder of an AppImage's run (an earlier
build wrote units of both kinds) or a program that is gone. That folder is known
by the name the AppImage runtime gives it, `.mount_*` or `appimage_extracted_*`.
A unit state that cannot be read counts as not running here, and when systemd
does not tell the unit's program, no refresh is offered: it may be the
operator's own. Two known limits, on macOS too. A daemon run by hand on the
default state dir, while the login service keeps failing beside it, counts as
the service's: the refresh restarts the service, and the old daemon stays
connected. On Linux that refresh also copies the bundled set over the installed
one, which may be newer: only the connected daemon's version is compared. And
all of a user's daemons share one default socket path, and the last one started
takes it. The app tells them apart by the state dir it connected through, so
another state dir's daemon that took the socket counts as the login service's
when the app reached it through the default state dir. Known limit
(a recorded residual, operator ruling 2026-10-15): a STOPPED installed set
that cannot start or connect has no in-app recovery — the toggle will not
copy over it and Refresh is offered only to a connected daemon. The manual
recovery: remove the installed `<state_dir>/bin/proxd`; the next toggle is
then a first install and copies the bundled set. If that first install fails
and its files cannot all be put back, the toggle returns the error naming
them before `enable --now`, so it starts nothing.

**The Firecracker VMM rides with the bundled copy (2026-10-01).** A release
AppImage carries the pinned `firecracker` beside its `proxd`
(`$APPDIR/usr/bin/firecracker`, plus its upstream license texts under
`usr/share/licenses/firecracker/`). `build-app-appimage-linux.sh` adds it
while repacking, not as a Tauri `externalBin`, so the `deb` convenience target
installs no `/usr/bin/firecracker`. The daemon looks for a `firecracker`
beside its own executable after env and config.toml (ADR 0023 decision 7, as
built). So `deploy_unit` copies the VMM to `<state_dir>/bin/firecracker` the
same way it copies `proxd`, and removes a stale one when the bundle carries
none. An external `proxd` gets nothing copied beside it.

**So does the YubiKey approval helper (gortyn/phase-7, P7-15).** The AppImage
carries `proxenos-factor` beside its `proxd`
(`$APPDIR/usr/bin/proxenos-factor`), added while repacking like the VMM and
not linuxdeploy'd: it links the HOST's `libpcsclite.so.1`, the one that speaks
the host's `pcscd`. proxd resolves a factor kind's helper beside its own
executable and never from `PATH` (gortyn/phase-7's decision 3), so
`deploy_unit` copies it to
`<state_dir>/bin/proxenos-factor` with the VMM, by the same rule
(`BUNDLED_SIBLINGS`), and removes a stale one when the bundle carries none.

### The AppArmor profile (Ubuntu 24.04+)

Under `kernel.apparmor_restrict_unprivileged_userns=1` an unprofiled proxd
cannot use the user namespace a rootless container sandbox needs
(`docs/future/0278`). The AppImage carries a profile template
(`usr/share/proxenos/apparmor/proxd`, from `assets/apparmor/proxd`), and
`deploy_unit` writes it to `<state_dir>/apparmor/proxd`, on a first install or a
Refresh (when it installs the bundle's files), with the stable proxd's
own resolved path filled in, but only for a path made of `[A-Za-z0-9/._+- ]`, since
AppArmor reads `,`, `{`, `*` and others as globbing even inside quotes. Another
path gets no file, and a stale one is removed; a failure here logs one warning
and never stops the deploy. The user loads it once:

```
sudo install -m 0644 <state_dir>/apparmor/proxd /etc/apparmor.d/proxd
sudo apparmor_parser -r /etc/apparmor.d/proxd
```

then restarts proxd. The file is writable by anything running as you: read it
before loading it (one profile, `proxd`, with your stable proxd's path
appended). It is narrower than the sysctl: it lifts the restriction for this
proxd and the programs it starts, not for other users' processes; code running
as you can still use it by replacing the binary at that path. On a host with more
than one Proxenos user, add each further user's
`@{proxd_paths}+="<their stable proxd>"` line to the installed
`/etc/apparmor.d/proxd` instead of re-running the install line, which would
replace the first user's profile. An installed `/etc` copy does not update when
a later release changes the profile: re-run the two lines. An external proxd
uses `assets/apparmor/proxd`, which covers `/usr{,/local}/bin/proxd`; another
path is added by hand.

## The updater + the Linux daemon-refresh (decision 4)

AppImage being the only vehicle collapses the updater story: `tauri-plugin-updater`
is retained as-is — the GitHub-releases `latest.json` endpoint + the pinned
minisign pubkey from phase-8, with Linux (`linux-x86_64`) artifacts added.
Tauri swaps the AppImage from its `.tar.gz` artifact. One signed path, one
vehicle; no Flatpak read-only-`/app` fork.

**An app update replaces `proxd`'s file, not the daemon that runs.** So both
platforms compare versions and offer a refresh:

- On macOS the bundle swap brings the new file, and launchd keeps the old
  process. The offer shows only for the login item that starts this app's own
  `proxd` and is the connected daemon; the refresh writes the plist again and
  starts the job from it (`launchd.rs`). Until the daemon is started again, by
  that or by a new login, the old one runs beside the new files.
- On Linux the GUI updates via the AppImage (carrying a fresh bundled `proxd`),
  but the *running* user-service `proxd` is a separate copy. So on connect the
  app compares the running version (the session's `daemon_version`) to the
  resolved one (`proxd --version`) and **offers** to refresh — `proxd_refresh`
  **stops** a running unit (any `ActiveState` but `inactive`/`failed`),
  **re-copies** the bundled `proxd` to the stable path, rewrites the unit, +
  `systemctl --user restart`. Each file it replaces is first moved aside to
  a name nothing holds — `<name>.prev`, else `<name>.prev-N` — so an earlier
  unfinished install's `.prev` (the older build's copy) is never renamed over;
  a failed install puts the old set back from exactly those names and, if the
  refresh stopped a running unit, starts the unit on it again (a unit that was
  not running stays stopped). If the old set could not be put back (a rename
  failed mid-install AND putting a file back failed), the unit is never
  started and the error names each file that was not restored. The unit
  stays ENABLED, so a later login, the toggle or Restart can start that
  possibly mixed set — the gap the operator's recorded stopped-broken-install
  residual covers (operator ruling 2026-10-15: no marker and no disable). The
  same state follows a SINGLE fault that kills the install between the first
  sibling's rename and proxd's (the app killed, a power loss). And a refresh
  stops only the UNIT: a daemon run by hand from `<state_dir>/bin/proxd`
  outside it keeps running beside the new siblings. And the one lock that
  serializes refresh, the toggle and Restart is in-process: the app enforces
  no single instance, so a second app instance can run a refresh beside the
  first's. `future/0300` (one build per directory, one atomic switch) removes
  all four by construction. The
  recovery is by hand: make
  `<state_dir>/bin` hold one build's `proxd`, `firecracker` and
  `proxenos-factor` (each `NAME.prev*` is an older copy of `NAME`), or remove
  `<state_dir>/bin/proxd` so the next toggle is a first install. A restart
  drops live sessions, so it is
  operator-initiated (an offer, never automatic), and it **no-ops for an
  externally-managed `proxd`** (decision 3 — the app never overrides an
  operator-provided binary, and never copies over it) and for a connected
  daemon that the unit does not run.

### The dev dogfood daemon (`tools/selfhost`, Linux)

`tools/selfhost/selfhost` (the dev-only dogfood lifecycle that powers the offload
tools — `/draft-commit` etc.) gained a Linux path beside the macOS one. It is
NOT the packaged app's login-service: it runs a **distinct** systemd `--user`
unit, `proxenos-dogfood.service` (vs the app's `proxd.service`), from a stamped
copy under `~/.proxenos/selfhost/bin/` (the macOS keychain-stable signing step is
a no-op on Linux), and keeps the same `update → smoke → swap → restart → verify →
auto-rollback` + LKG/`promote`/`rollback` shape over `systemctl --user`. The
units are distinct, but the dogfood daemon and the app login-item still share the
per-user IPC socket (`$XDG_RUNTIME_DIR/proxenos-<uid>.sock`) and `:8645` — run one
or the other. `cargo-nextest` is unaffected: its test daemons isolate
`XDG_RUNTIME_DIR` to a tempdir and use `--backend memory` (no socket, no `:8645`,
no keychain). The dogfood `smoke` isolates the same socket and uses a throwaway
port, so it can never hijack the running daemon's socket (`Listener::bind`
removes-and-rebinds on `AddrInUse`). It runs the default credential backend
with the backend doctor skipped, and its throwaway state dir holds no
credential, so it makes no keychain call either.
Full enumeration: `tools/selfhost/README.md` → "Test isolation".

**Sandbox-capable mode (0.10.6).** By default the dogfood `build()` uses the
empty-guest-image hatch (routing-only — the offload tools need only inference),
exactly as the CI `linux-app-build` job does. Setting `SELFHOST_BASE_IMAGE` to a
real base image (staged outside `target/` — build.rs's `copy_prebuilt` truncates a
same-tree source to 0 bytes) instead builds a **sandbox-capable** `proxd` that
launches agents in rootless youki sandboxes — the same youki path the daemon CI
exercises — so the app/daemon can be dogfooded "for real" against this persistent
daemon, with selfhost's current/LKG/promote/rollback loop. The macOS analog is
`SELFHOST_MACOS_GUEST_IMAGE` (left unset = macOS stays routing-only — Linux-first).
Backends come from `SELFHOST_BACKENDS` (a kind-agnostic list of `backend register`
arg-strings, forward-compatible with the Lemonade/vLLM adapters). No daemon change:
this is a build-time image swap + registration wiring in the dev tool; the
distinct-unit / shared-socket caveat above is unchanged.

## Sandbox mode and privileges (ADR 0008)

**The container tier is opt-in ([ADR 0038](../decisions/0038-linux-container-tier-is-opt-in.md),
release-readiness T7f).** Recipes, the CLI and the app request the virtualized
(Firecracker) tier by default, and the bundle ships its VMM and guest. A
container create refuses `unavailable` until `allow_container = true` is set
under `[sandbox]` in `<state_dir>/config.toml` and proxd restarts; only create is
gated, so a running container sandbox keeps working. Set the key on a host
without the virtualized tier (no `/dev/kvm`, VT-x off, a user outside the `kvm`
group, WSL2), for a **read-only bind** (the Firecracker tier serves read-write
binds only; the alternative is a read-write bind; read-only serving is
[`owed/release-readiness/t7/06`](../prds/release-readiness/owed/t7/06-the-micro-vm-tier-refuses-read-only-binds.md)), or to keep an `--interactive`
subscription login across launches. Stored container-tier recipes from an
earlier release refuse at launch until the key is set or the recipe is
re-registered with `--tier virtualized`. An older proxd refuses a
`config.toml` that contains the key, so remove it before a downgrade. The rest
of this section describes the container tier as it runs once opted in.

Both shipped units, the app's `proxd.service` and selfhost's
`proxenos-dogfood.service`, are systemd **user** units, so `proxd` runs as the
logged-in user and the container tier is **rootless**, the ADR 0008 default. The
daemon picks the mode from its real uid: uid 0 is root mode, any other uid is
rootless (`host_uid != 0` in `native_linux.rs`). Neither unit grants anything
more: the binary carries no setuid bit or file capabilities, and neither unit
sets `AmbientCapabilities=`, so real and effective uid agree.

`proxd` says which mode it runs, and what that mode guarantees, in ONE line per
start: INFO `native-Linux sandbox posture`, or a WARN naming each caveat and
refusal. With the container tier off, that line instead says it is off and names
the opt-in (INFO, or WARN under root mode), and the caveats are the doctor's.
`proxenos-doctor sandbox` prints the same report from the same source
(`backend/host_posture.rs`, compiled into the doctor via `#[path]`) plus the
opt-in rule, without reading `config.toml`, and `--mode root|rootless` checks
the other mode's prerequisites from a user shell. The doctor checks host facts;
it does not run a sandbox.

**Why the logged-in user, not a dedicated service account.** ADR 0008 decision 1
names a dedicated non-root user; the shipped units run as the logged-in user
instead (an ADR 0008 note is proposed for the operator). Two things decide it:
- the IPC listener accepts only peers with the daemon's uid
  (`proxenos-ipc` `listener.rs`, `verify_uid`), so the app and CLI would have to
  run as the service account;
- harness homes are owner-checked against `proxd`'s euid
  (`proxenos-kernel` `harness_folder.rs`), and they live in the user's home.

A lingering service account could run its own `systemd --user`, session bus and
Secret Service; it could not share the user's runtime approval at the seat, or
the user's keyring.

**What each mode needs, and what it guarantees.**
- **Cited** means read from the code or a pinned dependency.
- **Measured** means observed on a named host and run: odin (Bazzite, uid 1000,
  2026-10-15), `proxenos-doctor sandbox` and the odin gate's live container
  tests.
- **Not probed** means the daemon does not check it before a create.

| Touchpoint | Root mode | Rootless mode | Source |
|---|---|---|---|
| Daemon uid | 0 (uid 0 inside a user namespace, e.g. a toolbox shell, is WARNed: proxd picks root mode while libcgroups and libcontainer treat it as rootless) | the logged-in user | cited: `native_linux.rs` driver selection, `oci_spec.rs` `build_root(.., host_uid == 0)`, libcgroups `common.rs` `is_true_root` |
| cgroup hierarchy | unified v2 only | unified v2 only | cited: libcgroups built with `["v2", "systemd"]` (workspace `Cargo.toml`); a v1/hybrid host refuses create in both modes |
| cgroup driver | cgroupfs at the absolute `/proxenos/<id>` (libcgroups picks cgroupfs for any absolute path, although libcontainer forces its systemd flag whenever a user namespace is configured) | systemd `--user` transient scope under the user slice | cited: `oci_spec.rs` cgroup placement, libcgroups `common.rs` `create_cgroup_manager_with_root`; measured rootless: odin |
| systemd booted | n/a | required: libcgroups' systemd manager refuses when `/run/systemd/system` is absent (0.6.0 panicked) | cited: libcgroups `common.rs` `create_systemd_cgroup_manager`; probed (libcgroups' own `booted()` test), refused when absent |
| cgroup controller delegation | n/a | `cpu`, `memory` and `pids` must be delegated to `user@<uid>.service` (the spec sets all three) | cited: `oci_spec.rs` `build_resources`; not probed |
| User session bus | not used | required: `DBUS_SESSION_BUS_ADDRESS` or `$XDG_RUNTIME_DIR/bus`, resolved as libcgroups 0.7.0 resolves it | cited: libcgroups `systemd/dbus_native/dbus.rs`; probed, refused when absent |
| `busctl` | not used | required on PATH; libcgroups runs `busctl --user status` and reads `OwnerUID=` from it | cited: libcgroups `dbus.rs`; PATH presence probed, its output not probed |
| Lingering | n/a | `loginctl enable-linger $USER` for a seat that must run without a login session (a user unit stops at logout) | cited: `tools/selfhost/README.md` |
| User namespace | created, single-id map 0→0 | created, single-id map 0→the user; no `newuidmap`/subuid (a single mapping of one's own uid needs neither) | cited: `oci_spec.rs` `build_linux`, libcontainer `user_ns.rs` |
| Userns sysctls | `user.max_user_namespaces=0` refuses create (root's containers get a user namespace too) | `user.max_user_namespaces=0` and `kernel.unprivileged_userns_clone=0` each refuse create | cited: `host_posture.rs`; re-probed at every create |
| AppArmor userns restriction (Ubuntu 24.04+) | not affected | `kernel.apparmor_restrict_unprivileged_userns=1` blocks creates unless an AppArmor profile for `proxd` grants `userns`. The app writes one for the stable proxd to `<state_dir>/apparmor/proxd` (two sudo lines load it). WARNed at startup and relabelled after a failed create unless proxd's own label is exactly `proxd (unconfined)` | cited: `host_posture.rs` `apparmor_likely_cause`; measured: Ubuntu 26.04.1, AppArmor 5.0.2 (T7h): unprofiled the create fails (`userns_create` → `unprivileged_userns`, `sys_admin` DENIED), profiled it succeeds; Ubuntu 24.04 itself unmeasured; the decisive probe stays `docs/future/0279` |
| Rootfs read-only | OCI `root.readonly` set; libcontainer 0.7.0 remounts `/` read-only inside the container's user namespace and restates the mount's current flags (0.6.0 did not, the likely cause of 0248's failure); no root run has been measured on 0.7.0. Landlock beneath it | a recursive bind of the rootfs onto `/` with `ro`, the LAST spec mount; libcontainer binds by `open_tree` + `mount_setattr`, which only adds the read-only flag, so it holds on a locked-flag source too. Landlock beneath it, still REQUIRED: the daemon sets `PROXENOS_LANDLOCK_REQUIRED=1` and the entrypoint exits 64 on a non-enforcing Landlock even with `/` read-only | cited: `oci_spec.rs` `build_root`, `rootfs_ro_mount`; libcontainer 0.7.0 `process/init/process.rs`, `rootfs/mount.rs` `mount_into_container`; entrypoint `linux.rs` (`refuses_unenforced_landlock`); measured rootless: odin, a `/tmp` tmpfs (`nosuid,nodev`) and a btrfs home (2026-10-17, `docs/future/0277`); root UNSUPPORTED this release (0248) |
| Metadata writes on the shared base image | denied by the mount | denied by the mount (`EROFS`): `chmod`, `chown`, `utime`, xattrs, inode flags. Every container sandbox shares ONE base-image directory; libcontainer still creates missing mount points in it at create (`owed/release-readiness/t7/01`) | cited: `native_linux.rs` `a_sandbox_cannot_change_the_shared_rootfs`, `the_rootfs_refuses_xattr_and_inode_flag_writes`; measured: odin |
| Landlock ABI | any (defence in depth) | any; the mount denies `truncate()` on the rootfs, so ABI 1–2 is no longer a caveat; none refuses create | cited: `host_posture.rs` |
| Landlock path list | the read-only list always holds `/`; a spec env entry of the same name comes before the daemon's, and youki keeps the last of duplicate keys | same | cited: `landlock.rs` `compute_paths`, libcontainer `process/init/context.rs`; ordering pinned (`oci_spec.rs`) |
| `CAP_NET_ADMIN` | on the container init, inside its own user namespace, only when egress or inference is wired, to bring up loopback. The entrypoint clears the effective, permitted and inheritable sets before it serves any exec; the bounding set keeps `CAP_NET_ADMIN`, inert under `no_new_privs` | same | cited: `oci_spec.rs` `capabilities_for`; entrypoint `drop_all_capabilities` |
| `no_new_privileges` + seccomp allow-list | set | set | cited: `oci_spec.rs` |
| Kill and observe paths | uid ownership only: `pidfd_open` with `PIDFD_NONBLOCK`, the identity-checked `cgroup.kill`, `/proc/<pid>/cgroup` reads | same | cited: `native_linux.rs`; `pidfd_open` probed, refused when absent (`host_posture.rs`) |
| IPC clients | root only: the listener refuses any peer whose uid is not the daemon's | the logged-in user only. A sandbox's processes run as that same uid, so the boundary against them is path reachability: the shared socket is never bind-mounted in (ADR 0007), and binds that reach the runtime dir WARN | cited: `proxenos-ipc` `listener.rs` (`verify_uid`) |
| Daemon libraries | `libseccomp.so.2` must load; absent, `proxd` does not start | same | cited: workspace `Cargo.toml` |
| `/dev/kvm` (micro-VM tier only) | readable/writable; the VMM is not placed in a cgroup, and each create WARNs | the `kvm` group on distros shipping 0660; micro-VMs are placed in scopes of `systemd --user`, over the session bus; `busctl` is not needed for them | cited: `firecracker.rs` `probe_kvm`, `fc_cgroup.rs`; `proxenos-doctor virtualization` |
| proxd's own LSM confinement (SELinux/AppArmor) | unmeasured | the shipped profile is `flags=(unconfined)` + `userns`: it confines nothing, and processes proxd starts inherit it (measured T7h: the container payload reads `proxd (unconfined)`; seccomp + the capability drop still refuse `unshare`/`mount` there); SELinux unmeasured (0248) | 0248 names SELinux labels as a possible factor; T7h |

**The audit's answer to ADR 0008's question** ("nothing in the shipped shape
needs root beyond the optional mount-RO layer"): nothing in the container tier
needs root. Rootless needs the user's session (systemd, the bus, `busctl`,
lingering for a headless seat) and an unprivileged user namespace. Root adds the
cgroupfs driver. Root mode is unsupported in this release
(below). Both modes mount the rootfs read-only (rootless by a bind, since
2026-10-18). The micro-VM tier needs `/dev/kvm`, a
group, not root. Nothing found lets an exec skip the entrypoint's Landlock:
- the backend has no tenant-exec path;
- a missing `no_new_privs` exits 64;
- the read-only list is never empty, so the entrypoint's "both lists empty"
  arm cannot be reached on the container tier.

**A degraded host refuses at create, typed.** Where this mode cannot run a
confined sandbox, a container create refuses `unavailable`, naming the missing
prerequisite and its fix, before anything is allocated. Exactly these facts are
probed:
- either mode: no cgroup v2, `user.max_user_namespaces=0`, or `pidfd_open` with
  `PIDFD_NONBLOCK` refused (Linux below 5.10, or a seccomp profile);
- rootless: no Landlock, systemd not booted, no session bus, no `busctl` on
  PATH, or `unprivileged_userns_clone=0`.

A state directory too long for a sandbox's sockets is refused the same way.
Linux binds a Unix socket at a path of at most 107 bytes, so a container create
is refused when the state directory's path is over 42 bytes (over 39 for a
sandbox with the inference channel), and over 54 the micro-VM tier is absent.
This is computed from the path, not probed. proxd WARNs of it at startup when the
container tier is on, and over 54 also in the line that says why the micro-VM
tier is absent. `proxenos-doctor virtualization` checks the micro-VM tier's
limit; `proxenos-doctor sandbox` does not check the container tier's.

A rootless host on Landlock ABI 1–2, or under the AppArmor userns restriction
without the shipped profile, still runs, with the caveat WARNed once at startup.
Under the restriction without it, a create that then fails inside libcontainer
is refused `unavailable` with a hedged "likely cause" and the fixes, and its
detail goes to the log. The rows marked "not probed" still fail late, as `internal`.

### Root mode: UNSUPPORTED in this release

**Root is not a supported fallback for this release** (operator ruling,
2026-10-15, paraphrased: root is descoped). A host that cannot run rootless
gets the typed `unavailable` refusal and its fix, not a root unit. A root `proxd`
WARNs at every start that root mode is unsupported, and so does
`proxenos-doctor sandbox --mode root`, whatever the host's prerequisites read.

Why:
- **A root seat is a whole-seat change, not a unit swap.** A root `proxd`
  serves root clients only (the IPC listener's `verify_uid`), so the app and
  the CLI would run as root, and a sandbox's processes run as root through the
  0→0 map.
- **The root unit's own environment is missing pieces.** The credential broker
  needs a Secret Service on a bus a system unit does not have, and a system unit
  has no `XDG_RUNTIME_DIR`, where `proxd` puts its IPC socket.
- **Root create is unproven.** The one root container create on record failed
  at youki's exec stage, on libcontainer 0.6.0: a live test binary run under
  `sudo` on odin, with its bundle under `/tmp`. A real root `proxd` has never
  been run (`docs/future/0248`). The likely cause, unmeasured, was 0.6.0's bare
  read-only remount. It is gone from the code of 0.7.0, which restates the
  mount's flags (the table above), but no root run has been made on 0.7.0.

The way back is `docs/future/0248` (the failure) and `docs/future/0276` (a
privileged CI lane). The root code paths stay in the tree and are reported,
not removed.

## Rendering on a modern host: the EGL repack (v1.0/10.4)

The bundle `tauri build` produces is **not directly shippable**. tauri/linuxdeploy
pull the *build host's* (Ubuntu 22.04) `libwayland-*` and `libepoxy` in as
transitive GTK/WebKit deps. On a host with a much newer Mesa — exactly the target
audience, since Fedora Atomic / Bazzite ship bleeding-edge Mesa (26+) — those
stale glue libs can't talk to the host driver, and the webkit **web process**
aborts at startup:

```
Could not create default EGL display: EGL_BAD_PARAMETER. Aborting...
```

The webview never paints. The crash is backend-independent (X11 *and* Wayland)
and independent of `WEBKIT_DISABLE_DMABUF_RENDERER` / compositing-mode /
software-GL — it is the stale-userland-vs-new-host-Mesa skew, **not** a UI to
redesign and not a Proxenos logic bug. The libEGL/libGL/libgbm/libdrm *vendor*
libraries are (correctly) already excluded, so the host driver is in use; the
offenders are the GL/compositor **glue** (`libwayland-*`, `libepoxy`) that must
match the host too.

The fix is the standard AppImage posture for driver/display-server libraries —
exclude them so the host's modern copies load — applied as a **hard,
non-optional post-build step** in `build-app-appimage-linux.sh`:

1. `--appimage-extract` the freshly built AppImage,
2. delete `usr/lib/libwayland-*.so*` + `usr/lib/libepoxy.so*` from the AppDir,
3. make the AppDir readable by all (`chmod -R a+rX`). The pinned runtime extracts
   at 0755; newer ones (since 2026-09-28) extract directories 0700, and newer
   appimagetool builds refuse an AppDir other users cannot read, so this step
   keeps a bump from breaking the repack,
4. repack with the `appimagetool` inside the checked linuxdeploy plugin, and the
   checked type-2 runtime ("The AppImage tooling" below),
5. assert the AppImage starts with the checked runtime file (at most 16 bytes may
   differ: appimagetool writes a 16-byte digest into it), and that
   `--appimage-version` reports that file's `type2-runtime` commit. Both checks
   also run on tauri's own bundle before step 1, the bytes first, before the script
   runs the AppImage.

Hard, not optional, *because* the worst case — newest Mesa against the oldest-
glibc build userland — **is** the primary audience (immutable Atomic desktops).
Since the libs are *removed* (not re-bundled), the Ubuntu-build-vs-Fedora-host
path difference never bites: the host loader resolves them from `/usr/lib64`
(OSTree read-only `/usr`) unchanged.

### FUSE2 and the type-2 runtime (Atomic)

Fedora Atomic dropped the FUSE2 (`libfuse.so.2`) packages in the F44 cycle, so a
*type-1* AppImage fails to launch (`libfuse.so.2` not found) before any of its
code runs. Proxenos's AppImage uses the **static type-2 runtime**
(`AppImage/type2-runtime`), which carries no `libfuse2` dependency — confirmed by
`--appimage-version` (a `type2-runtime` commit) and `ldd` (no `libfuse`). The
exclusion repack embeds the checked runtime file, and the build **asserts** it
(step 5 above). Atomic users run the AppImage straight from `$HOME` — no
`rpm-ostree` FUSE2 layer.

### The AppImage tooling

Left alone, tauri downloads AppRun, linuxdeploy and linuxdeploy's AppImage
plugin, and the plugin downloads the type-2 runtime, all without a checksum.
The runtime is part of every AppImage we ship. So each build first runs
`scripts/fetch-appimage-tooling.sh`: it downloads the four files from fixed
release URLs into a fresh directory and refuses unless each matches its sha256
in `scripts/appimage-tooling.sha256`. tauri is pointed at that directory, and
its GitHub release downloads, the only kind tauri-cli 2.13.1 uses for these
tools, at a host that does not exist. If tauri-cli does not find the plugin it
goes on with an older one inside linuxdeploy, so the build also stops unless
the plugin it used is the checked file.

What the sums rest on: for AppRun, linuxdeploy and the runtime, the sum equals
the one GitHub shows for the release asset. GitHub shows none for the plugin, so
its sum is trust on first use (downloaded 2026-12-21). The runtime also carries
a signature that verifies, but the key comes from the same release and nothing
independent vouches for it. If upstream replaces or deletes a file, the build
stops; it never takes other bytes.

The runtime is upstream's dated release 20251108, the newest that is not the
moving `continuous` build. It predates upstream's change to 0700 directories: if
a user runs the AppImage in extract-and-run mode, the app's own files unpacked
under `/tmp` are readable by that machine's other users. Moving to a newer dated
release is a reviewed edit of one URL and one sum.

### The Critic pane (dogfooding)

The build sets `VITE_PROXENOS_CRITIC=1`, which unhides the dev-only Critic pane
through the frontend's existing build-time escape hatch (`App.svelte` /
`ui.svelte.ts` both gate on it — **no source change**). A **temporary dogfooding
enablement**; `VITE_PROXENOS_CRITIC=0` ships without it, and it should be dropped
before a public release. The Rust `run_critic`/`stage_*` commands degrade
gracefully when the in-repo `offload` tool / a `claude` binary are absent.

### A note on the Flatpak-first current

Atomic desktops are culturally Flatpak-first (Fedora recommends Flatpak and does
not officially endorse AppImage; the same sentiment recurs in the webkitgtk
threads). Worth knowing, but it does **not** reopen the decision: the
daemon-can't-live-in-bubblewrap constraint is unchanged, so AppImage stays the
right vehicle for *this* app even on a Flatpak-first distro.

## Build + CI

- **`scripts/build-app-appimage-linux.sh`** (the macOS-DMG-script mirror): build
  `proxd` and `proxenos-factor` release (the helper links pcsc-lite, so the
  build host needs `libpcsclite-dev`), stage the triple-suffixed `externalBin` sidecar
  (`binaries/proxd-x86_64-unknown-linux-gnu`, gitignored), `bun tauri build
  --features desktop --bundles appimage deb`. `externalBin` + the Linux
  `targets` are injected via `--config` (never the committed `tauri.conf.json`),
  matching the macOS discipline. It then runs the **EGL repack** (above —
  exclude `libwayland-*`/`libepoxy`, repack, assert the checked type-2 runtime) and sets
  `VITE_PROXENOS_CRITIC=1` (the dogfooding Critic pane).
- **CI `linux-app-check` and `linux-app-build` jobs** (ubuntu-22.04, the
  glibc floor; one job until 2026-10-08, split so the checks run beside the
  bundle build rather than in front of it): both install webkit2gtk-4.1 + the
  link deps; `linux-app-check` runs the desktop clippy/test/doc gates and
  `linux-app-build` builds the AppImage and uploads none. Both use the documented
  **empty base-image hatch** (`PROXENOS_PREBUILT_BASE_IMAGE` → an empty file)
  so `proxd` links without podman/musl — the jobs prove the desktop compile +
  the bundle structure, not the sandbox runtime (the real base image is a
  devbox/release concern, mirroring the `macos` job's guest-image hatch). On
  every run but a push to main (PRs, the merge queue) the AppImage is built
  **unoptimized**: the workspace crates at opt-level 0, every dependency as
  optimized as main builds it (`PROXENOS_APPIMAGE_UNOPTIMIZED=1`; the script
  carries the measurements), and the run summary says so. A push to main builds
  it fully optimized, once per merged tree, and `release.yml` ships its own.
  The trade: under the merge queue, a failure only the optimized build hits (a cold
  build past the timeout, disk, a link error) first shows on main's push
  run, after the merge, and turns main's `ci-gate` red; the queue run no
  longer catches it. Accepted (operator, 2026-10-08) over building the
  optimized AppImage twice per merge. The cheap `linux` `--workspace` job and
  the `app` (frontend/ts-rs) job are untouched.
- **`release.yml`** gains a Linux AppImage build + a `latest.json` merge step,
  authored alongside the pending-secrets macOS path. `appimage-linux` builds and
  tars the **repacked** AppImage; `sign-appimage`, a job of its own that builds
  nothing, signs that `.AppImage.tar.gz`. So the updater key is never on the
  machine that builds, and the signature matches the shipped bytes.

## Where it runs vs. where it builds (immutable host)

On an immutable Fedora-Atomic-class host the AppImage **runs** with nothing
installed (self-contained). The **build** needs the GTK/webkit toolchain, which
the immutable base doesn't carry — so the build happens in a toolbox/distrobox
container (ubuntu:22.04) or in CI. This split is intrinsic to immutable distros
and is the documented workflow.

## What stays out (phase-10 non-goals)

Flatpak / any sandboxed packaging (infeasible for the daemon); Snap/AUR;
`deb`-as-distribution; Windows; splitting `proxd` into its own distribution *now*
(the seam is built, the split is [`../future/0028`](../future/0028-standalone-proxd-distribution.md));
the `future/0052` hosted-CI PTY substrate fix (the terminal pane is
devbox-proven); any daemon/transport/routing/credential/endpoint/audit-kind
change — phase-10 is a client-and-packaging phase, audit kinds stay 43.
