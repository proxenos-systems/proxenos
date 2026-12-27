# Self-hosted Linux CI runners on `frigg`

The Linux CI design began by moving the gate onto `frigg` bare metal and now
runs it in the `eir` / `gna` / `hlin` / `syn` guest pool on that host. This
document keeps the original measurements and milestones as the decision
record, then documents the current pool and its trust boundary. Follows `docs/plan-template.md`.

Companion changes live in the **infra** repo (net-new runner role);
this doc is the single reference for both halves.

---

## Current guest-pool trust boundary

`eir`, `gna`, `hlin` and `syn` are persistent Fedora VMs, each with one
repo-scoped runner under the unprivileged `ghrunner` account. They are a
private-repository speed tier, not public-PR isolation. Both normal Linux lanes route on the shared
`linux-vm` capability; the `guest-<name>` labels exist only so the trusted
nightly refresh can address every cache independently.

The infra repo's boundary is deliberately small and operationally one-way:

- `provision-vm-runners.yml` refuses retained root or cache disks when a domain
  is absent. Its guest-storage half refuses once the root-owned runner service
  exists, so a rebuild starts with both disk paths absent rather than pairing a
  new root with an old writable cache.
- `configure-ci-guests.yml` is pre-registration only. Its always-run guard
  refuses an installed runner service before mutation. A fresh build pins
  `ghrunner` to uid/gid 1001 with no supplementary groups, requires sudo's
  complete policy to report no authorization, and proves that identity can
  actually open `/dev/kvm` read-write before claiming `nested-kvm`.
- `configure-gh-runner-guests.yml` refuses a local service, local `.runner`, or
  a same-name GitHub record (and refuses a bounded API page that could be
  incomplete). Registration is fresh-only and does not use `--replace`.
  All privileged filesystem and timer setup finishes before the runner service
  starts; the remaining tasks are controller-side API reads.
- These are operator guards, not a distributed transaction protocol. The
  fleet has one trusted operator; concurrent playbook invocations,
  `--start-at-task`, and in-place label/version repair are unsupported. If
  activation is interrupted after a GitHub identity is created, or any active
  runner needs an upgrade or repair, stop it through the trusted service
  manager, delete the exact API record, and destroy and recreate **both** guest
  disks. No runner credential, HOME, compiler cache, checkout, or disk crosses
  that rebuild.

This boundary prevents PR-controlled state from becoming a root provisioning
input; it does not sanitize warm state between unprivileged jobs. The
[fleet-wide go-public transition](#the-go-public-transition-fleet-wide)
therefore routes a fork's pull request hosted from the flip, and removes the
repo-scoped registrations before outside contributions are accepted.

---

## Decision

### The measurement first

Optimizing anything off the critical path is wasted work — the jobs run in
parallel, so wall clock is the slowest job, not the sum. Run `29960188434`
(byzantion/phase-9 PR, 27m45s wall):

| job | wall | critical path? |
|---|---|---|
| **`linux`** | **27m45s** | **← this is the wall clock** |
| `linux-app-build` | 14m11s | no — but it is the *floor* once `linux` moves |
| `macos` | 4m41s | no |
| `windows` | 3m24s | no |
| `app` / `license` / `preflight` / `docs-tracker` | ≤47s | no |

`linux` decomposed — nextest reports test execution separately from cargo's
compile, so the two are separable from the run log:

| segment | time | effect of moving to frigg |
|---|---|---|
| overhead — `Free up runner disk` 1m02, rust-cache restore 1m08 + save 1m16, toolchain 15s, apt 14s | **3m55s** | → ~0; all of it is hosted-runner tax |
| compile — clippy 5m23 + ~6m06 inside the nextest step + ~2m across the mesh steps | **13m30s** | → ~2–4m warm/incremental |
| test execution — 296s + 10s + 34s + 145s + 30s | **8m35s** | → ~9–10m, i.e. **slower** |

**The CPU is honestly assessed, not assumed.** The 8m35s of test execution is a
floor, and part of it is *serialized by design*: `.config/nextest.toml` sets
`serial-sandboxes = { max-threads = 1 }` because concurrent rootless container
creation over the systemd-user dbus wedges ~1-in-6 runs (`docs/future/0009`).
Serialized tests are pure single-thread wall clock, and a Zen 1 Ryzen 1700 is
meaningfully slower per-thread than a hosted vCPU. **Expect the test half to
regress ~10–20%.** The entire win is in compile + overhead, where 16 threads
(post-SMT) and a warm `target/` both apply.

Net: `linux` **27m45s → 11–14m warm**; workflow wall clock **→ ~14–15m**,
bounded by `linux-app-build`.

### What Phase 1 committed to (historical)

The guest-pool move and Phase 2 supersede the topology/job-count statements
below; they remain here to preserve the decision sequence and its measurements.

- **Exactly one job moves: `linux`.** Everything else stays hosted. It gains one
  new **self-hosted-only step**: the Firecracker live tier, which hosted runners
  cannot execute at all (no `/dev/kvm`) — ~11s, and it must stay an isolated
  invocation. See "The Firecracker tier" below.
- **Two non-ephemeral runners** on frigg, repo-scoped (**private-state
  topology; retired at the go-public transition below**), label `frigg-ci`.
- **A warm in-tree `target/`** as the single caching mechanism. No sccache.
- **XFS project quota** as the hard disk bound, since `/var` is XFS with
  `prjquota` and enforcement is *already on*.
- **SMT re-enabled** (8 → 16 threads).
- **`vars.LINUX_RUNNER`** as a one-second failover lever back to hosted, for jobs
  queued after the unset (a job already waiting keeps its runner label; the
  Risks table's frigg-offline row says how a waiting queue entry is cleared).

| job | decision | reasoning |
|---|---|---|
| **`linux`** | **→ frigg** | The whole critical path; all ~17m of compressible time is here. |
| `linux-app-build` | ~~**stay hosted (`ubuntu-22.04`)**~~ **superseded — Phase 2 (below)** | The 22.04 pin is the Tauri-2 **glibc floor** for the AppImage — a correctness constraint. Fedora 44 silently raises the floor and breaks the artifact for users. Also off the critical path, so moving it buys **zero** wall clock until `linux` drops under 14m11s. *Both premises expired at milestone 5: the trigger fired, and Phase 2 moves the job inside an ubuntu-22.04 container so the floor holds on frigg.* |
| `preflight` | stay hosted | 6–8s; keeping it hosted means frigg's health never gates the workflow. |
| `macos` | ~~stay hosted~~ **→ Apple-Silicon runner (`vars.MACOS_RUNNER`)** | *The "no macOS hardware" premise expired 2026-08-20 (a Mac mini joined the fleet). The macOS lane's design + rollout ledger: [`self-hosted-ci-runner-macos.md`](self-hosted-ci-runner-macos.md).* |
| `ios` | **→ the same Mac (`vars.IOS_RUNNER`)**, new 2026-10-08 | *Proxenos Root's simulator tests and its FFI; hosted `macos-26` otherwise. Its own lever so it rolls back without moving `macos`: [`self-hosted-ci-runner-macos.md`](self-hosted-ci-runner-macos.md), "The iOS lane".* |
| `windows` | ~~stay hosted pending M6.2~~ → routed to baldur 2026-08-23 → **hosted again, full gate** (baldur retired 2026-09-16) | *The hosted arm gained the full hermetic gate in #321 — the pinned z3 made `proxenos-prover` buildable there — so retiring the box cost wall time, not coverage. `vars.WINDOWS_RUNNER` is unset and no Windows runner is registered. Mjolnir is a separate Windows artifact-consumer seat, never a runner. Design + ledger: [`self-hosted-ci-runner-windows.md`](self-hosted-ci-runner-windows.md).* |
| `app` / `license` / `ee` / `docs-tracker` | stay hosted | ≤47s each. `ee` is new at byzantion/10.3 and unmeasured. |

**Phase-2 trigger, recorded but not done now:** once `linux` measures
consistently under **~12 min**, `linux-app-build` becomes the critical path.
Only then move it, and only **inside an `ubuntu:22.04` container** to preserve
the glibc floor. *(FIRED at milestone 5 — see "Measured result"; the move is
"Phase 2 — `linux-app-build` in a container", below.)*

### Verified live on frigg (not inherited from an earlier session)

*(Plan-time snapshot, kept as the baseline it was measured against. As of the
milestone 1b–3 rollout SMT is on — 16 threads — and `/var` reads 223.0 GiB
usable with ~164 G free; `Linger` is now yes for both `core` and `ghrunner`.)*

FCOS 44 / kernel 7.0.12 / `ucore-hci:stable`; 8 threads
(`mitigations=auto,nosmt`); 214 G free on `/var`; podman 5.8.4;
`user.max_user_namespaces=127484`; subuid `core:524288:65536`; `/dev/fuse` +
`fuse-overlayfs` present; cgroup v2 delegating `cpu memory pids`;
`api.github.com` reachable in 28 ms; `Linger=no`; no runner installed;
`/etc/containers/systemd/` empty.

Two findings shape the design:

- **`/var` is XFS with `prjquota` and project-quota enforcement is already ON.**
  A kernel-enforced hard directory cap needs no reconfiguration.
- **`nosmt` is removable.** `/usr/lib/bootc/kargs.d/` is empty and the
  deployment origin carries no karg lines, so it is a plain deployment karg.
  `/sys/devices/system/cpu/smt/control` reads `off`, not `forceoff`, so SMT
  toggles at runtime with **no reboot** — which makes it cleanly A/B-measurable.

### Two corrections to the original framing

1. **`target/` is not multiplied per branch.** A runner reuses one
   `_work/<repo>/<repo>` directory and checks out whatever ref, so branches
   *thrash* a single target dir rather than each getting one. Feature
   permutations (default/mesh/desktop) and the separate `ee/` workspace
   multiply *within* it. **Branch-aware eviction is therefore moot and is
   deliberately not built** — it would be machinery guarding nothing.
2. **A shared or redirected `CARGO_TARGET_DIR` is a correctness trap, not a
   perf choice.** `tools/fleet/README.md` documents it and the code enforces
   it: `crates/proxenos-sandbox/tests/integration/native_linux.rs:1241`
   hardcodes the in-tree fixture path
   `crates/proxenos-sandbox/tests/fixtures/seccomp-probe/target/…`, and
   `crates/proxenos-sandbox/build.rs:336` does
   `.env_remove("CARGO_TARGET_DIR")` to defend it. Redirect the target dir and
   the landlock/seccomp enforcement tests **silently skip** — a green run that
   tested less. **This plan never sets `CARGO_TARGET_DIR`.**

### Normative specs touched

**None.** No invariant, capability tag, audit kind, proto, or migration
changes. Audit kinds stay **51**. This is CI infrastructure only.

### Dependency additions

**None to the Rust workspace.** Host-side tooling on frigg only, via the
existing `homebrew_packages` convention: `cargo-nextest`, `cargo-sweep`,
`protobuf`, `z3`, `libseccomp`, `dbus`, **`gcc`** (plus
`btop`/`htop`/`iftop`/`vim`). Rust itself comes from **rustup**, not Homebrew —
see the toolchain split below.

**`gcc` is not optional, and its absence fails late.** ucore/FCOS ships only
`libstdc++.so.6` (the runtime SONAME) with no unversioned `libstdc++.so` and no
`g++`, so `proxenos-prover`'s z3 link (`-lstdc++`) cannot resolve — measured on
frigg: `gcc t.c -lstdc++` fails with `cannot find -lstdc++`. Homebrew's `gcc`
supplies the symlink, reached via
`LIBRARY_PATH=/home/linuxbrew/.linuxbrew/opt/gcc/lib/gcc/current`. Use
`LIBRARY_PATH`, **not `RUSTFLAGS`**, so it does not invalidate the cargo cache —
which matters more here than usual, since the warm cache is the whole point.
The trap is that **`clippy` and `doc` both pass without it** (neither performs a
final link); only `build`/`test` fail.

### Execution model — host systemd, not a Quadlet

A deliberate deviation from the fleet's Quadlet convention, and it removes the
highest-risk item outright. The runner agent runs as a **host systemd service**
and the toolchain is **Homebrew-on-host**, which
`ansible/playbooks/install-tools.yml` already implements. Consequently
`build.rs` calls **host** podman and the `libcontainer` tests use **host** user
namespaces: **no podman-in-podman, no nested user namespaces.** This is exactly
the recipe `tools/fleet/README.md` already proves on the Bazzite/Odin devbox
("the privileged-test path runs host-native, no container nesting").

**Toolchain split — load-bearing.** Homebrew's `rust` formula ships no
`rustup`, and `build.rs:302 require_musl_target` **falls through silently when
`rustup` is absent** — so a Homebrew-only Rust would pass preflight and then
fail deep inside `assets/base-image/build.sh`. Therefore: **Rust via rustup**
(into the runner user's `~/.cargo`), **C-level deps via Homebrew**. This also
means the `linux` job's toolchain step works unchanged on the runner: it drives
that same rustup. Since 2026-08-20 that step reads `rust-toolchain.toml` rather
than calling `dtolnay/rust-toolchain@stable` — the file now pins the channel
and carries the components and the `x86_64-unknown-linux-musl` target together,
which the action could not do (its `targets:` input attached them to whatever
`stable` resolved to, so a file-pinned toolchain would have had none). The
step's `rustup show active-toolchain || rustup toolchain install` form reaches
its fallback branch only on rustup >= 1.28; older rustup auto-installs on
`show` and never gets there, so every rustup version works.

### Milestone 1 — VALIDATED on frigg, 2026-07-26

The host-native premise is proven by execution, not argument.
`cargo nextest run -p proxenos-sandbox --profile ci` on frigg: **151 tests run,
151 passed, 0 skipped**, 2m16s wall / 103.5s execution, **0 leaked systemd
scopes**. The privileged tests genuinely executed — a self-skip returns in
microseconds, these did not:

| test | time |
|---|---|
| `native_linux::landlock_blocks_etc_truncate` | 12.88s |
| `native_linux::memory_limit_terminates` | 12.67s |
| `native_linux::wall_clock_terminates` | 11.79s |
| `native_linux::create_destroy_round_trip` | 10.83s |
| `native_linux::egress_policy_registered_on_create_unregistered_on_destroy` | 10.34s |
| `native_linux::landlock_blocks_etc_write` | 8.97s |
| `native_linux::seccomp_blocks_keyctl` | 8.81s |
| `native_linux::exec_in_echo_hello` | 8.27s |
| `base_image::*` (6 tests) | 5.9–11.7s |

`build.rs` drove **host** podman plus the musl cross-compile to a correct
94,501,410-byte artifact (`cargo build -p proxenos-sandbox`, 5m36s wall / 9m03s
user). No nesting anywhere. Supporting facts measured the same day: systemd user
manager `running` with `/run/user/1000/bus` present, cgroup v2 delegating
`cpu memory pids`, rootless `podman run` OK.

### The Firecracker tier — a coverage GAIN, not just speed

On a GitHub-hosted runner `/dev/kvm` opens for the job only after a `chmod`
(measured 2026-12-26 on six machines), and proxd is built there without a guest,
so the daemon's Firecracker tests self-skip. Where main's guest kernel is in the
cache, the sandbox crate's live tests run there as the `linux` job's last steps,
which block nothing (`hosted only, informational` in `ci.yml`). frigg is bare
metal: `/dev/kvm` is mode 0666 by systemd-udev default on Fedora-family (no
`kvm` group needed), `kvm_amd` is loaded, and all 8 cores carry SVM. Measured on
frigg with firecracker v1.16.1 (checksum-verified release binary; not packaged
on Fedora):

| test | time |
|---|---|
| `firecracker::live_fc_writable_bind_roundtrip` | 4.48s |
| `firecracker::live_fc_share_link_semantics_and_installers` | 4.16s |
| `firecracker::live_vm_oom_classified_memory_limit_exceeded` | 1.44s |
| `firecracker::live_boot_handshake_exec_and_mac_stack` | 1.21s |

**5 tests run, 5 passed, in 11.3s total** (the fifth,
`live_egress_git_clone_allow_and_deny`, additionally needs
`PROXENOS_LIVE_INTERNET_TESTS` and self-skipped). Boot handshake 1.21s against
Odin's recorded 0.87s — the expected Zen 1 penalty, still inside the 2s budget.

**It was an ISOLATED step, never a job-wide env (2026-07-26 to 2026-10-09).**
A non-empty `PROXENOS_PREBUILT_FIRECRACKER_GUEST_IMAGE` plus a valid binary
makes every proxd-spawning hermetic test unpack the ~540 MB guest into `/tmp`
at startup; at gate concurrency that produced **24 ENOSPC failures on Odin's
16 GiB tmpfs** (byzantion/8.5 as-built). frigg's `/tmp` is tmpfs **15.6 G** —
the identical exposure. The proven shape was `tools/m85/run-odin.sh`: one
nextest invocation per arm with the env exported only inside it. Since
2026-10-09 the guests embed the guest job-wide and the daemon's test fixture
removes the per-daemon unpack instead ("The daemon's Firecracker tests",
below). The FC step:

- sets `PROXENOS_LIVE_FIRECRACKER_TESTS=1` and
  `PROXENOS_FIRECRACKER_{GUEST_KERNEL,GUEST_ROOTDISK}` **in that step only**,
  over the two files of the guest this commit built (below), and sets
  `PROXENOS_REQUIRE_LIVE_SANDBOX=1` (as the workspace test step does), so an
  unset or missing VMM, kernel or rootdisk fails the tests instead of skipping them;
- uses the VMM the Linux bundle ships as `PROXENOS_FIRECRACKER_BINARY`:
  `assets/firecracker-vmm/fetch.sh` fetches the same pinned, sha256-checked
  release (since 2026-10-01; the runner's env file supplied it before; since
  2026-10-09 the embed step fetches it once for the whole job). On a runner
  without read-write `/dev/kvm` the embed step's
  `PROXENOS_REQUIRE_FIRECRACKER_TIER=1` should fail the workspace test step's
  daemon tests first, and this step, whose `if:` has no `always()`, is then
  skipped; its `/dev/kvm` arm fails it only where that gate did not fire;
- needs no embed: the sandbox tier reads the kernel/rootdisk paths directly.
  The job-level `PROXENOS_PREBUILT_FIRECRACKER_GUEST_IMAGE` reaches this step
  unused, with the same value as every other cargo step, so it costs no
  rebuild;
- names the workspace and features of the workspace test step, to reuse its build: with
  `-p proxenos-sandbox` it compiled eight of our crates again (34.54 s and 36.08 s in runs
  51476363352 and 51475785394). It runs
  `-E 'package(proxenos-sandbox) & test(/^firecracker::live_/)'` so it is one bounded
  invocation.

Verified during the run: `/tmp` never exceeded 1%.

**The guest comes from the PR's own commit (2026-10-01).** Until then the step
read `GUEST_KERNEL`/`GUEST_ROOTDISK` from the runner's env file, pointing at a
copy built by hand under `/var/lib/proxenos-ci/guest/`. That copy went stale
whenever the guest changed, so a guest change was never tested here before it
merged. Now the `linux` job builds the guest itself, with
`assets/firecracker-guest/build.sh` and the runner's podman, and the step unpacks
the archive ONCE into `RUNNER_TEMP` (the runner's disk, not the `/tmp` tmpfs,
emptied per job) and deletes the unpack on exit. The archive stays in the
runner's tool cache. The runner env file's three
`PROXENOS_FIRECRACKER_*` paths are overridden and no longer read, and neither
is `/usr/local/bin/firecracker` on the guests. (The job used to wait for the
hosted `guest-image-firecracker` job and download its image. That job still
builds the guest on every run, and `ci-gate` needs it.)

So the lane tests a guest of its own making, not the hosted build. Both jobs print
the archive's sha256, and equal sums mean the same guest: they were equal in run
51184347895 (2026-12-22). Nothing in CI boots the image that a dispatched bundle or
a release carries, and nothing did before (`owed/release-readiness/t9/164`).

The build takes no layer from an earlier one, so the packages are installed twice in
a job, once for each of the two images `build.sh` makes: 18 s more on `hlin` in that
run. The guests have no mirror: a base image that is not in a runner's store comes
from Docker Hub, and a failed pull stops the job. That run pulled none.

The kernel is what takes minutes, so each runner keeps one at
`$RUNNER_TOOL_CACHE/proxenos-fc-kernel/`, named after `FCGUEST_VMLINUX_SHA256` and
the hash of `build-kernel.sh`. The step checks its copy against the pin on every run.
A change to that script or to the pin, or a new runner, costs a kernel build, 196 s
on `hlin`. A new kernel that matches the pin is kept as soon as it is built and
replaces the kept one, so the next job there without that change builds its own again.
One that misses the pin is used and not kept, with a warning. If the image does not
build, the job stops there.

The by-hand build this replaced (`assets/firecracker-guest/build.sh`, 7m37s
on frigg) left one reproducibility datum worth recording: frigg's `vmlinux` came out
`d3ecb779914f2dedc5a90929ceaf77da3aab691cb240a861437fabdefccf2fd8`, **byte-identical
to the hash recorded when the same kernel was built on Odin** — a genuine
cross-machine reproduction. `rootdisk.ext4` did NOT match (`70f9ed88…` vs
`87b65e65…`), which is expected rather than alarming: it embeds the
cross-compiled entrypoint, and `build.sh`'s own header scopes cross-machine
identity to "the same rustc, musl-target, tar and zstd versions" (frigg is on
rustc 1.97.1; the Odin build predates it). A matching toolchain would not have
been enough: release-readiness/T9 (2026-10-17) measured an Odin build and a CI
build of one commit differing in the entrypoint's link layout (the host `cc`),
an empty `/etc/hosts` from the runner's podman, the apt mirror state, and on
Odin the SELinux label `mkfs.ext4 -d` copied (`owed/release-readiness/t9/03`,
`future/0183`). The label, the link layout and the hosts file have been fixed in
the recipe since; the mirror state has not.

### The daemon's Firecracker tests (2026-10-09)

The FC step covers the sandbox crate. The daemon's own Firecracker-tier
tests (`recipes_live_e2e::live_fc_coexists_with_youki_sandbox` and
`live_fc_daemon_restart_reconciles_orphan`,
`attach_live_e2e::live_fc_tmux_session_survives_a_dropped_attach` and
`live_fc_pty_tty_hardening`, and the `ssh_e2e` G1 and notice Firecracker
twins) need more: proxd itself must embed the guest, or its tier is absent and
their launches return `unavailable`. Until 2026-10-09 no CI lane embedded it,
so they skipped everywhere and ran only by hand (`tools/m85/run-odin.sh`).
Now, on the guests only:

- **The embed step** runs before the first cargo step, right after the step
  that builds this commit's guest. It stores the archive at
  `$RUNNER_TOOL_CACHE/proxenos-fc-guest/<sha256>.tar.zst`, fetches the pinned
  VMM, and exports `PROXENOS_PREBUILT_FIRECRACKER_GUEST_IMAGE`,
  `PROXENOS_FIRECRACKER_BINARY`, `PROXENOS_REQUIRE_FIRECRACKER_TIER=1` and
  `PROXENOS_TEST_FC_GUEST_DIR` (below) through `$GITHUB_ENV`. The daemon's
  Firecracker tests then run in the main nextest step. A hosted
  runner's proxd embeds no guest, so those tests skip there. The G1 and
  notice twins run on the guests too. Until 2026-10-10 they skipped there:
  `host_tools_skip_reason` found that `ssh-keygen` could not write a key
  (CI run 34210798953; every `ssh_e2e` test took ~0.02 s on `syn` in run
  37905417070), and nothing gated that skip. The guests' SELinux policy
  confined `ssh-keygen`; the fix was on the guests. Since then
  `PROXENOS_REQUIRE_SSH_TOOLS` on the main nextest step fails any test that
  would skip because OpenSSH cannot run, on both runner kinds.
- **Why a content-addressed path.** `build.rs` re-runs on the variable's
  value (`rerun-if-env-changed`) and on the archive's mtime
  (`rerun-if-changed`). A new build of the same bytes has a fresh mtime, so
  it would re-run the build script on every job and recompile
  `proxenos-sandbox` and everything that depends on it in the warm `target/`.
  The step writes the archive only when its sha256-named path is absent or
  fails its checksum. An unchanged guest therefore leaves both the value and
  the mtime alone, and a changed guest is a new path, so a new value. The cache
  keeps one archive. Every cargo step sees the same value, because a step
  without it would rebuild the same dependents again. The design rests on
  the archive being byte-reproducible: six hosted PR runs at six heads produced
  one sha (`237e1bac…`). `future/0183` (Resolved) traced Odin's per-build
  difference to the SELinux label `mkfs.ext4 -d` copied, fixed by
  `no_copy_xattrs`; hosted runners have no SELinux. Every job installs the
  guest's Debian packages afresh, since the build takes no layer from an earlier
  one (`BUILDAH_LAYERS`), so the archive changes when Debian publishes a new
  version of one, and the next job on each runner rebuilds once. If it stops
  reproducing, every job re-embeds and rebuilds those dependents; the disk stays
  bounded.
- **One unpack, shared.** Before every proxd spawn, the daemon tests'
  fixture `link_shared_firecracker_guest`
  (`crates/proxenos-daemon/tests/integration/common/mod.rs`) runs the
  product's `unpack_if_needed` once per guest hash into
  `<base>/proxenos-test-fc-guest-u<uid>/<sha>/`. It holds a file lock in that
  directory while it does so, evicts other hashes' copies (best effort: a
  failure is printed, never fatal), clears the daemon's
  `${state_dir}/firecracker-guest/`, and symlinks `vmlinux`, `rootdisk.ext4`
  and `.hash` into it. The daemon finds a matching `.hash` and keeps the
  links, and nothing writes the files after the unpack (the backend attaches
  the rootdisk `is_read_only`). `<base>` is `PROXENOS_TEST_FC_GUEST_DIR`,
  which the embed step sets to `$RUNNER_TOOL_CACHE/proxenos-fc-guest-unpacked`
  on the runner's disk, beside the archive cache and out of reach of its
  eviction; elsewhere it is the temp dir. A daemon's state dir holds three
  symlinks rather than ~540 MB. Anyone can create the directory's name in a
  shared `/tmp`, so the fixture creates it 0700 and uses it only when it is
  a real directory, owned by the test's uid and writable by nobody else,
  under an absolute base that no one else can write without the sticky bit.
  Otherwise the daemon unpacks its own copy and the fixture prints one line
  saying why (proved on Odin with the directory chmodded 0777: the line
  printed, proxd unpacked, the test passed). A run with a different guest
  evicts the copy that running daemons link to, so two runs with different
  images must not share a `<base>` at once. On the CI guests `<base>` is in
  the runner's tool cache, and each guest has one runner, which runs one job
  at a time. The fixture's own hash of the guest archive costs ~50 ms per
  test on Odin (median of 59 spawns), one pass per test process.
- **The base image too.** Every Linux proxd unpacks the ~0.9 GB base image
  into its own `${state_dir}/base-image/` unless the `.hash` there matches,
  so the same fixture's `link_shared_base_image` (called with the guest's
  through `link_shared_images`) does for it what the bullet above does for
  the guest, through the same private-directory, lock and eviction code:
  one unpack per image hash in `<base>/proxenos-test-base-image-u<uid>/<sha>/`,
  and `${state_dir}/base-image` a single symlink to its `base-image`. proxd reads the
  `.hash` through the link and skips its unpack; on a mismatch, while the
  link's target exists, it removes the link, never the shared tree, and
  unpacks its own copy. A dangling link (its unpack evicted by a run with
  another image) makes proxd refuse to start. The tree is the rootfs every
  native sandbox mounts read-only, but youki's mount-point creation, before
  that read-only mount, adds empty directories and files to it. Those
  leftovers persist across tests, and across runs until the image hash
  changes, so a guest mount path must keep one kind (file or directory) in
  every test. The fixture's hash pass over this archive, one per test
  process, is unmeasured; the ~50 ms above is the guest archive's.
  `<base>` is `PROXENOS_TEST_BASE_IMAGE_DIR`, which a step of its own sets
  to `$RUNNER_TOOL_CACHE/proxenos-base-image-unpacked` on every self-hosted
  run, with or without the guest embed, in ci.yml's `linux` job and in
  nightly-cache-refresh.yml's `refresh-linux` job; elsewhere it is the temp
  dir (owed/release-readiness/t13/144). The `linux` job's step also removes
  this user's copy from `/tmp`, a leftover of a run without the variable.
  Locally, Linux gates run at once on one machine from checkouts with
  different images (several worktrees, say) must each set their own
  `PROXENOS_TEST_BASE_IMAGE_DIR`, and their own `PROXENOS_TEST_FC_GUEST_DIR`
  for the guest: in a shared `<base>` one gate's eviction removes the copy
  the other gate's daemons link to.
- **Why the copy is not in the guests' `/tmp`.** The first CI run of the
  embed (run 37910947678, `syn-1`) failed 11 daemon tests on both tries with
  `Disk quota exceeded`. The guests' `/tmp` is a 5.9 GB tmpfs mounted with
  `usrquota`; read idle on `syn` after that run, it held 2.0 GB in 119
  entries, the fixture's 513 MB copy among them. The shared copy added no
  per-daemon bytes; the per-daemon base-image unpacks at gate concurrency,
  which predate the embed, did the rest. The copy now lives on the runner's
  disk, so the embed adds nothing to `/tmp`, and the embed step removes this
  user's fixture copies from `/tmp` (any there is a leftover, like that
  run's). The per-daemon base-image unpacks then still overran the
  runner's `/tmp` quota at the guests' full concurrency until they were
  shared too (the bullet above). Test state dirs stay in `/tmp`: the Firecracker backend refuses a
  state dir whose `fc/<sandbox id>/v.sock_52007` path passes 107 bytes,
  which leaves about 54 characters for the state dir, and `/tmp/.tmpXXXXXX`
  is 15. Leftover test directories in `/tmp` are this host's concern: a test
  killed by a signal leaves its `TempDir` behind, and only
  `systemd-tmpfiles` (10 days on Fedora) or a reboot removes it.
- **The REQUIRE gate.** A daemon Firecracker test whose tier is absent
  gives up in one place, `defer_firecracker_tier`: a micro-VM `LaunchRecipe`
  or, in the two attach drives, a `SandboxCreate` refused `unavailable`, or
  a guest without tmux. Under `PROXENOS_REQUIRE_FIRECRACKER_TIER` the give-up
  fails the test; otherwise it prints
  `skipping <test>: DEFERRED[firecracker-tier]: <why>` (the evidence runners
  match the `skipping` head). A Firecracker launch answered `internal`, or
  an attach drive's create failing any other way, is a fault on any host and
  goes through `defer_live_sandbox`, so `PROXENOS_REQUIRE_LIVE_SANDBOX` fails
  it on hosted too; any other launch code fails the test directly. A failed
  Firecracker launch first destroys every live micro-VM the daemon holds,
  since a failed setup command leaves its sandbox running, and every
  Firecracker test destroys its VM on every exit after the launch (the
  orphan test's post-crash half relies on the reconcile it tests): a VMM
  can outlive a killed daemon. A test that nextest kills at its slow-timeout
  runs no destroy, and its VMM can survive; test code has no cgroup-scoped,
  identity-checked kill to fall back on, so there is no backstop in
  `LiveDaemon`'s `Drop`. On the guests a 9p share-budget refusal, which
  is also `unavailable`, now fails rather than skipping. The G1/notice
  host-tools skip and the opt-in tests' env gates do not go through it.
- **If the guest does not build**, the job stops at that step, before any test.

Costs: proxd and the daemon's integration test binary each carry the ~115 MB
archive. Every test proxd on the guests hashes it at startup and, with the
tier offered, runs the Firecracker reconcile and its empty-slice sweep. The
nightly refresh builds without the embed, so on each member the first
`linux` job after it rebuilds `proxenos-sandbox`'s dependents once.

Measured on Odin before the flip (2026-10-08/09, CI's guest `237e1bac…`, the
lane's REQUIRE variables set), three runs: `cargo nextest run -p
proxenos-daemon --profile ci` ran 546 tests, all passed, none deferred. The
five daemon Firecracker tests took 2.5–5.6 s each and the notice lag
measurement 27–28 s. Up to 25 test daemons held links to the one 513 MB
shared unpack at once, and its `.hash` kept its first-run mtime across the
later runs (no re-unpack). `/tmp` peaked at 9.3–10.3 GiB, most of it the
per-daemon base-image unpacks that predate this change. The suite took
125–126 s against 91 s with no embed, about the Firecracker tests' own serial
time. The gate fires: with no embed and `PROXENOS_REQUIRE_FIRECRACKER_TIER=1`
the six Firecracker tests (the five plus notice) all failed on the gate's
message, and without the variable they all skipped with
`DEFERRED[firecracker-tier]`.

### `ci.yml` changes

Only the `linux` job is touched. Guards use the built-in **`runner.environment`**
context (`'github-hosted'` | `'self-hosted'`), so the workflow stays green on
both runner types with no label plumbing:

```yaml
  linux:
    runs-on: ${{ vars.LINUX_RUNNER || 'ubuntu-latest' }}
    timeout-minutes: 45
```

**As built since 2026-12-09:** the lever routes pull requests and merge-queue
runs (`(github.event_name == 'pull_request' || github.event_name == 'merge_group')
&& vars.LINUX_RUNNER || 'ubuntu-latest'`), so the tree that lands gets the
Firecracker live tier. Main-push runs are hosted, with a 105-minute budget, and
restore main's entry from `linux-hosted-cache.yml`; so are queue runs whose
`linux` job is queued after the lever is unset (a waiting one: the Risks
table's frigg-offline row). From 2026-10-08 to 2026-12-09 the lever routed pull requests
only, and the tree that landed got no Firecracker live tier.
Why and how: [`ci-runners.md`](ci-runners.md).

Four steps become hosted-only, each correct on its own merits:

| step | why it must not run on frigg |
|---|---|
| `Free up runner disk` | targets Ubuntu image paths; `sudo rm -rf` is wrong on a persistent host |
| `Install protoc + libseccomp-dev + …` | there is no apt on rpm-ostree |
| `Allow unprivileged user namespaces` | Ubuntu-24.04 AppArmor concern; frigg already reports `user.max_user_namespaces=127484` |
| `Swatinem/rust-cache@v2` | would tar and upload a ~40 G `target/` to a 10 G-limited GitHub cache |

**The checkout trap — the one that silently costs the entire win.**
`actions/checkout` defaults to `clean: true`, which runs **`git clean -ffdx`**;
the `-x` includes ignored files, so it would delete `target/` on every run and
the warm cache would never exist. Verified: root `.gitignore:4` is a bare
`target`, and `git check-ignore` confirms it matches `target`, `ee/target`,
**and** `crates/proxenos-sandbox/tests/fixtures/seccomp-probe/target`. So
`git clean -ffd` *without* `-x` clears stale untracked files while preserving
all three build caches. (2026-11-05: it also matches `spikes/iroh-mesh/target`,
the spike workspace's ~5 GB target, which persists the same way; four in all.)

```yaml
      - uses: actions/checkout@v5
        with:
          clean: ${{ runner.environment == 'github-hosted' }}
      - name: Reset tree, preserving ignored build caches (self-hosted)
        if: runner.environment == 'self-hosted'
        run: git clean -ffd && git reset --hard HEAD
```

**Disk reporting without widening the token.** `ci.yml` declares
`permissions: contents: read`. A real PR comment would need
`pull-requests: write` on every run just to report disk usage. Use
**`::warning::` annotations** instead — they surface in the run summary and the
PR checks UI and need no permission. New `scripts/ci-cache-report.sh` reports
only; it never deletes. Eviction is a host concern.

### Caching design

**One mechanism: a warm in-tree `target/` on a non-ephemeral runner.**

- **Persists:** the runner workspace
  `<ci_runner_home>/<n>/_work/proxenos/proxenos`, including `target/`,
  `ee/target/`, `spikes/iroh-mesh/target/`, the seccomp-probe fixture target,
  and `app/node_modules` — all
  preserved by the `git clean -ffd` rule. Plus a **shared**
  `CARGO_HOME=<ci_runner_home>/cargo-home` across both runners (cargo's
  package-cache lock makes concurrent access safe; it briefly blocks).
- **Not shared:** `target/` is per-runner-instance — two concurrent jobs cannot
  share one checkout. This is the dominant disk cost and why runner count is a knob.
- **Not scoped per branch:** one `_work` dir is reused across refs. Branch
  switching costs a rebuild of changed crates, not disk.
- **Why not sccache:** it caches neither `build.rs` nor linking. This
  workspace's `build.rs` shells to podman for a ~94 MB rootfs and
  cross-compiles a static-pie musl entrypoint — a large share of compile time
  that sccache cannot touch. On a persistent single-tenant box a warm `target/`
  strictly dominates, and the XFS quota gives a *harder* bound than sccache's
  advisory `SCCACHE_CACHE_SIZE`. The later go-public decision routes PRs to
  GitHub-hosted runners instead of trying to preserve this cache on reused
  self-hosted hardware.
- **Poisoned-cache recovery:** unset the Linux routing variables first, stop
  and retire the exact runner identity through trusted service/API controls,
  and rebuild both guest disks. Do not run privileged cleanup against a cache
  that may contain workflow-controlled state. Hosted is always cold and
  authoritative: a green self-hosted run that a hosted run contradicts is a
  cache bug, and hosted wins.

### Cache lifecycle and disk pressure

**Hard bound — XFS project quota.** One project id covers `<ci_runner_home>`,
and because the runner user's HOME lives inside that tree, **`target/` × 2, the
shared `CARGO_HOME`, rootless podman image storage, and `_work` all count
against one kernel-enforced cap.** When it trips the kernel returns ENOSPC **to
the runner alone** — inference workloads never see it. This is an enforcement
boundary, not an alert.

Sizing — **re-derived from measurement at milestone 2**, which corrected the
estimate twice over:

| item | est. | measured |
|---|---|---|
| `target/` per runner | ~35 G | **24 G** (a warm single-checkout tree after a full gate) |
| `ee/target` per runner | ~5 G | ~5 G |
| `_work` overhead (`_actions`, `_tool`, `_temp`) | ~2 G | ~2 G |
| × 2 runners | ~84 G | **~62 G** |
| shared `CARGO_HOME` | ~4 G | ~4 G |
| rootless podman storage | ~8 G | ~8 G |
| **total** | ~96 G | **~74 G** |

The cap stays **110 G**, now against a *four*-tenant budget rather than three.
`/var` is **223.0 GiB** usable (not the 224 `df -h` rounds to):

```
223 total − 15 os − 50 models − 25 selfhost − 10 bench − 10 never-fill = 113 G ceiling
```

The fourth tenant is the one the first pass missed: `~core/ci-validate/proxenos`
(24 G) is **not** a stale validation tree — it is the checkout
`proxenos-dogfood.service` rebuilds proxd from, and `selfhost`'s `git_stamp`
requires that real clone. It is standing, not disposable. Counting it lands the
ceiling at 113 G, so 110 keeps 3 G of slack and is ~1.5× the measured steady
state.

**The reserves are asserted, not advisory.** Each is its own `host_vars` knob and
the play fails loudly if `cap + reserves` exceeds the filesystem, so raising a
reserve without lowering the cap cannot silently overcommit. That also makes the
dedicated model drive a one-line change: set the models reserve to 0 and raise
the cap — the assert re-derives the ceiling, and the same mechanism covers moving
the selfhost tree or putting the runner on its own disk (`ci_runner_quota_mount`
and `ci_runner_home` move together, and the reserves collapse to headroom alone).

**The bound is proven, not assumed.** With the cap temporarily lowered to 100 MiB,
a 300 MiB write as `ghrunner` produced exactly 99 MiB and stopped, while `/var`
still reported 165 G free and `llama-server` and `proxenos-dogfood` both stayed
`active` (frigg, 2026-07-26). ENOSPC reached the runner and nothing else.

**TTL eviction — `gh-runner-sweep.timer`, daily, on frigg.** A host timer, not a
CI step: a CI-side cleanup adds latency to every PR and only runs when CI runs,
which is precisely when it may already be too late.

```
cargo sweep --time <ci_runner_sweep_ttl_days>   # each _work target/ + ee/target
podman system prune -f --filter until=<ci_runner_sweep_ttl_days>d
```

`cargo-sweep` is the right tool because it prunes by artifact mtime **and** by
stale toolchain — which is what actually accumulates as feature permutations and
dep versions churn inside one `target/`. It gates on no `gh-runner@*.service`
job being mid-build, so it never deletes artifacts out from under a running cargo.

**Watchdog — `gh-runner-watchdog.timer`, every 5 min.** Two independent
thresholds, protecting different things:

| condition | action |
|---|---|
| quota ≥ `ci_runner_disk_warn_pct` (80%) | a warning line to the journal (the webhook was dropped, open question 1; CI's own `::warning::` comes from `scripts/ci-cache-report.sh`, not the watchdog) |
| quota ≥ `ci_runner_quota_halt_pct` (95%) | **stop** `gh-runner@*`, log a HALT line to the journal; the variables are the operator's to unset |
| `/var` ≥ `ci_runner_var_halt_pct` (90%) | same — protects the LLM tenant regardless of who filled the disk |

The halt path **does not unset the `LINUX_RUNNER` repo variable**: the shipped
watchdog is tokenless (open question 2), so it stops the runners and logs a
HALT line that says to set `vars.LINUX_RUNNER` / `vars.LINUX_APP_RUNNER` back
on resume. Until the operator unsets the variables by hand, routed runs queue
against the stopped runners, and the unset moves only jobs queued after it (a
waiting queue entry: the Risks table's frigg-offline row). Refusing new jobs with a clear signal beats dying
mid-build on ENOSPC — which is exactly the failure the hosted job's `sudo rm -rf` dance
papers over.

Alerting is host-side (`systemd-cat` to the journal; no webhook, open
question 1), so it fires **even when CI is not running** — the failure mode a
PR-only warning can never catch. The watchdog also appends
`timestamp,var_used_pct,quota_used_gb,quota_pct` to a rotated
`metrics.csv` so growth is visible as a trend before it is an incident.

### The go-public transition (fleet-wide)

The current repo-scoped, non-ephemeral runners are a private-repository
optimization, not a public-PR execution substrate. The go-public work is split
in two (PRD REL-3; the follow-ups doc's fleet item is canonical). At the
visibility flip, a fork's pull request's own runs are GitHub-hosted, and a
fork's pull request is never enqueued: the runners may stay for
same-repository branches and the merge queue, with every `pull_request` job
routing a fork's pull request to a GitHub-hosted runner and no fork run
approved while a self-hosted label exists. `ci.yml` does this routing: each
lever reads `preflight`'s `self_hosted_ok`, which is `'false'` for a pull
request whose head is not a branch of this repository (and for an event with
no routing rule); a push, a dispatch and a same-repository pull request keep
the levers as set ([ci-runners.md](ci-runners.md), "A lever routes this
repository's own branches only"). The queue stays on owned hardware so the
tree that lands gets the Firecracker live tier. A wanted outside change is
re-pushed as a branch here after review, `tools/fleet/enqueue.sh` refuses a
fork's pull request, and `preflight` fails a merge-queue run whose newest
entry is a fork's pull request, or cannot be read, before any job reaches
owned hardware, as long as the fork leaves the workflow files unedited; the
stated residual is a pull request enqueued behind a fork's before that fork
entry's run fails, a window of minutes, which runs on owned hardware with the
fork's change in its tree. A fork's own run is hosted and may fail on a
hardware-only check, accepted for now. That routing, the tripwire, and the
line lint in `scripts/ci-gate-table.py` over every workflow's runners stop a
mistake; none is a security boundary. A fork's pull-request run, and a queue
run holding a fork's change, execute the fork's own copy of the workflow, so a
fork that edits `preflight`, or adds a workflow, defeats the tripwire, and a
fork can edit the lint too. The boundary is fork-run approval, never approving
a fork's run while a self-hosted runner exists; and never enqueueing a fork's
pull request and the cutover below, the only controls against a hostile fork
in the queue; the cutover comes before outside contributions are accepted. The
live proof is the operator's synthetic fork pull request from an outside
account, after the flip; until then, the table's rows.
Before outside contributions are accepted, cut over:
atomically delete
`LINUX_RUNNER`, `LINUX_APP_RUNNER`, `MACOS_RUNNER`, `IOS_RUNNER`, and
`WINDOWS_RUNNER`, clear
`LINUX_POOL_MEMBERS`, then disable the local services and remove every
repo-scoped registration through trusted OS and GitHub APIs. A workflow can
request labels directly, so an unset routing variable and capability labels
are not security boundaries. The alternative is the PRD's (REL-3, its
contributions part): every self-hosted runner a contribution's job can reach
is disposable per job, on an isolated network, with no credentials and no
fleet-mesh seat, holding a seat on a dedicated test mesh only under the PRD's
conditions.

Owned hardware can remain useful after that cutover, but in a separate trust
domain: organization runner groups restricted to exact reviewed workflows,
executing only protected-main pushes or manual dispatches mechanically pinned
to `refs/heads/main`. Those trusted jobs may retain warm caches. Under the
cutover, pull-request and merge-queue checks run hosted; under the
alternative, on its disposable per-job runners; until either, a
same-repository branch's checks may still run self-hosted. The trusted
hardware jobs are post-merge/manual capability evidence and all release
bundle producers stay hosted.

If untrusted PR code ever needs hardware-only coverage, registration lifetime
and machine lifetime must coincide. Use a fresh disposable machine from a
trusted image for each job, JIT/ephemeral registration, destroy or restore it
afterward, and reuse no writable HOME, workspace, compiler, package cache, or
host mount. GitHub explicitly warns that JIT on reused hardware can expose
prior state; `--ephemeral` alone is not sanitization. The worker network must
deny host management, RFC1918/LAN and metadata-service access and contain no
credentials. If a platform cannot provide that boundary, its specialized tier
stays trusted-main/manual.

SMT must not be mistaken for a go-public control: if fork PRs ever reach a
self-hosted runner, arbitrary code execution already dwarfs cross-thread side
channels. The exact cutover and acceptance checks live in
[`docs/release-engineering-followups.md`](../release-engineering-followups.md),
the repo's canonical pre-1.0 blocker list.

### Data inventory

| Stream | What's in it | Where it flows | Where it's stored | Retention (how long; what ends it) |
|---|---|---|---|---|
| Build cache | Compiled artifacts derived from repo sources; no user or customer data | GitHub → frigg disk | `<ci_runner_home>/<n>/_work/…/target`, `ee/target`, shared `CARGO_HOME` | TTL `ci_runner_sweep_ttl_days` (10 d) via `cargo sweep`; forcibly ended by quota pressure or runner teardown |
| Source checkout | The private `proxenos` tree at the built ref | GitHub → frigg disk | `<ci_runner_home>/<n>/_work/proxenos/proxenos` | Overwritten each run; deleted at runner teardown or cache wipe |
| Podman image storage | Debian-trixie base-image layers built by `build.rs` | registry + local build → frigg disk | rootless podman store under `<ci_runner_home>` | `podman system prune` at 10 d; ended by quota pressure or teardown |
| CI job logs | Build/test output; env var **names** may appear, values are not echoed | frigg → GitHub Actions log store | GitHub | GitHub's default 90-day workflow log retention |
| Disk metrics | `timestamp,var_used_pct,quota_used_gb,quota_pct` — host telemetry only, no repo content | watchdog → local file (no webhook) | `<ci_runner_metrics_dir>/metrics.csv` (`/var/log/proxenos-ci`, outside the runner's home: As-built notes) | Rotated; 30 days |
| Runner registration record | Runner name, labels, OS — visible in repo settings | frigg → GitHub | GitHub repo settings | Until the runner is deregistered |

### Custody table

Credential custody **is** in scope. **AS-BUILT: there is no PAT, and no
long-lived GitHub credential exists anywhere in this design.** The plan
originally assumed one for registration and for the watchdog's failover lever;
both assumptions dissolved.

Registration needs only a short-lived token, and `gh` on the workstation already
holds admin on the repo — so the play mints one via `delegate_to: localhost` at
execution time and passes it in memory (`no_log`), never writing it to frigg.
The watchdog's auto-flip was dropped outright (open question 2), which removes
the only reason to keep a `Variables: write` credential on the box.

| Step | Where it lives | Form | Who can reach it |
|---|---|---|---|
| Registration token minting | `gh api -X POST .../registration-token` on the **workstation**, at play time | GitHub-issued, ~1 h TTL | the running play |
| Registration token in transit | Ansible → frigg over SSH, `no_log: true` | SSH-encrypted; **never written to frigg disk** | the running play |
| Workstation GitHub auth | the operator's existing `gh` login (keyring) | OAuth token in the macOS keyring | the operator's macOS account |
| Runner credentials at rest | `<ci_runner_home>/<n>/.credentials_rsaparams` | RSA key material, **mode 0600** (written by the agent itself) | `root`, `ghrunner` |
| Runner metadata at rest | `<ci_runner_home>/<n>/.credentials`, `.runner` | client id + pool metadata, **no key material**, mode 0644 | `root`, `ghrunner` |
| Watchdog token | **does not exist** — the auto-flip was dropped | n/a | n/a |
| Backup | none — no credential is backed up; all are re-issuable | n/a | n/a |
| Revocation / recovery | stop through the trusted service manager, delete the exact GitHub API record, then rebuild both guest disks; the workstation `gh` login is revocable independently | n/a | the operator |

The 0644 modes on `.runner`/`.credentials` are the agent's own doing and are left
alone rather than tightened: they carry no key material, `<ci_runner_home>` is
mode 0700 so nothing else can traverse to them, and chmod'ing them would fight
the agent's rewrites on every token refresh. The one file that *is* key material
is already 0600 without intervention.

### Disclosure

**Disclosure: no user-visible change.** CI infrastructure only — no shipped
artifact, runtime behavior, default, or semantic changes. `linux-app-build`
is deliberately left on `ubuntu-22.04` precisely so the AppImage's glibc floor
does **not** change for users. No changelog or release-note entry is warranted;
the go-public posture change is recorded in
`docs/release-engineering-followups.md`.

---

## Alternatives considered

- **Runner in a Podman Quadlet** (matching every other fleet workload). Lost on
  risk: it requires podman-in-podman *and* nested user namespaces for
  `libcontainer`, with the 65536 subuid range subdivided for the inner engine —
  unproven on frigg. The host-systemd model deletes the problem instead of
  solving it. **Re-open if** the runner ever needs to serve a second repo with
  a conflicting toolchain.
- **sccache instead of a warm `target/`.** Genuinely attractive for its bounded
  LRU. Lost because it caches neither `build.rs` (podman rootfs, musl
  entrypoint) nor linking, so it recovers materially less of the 13m30s, and
  because XFS quota already supplies a harder bound. It does **not** reopen
  automatically at the go-public flip: outside contributions run on hosted runners. Revisit
  it only if a future clean disposable self-hosted worker needs remote cache.
- **Moving `linux-app-build` to frigg now.** Lost twice over: it would raise
  the AppImage glibc floor (a correctness break for users), and it buys zero
  wall clock while `linux` is slower than it. **Re-open when `linux` is
  consistently under ~12 min**, and then only in an `ubuntu:22.04` container.
  *(Re-opened: the condition held at every milestone-5 sample — Phase 2, below.)*
- **Branch-aware cache eviction.** Lost to correction (1): one `_work` dir is
  reused across refs, so there is no per-branch target dir to evict.
- **PR comments for disk reporting.** Lost because it needs
  `pull-requests: write` on every run; `::warning::` annotations convey the
  same thing at zero permission cost. **Re-open** only if annotations prove
  too easy to miss.
- **Leaving `nosmt` on.** Lost because frigg has no mutually-distrusting
  tenants and compile is the half we are optimizing. The go-public control is
  hosted fork-PR routing, not SMT; revisit SMT only if the host later serves
  mutually distrusting tenants.
- **One runner instead of two.** Viable and half the disk; lost because the
  per-ref concurrency group lets several runs be in flight and a single runner
  serializes them behind a multi-minute job. Rollout defers the second runner
  until queueing is actually observed.

---

## Risks

| risk | how we'd notice | what bounds the damage |
|---|---|---|
| **Zen 1 makes the serialized test half slower** — structural, ~8m35s, partly `max-threads = 1` by design | the per-segment timing comparison at rollout step 5 | The kill criterion below. This is the leading candidate for abandoning the effort. |
| **Warm-cache staleness yields a green-but-wrong run** | a hosted run disagreeing with a self-hosted one. Since 2026-12-09 a routine landing gets no hosted `linux` run (its PR and queue runs both go to the guests, and `preflight` skips the `main` push after a green queue run), so that comparison comes only from the failover or a `main` push `preflight` runs; the guests' nightly cold rebuild is the remaining cold build | `git clean -ffd`; never setting `CARGO_TARGET_DIR`; the "hosted wins" tiebreaker. Residual cargo-fingerprint bugs remain — real, not fully eliminable. Accepted on 2026-12-09 with the queue move: the landing gate now carries the warm-cache risk PR runs already carried, and the nightly cold rebuild bounds how long a stale fingerprint survives. |
| **Shared-host contention starves inference** | inference latency; `metrics.csv` trend | `CPUQuota` / `MemoryHigh` / `Nice=5` on the unit for CPU and RAM; XFS quota for disk. |
| **frigg offline ⇒ jobs queue up to 24 h.** `timeout-minutes` only starts once a job *begins*; no workflow setting shortens the queue wait | PRs and, since 2026-12-09, merge-queue entries sitting in "Queued" | The guests run no watchdog (the infra repo's guest play replaces it with the sweep's high-water tier), and frigg's own watchdog is tokenless: nothing reroutes by itself. The operator's manual unset of `vars.LINUX_RUNNER`, and of `vars.LINUX_APP_RUNNER` when it points at the pool, is the failover. Runs queued after the unset go hosted at once. A job's runner is chosen when the job is queued, so a queue entry whose `linux` job is already waiting is dequeued and enqueued again with fresh merge words (cancelling its run also ejects it), or it waits out the queue's 120-min check timeout. A hard panic mid-job still costs one 45-min timeout. |
| **Disk fills and wedges both tenants** | warn at 80% of quota; halt at 95% quota / 90% `/var` | On frigg bare metal: XFS project quota returns ENOSPC to the runner only; the halt path stops the runners and logs a HALT line saying to set `vars.LINUX_RUNNER` / `vars.LINUX_APP_RUNNER` back on resume. Nothing fails over by itself (the watchdog is tokenless): the operator's manual unset of `vars.LINUX_RUNNER`, and of `vars.LINUX_APP_RUNNER` when it points at the pool, sends the lanes' jobs queued after it hosted (a waiting queue entry: the row above). A guest runs no watchdog: its cache disk is its own, and a full one is a red job. |
| **`ee` job timing is unmeasured** — new at byzantion/10.3, absent from every run timed here | first post-merge run | It stays hosted, so it cannot affect this work; it may shift the critical path independently. Measure after phase-10 merges. |
| ~~The watchdog token is a long-lived secret on the box~~ — **stale: the shipped watchdog is tokenless** | n/a | Halting the runner units host-side stops the bleeding but fails nothing over: routed runs queue until the operator unsets the lever(s) by hand, and the unset moves only jobs queued after it (the rows above); the resume instruction is a journald log line naming the repo variable(s). No standing GitHub credential exists on frigg (registration tokens are minted on the workstation, in memory). |

**Rollback** is per-step and listed in the milestone table; every step reverts
independently, and the whole effort reverts by unsetting its repo variables
(`LINUX_RUNNER`, and `LINUX_APP_RUNNER` when it points at the pool).

---

## First milestones

Each is independently revertible; none is entered until the previous is green.

| # | milestone | acceptance criterion | rollback |
|---|---|---|---|
| 0 | ~~**Baseline frozen**~~ — **DONE** | **MET:** three hosted `linux` runs — **27m45s** (`29960188434`), **25m57s** (`29816482843`), **25m22s** (`29974999503`); `linux-app-build` 14m11s / 13m01s / 13m14s alongside | n/a |
| 1 | ~~**Toolchain only**~~ — **DONE 2026-07-26** (validated ad-hoc over SSH as `core`; still to be codified into `install-tools.yml` and re-run as `ghrunner`) | **MET:** 151/151, 0 skipped, `native_linux::` tests ran 8–13s each. See "Milestone 1 — VALIDATED" above | `brew uninstall`; nothing else touched |
| 1b | ~~**Codify** milestone 1 into the playbooks, re-run as the `ghrunner` user~~ — **DONE 2026-07-26** | **MET:** 151 run / 151 passed / 0 skipped as `ghrunner`, `native_linux::` 8–12s each, base image built for real by rootless podman | revert the playbook |
| 1c | ~~**FC artifacts** — firecracker binary + guest image at stable paths~~ — **DONE 2026-07-26** | shared, root-owned: `/usr/local/bin/firecracker` + `/var/lib/proxenos-ci/guest/` | delete them; no CI step reads `/usr/local/bin/firecracker` or `/var/lib/proxenos-ci/guest/`, so deleting them changes no CI step (the FC step, above) |
| 2 | ~~**Quota + timers**, no runner yet~~ — **DONE 2026-07-26** | **MET:** cap enforced (a 300 MiB write capped at 99 MiB with `/var` 165 G free and both tenants unaffected); both watchdog thresholds fire; the 5-min timer self-triggered | remove project id; `systemctl disable --now` the timers |
| 3 | ~~**One runner**, label `frigg-ci`, `vars.LINUX_RUNNER` left **unset**~~ — **DONE 2026-07-26** | **MET:** `frigg-1` online/idle, labels `[self-hosted, Linux, X64, frigg-ci]`, repo variables still **0** | `systemctl disable --now gh-runner@1`; `config.sh remove` |
| 4 | **`ci.yml` PR** merged, still hosted | CI green with the variable unset — proves every guard no-ops on hosted | revert the PR |
| 5 | ~~**Flip** — set `vars.LINUX_RUNNER=frigg-ci`~~ — **DONE 2026-07-27** | **MET, decisively:** 11 samples (1 cold + 10 warm across five change sizes). Warm `linux` **472–625s** vs a 1585s same-tree hosted control; workflow wall clock **710–919s** vs a 1535–1698s baseline. Kill criterion (<~18m) cleared at every size, worst case 42% under. See "Measured result" below | unset the variable — instant for jobs queued after it (a waiting queue entry: the Risks table's frigg-offline row), no deploy |
| 6 | ~~**SMT on** (runtime write)~~ — **DONE**, out of order (it is a cheap runtime toggle and everything after milestone 1 measured on 16 threads) | `nproc` = 16 | `echo off > /sys/devices/system/cpu/smt/control` |
| 7 | **Second runner** | ~~only once single-runner queueing is observed to hurt~~ **re-scoped by Phase 2 (2026-08-07):** deferred to the planned 5900XT upgrade (16c/32t) — with both jobs on one box, a second instance on the Ryzen 1700 mostly re-divides the same CPU, while 5900XT gives each instance ~8 dedicated cores | `systemctl disable --now gh-runner@2` |
| 8 | **Phase-2 `ci.yml` PR** merged, still hosted (`vars.LINUX_APP_RUNNER` unset) | CI green with the variable unset, **and** the downloaded `proxenos-appimage` artifact is a real type-2 AppImage (the upload-path change is what a green checkmark alone doesn't prove) (CI uploads no AppImage since PR #1013, so this check cannot be repeated from an artifact) | revert the PR |
| 9 | **Phase-2 flip** — set `vars.LINUX_APP_RUNNER=frigg-ci` | after the milestone-8 hosted run and the off-CI pre-warm. *As-built (operator call, 2026-08-07): flipped immediately, NOT gated on the `future/0009` soak — added CI load is exactly the "normal load" the soak criterion counts, so coverage strengthens the arm. The iac slice/sweep changes follow separately; the wrapper degrades gracefully without the slice.* | unset the variable — instant for jobs queued after it (a waiting queue entry: the Risks table's frigg-offline row), no deploy, independent of `LINUX_RUNNER` |

---

## Measured result (milestone 5, 2026-07-27)

Eleven samples on a scratch PR: one cold, then ten warm spanning five change
sizes chosen by dependency fan-in, with repeats at three of them so the numbers
carry a variance estimate rather than a single hopeful reading. Every sample
green. Control is run `30222234057` — the **same tree** on a hosted runner, not
the week-old baseline.

### The `linux` job, warm

| change | touches | fan-in | lint+doc | test | **wall** |
|---|---|---|---|---|---|
| docs-only | a doc file | — | 16 / 18s | 449 / 447s | **476 / 475s** |
| leaf crate | `proxenos-doctor` | 0 | 17 / 18s | 446 / 447s | **472 / 474s** |
| mid crate | `proxenos-routing` | 4 | 32 / 33s | 470 / 472s | **512 / 515s** |
| wide crate | `proxenos-store` | 14 | 61s | 525s | **595s** |
| widest | `proxenos-types` | **20** | 71 / 72 / 74s | 544 / 541 / 539s | **625 / 623 / 622s** |

Repeats land within **0.6%** (the three `widest` runs span 3s on a ~10-minute
job). Cost scales monotonically with fan-in exactly as expected, so the spread is
change size, not noise.

### Where the time went (vs the same-tree hosted control)

| segment | hosted | frigg warm | note |
|---|---|---|---|
| hosted-runner tax | 146s | **0s** | disappears entirely |
| harness setup | 11s | 4–8s | — |
| lint+doc (pure compile) | 415s | **16–74s** | the warm cache; `clippy` 320s → 1s on a docs-only change |
| test steps (compile + run) | 1009s | 446–544s | compile half gone; execution is the floor |
| **`linux` wall** | **1585s** | **472–625s** | **2.5–3.4×** |

### The metric that actually matters

| | baseline (3 runs) | measured (10 warm) |
|---|---|---|
| `linux` | 1519 / 1552 / 1585s | **472–625s** |
| `linux-app-build` (hosted, untouched) | 781 / 851s | 695–903s |
| **workflow wall clock** | **1535–1698s** | **710–919s**, mean **813s** |

**Workflow wall clock equals `linux-app-build` + ~15s in every sample.** `linux`
is no longer the critical path: its worst case (625s) is 70s *below* the best
`linux-app-build` (695s). The plan projected "→ ~14–15m, bounded by
`linux-app-build`"; the measured mean is 13m33s.

**Therefore the phase-2 trigger has fired.** This document said to revisit
`linux-app-build` "once `linux` measures consistently under ~12 min". It does, at
every change size. Further work on `linux` buys **zero** wall clock; the next
gain, if wanted, is `linux-app-build` inside an `ubuntu:22.04` container to
preserve the glibc floor.

### Two predictions the measurement overturned

**The test half got FASTER, not slower.** This plan's leading risk was that
serialized sandbox tests would regress 10–20% on Zen 1 — "the leading candidate
for abandoning the effort". Measured from nextest's own execution timings on an
identical 1133-test set (1133 run / 7 skipped on *both* runners):

| step | hosted | frigg |
|---|---|---|
| nextest (workspace) | 301.5s | 230.6s |
| ipc / mesh / daemon / agora (mesh) | 220.4s | 196.4s |
| **comparable total** | **521.8s** | **427.0s** — **18% faster** |

Plus the Firecracker live tier at 13.7s, which hosted did not run then.

**Cold, frigg is SLOWER than hosted.** The cold run was 1514s vs the 1585s
control — only 4.5%, because its lint+doc segment was **489s against hosted's
415s (18% slower)**. Zen 1 loses on raw compile; the entire win is the warm cache
plus the vanished tax. Worth stating plainly: this result does not generalize to
a runner without a warm `target/`.

### Disk

| point | quota used | `_work` |
|---|---|---|
| pre-flip | 2.47 GB | 0 |
| after the cold run | 25.31 GB | 22.81 GB |
| after docs / leaf changes | 25.31 GB | 22.81 GB (flat) |
| after wide / widest rebuilds | **28.02 GB** | 25.51 GB |
| samples 9–11 | **28.02 GB** (plateau) | 25.51 GB |

Growth is **bounded, not linear**: one full build plus one wide rebuild reaches
steady state at 28 GB — **25% of the 110 GB cap**. Two runners would be roughly
56 GB, still comfortably inside it. (The sample-4 row is absent from the series:
its snapshot ran while the host was wedging and every field came back empty.
Recorded as the incident's fingerprint rather than interpolated.)

Queue wait was 9–14s on every sample; no queueing was observed, so **milestone 7
stays untriggered**.

### The stability finding — read `future/0009` before adopting this

The measurement was interrupted at sample 4 by a **whole-host livelock**:
multiple CPUs at 100% system, stuck tasks all `systemd-nsresourced` /
`systemd-userwork`, RCU stalled, recovery by physical power cycle. Root cause is
**not** this workload and not the hardware — it is `systemd-nsresourced`
(systemd ≥ 256) whose BPF-LSM hooks sit on every userns-context
`chown`/`mkdir`/`mknod`/`symlink`/`link` and on every namespace free.
`ubuntu-latest` is systemd 255 and has no such daemon, which is why the identical
suite never wedges there.

Mitigated on frigg by masking the unit; proven by 906 sandbox tests with zero
lockups, then seven full CI runs (samples 5–11) with `restarts=0` and both
inference tenants up throughout. Full mechanism, evidence and disclosure posture:
`docs/future/0009`.

**The mask is codified** (stale claim fixed 2026-08-07): it landed in
the infra repo's runner play as `ci_runner_mask_nsresourced: true`
(`host_vars/frigg.yml`), so a reimage reapplies it rather than silently
reintroducing a defect that takes the whole box down.

Paired repeats across the change (samples 2/3 with the daemon active, 7/8 with it
masked) came in at 476→475s and 472→474s — **within 0.4%**, so the mask is
performance-neutral for CI and the two halves pool into one series. Noted because
the standalone sandbox suite *did* speed up (103.5s → 94.2s); that 9% does not
survive into a full run, and projecting it would have overclaimed.

---

**How success is measured, not assumed:** the same
`gh run view --json jobs` decomposition used to build this plan, over ≥5 warm
runs, against the frozen baseline. The metric is **workflow wall clock**, not
the `linux` job — pushing `linux` below 14m11s stops helping. Compile and test
segments are tracked separately; a test-execution regression beyond ~20% is a
real finding, and the answer may be to keep `linux` hosted and use frigg only
for `linux-app-build` in phase 2.

**Kill criterion, stated up front:** if warm `linux` does not land under
~18 min after milestone 6, the compile half is not the bottleneck the
measurement suggests — unset the variable, keep frigg as a devbox, and stop.
No sunk-cost continuation.

---

## Phase 2 — `linux-app-build` in a container (designed 2026-08-07)

The milestone-5 trigger fired (above): workflow wall clock equals
`linux-app-build` + ~15s in every sample, so the remaining gain is this job.
The 22.04 pin is a property of the **artifact**, not the host, so the job moves
into an ubuntu-22.04 container on frigg — the container is the mechanism that
preserves the glibc floor, not a convenience.

### Mechanism

- **A second, independent lever:** `vars.LINUX_APP_RUNNER` (unset ⇒ hosted
  `ubuntu-22.04`, exactly as before). The two jobs flip separately; the
  watchdog/runbook resume instructions name both variables.
- **One transparent shim, not twin steps:** every gate command runs through
  `scripts/ci-app-exec.sh` — a plain `exec "$@"` on hosted (commands stay
  byte-identical in `ci.yml`), a `podman run` of the CI container on
  self-hosted. Same step names on both environments keeps the
  `gh run view --json jobs` decomposition directly comparable.
- **The image** builds on demand from `scripts/ci-app-image/` (digest-pinned
  `ubuntu:22.04` base; the hosted job's apt list + compilers; pinned protoc;
  bun pinned by `--build-arg` from `.bun-version` and checked against
  `.bun-version.sha256`). Freshness is a content hash over the build context +
  `.bun-version` + `.bun-version.sha256`, carried in an image **label**
  on the stable `:current` tag — a rebuild leaves the superseded image
  dangling for the existing TTL prune (hash-suffixed *tags* would accumulate
  ~2 GB per edit, unpruned).
- **Caches** are bind mounts under the existing quota: a per-runner-instance
  `~ghrunner/ci-app-cache/target-<instance>` (`CARGO_TARGET_DIR` — never the
  in-tree `target/`, which belongs to the host-side `linux` job; never shared
  across instances, because tauri's bundle phase writes outside any cargo
  lock) plus one persistent `/root` mount (rustup, cargo registry, bun cache).
  The AppImage tooling is not cached there: each build fetches it afresh and
  checks it (`scripts/fetch-appimage-tooling.sh`).
- **Containment:** `--cgroup-parent=ci-app.slice` — rootless podman payloads
  otherwise land in user-manager scopes *outside* the runner unit's
  CPUQuota/MemoryHigh, and a release compile must not starve the inference
  tenant. The slice unit is iac-provisioned; absent, systemd creates it
  unbounded (degraded, never failing). `--security-opt label=disable` because
  FCOS SELinux is enforcing and `:Z` would relabel a ~20 GB target per run.
- **Artifact staging:** the build script's optional `APPIMAGE_OUT` copies the
  final AppImage to a workspace-relative dir, a path valid on both
  environments (the container's target dir is not host-visible at
  `target/...`). CI set it for its AppImage upload; the job no longer uploads
  one, so nothing in CI sets it. Optional so `release.yml` — which uploads
  updater artifacts straight from the target dir, and stays hosted — is untouched.
- **Checkout keeps the `linux` job's `clean:` guard** (milestone-8 row): the
  two jobs share a `_work` checkout, and a default clean here would wipe the
  other job's warm target on every run.

### Serialization is accepted (operator call, 2026-08-07)

One runner serves both jobs, so `linux` and `linux-app-build` **serialize**;
the warm mean may regress vs the hosted-app-build 813s baseline. Accepted
because the metric is the end-to-end **distribution**: frigg idles 20+ min
today waiting on the hosted job, persistent caches eliminate the cold class
(~35 min hosted) entirely, and hosted queue variance goes with it.
Serialization also removes concurrent-contention risk while `future/0009`'s
soak completes — and the flip itself deliberately did NOT wait for the soak
(milestone-9 row): the added job is more of the load the criterion measures.
The second instance (milestone 7) waits for the 5900XT
upgrade; a dedicated cache HDD is a further operator-offered lever, deferred
until measurements show the 110 GiB cap actually binds (single-runner
projection: ~51–61 GB steady state). Before a second instance shares a podman
store, the `linux` job's clean-up of left-over containers and images (`ci.yml`)
has to go: it would end the neighbour's build.

### Nightly cache refresh — the Linux lanes

`.github/workflows/nightly-cache-refresh.yml` wipes BOTH self-hosted Linux
build caches and rebuilds them cold on a schedule (`17 14 * * *` — 7:17am PDT /
6:17am PST, the operator's quiet hours and out of the hours merges are most
often queued, since a merge-queue job routed to the guests waits for the
refresh and builds cold (`linux-app-check` and `linux-app-build` run on
`merge_group` and reach the guests when `LINUX_APP_RUNNER` points there;
the `linux` lane routes only `pull_request` runs there); an off-`:00` minute
dodges GitHub's contended top-of-hour cron slot): `refresh-app` wipes the
executing instance's `ci-app-cache/target-<instance>` (keeping the small bounded
`/root` mount), and `refresh-linux` runs a deliberate `git clean -ffdx` on
the `_work` checkout — the exact operation the CI lanes' checkout guard
prevents, run while the job holds the instance's only slot so the tree is
idle by construction — then rebuilds via `scripts/gate.sh` (the canonical
runner, zero command drift) plus the mesh lanes (LOCKSTEP with ci.yml).
The same workflow's `refresh-windows` and `refresh-macos` jobs wipe and
re-warm the Windows and macOS runners' in-tree `target/`; their runner docs
(`self-hosted-ci-runner-windows.md`, `self-hosted-ci-runner-macos.md`) cover
them.

Each lane's disk steady-state therefore becomes ONE day's growth rather than
an unbounded plateau — the reason the cache-HDD lever likely never triggers.
TTL-based sweeping cannot bound these dirs: a workspace-wide rebuild (an MSRV
bump, an edition change) refreshes every artifact mtime and resets the sweep
clock — observed 2026-08-07, when the in-tree target had grown 25.5G→60G in
eleven days while the daily cargo-sweep pass reported "Cleaned nothing /
0.00 B" (working as designed; everything was fresher than the TTL). The
sweep stays as the backstop for what the nightly doesn't cover (the podman
store's TTL prune).

The cold paths (container image rebuild-if-stale, rustup install, the REAL
base-image build via rootless podman, network fetches) stay continuously
proven instead of being discovered broken during an incident revert; measured
cold cycles: app lane 12m29s (2026-08-07 validation run). Deliberately NO
added jitter: the collision domain is the runner's single job slot, and
serialization is structural — a refresh queues behind anything running, and
vice versa; the two jobs also serialize against each other. Per-lane gating
(`if: vars.LINUX_APP_RUNNER != ''` / `vars.LINUX_RUNNER != ''`) means
unsetting a lever disables that lane's nightly wholesale. Step names mirror
the CI lanes where possible, so the nightly doubles as a standing cold-build
time series beside the PR lanes' warm one. A red nightly is a SIGNAL, never
a merge blocker. Schedule triggers read the default branch, so changes
activate on merge to main.

**Every pool member, not whichever wins the queue** (2026-08-16). Once the
runner became a *pool* rather than a single box, "wipe the executing instance"
stopped bounding anything: a job lands on one member, and the others can go
several nights un-wiped. Both jobs therefore fan out over a matrix of
**`vars.LINUX_POOL_MEMBERS`** — a JSON array of the members' identity labels,
e.g. `["guest-hlin","guest-syn"]` — so every member is wiped and rebuilt on
both lanes nightly, and every member starts the morning warm.

Three things worth knowing about the shape:

- **The variable holds identity labels, and naming them is the substrate's
  job.** GitHub cannot express "run this on every runner carrying label X" — a
  matrix needs addressable targets and repo-scoped runners cannot use runner
  groups — so per-runner labels are the only mechanism. Keeping the list in a
  repo variable rather than in the workflow preserves the seam: adding a runner
  is one variable edit and no PR here.
- **`runs-on` targets the member label alone**, never composed with the lane
  variable. Composing would mean an incident-time flip of `LINUX_RUNNER` leaves
  this workflow asking for two labels no runner carries, and an unsatisfiable
  `runs-on` queues forever rather than going red. Full rollback is two
  variables: point the lane variables where CI should run, and clear
  `LINUX_POOL_MEMBERS` to stop this workflow. The go-public baseline is
  stricter: delete both lane variables and `LINUX_POOL_MEMBERS` before
  disabling and removing the repo-scoped pool.
- **`fail-fast: false`**, because each member is an independent cache on an
  independent machine and a partial refresh beats none. The run's peak load —
  every member building at once — is also the best standing measurement of the
  host under full pool contention, which resets the cold-build time series:
  contended cold numbers are not comparable to the serialized single-runner
  ones above.

### Measurement

Same idiom as milestone 5: ≥5 warm runs, `gh run view --json jobs`, per-step
against the frozen baseline (hosted app-build warm 695–903s; wall 710–919s,
mean 813s; cold ~35 min). Track separately: the app-build steps vs the hosted
band; the serialized handoff wait; `systemd-cgls` placement under
`ci-app.slice`; the slice's `memory.peak`; the quota plateau after one cold +
five warm runs.
**Kill criteria:** frigg warm app-build persistently ≥ the hosted warm band;
quota steady-state >80% with no lever left; any `future/0009`-class wedge —
unset `LINUX_APP_RUNNER`, frigg keeps serving `linux` alone. The hosted
tiebreaker rule above applies verbatim to this job too. All frozen numbers
assume 16 threads; if the `future/0009` endgame lands on an `nosmt` posture,
re-baseline before reading a slow warm series as a kill signal.

---

## Adjacent finding — base-image zstd level (separate change, not runner work)

Surfaced while validating milestone 1: `assets/base-image/build.sh` compresses
with `zstd --ultra -22 --long=27`, **single-threaded**, which pegged one frigg
core for ~250–280s of the 5m36s cold build. Measured on the real 394 MiB rootfs
tar (frigg, zstd 1.5.7):

| setting | secs | bytes | vs `-22` |
|---|---|---|---|
| `-3` | 1 | 137,715,047 | +45.7% |
| `-12` | 11 | 114,950,997 | +21.6% |
| `-12 --long=27` | 11 | 108,013,371 | +14.3% |
| `-12 --long=27 -T4` | 7 | 108,013,371 | +14.3% |
| `-15 --long=27` | 31 | 106,864,774 | +13.1% |
| `-19 --long=27` | 105 | 95,664,997 | +1.2% |
| `--ultra -22 --long=27` (current) | ~250–280 | 94,501,410 | — |

Three things the data settles. **`--long=27` is free** — at level 12 it costs no
time and saves 6.9 MB, so it should never be dropped. **`--ultra -22` has poor
marginal return** — it buys 1.2% over `-19 --long=27` for ~2.5× the time.
And `-T4` produced **byte-identical** output to single-threaded here while being
36% faster.

Reproducibility is **not** the constraint people assume: it means *same inputs →
same bytes*, and nothing pins the artifact's value (`base_image.rs` computes the
SHA at runtime purely as a re-unpack sentinel). The level is safe to change. The
knob that WOULD break `build.sh`'s stated cross-machine aim (not met today:
`owed/release-readiness/t9/03`) is **`-T0`**,
whose output depends on host core count — and which would shift on frigg the
moment SMT takes `nproc` 8→16. Any threading must use a pinned `-T<N>`.

The real cost of lowering it is **distribution size**: the tar is embedded into
`proxd` via `include_bytes!`, so +13.5 MB lands in every DMG, AppImage, and
signed updater download. Suggested resolution — make the level an env knob
defaulting to `-12 --long=27 -T4` (what dev and cold CI pay) with `release.yml`
setting `--ultra -22 --long=27` (paid once per release, user downloads unchanged).

Note this is **largely orthogonal to the runner work**: with a warm `target/`,
`build.rs` does not re-run on a typical CI run, so this is a cold-build and
local-dev win. It belongs in its own commit. **DECISION PENDING** — operator
leaned `-12`; the `--long=27`/`-T4`/release-split refinement is unconfirmed.

## Open questions — RESOLVED 2026-07-26

1. **Alert channel.** ~~`ci_runner_alert_webhook`~~ — **journald only.** The var
   is gone rather than left empty; `journalctl -t gh-runner-watchdog` is the
   record. Re-open if an alert is ever missed in practice.
2. **The watchdog's GitHub token.** **Option (b): the auto-flip is dropped.** A
   long-lived Variables-write credential sitting on the same machine as a live
   mesh identity is not worth a five-minute failover — stopping the runners
   already stops the bleeding, and flipping the variable by hand is instant for
   jobs queued after it (a waiting queue entry: the Risks table's frigg-offline
   row).
   This removes the only long-lived secret the design would have had, which is
   also why the custody table above no longer has a PAT row at all.
3. **Model and libvirt disk budget.** **Answered with numbers**, and the answer
   corrected the arithmetic: the first pass had three tenants and the box has
   four (see the sizing section). 110 G against a 113 G ceiling on 223.0 GiB
   usable. A dedicated model drive is expected, so the reserves are separate
   asserted knobs specifically to make raising the cap a safe one-line change.

## As-built notes

Findings from the milestone 1b–3 rollout that the design did not anticipate.
Recorded because each cost real time or would have failed silently.

- **`runuser` does not change directory.** The playbooks run as root and drop to
  the runner user with `runuser` rather than Ansible's `become_user` (whose temp
  dir lives under a 0700 home the target user cannot traverse, with no `setfacl`
  on root's `secure_path`). But a `runuser` command inherits Ansible's cwd — the
  *connecting* user's 0700 home — and rootless podman re-execs inside a user
  namespace and chdirs back to it, dying with `cannot chdir to /var/home/core:
  Permission denied`. Every such task needs an explicit `chdir`. `rustup-init`
  does not care; podman does.
- **Two idempotency gates were wrong in ways that only a second run reveals.**
  `xfs_quota project -c` prints two informational lines and exits 0 even on a
  fully-set tree, so gating on non-empty stdout re-swept forever; the real signal
  is a per-path `... is not set` line. And Ansible's `search` test is `re.search`
  **without** `re.MULTILINE`, so a `^` anchor silently never matches a project
  that is not on the report's first line — the hard limit is compared numerically
  by field instead. A third: the runner tarball is deleted after unpacking, so an
  unconditional `get_url` re-fetched and re-deleted it every run.
- **`podman system prune --filter until=` takes a Go duration, whose largest unit
  is hours.** `until=10d` fails outright with `failed to parse value as time or
  duration`; since the sweep script does not run under `set -e`, that would have
  been a silently skipped prune forever. It is `until=240h` now.
- **The env-file question (a shell script, not a systemd `EnvironmentFile`)
  resolved toward exec-through-a-shell.** `gh-runner@.service` runs
  `/bin/bash -c '. "$HOME/.proxenos-ci-env"; exec "$HOME/%i/run.sh"'` rather than
  a generated `KEY=VALUE` twin, so `brew shellenv` stays the authority on the
  prefix layout instead of being hand-mirrored into a second file that drifts.
  Verified from `/proc/<pid>/environ` on the running unit: `LIBRARY_PATH`,
  `PKG_CONFIG_PATH`, `XDG_RUNTIME_DIR`, the dbus address, and brew + cargo on
  `PATH` are all present.
- **A system unit inherits no login session.** `XDG_RUNTIME_DIR` and
  `DBUS_SESSION_BUS_ADDRESS` are named explicitly in the unit, and
  `loginctl enable-linger` is what makes `/run/user/<uid>` exist at boot — the
  pair is what lets rootless podman and libcontainer's systemd cgroup manager
  work from a `User=` system service.
- **The Firecracker artifact paths live in the runner's environment, not in
  `ci.yml`.** The toolchain env file exports
  `PROXENOS_FIRECRACKER_{BINARY,GUEST_KERNEL,GUEST_ROOTDISK}`, so the workflow
  names no host-specific path. ci.yml's live tier no longer reads them: the
  embed step exports the VMM's path and the live-tier step the kernel's and
  rootdisk's. An unset or missing VMM, kernel or rootdisk fails that step.
  Without read-write `/dev/kvm` the embed
  step's `PROXENOS_REQUIRE_FIRECRACKER_TIER=1` should fail the daemon tests
  first, and the step, whose `if:` has no `always()`, is skipped (the FC step,
  above).
- **The artifacts had to leave the home directory.** `~core` is 0700, so a
  dedicated runner user could not read the firecracker binary or guest images
  staged there during milestone 1; and charging fixed assets to a churn quota is
  the wrong shape. They are root-owned at `/usr/local/bin/firecracker` (a real
  `bin_t` path on this SELinux-enforcing host) and `/var/lib/proxenos-ci/guest/`.
- **The runner could not accept a job at all, and every signal said it could.**
  Found while preparing the milestone-5 flip — `systemctl status` read
  `active (running)` and the GitHub API reported `frigg-1` `online, busy: false`,
  while the agent had been in a crash loop for an hour. `ExecStart` is
  `bash -c '. env; exec run.sh'`, so MainPID is `run.sh`, whose upstream default
  path installs **no signal trap**; `run-helper.sh` and `Runner.Listener` are
  grandchildren. `KillMode=process` therefore signalled only the bash wrapper on
  stop and left the listener alive still holding the GitHub broker session, so
  every listener started afterwards got HTTP 409 `SessionConflictException`,
  retried 240 s, exited **0**, and `Restart=always` brought it back — unbounded,
  because at ~250 s per cycle a `StartLimitIntervalSec=300` window could never
  accumulate its burst of 5. The trigger was the play's own
  `state: restarted` handler firing three seconds after the listener first
  printed "Listening for Jobs". Fixed in the infra repo
  (`ansible/playbooks/templates/gh-runner@.service.j2`) with upstream's own
  `RUNNER_MANUALLY_TRAP_SIG=1` — which selects `run.sh`'s `runWithManualTrap()`,
  `set -m` plus `trap 'kill -INT -$PID'`, i.e. a **process-group** signal that
  actually reaches the grandchild — plus `KillMode=mixed` as the structural
  backstop, `TimeoutStopSec` 5→10 min (GitHub's default cancel timeout is 5, and
  Fedora's `TimeoutStopFailureMode=abort` drop-in would SIGABRT the overrun),
  `SuccessExitStatus=143`, `StartLimitIntervalSec=1h`/`Burst=8`, and the
  `After=`/`Wants=user@<uid>.service` ordering. **The ordering fix could not have
  shipped alone** — applying it re-runs the handler that causes the bug.
- **`KillMode=mixed` reaches less of a CI job than it looks like it does.** The
  unit's cgroup holds the agent, but a job's heavyweight children are placed in
  transient scopes under the *user* manager by design: rootless podman, the
  `libcontainer` sandboxes (rootless takes the systemd cgroup driver,
  `backend/native_linux.rs`) and firecracker VMMs
  (`proxenos-vm-<hex>.scope` in `proxenos-vm-<hex>.slice`,
  `backend/fc_cgroup.rs`). A cgroup-scoped kill
  of the service never touches them; only the graceful SIGINT path reclaims them
  via ordinary test teardown. Same root cause, second consequence: the unit's
  `CPUQuota`/`MemoryHigh` guards bind the *agent*, not the containers and VMs —
  `user-1001.slice` carries no drop-in, so it is `infinity` on both for exactly
  the workload that consumes the most. The "CI must not starve the inference
  tenant" commitment is therefore half-enforced today; closing it is a
  `user-1001.slice.d` drop-in templated from the same `ci_runner_*` vars, and its
  own change with its own contention measurement.
- **Metrics live outside the runner's home** (`/var/log/proxenos-ci/metrics.csv`),
  so a CI job can neither delete its own telemetry nor charge the row history to
  the CI quota. The plan's `target_gb` column was dropped: a `du` over a
  multi-gigabyte tree every five minutes is real I/O contention against the
  inference tenant, and the project quota already aggregates the same bytes.

---

## Before submitting — hard-requirement check

- [x] Every data stream is a row in the data inventory, and every row states a
      retention duration.
- [x] Credential custody is in scope; the custody table covers every step,
      including generation, transit, transient use, backup, and revocation.
- [x] The Disclosure line is filled in: **no user-visible change**.
