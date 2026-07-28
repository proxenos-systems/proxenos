# future/0009 — rootless container creation wedges the systemd user stack

> **Status:** Open
> **Kind:** defect
> **Severity:** moderate
> **Blocking:** **Blocks adopting the self-hosted Linux CI runner — root cause
> UNRESOLVED.** `frigg` livelocked three times (2026-07-27), the second and third
> with the `systemd-nsresourced` mask applied AND at idle, so that mask is not the
> fix. Not blocking any release; `vars.LINUX_RUNNER` is unset, so CI runs hosted
> **Note:** Two mechanisms are documented here and a third thing is going on.
> (A) concurrent transient-scope creation over the session bus — mitigated by
> test serialization. (B) `systemd-nsresourced`'s BPF-LSM hooks on systemd >=
> 256 — masked, which removed those tasks from the stuck list but did NOT stop
> the host locking up. (C) an unexplained whole-host livelock, three times, with
> disjoint stuck tasks; leading hypothesis is the `xe` (Arc B50) console-repaint
> path, on direct evidence — see "Second incident" and the trial log's reading of
> the third. The Zen 1 / SMT erratum is the weaker alternative. Production is unaffected
> by A and B (`proxd` creates sandboxes on demand, not in bursts). **Three earlier
> claims in this note are RETRACTED and marked inline: the "tests self-skip on
> unprivileged runners" scoping, the reasoning that excluded hardware, and the
> 08:35 onset time for incident 2 (measured: 08:39:46).**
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

**2026-07-27 08:39:46 UTC, same host, `systemd-nsresourced` masked and its BPF
programs confirmed detached (`bpftool prog list | grep -c userns_restrict` = 0).**
The machine livelocked again.

> This section first recorded the onset as **08:35**, back-computed from a
> `stuck for 100s` counter on the console photo. That is wrong: the watchdog
> counter measures backwards from when the watchdog *printed*, not from onset.
> The journal-derived onset is 08:39:46, and it materially changes the reading —
> see "The onset is measured now, not inferred" below.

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
lockup began at 08:39:46 — 59 minutes later, with nothing building. Both PRs that
ran before it (`#163`, `#164`) passed on this runner, at 660 s and 740 s.

### The onset is measured now, not inferred

The host was demonstrably **healthy until 08:39:26** and dead ~20 s later. proxd's
mesh supervisor writes a `conn_registered`/`conn_closed` pair every 30 s, and that
pair lands on schedule with no gap or delay right up to the last one before the
wedge; the ~60 s `poll_send` warning fires normally at 08:39:21 too:

```
08:38:26 / 08:38:56 / 08:39:26   conn_registered + conn_closed   (30s, on time)
08:39:21                         poll_send WARN                  (~60s, on time)
08:39:46                         xe [drm] vblank wait timed out on crtc 0
08:39:47                         second identical timeout — journal ENDS HERE
```

This matters because it decides the direction of causation. A vblank wait times
out when vblank interrupts stop being serviced, which an already-wedging host
would cause on its own — so if the timeout had appeared minutes *after* onset it
would be a symptom and the lead would be worthless. It does not. There is no
degradation, no slowdown, and no gap before it: normal → vblank timeout → total
loss of the journal, inside one second. **The vblank timeout is the first
anomaly of the incident, not a downstream consequence of one.**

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
`drm_fb_helper_damage_work` is the framebuffer-console repaint path. Three facts
make this the strongest lead:

- **Those two WARNINGs are the ONLY kernel traces that reached disk** in the
  wedged boot; no soft lockup did.
- **No other boot has a single vblank timeout.** Boots −3, −2 and the one after
  each carry 26 benign `drm` lines and zero timeouts; the wedged boot has 34 and
  both timeouts.
- **Nothing precedes it.** The 30 s mesh heartbeat runs on time until 08:39:26,
  20 s before the timeout — so this is the first anomaly, not a symptom of an
  already-wedging host (see the onset section above).

Plausible shape: the console repaints, `drm_fb_helper_damage_work` waits for
vblank, the wait times out while holding locks, and the console path wedges —
after which every task that tries to `printk` looks stuck. That accounts for the
arbitrary and disjoint stuck-task sets across the two incidents, and for incident
2 hitting at idle. The Arc B50 llama.cpp quadlet landed 2026-07-26
(`homelab-iac 9e9c204`) — the same window as SMT.

The original phrasing had the wait time out "on a GPU busy with compute". That
half is now doubtful: incident 2 was at idle with no inference running, and an
idle Arc B50 sits in `gt-c6` at `act_freq=0`. A repaint that has to wake a
deeply-idle GPU is at least as plausible a stimulus as one contending with
compute, and the two are distinguishable — the probe below records GT state on
every line so a wedge says which.

### The repaint load is a constant, so it is not by itself the trigger

`btop` runs on tty1 by operator habit (a physical `login → bash → btop`, not a
unit), and it repaints continuously — measured at **~6
`drm_fb_helper_damage_work` items/s** via ftrace. A console session is present in
**every retained boot**, including ones that did not wedge:

| boot | started | tty session opens | outcome |
|---|---|---|---|
| −7 … −5 | 2026-07-26 | 3 / 1016 / 176 | clean |
| **−4** | 2026-07-26 11:41 | 132 | **clean for 9.9 h** |
| −3 | 2026-07-26 21:35 | 21 | wedged (incident 1, under CI load) |
| −1 | 2026-07-27 04:14 | 27 | wedged (incident 2, at idle) |

(The counts are `New session … type 'tty'` events, so they measure login churn,
not concurrency; the point is only that every boot has console sessions. In the
wedged boot −1 the console session opened at 04:14:48 and was **never removed** —
it was live through the wedge.)

Boot −4 is the load-bearing row: it started *after* all three 2026-07-26 changes
had landed (`12f93da` 09:05 UTC, `8657c06` 10:33, `9e9c204` 11:04), so it ran the
complete post-change configuration — SMT on, the llama.cpp quadlet on the Arc,
mesa removed, btop repainting the console — for **9.9 hours without wedging**.

So continuous fbcon repaint is at most a necessary condition, never a sufficient
one — and none of the 2026-07-26 changes is sufficient either. Something has to make a repaint's
vblank wait actually *time out*, and that something is still unidentified. This
also means btop is not a variable to remove: it was present across the clean
boots and both wedged ones, and the operator wants it.

**Eliminated cheaply:** DPMS console blanking. `consoleblank` is already `0`, so
a blank-triggered modeset is not the trigger; the vblank waits come from real
console writes.

**Eliminated by mechanism:** the `mesa-vulkan-drivers` removal in `8657c06`.
That layer is a *host userspace* Vulkan ICD; it cannot affect the in-kernel
`xe`/fbcon path that the WARNING traces, and the containerized llama.cpp ships
its own userspace stack. It shares the 2026-07-26 window with SMT and the quadlet
but is not a candidate for a kernel-side vblank timeout.

### The probe — rev 1 was inert, and that was measured

`lockup-probe.service` (`/usr/local/bin/lockup-probe`, transient via
`systemd-run --collect`) exercises both halves of the hypothesis and gives a
last-alive timestamp so onset is known even when the journal loses everything.
**Its first revision tested neither half**, which is recorded here because the
failure mode is the same one this note already carries twice — believing an
instrument rather than checking it.

- **The console writes never reached the console.** A `/dev/kmsg` write with no
  `<N>` prefix is emitted at the default message loglevel — level 4, visible as
  `user :warn` in `dmesg -x` — and `console_loglevel` is also 4
  (`/proc/sys/kernel/printk` = `4 4 1 7`). printk suppresses when
  `level >= console_loglevel`, so nothing was painted. Confirmed by a
  pid-filtered ftrace on `drm_fb_helper_damage_area`, which excludes btop's
  concurrent repaints: **0** paint events for the rev-1 write, **1** for a
  `<3>`-prefixed one.
- **The two halves never overlapped.** Rev 1 wrote to kmsg, *then* started an
  inference that returned in 0.57 s, then slept 60 s. The hypothesis is about
  their interaction; GPU duty cycle was ~0.35 s per 300 s (~0.1%), and the write
  was always complete before the GPU woke.
- `curl -s` without `-f` exits 0 on HTTP 4xx/5xx, so `gpu-inference ok` was not
  evidence the GPU had served anything; and the log was never synced, though its
  entire purpose is to survive the power cycle that recovery requires.

Rev 2 (2026-07-27 09:21 UTC) fixes all of it: `<3>` prefix so writes actually
repaint, console writes at 4/s driven **concurrently** with a ~700-token
inference, `curl -f` plus a body check, `sync -d` per line, and GT state on every
line. Verified live — a burst holds the GPU at `gt-c0`/2250 MHz for ~36 s under
141 concurrent repaints, while the 60 s idle heartbeat repaints against
`gt-c6`/`freq=0`. Rev 1 is kept at `/usr/local/bin/lockup-probe.rev1.bak`.

Reading it: a wedge on a heartbeat line (`gt=gt-c6 freq=0`) means a repaint hit a
sleeping GPU; a wedge mid-burst (`gt=gt-c0 freq=2250`) means the compute-contention
shape. It is deliberately **not** reboot-surviving — recovery is a manual power
cycle, and a probe that resumed on its own could re-wedge the box before it could
be inspected.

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

## Trial log (append one row per arm; a clean arm is NOT evidence)

Wedges are intermittent on a ~7-10 h scale and a clean 9.9 h boot predates all of
this, so no single surviving arm concludes anything. Record actual observed
values, not requested ones.

Boots are dated, not numbered relative to now - the `-N` indices shift under
every reboot and this table outlives them.

Durations are boot-to-end, rounded to the minute; where probe coverage started
later than the boot, the covered span is given separately.

| arm (UTC) | SMT | probe | outcome |
|---|---|---|---|
| 07-27 04:14-08:39 | on | **none** | **WEDGED** at 08:39:46, 4 h 26 m. Idle. First anomaly: the `xe` vblank timeout on crtc 0 |
| 07-27 08:50-15:45 | on | rev 1 to 09:21, then **rev 2** | **WEDGED** at ~15:45:55, 6 h 55 m. Idle. Nothing reached disk |
| 07-27 18:10 - 07-28 06:29 | **off** (`nosmt` karg) | rev 2 (from 18:13) | **CLEAN 12 h 19 m** (12 h 16 m probe-covered), then SMT flipped on in place |
| 07-28 06:29-08:06 | **on** (runtime) | rev 2 | CLEAN 1 h 37 m, ended deliberately (capture-path test, below) |
| 07-28 08:14-09:39 | **on** (runtime, re-flipped 08:19) | rev 2 | CLEAN 1 h 25 m, ended by an operator reset |
| 07-28 10:44-19:09 | **on** (runtime, re-flipped 10:51) | rev 2 | **CLEAN 8 h 25 m** (8 h 18 m SMT-on), ended deliberately to start the C-state arm |
| 07-28 19:16- | on (**native**, no karg) | rev 2 | running - the first `processor.max_cstate=1` arm (below) |

> **The probe column was wrong in both wedge rows when this table was first
> written, and the correction changes what the clean arm means.** The probe log's
> first line is `2026-07-27T09:06:18Z`, which falls inside the *second* wedged
> boot - so the boot that produced the `xe` vblank trace ran **no probe at all**.
> And the second wedged boot ran **rev 2** from 09:21:22 onward, not rev 1: its
> kernel log carries real `LOCKUP-PROBE burst` lines with the GPU at `gt-c0`
> 2233-2250 MHz.

**So the 12 h 19 m clean arm is confounded by one variable, not three.** The
"a probe that keeps the GPU awake may itself suppress the fault" hedge is
**falsified**: rev 2 ran for 6 h 24 m of the second wedged boot and the host
wedged anyway. `systemd-nsresourced` was masked across both that boot and the
clean one, so it does not separate them either. What is left is SMT - still
n=1, still not evidence, but no longer three-way ambiguous.

### The second wedge's discriminator, read

Rev 2 records GT state precisely so a wedge says which half fired, and that
reading was never taken. The probe's last written line is:

```
2026-07-27T15:45:54Z i=343 load=0.24 0.15 0.16 smt=on gt=gt-c6 freq=0 pm=active
```

The loop writes its `<3>` kmsg **before** the log line, and `i=343`'s kmsg is the
first thing missing from the journal - `i=342`'s is present, and unrelated mesh
lines keep landing until 15:45:56. There is no shutdown sequence, so this was a
wedge and not a reboot. The last thing that happened before the journal died was
a console repaint issued against a GPU in `gt-c6` at `freq=0`.

By the probe's own reading key that is the **sleeping-GPU** arm, not compute
contention - and it agrees with the vblank incident, which was also idle. Both
captured wedges now point the same way: a repaint waking a deeply-idle Arc, not
a repaint contending with Vulkan compute.

**A harness defect worth repeating for the next reader.** A per-boot SMT
alternation unit was written that toggled `/sys/devices/system/cpu/smt/control`,
without checking that SMT was pinned structurally by a `mitigations=auto,nosmt`
karg. It could not have worked, and had it appeared to run it would have labelled
an arm "SMT on" that was not. It has been removed. SMT is controlled at the karg
layer; a runtime write is possible only because the control file reads `off`
rather than `forceoff`, and it does NOT survive a reboot - so after any
auto-reboot the arm silently reverts to SMT off. The probe's per-minute `smt=`
field is the authority on which arm actually ran.

### Capture paths, tested by deliberate crash - both failed

Three incidents have produced one trace between them, because recovery is a
reset and a reset writes nothing. Two crash-surviving capture paths were tried
on 2026-07-28. **Both were verified by deliberately panicking the box
(`echo c > /proc/sysrq-trigger`) rather than by reading their status output**,
and both failed - which is the whole reason to test them, since "registered",
"operational" and "loaded" all reported success beforehand.

**`efi_pstore` - non-functional, do not rely on it.** Everything reads correct:
`pstore: Registered efi_pstore as persistent store backend`, `/sys/fs/pstore`
mounted, `efivarfs` rw with 145 variables, `pstore_disable=N` (the
`efi_pstore.pstore_disable=0` karg is already set), `record_size=1024`. A
verified panic at 08:06:42 wrote **nothing**; `/sys/fs/pstore` was empty on the
next boot.

**`kdump` - armed, correctly configured, capture kernel still fails.**
`kexec-tools` 2.0.32 and `kdump.service` ship on the image; only the reservation
was missing, so `crashkernel=512M` was appended (`kdumpctl estimate` recommends
272M, so it is not undersized) and the unit enabled. It arms cleanly
(`kexec: loaded kdump kernel`, `kexec_crash_loaded=1`), and it resolves the
awkward ostree layout **correctly** - the capture initramfs carries
`xfs /dev/disk/by-uuid/<root>` plus
`path /ostree/deploy/fedora-coreos/var/crash`, which is right for a composefs
`/` with `/var` on `/dev/sda4`. A verified panic at 08:13:30 still produced no
vmcore. The box returned in **36 s**, against **58 s** for the first crash: the
first waited out `kernel.panic=30` before resetting, the second did not, so
`crash_kexec()` did fire and the capture kernel booted and then died on its own
`panic=10`.

Two things follow, both cheap:

- The capture initramfs loads **`xe`** (4.8 MB, second-largest module after
  `xfs`) - the capture kernel initialises the exact driver under suspicion, on a
  GPU whose state the panic just left arbitrary. `modprobe.blacklist=xe` has been
  appended to `KDUMP_COMMANDLINE_APPEND` in `/etc/sysconfig/kdump` and the
  initramfs rebuilt. **This is UNVERIFIED** - it costs a reboot to prove, and the
  arm running at the time was not worth spending. Treat kdump as broken until a
  vmcore actually lands in `/var/crash`.
- `kdump-capture.service` logs `StandardError=journal+console`, so the capture
  kernel's failure is **printed on the physical screen**. One deliberate crash
  watched at the monitor settles this in a single shot, with no instrumentation
  at all.

`/etc/sysctl.d/99-lockup-capture.conf` now sets `softlockup_panic=1`,
`hardlockup_panic=1`, `panic_on_oops=1`, `panic=30`. That is capture-only - it
does not touch the stimulus - and it is what makes a livelock reach kdump at all
rather than spinning until the hardware watchdog resets it. It also shortens
unattended recovery from 60 s to 30 s. Delete the file to revert.

**This unblocks the step the note records as blocked.** The fbcon unbind
(`echo 0 > /sys/class/vtconsole/vtcon1/bind`) was gated on a wired netconsole
listener because unbinding removes the only capture path that has ever worked.
A working kdump replaces that prerequisite outright - its dump runs in panic
context straight from the kernel ring buffer and never touches the console. So
the ordering is now: fix kdump, prove it with a deliberate crash, *then* unbind
fbcon - and no listener box is needed.

### SMT is weakening, and the Zen 1 line was probed with the wrong knob

SMT-on arms have now run 8 h 25 m, 1 h 37 m and 1 h 25 m clean, against wedges at
4 h 26 m and 6 h 55 m. The longest single SMT-on arm outlives both wedges.

One caveat was over-stated here and is withdrawn: the runtime-flip arms ran under
`mitigations=auto,nosmt` with SMT re-enabled after boot, which looked like it
might not be comparable to the wedged boots' native SMT. It is - the observable
mitigation state is identical either way (`spectre_v2: … STIBP: disabled`,
`retbleed: … SMT vulnerable`, the same VMSCAPE warning); only the
`SMT mitigations: on` vs `auto` line differs. So those arms count.

The Zen 1 alternative, meanwhile, has never actually been tested. The kernel
names one Zen 1 defect at boot:

```
AMD Zen1 DIV0 bug detected. Disable SMT for full protection.
```

That is a speculative data-leak bug, and SMT *is* its mitigation - but it does not
hang hosts. The Ryzen 1000 defect matching this symptom is the idle/low-load
freeze, whose documented mitigations are the BIOS *Power Supply Idle Control →
Typical Current Idle* setting or removing the deep C-state. **SMT is not its
mitigation**, so every SMT arm so far has been turning a knob that does not touch
it. The two hypotheses were conflated under one "Zen 1 / SMT" heading.

The host is deep-idle nearly all the time: over the 8 h arm, `cpu0` C2 residency
was 28,670 s of 29,280 s uptime (**98 %**), entered 1.19 M times, while the probe's
duty cycle is only ~12 %. Both captured wedges were idle.

### The C-state arm (running)

Baseline restored to the configuration that actually wedged - `mitigations=auto`,
SMT native from boot, the `nosmt` karg removed - plus exactly one new variable:
`processor.max_cstate=1`. **Verified on the way up rather than assumed**:
`/sys/devices/system/cpu/cpu0/cpuidle/` now lists only POLL and C1, C2 is gone,
and C1 residency is ~94 %, so the box still idles, just shallowly. Tctl 36.4 °C,
so the lost C-state costs nothing thermally.

Two host facts worth recording, both methodology-relevant:

- **This board exposes no AMD CBS menu**, so *Power Supply Idle Control* cannot be
  set at all (the only power item is `ErP Ready`, which is S5 standby compliance,
  not runtime C-states). The kernel karg is the only lever for this hypothesis
  here, and a clean result therefore implicates deep C-states without isolating
  the power-delivery mechanism the erratum is usually attributed to.
- **`rpm-ostreed-automatic.timer` had a different image digest staged** (7 packages
  upgraded, same kernel). It would have applied silently on any wedge-triggered
  auto-reboot, changing the OS mid-experiment with nothing in the trial log to
  show for it. Dropped with `rpm-ostree cleanup -p` and the timer disabled for the
  duration.

Reading it: wedges landed at 4 h 26 m and 6 h 55 m and the clean SMT-on record is
8 h 25 m, so this arm has to clear roughly **10 h to be interesting and 24 h to be
worth acting on**. Anything shorter is inside noise already observed.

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
