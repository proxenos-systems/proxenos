# future/0009 — rootless container creation wedges the systemd user stack

> **Status:** Open
> **Kind:** defect
> **Severity:** moderate
> **Blocking:** **Blocks adopting the self-hosted Linux CI runner — root cause
> UNRESOLVED.** `frigg` livelocked twice (2026-07-27), the second time with the
> `systemd-nsresourced` mask applied AND at idle, so that mask is not the fix.
> Not blocking any release; `vars.LINUX_RUNNER` is unset, so CI runs hosted
> **Note:** Two mechanisms are documented here and a third thing is going on.
> (A) concurrent transient-scope creation over the session bus — mitigated by
> test serialization. (B) `systemd-nsresourced`'s BPF-LSM hooks on systemd >=
> 256 — masked, which removed those tasks from the stuck list but did NOT stop
> the host locking up. (C) an unexplained whole-host livelock, twice, with
> disjoint stuck tasks; leading hypothesis is the Zen 1 erratum surfaced by
> enabling SMT on 2026-07-26 — see "Second incident". Production is unaffected
> by A and B (`proxd` creates sandboxes on demand, not in bursts). **Two earlier
> claims in this note are RETRACTED and marked inline: the "tests self-skip on
> unprivileged runners" scoping, and the reasoning that excluded hardware.**
> **First flagged:** v1.0/phase-4.9, on x86_64 Aurora (rootless, systemd-user
> cgroups); mechanism B added 2026-07-27 from the self-hosted CI runner work
> on frigg.
> **Owner:** founder

## Summary

Two mechanisms wedge the systemd **user** stack under rootless container
creation. They are unrelated in cause and in fix, and are documented separately
below; this note covers both because the observable — a hung create and a
leaked scope — is the same, and a reader hitting one will search for the other.

| | mechanism A | mechanism B |
|---|---|---|
| trigger | many *concurrent* transient-scope creations over the session bus | sustained user-namespace churn, at any concurrency |
| needs | any systemd | systemd **>= 256** (`systemd-nsresourced`) |
| blast radius | the hung test; a leaked scope | **the whole host** — multi-CPU soft lockup |
| mitigation | serialize container creation in tests | mask `systemd-nsresourced` |

## Mechanism A — concurrent transient-scope creation over the session bus

On the rootless backend, `NativeLinuxBackend::create()` places each container in
a systemd **transient scope** under the user slice, created over the per-user
session bus (dbus) via youki's systemd cgroup manager (ADR 0008). When MANY such
creations happen concurrently — as they do when `cargo test` runs the
create-dependent `native_linux.rs` tests in parallel (default ~13-way) — the
systemd-user manager intermittently **wedges**: a container init gets stuck and
the owning test hangs (visible as `... has been running for over 60 seconds`,
typically on the exec-heavy tests), leaking the transient scope.

It is **not** a memory/OOM issue (observed with ~96 GiB free) and **not** caused
by any one test — non-credential exec tests (`exec_in_echo_hello`) are among
those that hang. It is inherent to concurrent scope creation over the session
bus.

## Measured wedge rate (x86_64 Aurora, 2026-06-03)

Full `native_linux` integration suite (13 create-dependent tests), per run:

| `--test-threads` | runs | passes | wedges |
|---|---|---|---|
| 1 (serial)       | 2    | 2      | 0      |
| 4                | 6    | 5      | 1      |

`--test-threads=4` wedged ~1-in-6 (~17%); only fully-serial creation was
wedge-free. The wedge probability rises with concurrency, so no bounded count
`> 1` is reliable — the only wedge-proof level is serial creation.

## Mitigation A (in place)

Both live test files serialize container creation through a process-wide
`tokio::sync::Mutex` acquired at the top of each test
(`serial_guard()` in `crates/proxenos-sandbox/tests/native_linux.rs` and
`crates/proxenos-daemon/tests/integration/sandbox_live_e2e.rs`). Container creation never
overlaps, so `cargo test` (at any `--test-threads`, including the
`cargo test --workspace` default) is reliable. Cost: the native_linux integration
suite runs sequentially (~38s) instead of ~7-13s, which is acceptable for an
integration suite.

When a pre-mitigation run wedged it leaked transient scopes; clean up with:

```sh
for s in $(systemctl --user list-units 'proxenos-*' --all --no-legend | awk '{print $1}'); do
  systemctl --user stop "$s"
done
systemctl --user reset-failed
```

## Mechanism B — `systemd-nsresourced` BPF-LSM livelock (systemd >= 256)

Found 2026-07-27 on **frigg** (FCOS 44, systemd 259, Ryzen 1700, 16 threads)
while measuring the self-hosted Linux CI runner. Serialization does **not**
prevent it: mechanism A is about concurrency, this one is about cumulative
namespace churn.

**What happened.** After roughly four full CI runs (~40 min of sandbox work) the
host livelocked hard enough that ssh, journald and the console all stopped
responding. The kernel's own record, from the console (journald never flushed
these — the last entry on disk predates them, which is why the trace exists only
as a photo):

```
watchdog: BUG: soft lockup - CPU#12 stuck for 361s! [journal-offline:210513]
watchdog: BUG: soft lockup - CPU#14 stuck for 387s! [kworker/u66:2:206612]
watchdog: BUG: soft lockup - CPU#10 stuck for 205s! [systemd-nsresou:209577]
watchdog: BUG: soft lockup - CPU#4  stuck for 205s! [systemd-userwor:209570]
watchdog: BUG: soft lockup - CPU#2  stuck for 205s! [systemd-nsresou:209513]
watchdog: BUG: soft lockup - CPU#8  stuck for 205s! [systemd-nsresou:209501]
rcu: INFO: rcu_preempt self-detected stall on CPU ... (t=430013 jiffies, ncpus=16)
```

Every stuck task is `systemd-nsresourced` or `systemd-userwork`
(`systemd-userdbd`'s lookup workers), all at **100% system, 0% idle**. Not
memory — 29 of 31 GiB were free. Not the Firecracker tier: the only OOM traces
in the journal are `memory_max_write` -> `mem_cgroup_out_of_memory`, i.e.
`live_vm_oom_classified_memory_limit_exceeded` asserting its own contract, and
that step passed.

**Why.** `systemd-nsresourced` ("Namespace Resource Manager", new in systemd
256) attaches BPF-LSM programs at startup and keeps them attached system-wide:

```
userns_restrict_path_chown / _mkdir / _mknod / _symlink / _link
userns_restrict_free_user_ns
```

That is a hook on every `chown`/`mkdir`/`mknod`/`symlink`/`link` performed in a
user-namespace context, plus one on every namespace *free*. This workload is
close to a worst case for it: the sandbox suite creates and destroys hundreds of
user namespaces, and the byzantion/9.3 9p server's own operations are exactly
the hooked set.

**Why hosted CI never sees it, and the scoping correction.** `ubuntu-latest` is
24.04 on systemd 255 — it predates `nsresourced` entirely, so the same tests
take the classic `/etc/subuid` path. Measured on the same commit, the two
runners execute an **identical** test set: `1133 tests run, 1133 passed, 7
skipped` on both. So this note's original claim that the privileged tests
"self-skip on unprivileged runners" and therefore do not affect CI is **false** —
they run in hosted CI and always have. The correct statement is that hosted CI
is immune to mechanism B by systemd version, not by skipping.

## Mitigation B (in place on frigg)

```sh
sudo systemctl mask systemd-nsresourced.service systemd-nsresourced.socket
sudo systemctl reboot     # detaches the BPF-LSM programs and clears the stale socket
```

Nothing depends on the unit (its reverse-dependency list is only itself, and it
is `preset: disabled`, socket-activated). Rootless podman and `libcontainer`
fall back to the classic `/etc/subuid` path, which requires the runner user to
have subordinate ranges allocated — `ghrunner` does (`589824:65536`).

**What the mask demonstrably does:** six back-to-back runs of
`cargo nextest run -p proxenos-sandbox --profile ci` immediately after — 906
tests, 151/151 each time, at 94.19 / 94.34 / 94.42 / 94.36 / 94.40 s (spread
+/- 0.12 s) — then seven full CI runs. `systemd-nsresourced` and
`systemd-userwork` have not appeared in a stuck-task list since. It is also
slightly *faster* than the 103.5 s recorded with the unit active, consistent
with the BPF-LSM hooks leaving the filesystem hot path.

> **It did NOT stop the host locking up.** See "Second incident" below. This
> section originally read "Evidence it works" and treated the clean runs as proof
> the root cause was fixed. That was wrong, and the correction is the point of
> the next section.

**Codified** 2026-07-27 in `homelab-iac`: `ci_runner_mask_nsresourced` in
`host_vars/frigg.yml` plus a masking task in `configure-gh-runner.yml`
(tag `nsresourced`), verified in both directions.

## Second incident — the causal claim above does not hold

**2026-07-27 08:35 UTC, same host, `systemd-nsresourced` masked and its BPF
programs confirmed detached (`bpftool prog list | grep -c userns_restrict` = 0).**
The machine livelocked again.

Same shape — multiple CPUs at 100% system, 0% idle, soft lockups 100–164 s —
but a **disjoint set of stuck tasks**:

```
watchdog: BUG: soft lockup - CPU#3  stuck for 100s! [.NET TP Worker:230455]
watchdog: BUG: soft lockup - CPU#11 stuck for 101s! [kworker/11:0:216809]
watchdog: BUG: soft lockup - CPU#0  stuck for 138s! [.NET TP Worker:229795]
watchdog: BUG: soft lockup - CPU#1  stuck for 131s! [pmdaroot:1762]
```

`.NET TP Worker` is the GitHub Actions runner agent; `pmdaroot` is Performance
Co-Pilot. **No `systemd-nsresourced`, no `systemd-userwork`** — the mask worked
in the narrow sense that those actors are gone. And critically:

**It happened at IDLE.** The last CI job completed successfully at 07:40:41; the
lockup began at 08:35 — 55 minutes later, with nothing building. Both PRs that
ran before it (`#163`, `#164`) passed on this runner, at 660 s and 740 s.

### What this changes

- **Mechanism B is demoted from "the cause" to "an observed participant".** The
  BPF hooks were real, the stuck tasks were real, and masking removed them from
  the picture. None of that establishes they caused the host to lock up.
- **The reasoning that excluded hardware is retracted.** It ran "masking a
  userspace daemon fixed it, therefore hardware is not implicated" — post hoc,
  and now falsified. The first lockup took ~40 minutes of load to appear and the
  second ~4.5 hours of idle uptime, so a few clean hours never excluded anything.
- **The common factor across both incidents is the lockup shape, not the tasks.**
  Two incidents, two disjoint stuck-task sets, one under heavy churn and one at
  idle. That pattern fits an underlying instability in which the spinning task is
  whatever happened to be scheduled.

### Leading hypothesis: the GPU display path, not the CPU

Two hypotheses were entertained and the evidence favours the second.

**Zen 1 / SMT (weaker).** The Ryzen 1700 has a documented random-freeze erratum
that bites at low load, and SMT was enabled 2026-07-26 as milestone 6, removing
a longstanding `nosmt` karg. Suggestive timing, but no direct evidence.

**The `xe` (Intel Arc B50) display path — DIRECT EVIDENCE.** On the reboot after
incident 2, kernel traces from the wedged boot HAD reached disk, and the first
anomaly in that boot is:

```
xe 0000:2b:00.0: [drm] vblank wait timed out on crtc 0
WARNING: drivers/gpu/drm/drm_vblank.c:1320 at drm_crtc_wait_one_vblank+0x1b1/0x240
CPU: 8  Comm: kworker/8:1   Workqueue: events drm_fb_helper_damage_work
  drm_client_modeset_wait_for_vblank
  drm_fb_helper_damage_work
```

`xe` drives the Arc B50 — the same GPU llama.cpp runs Vulkan on.
`drm_fb_helper_damage_work` is the framebuffer-console repaint path. Two facts
make this the strongest lead:

- **Those two WARNINGs are the ONLY kernel traces that reached disk** in the
  wedged boot; no soft lockup did.
- **No other boot has a single vblank timeout.** Boots −3, −2 and the one after
  each carry 26 benign `drm` lines and zero timeouts; the wedged boot has 34 and
  both timeouts.

Plausible shape: the console repaints, `drm_fb_helper_damage_work` waits for
vblank on a GPU busy with compute, the wait times out while holding locks, and
the console path wedges — after which every task that tries to `printk` looks
stuck. That accounts for the arbitrary and disjoint stuck-task sets across the
two incidents, and for incident 2 hitting at idle. The Arc B50 llama.cpp quadlet
landed 2026-07-26 (`homelab-iac 9e9c204`) — the same window as SMT.

**Eliminated cheaply:** DPMS console blanking. `consoleblank` is already `0`, so
a blank-triggered modeset is not the trigger; the vblank waits come from real
console writes.

### State as of writing, and why the obvious next test is blocked

`LINUX_RUNNER` unset (CI runs hosted); `systemd-nsresourced` masked; SMT
restored to ON so the GPU hypothesis can be tested alone. **The box is left
otherwise untouched deliberately.**

The targeted test would be to stop the kernel repainting the console on `xe` —
but this kernel's `xe` has no `enable_display` parameter, and unbinding fbcon
(`echo 0 > /sys/class/vtconsole/vtcon1/bind`) would remove the only capture path
that has ever worked here. netconsole was attempted as a replacement and **does
not deliver** to the workstation: it is on Wi-Fi behind a randomized MAC, and a
raw L2 frame to that address does not arrive (host firewall confirmed off).

**So the prerequisite for the next step is a wired listener** — then netconsole,
then unbind fbcon, then watch. Until then the honest position is: root cause
unresolved, the GPU display path is the leading suspect, and the host is not
trustworthy for CI.

**Do not file the upstream systemd report.** It is framed around mechanism B as
the cause, which incident 2 contradicts.

## Follow-up (optional, pre-release)

- **(B, do first if the runner is adopted)** codify the `systemd-nsresourced`
  mask in `homelab-iac`'s runner play, so a reimage cannot silently reintroduce
  it.
- **(B)** decide whether this is worth reporting upstream. The reproducer is
  narrow but real — sustained userns create/destroy on systemd 259 with the
  `userns-restrict` BPF-LSM programs attached. We have the console trace and a
  clean A/B (masked vs not) on identical hardware and workload.
- **(B)** re-check on any host that later runs systemd >= 256 — the macOS and
  Windows lanes are unaffected, but a Fedora/Arch devbox would be exposed. Odin
  and any future Linux seat should be checked before they run the suite in bulk.
- **(A)** determine whether the wedge is a youki-0.6.0 systemd-manager issue, a
  systemd-user/dbus throughput limit, or our supervisor — and whether a retry /
  backoff around scope creation would let bounded parallelism be safe.
- **(A)** if a privileged (root, cgroupfs) CI lane is added for these tests,
  re-measure: the cgroupfs manager does not go through the session bus and may
  not wedge, in which case the serialization could be relaxed for root mode.
