# future/0009 — rootless container creation wedges the systemd user stack

> **Status:** Open
> **Kind:** defect
> **Severity:** moderate
> **Blocking:** **Root cause UNRESOLVED; the BIOS C-state arm is ACCEPTED as
> the operative fix (operator call 2026-08-08 — the 10.5.1 soak criterion is
> retired, reopen on recurrence; see "Status 2026-08-08").** `frigg` livelocked THREE times (2026-07-26/27
> — the third reached main only with the trial-log salvage below), the later
> two with the `systemd-nsresourced` mask applied AND at idle; wedges came at
> ~40 m (under load), 4 h 26 m and 6 h 55 m (idle) of uptime. The box is back
> as of 2026-08-05 with an operator-applied BIOS change — C-state disablement,
> the BIOS-level form of the lever the shelved `processor.max_cstate=1` karg
> arm reached for — and has run ~2 days clean under normal load: past every
> prior clean interval (previous best 12 h 19 m) and ~7× the longest pre-wedge
> uptime, but with the lockup probe NOT running, so the evidence is uptime +
> CI survival, not probe coverage. Operator confidence ~90%; see "Status
> 2026-08-07". Not blocking any release. `vars.LINUX_RUNNER` has been
> `frigg-ci` since 2026-07-27, so the `linux` CI job routes to `frigg-1` —
> since the 2026-08-07 mesh-default flip its `--workspace` gate includes the
> mesh suites (the former per-crate `--features mesh` lanes are subsumed).
> **First BIOS-arm data points (byzantion/10.5.1, 2026-08-05):** the box
> survived the full CI `linux` gate (run 31051383870, 22:06–22:17Z) at
> ~1 h 25 m–1 h 37 m uptime, then a complete workspace build + selfhost roll +
> voucher fetch through 2 h 19 m uptime, with zero watchdog/MCE/hung-task
> traces in the boot journal. **Soak criterion (set at
> 10.5.1): the BIOS arm counts as discharged after 7 consecutive days of
> uptime under normal load (CI jobs + llama serving + the vouchered seat)
> with zero hardware-watchdog resets, recorded here with uptime captures.**
> **Note:** Two mechanisms are documented here and a third thing is going on.
> (A) concurrent transient-scope creation over the session bus — mitigated by
> test serialization. (B) `systemd-nsresourced`'s BPF-LSM hooks on systemd >=
> 256 — masked, which removed those tasks from the stuck list but did NOT stop
> the host locking up. (C) an unexplained whole-host livelock, three times, with
> disjoint stuck tasks; leading hypothesis is now the Zen 1 idle/low-load freeze
> via deep C-states — see "The Zen 1 conflation, untangled" — with the `xe`
> (Arc B50) console-repaint path, previously the lead on direct evidence,
> reread as the first visible casualty rather than the origin ("Status
> 2026-08-07"). Production is unaffected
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

**Note (2026-12-27, ADR 0039):** the Linux container is gone, and mechanism A in the form below
with it. A micro-VM asks the same user systemd for one scope per sandbox, so its live tests still
run one at a time. Mechanism B and the host freezes do not depend on that code and stay as
described.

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

**Codified** 2026-07-27 in the infra repo: `ci_runner_mask_nsresourced` in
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
(the infra repo's `9e9c204`) — the same window as SMT.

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

### State as of 2026-07-27, and why the obvious next test was blocked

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

## The trial arms (2026-07-27 → 07-28), salvaged from the un-merged branch

> This section and the two after it were written on the `docs/lockup-smt-arm`
> branch (PR #166) during the 07-27/28 investigation and never merged; they are
> folded in here, condensed, after the fact. The SMT arms read differently now —
> "The Zen 1 conflation, untangled" below is why they could not have found the
> fault — but the discipline stands: a clean arm is NOT evidence, wedges were
> intermittent on a 4–7 h scale, and actual observed values (the probe's
> per-minute `smt=`/`gt=` fields) are the authority on which arm ran, never the
> operator's intent.

| arm (UTC) | SMT | probe | outcome |
|---|---|---|---|
| 07-27 04:14–08:39 | on | **none** | **WEDGED** at 08:39:46, 4 h 26 m. Idle. First anomaly: the `xe` vblank timeout on crtc 0 |
| 07-27 08:50–15:45 | on | rev 1 to 09:21, then **rev 2** | **WEDGED** at ~15:45:55, 6 h 55 m. Idle. Nothing reached disk — the THIRD livelock, previously uncounted in this note |
| 07-27 18:10 – 07-28 06:29 | **off** (`nosmt` karg) | rev 2 (from 18:13) | **CLEAN 12 h 19 m** (12 h 16 m probe-covered), then SMT flipped on in place |
| 07-28 06:29–08:06 | **on** (runtime) | rev 2 | CLEAN 1 h 37 m, ended deliberately (capture-path test, below) |
| 07-28 08:14–09:39 | **on** (runtime) | rev 2 | CLEAN 1 h 25 m, ended by an operator reset |
| 07-28 10:44–19:09 | **on** (runtime) | rev 2 | **CLEAN 8 h 25 m** (8 h 18 m SMT-on), ended deliberately to start the C-state arm |
| 07-28 19:16– | on (**native**, no karg) | rev 2 | the `processor.max_cstate=1` karg arm — ended ~1 h in when the box went off the network, cause never diagnosed; investigation shelved |
| 2026-08-05– | on (native) | **none** | the BIOS C-state arm — running; see "Status 2026-08-07" |

Two corrections from the branch matter to the reading. **The probe column was
wrong in both wedge rows as first written**: the first wedged boot ran no probe
at all, and the second ran rev 2 — real bursts holding the GPU at `gt-c0`
2233–2250 MHz — for its last 6 h 24 m and wedged anyway. That **falsifies** the
"a probe that keeps the GPU awake may itself suppress the fault" hedge, and
leaves the 12 h 19 m clean arm confounded by ONE variable (SMT), not three. And
the third wedge's discriminator WAS readable after all: the probe's last written
line is

```
2026-07-27T15:45:54Z i=343 load=0.24 0.15 0.16 smt=on gt=gt-c6 freq=0 pm=active
```

— the loop writes its `<3>` kmsg *before* the log line, `i=343`'s kmsg is the
first thing missing from the journal, and unrelated mesh lines keep landing for
two more seconds, so this was a wedge, not a reboot, and the last recorded act
was a console repaint against a GPU asleep in `gt-c6` at `freq=0`. Both captured
wedges point at deep idle.

**A harness defect worth repeating for the next reader.** A per-boot SMT
alternation unit was written that toggled
`/sys/devices/system/cpu/smt/control`, without checking that SMT was pinned
structurally by a `mitigations=auto,nosmt` karg. It could not have worked, and
had it appeared to run it would have produced an arm labelled "SMT on" that was
not one. It has been removed. SMT is controlled at the karg layer; a runtime
write is possible only because the control file reads `off` rather than
`forceoff`, and it does NOT survive a reboot — so after any auto-reboot the arm
silently reverts to SMT off. Same class of error as the rev-1 probe above: a
test setup is a claim requiring evidence, exactly like a conclusion.

## Capture paths, tested by deliberate crash — both failed (2026-07-28)

Three incidents produced one trace between them, because recovery is a reset
and a reset writes nothing. Two crash-surviving capture paths were tried,
**both verified by deliberately panicking the box
(`echo c > /proc/sysrq-trigger`) rather than by reading their status output** —
and both failed, which is the whole reason to test them, since "registered",
"operational" and "loaded" all reported success beforehand.

**`efi_pstore` — non-functional, do not rely on it.** Everything reads correct:
`pstore: Registered efi_pstore as persistent store backend`, `/sys/fs/pstore`
mounted, `efivarfs` rw with 145 variables, `pstore_disable=N`,
`record_size=1024`. A verified panic at 08:06:42 wrote **nothing**;
`/sys/fs/pstore` was empty on the next boot.

**`kdump` — armed, correctly configured, capture kernel still fails.**
`kexec-tools` 2.0.32 and `kdump.service` ship on the image; only the
reservation was missing, so `crashkernel=512M` was appended (`kdumpctl
estimate` recommends 272M, so it is not undersized) and the unit enabled. It
arms cleanly (`kexec_crash_loaded=1`) and resolves the ostree layout correctly
(`xfs /dev/disk/by-uuid/<root>` plus
`path /ostree/deploy/fedora-coreos/var/crash`). A verified panic at 08:13:30
still produced no vmcore — the box returned in 36 s against 58 s for the pstore
crash, so `crash_kexec()` did fire and the capture kernel booted and then died
on its own `panic=10`. The capture initramfs loads **`xe`** — initialising, in
the capture kernel, the exact driver then under suspicion, on a GPU whose state
the panic just left arbitrary — so `modprobe.blacklist=xe` was appended to
`KDUMP_COMMANDLINE_APPEND` in `/etc/sysconfig/kdump` and the initramfs rebuilt.
**UNVERIFIED** — treat kdump as broken until a vmcore actually lands in
`/var/crash`. `kdump-capture.service` logs to journal+console, so one
deliberate crash watched at the physical screen settles it.

**These changes are LIVE on frigg and this section is their only
documentation**: the `crashkernel=512M` karg, the kdump unit enabled, the `xe`
blacklist in `/etc/sysconfig/kdump`, and
`/etc/sysctl.d/99-lockup-capture.conf` setting `softlockup_panic=1`,
`hardlockup_panic=1`, `panic_on_oops=1`, `panic=30`. The sysctl file is
capture-only — it does not touch the stimulus — and is what makes a livelock
reach kdump at all rather than spinning until the hardware watchdog resets it;
it also shortens unattended recovery from 60 s to 30 s. Delete the file to
revert. A working kdump also replaces the wired-netconsole prerequisite
recorded above for the fbcon unbind: its dump runs in panic context straight
from the kernel ring buffer and never touches the console.

## The Zen 1 conflation, untangled — the SMT arms probed the wrong knob (2026-07-28)

The "Zen 1 / SMT (weaker)" heading above conflates two different Ryzen 1000
defects, and pulling them apart is what opened the arm that now looks like the
fix.

The kernel names one Zen 1 defect at boot: `AMD Zen1 DIV0 bug detected.
Disable SMT for full protection.` That is a speculative data-leak bug, and SMT
genuinely is its mitigation — but it does not hang hosts. The Ryzen 1000 defect
matching THIS symptom is the documented idle/low-load freeze, whose mitigations
are the BIOS *Power Supply Idle Control → Typical Current Idle* setting or
removing the deep C-state. **SMT is not among them — so every SMT arm above was
turning a knob that cannot touch it.** And the host lives in the fault's
habitat: over the 8 h 25 m arm, `cpu0` C2 residency was 28,670 s of 29,280 s
uptime (98%), entered 1.19 M times; both captured wedges were idle. (A
runtime-flip comparability caveat was raised and withdrawn on the branch: the
observable mitigation state is identical between a runtime SMT flip and native
SMT — `STIBP: disabled`, `retbleed: SMT vulnerable` either way — so the SMT-on
clean arms count, and the longest outlives both wedges.)

The first C-state arm (07-28 19:16) restored the exact configuration that
wedged — `mitigations=auto`, SMT native from boot, the `nosmt` karg removed —
plus one variable: `processor.max_cstate=1`, verified on the way up rather than
assumed (cpuidle lists only POLL and C1, C2 gone, C1 residency ~94%, Tctl
36.4 °C, so the lost C-state costs nothing thermally). Two methodology facts
recorded with it: this board exposes **no AMD CBS menu**, so *Power Supply Idle
Control* cannot be set and a C-state lever is the only one available — a clean
result implicates deep C-states without isolating the power-delivery mechanism
the erratum is usually attributed to; and `rpm-ostreed-automatic.timer` had a
different image digest staged, which would have applied silently on any
wedge-triggered auto-reboot and changed the OS mid-experiment with nothing in
the trial log to show for it — dropped (`rpm-ostree cleanup -p`) and the timer
disabled for the duration. The arm ended ~1 h in when the box went off the
network, cause never diagnosed, and the investigation was shelved until
2026-08-05.

## Status 2026-08-07 — the BIOS C-state arm, two days clean

The 2026-08-05 BIOS change is C-state disablement — the BIOS-level form of the
same lever the shelved karg arm reached for. Since then the box has run ~2 days
clean under normal load (CI `linux` runs including full gates, llama serving,
the vouchered seat): past every prior clean interval (previous best 12 h 19 m)
and ~7× the longest pre-wedge uptime. The lockup probe is NOT running, so there
is no per-minute arm coverage — by this note's own discipline the evidence is
uptime + CI survival, not probe data. Operator confidence: ~90%. **The 10.5.1
soak criterion stands**, and the note stays Open until it discharges.

What this does to the ranking: the Zen 1 idle/low-load freeze via deep C-states
is promoted to leading hypothesis, and the `xe` console-repaint path — the lead
above, on direct evidence — is demoted to the observed first anomaly rather
than the origin. The two are compatible: the measured onset stands (normal →
vblank timeout → journal loss, inside a second), but under the C-state reading
a deep-idle stall stops interrupt service and the repaint's vblank wait is
simply the first thing that visibly starves — on both captured wedges the GPU
sat in `gt-c6` at `freq=0`, idle. That is an interpretation, not a measurement,
and it is recorded as such, pending the soak.

## Status 2026-08-08 — arm accepted, criterion retired; first planned reboots

Operator call: the BIOS C-state arm is accepted as the operative fix and the
10.5.1 soak criterion is retired as arbitrary — three days clean, past every
prior clean interval (~6× the previous best of 12 h 19 m), zero contrary
signals. The note stays Open as the reopen hook only: a recurrence under
SMT-on / C-states-off-in-BIOS reopens the investigation; nothing else does.
Planned reboots are explicitly fine from here; unplanned resets remain the
signal.

Same day, frigg took its first planned reboots since the arm began
(the infra repo's side): rebase onto `ucore-hci:lts`, SMT persisted as
`mitigations=auto` (the runtime-only write is gone), `processor.max_cstate=1`
dropped as redundant with the BIOS setting — the 10.4 arm table's "none" in
the karg column was wrong; the karg had survived on the booted deployment —
`efi_pstore.pstore_disable=0` retained until this note closes, and
`rpm-ostreed-automatic.timer` re-enabled, staging only (the stale-digest
hazard recorded at 10.4 is now codified against in the infra repo). Detour worth
keeping: the first lts boot died in GRUB at `bad shim signature` —
`kernel-longterm` is ublue-signed, not Fedora-signed, and the box runs Secure
Boot — recovered from the pinned deployment, fixed by enrolling the ublue MOK
(`akmods-ublue.der`). Back up on 6.18.42-200 with 16 threads and every tenant
green: CI runner, the llama → proxd chain end-to-end, the vouchered seat
(8 members), and a full infra repo converge replay at zero changed.

**Live-state correction, 2026-08-22:** `/proc/cmdline` again contains
`processor.max_cstate=1`. Nothing in the recorded evidence identifies which
later deployment restored it, so the history above is not rewritten into a
guess. The parameter remains falsified and is not part of the accepted arm;
the infra repo's provision-time proof now verifies the compiled ACPI CPUIdle path,
the effective suppression parameters, `current_driver=none`, and zero idle
states without treating this karg as evidence. Remove the stale karg on the
next planned host deployment/reboot.

## Follow-up (optional, pre-release)

- **(B, do first if the runner is adopted)** codify the `systemd-nsresourced`
  mask in the infra repo's runner play, so a reimage cannot silently reintroduce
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
