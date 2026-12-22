# future/0049 — Host shares under the Firecracker micro-VM tier: the 9p performance ceiling

> **Status:** Open
> **Kind:** deferred-feature
> **Blocking:** Not blocking. Writable host-visible mounts under the micro-VM
> tier are **RESOLVED as of byzantion/9.3–9.5** — they ride an in-daemon
> 9P2000.L share plane (ADR 0026), not virtio-fs, and the recipe layer chooses
> per role (workspace: shared when a path is supplied; harness: always guest
> scratch). **(1) the symlink refusal is now RESOLVED** (ADR 0027: a vendored
> `p9` creates symlinks under a target-containment policy, so `npm` installs
> into a shared workspace — §1 below; bun's `file:`-dep install left no usable
> `.bin` on the share on bun 1.3.14 (2026-07-21) and on 1.4.2 (PR #865's CI)
> for an undiagnosed reason and leaves one that runs through the share on bun
> 1.4.4 (PR #997), npm remains the supported path). **(2) the
> performance ceiling of
> 9p** stays open, for which Cloud Hypervisor remains the recorded virtio-fs
> revisit path (ADR 0023 alternatives), now behind a measured threshold rather
> than a capability gap.
> **Trigger:** (2) is a recipe-realistic workload crossing the §2 measured
> ABSOLUTE floor — an npm/build-class install over **120 s** on a share (tmpfs
> control under **15 s**), or a metadata-heavy op over **10 s** on a share at
> >20× native — after in-9p tuning is shown insufficient. Measured at
> byzantion/9.6 (2026-07-21): every 9p wall time was under 1.7 s and npm was
> 1.7× tmpfs, so NO trigger fires today (numbers first, per the VM-pooling
> precedent; the ratios are high on metadata-fast ops but the absolutes are
> not). (This doc stays Open on (2) alone; (1) is retained as the resolved
> record.)
> **Note:** Recorded at the byzantion/phase-8 kickoff, 2026-07-16. (Original
> Severity:) Feature gap, deliberate — v1 of the tier shipped RO-rootdisk +
> tmpfs only (ADR 0023 decision 6; the phase-8 PRD ledger 11).
> **byzantion/8.3 update:** role-based scratch is RESOLVED-for-scratch — a
> VM-floor recipe's `Workspace`/`Harness` role mounts realize as guest-local
> tmpfs (`MountRealization::GuestTmpfs`; 1 GiB/role, VM-ephemeral), so the
> seeded harnesses launch on the tier without host shares. What stayed open at
> 8.3 was exactly host-visible, persistent shares.
> **byzantion/9.5 update — RESOLVED-for-9p.** That remainder is now closed on
> Linux: writable `Bind`s are served in-daemon as 9P2000.L over per-VM mux
> listeners (byzantion/9.3), the guest mounts them from cmdline tokens
> (byzantion/9.4), and `recipe_launch` picks the realization per launch
> (byzantion/9.5) — so a seeded VM-floor recipe launched with `--workspace`
> gets a live host-writable `/workspace`. Read-only shares remain a typed
> refusal (the `p9` crate's server is rw-only; ADR 0026 decision 5), and the
> Windows tier's own share story is `docs/future/0037`, not this note.
## §1 — The symlink refusal → RESOLVED (ADR 0027)

**The problem (measured at byzantion/9.5).** Upstream `p9` answered `TSYMLINK`
with `EACCES` unconditionally — a one-line policy in crosvm's server
(`// symlinks are not allowed.`), not a protocol limit and not our Landlock
(which grants `from_all`, including `MAKE_SYM`). `mknod` was refused the same
way; `link` (hardlink), `rename_at`, `mkdir` and ordinary writes all work. The
maintained fork `jetstream_p9` carried identical code, so a dependency swap did
not escape it. The consequence, measured in
`live_fc_share_link_semantics_and_installers`: **npm and bun BOTH realize
`node_modules/.bin` entries as symlinks**, so a package install onto a share
died on the first bin link (bun the worse — it printed "Failed to install" and
still exited 0). The harness role sidestepped it by staying guest scratch
(byzantion/9.5); a project's own install in a SHARED WORKSPACE did not.

**The fix (ADR 0027).** A vendored `p9` (`third_party/p9`,
`p9-server-hardening.patch`, via `[patch.crates-io]` — the arcbox-vz precedent)
implements `TSYMLINK` behind a default-off `Config.allow_symlinks` knob (on for
the `fc_shares.rs` call site only), under QEMU-virtfs-style **`passthrough`
with a target-containment check**: absolute targets and relative targets that
lexically escape the share root refuse `EACCES`; an out-of-root parent fid
refuses `EACCES`; malformed link names refuse `EINVAL`; `mknod` stays refused.
npm's `.bin` links are relative and contained, so they pass — the same
characterization test (proven on Odin 2026-07-21) now asserts `npm install`
succeeding and its `.bin` executing through the share. bun's `.bin` link is
ALSO relative-contained, so the policy admits it too, yet bun's
`file:`-dependency install failed on the share for a bun-specific reason not
diagnosed here (measured 2026-07-21 on bun 1.3.14; the ABSENT pin held on
the 1.4.2 guest in PR #865's CI); npm is the supported installer and that failure was
recorded, not chased. On bun 1.4.4 bun reports the install complete and `-x`
finds the `.bin` on the share (CI run 44504943005, job 135497235716; the
control, where the ABSENT pin passed, is job 135254340056).
Since PR #997 the live test also runs that bin through the share, and it runs (control
20261222-045405Z-678957-000000; with its interpreter missing the test fails, run
20261222-045408Z-679155-000000). Why 1.4.4 differs is not diagnosed.
QEMU's `mapped`/`mapped-xattr` models were
rejected (they keep the host safe but make host-side tools see garbage,
defeating the point of sharing). The threat is a guest planting a link that
HOST-side tools later follow (grep, backup, editor); the containment check
closes that passive-read channel, and the per-thread landlock remains the sole
boundary for every operation the *server* performs. **Recorded residual:** the
check is creation-time and lexical, so a later `rename` of a link's parent can
re-point a contained `..`-target on host-side resolution (a rename-TOCTOU test
asserts the server still follows nothing out of root). Full decision + threat
model: ADR 0027.

**Alternatives that did NOT reach the user's project** (recorded so the choice
stays deliberate): baking symlinks into the base image covers only the harness
(`future/0015` §1 — already off the share since 9.5); a project's `.bin` links
are unknown at build time and live on the shared directory. An entrypoint-time
tmpfs over `<workspace>/node_modules` is feasible (PID 1 can mount) but
ecosystem-specific and makes installed deps host-invisible. The larger
structural alternative — shipping ALL npm-installed artifacts as pre-built
image/rootfs layers rather than installing live into a shared directory — would
remove the need for runtime symlink creation entirely, but requires a
per-project dependency-resolution-and-layer-build pipeline and a fundamentally
different workflow from the live shared workspace that is the phase headline;
deferred as too large for now, and it could retire `allow_symlinks` back to the
upstream refusal if such a pipeline ever lands. Routing around (the WSL/Crostini
"keep projects native" answer) was rejected because our guest is ephemeral and
the host directory IS the project — there is no native filesystem to retreat to.

## §2 — What is still deferred on speed

The 9p share plane is a correctness-complete but not performance-optimized
vehicle: every guest filesystem operation is a round trip
over a vsock-framed protocol served by a single-threaded-per-connection,
landlock-confined daemon thread. `cache=mmap` (the byzantion/9.4 verdict) keeps
mmap-exec working and absorbs some read traffic, but metadata-heavy workloads —
`npm install`, a large `git status`, a recursive build — are the shape most
likely to hurt.

**Measured at byzantion/9.6** (Odin, firecracker v1.16.1, guest node v24.16.0,
git 2.47.3; medians via the `date +%s%N` in-shell methodology of
`live_fc_workspace_bench_9p_tmpfs_native`, transcript
`results/transcripts/M9.6-bench.log`):

| workload | 9p share | guest tmpfs | host native | 9p / native |
|---|---|---|---|---|
| repo generation (2,000 files) | 1644 ms | 63 ms | 34 ms | 48.4× |
| `git status --porcelain` | 411 ms | 2 ms | 4 ms | 102.8× |
| 200-iteration edit loop | 974 ms | 78 ms | 73 ms | 13.3× |
| `npm install` (express, 67 pkgs, warm `--prefer-offline`) | 677 ms | 403 ms | (no host npm) | 1.7× vs tmpfs |

The ratios are brutal on metadata-fast operations (`git status` 102.8× native,
205.5× tmpfs) but **every measured 9p wall time is under 1.7 s**, and the
recipe-realistic `npm install` is only 1.7× its tmpfs control — so *ratio alone
is not the signal*: a 100× multiplier on a 4 ms operation is not pain. The one
workload inside the PRD's expected 5–20× band is the edit loop (13.3×); the
metadata ratios sit above it only because native is near-instant. The honest
conclusion is that 9p is usably fast for these workloads today, and the trigger
must be ABSOLUTE.

**The Cloud-Hypervisor recast trigger (measured, not vibes):** revisit CH/virtio-fs
when, AFTER option 1 (in-9p tuning) has been tried and shown insufficient, a
recipe-realistic workload crosses an absolute floor — an `npm install`/build-class
run exceeding **120 s** on a share while the same-guest tmpfs control stays under
**15 s** (today 0.68 s / 0.40 s), OR a metadata-heavy operation (`git status`,
recursive stat) on a real project exceeding **10 s** on the share with a >20×
native ratio (today 0.41 s at 102.8× — the ratio is met, the absolute is not, so
no trigger). Below those floors the recorded wall-times are the accepted cost of
the live host view (the WSL2 `/mnt/c` precedent); "9p feels slow" remains not a
trigger. The recorded options, in rough preference order:

1. **Tune within 9p first** — `msize`, cache mode, and per-share connection
   concurrency are all in our hands and cost no dependency change. The cheapest
   experiment, and the one that must be shown insufficient before any VMM swap.
2. **Cloud Hypervisor** — the same external-process orchestration shape (a
   near-drop-in behind the same backend structure), WITH virtio-fs. The ADR 0023
   "Alternatives" entry names it the revisit path; the `SandboxKind`/tier naming
   is deliberately vendor-neutral so a VMM swap is not a wire change. This is a
   whole-backend decision with its own security review, not a tuning knob.
3. **virtiofsd beside Firecracker** — upstream still has no support; re-check at
   trigger time rather than assuming the answer has not changed.
4. **Block-device or copy-in/out schemes** — no live host view, so they solve
   only narrow cases (RO reference data, artifact drop-off). Retained for
   completeness; the live writable view is exactly what 9.3–9.5 shipped.

The guest-side seam for any replacement is the cmdline-token mount path in
`agent-entrypoint/src/linux.rs`: `proxenos.mount9p.<i>` (9p, byzantion/9.4) beside
the older `proxenos.mount.<i>` (virtiofs-typed, used by the AVF backend). A VMM
swap changes which token the backend emits, not the guest contract.

**Cross-reference, 2026-10-18 (a harness HOME, not a workspace).** The
`future/0141` §Deferred NativeVm measurement (Firecracker half, odin, a release
`proxd`) measured a harness-HOME-shaped load on this share plane. The
metadata clause's numbers are met: a Node stat walk of an installed HOME
(~21k entries) took 40.2 s on the share against 0.06 s native (705×), and
every `pi` start took 13.6 s (45×). The install clause is not met: the
worst warm reinstall took 43 s, under 120 s. In-9p tuning has not been tried,
so the trigger has NOT fired. That arm is `owed/release-readiness/t4/01`, and
it starts from two measured facts: the server negotiates `msize` down to
65560, and `cache=mmap` caches no lookups. The byzantion/9.6 numbers above
came from a debug test build and a workspace-shaped load; the HOME numbers
are in 0141 and the transcripts under
`docs/prds/release-readiness/results/transcripts/NativeVm-HH-FC/`. This note
changes no status.
