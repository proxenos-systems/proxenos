# future/0278 — Ship an AppArmor profile for proxd that grants `userns`

> **Status:** Resolved
> **Kind:** deferred-feature
> **Resolved:** release-readiness/T7h (2026-10-21) — the AppImage ships an AppArmor
> profile granting proxd `userns`; the app writes it filled in for the installing
> user's stable proxd, and the user loads it with two sudo lines; the hint and the
> startup caveat narrow to the exact shipped label. Measured on Ubuntu 26.04.1.
> **Blocking:** **Gate RELEASE** of the release-readiness PRD (Appendix B, so
> REL-9 covers it). On Ubuntu 24.04+ (`kernel.apparmor_restrict_unprivileged_userns=1`
> by default) an unprofiled proxd cannot create the user namespace every
> rootless container sandbox needs, so the Linux package does not run its own
> default posture there. Filed from release-readiness T7d on the operator's
> ruling of 2026-10-15 (paraphrased: file the AppArmor profile as a release
> item).
> **Trigger:** an Ubuntu 24.04 cloud-image VM on odin (KVM) to measure it on;
> the Linux packaging work for the first tagged release.
> **Owner:** founder

**2026-12-27 ([ADR 0039](../decisions/0039-every-sandbox-is-a-virtual-machine.md)):** the profile is gone
with the Linux container, the only thing that needed it. The AppImage carries none, and the app
writes none. A copy that an earlier app wrote to `<state_dir>/apparmor/proxd` stays there as a file
that nothing reads.

## Scope after T7f (2026-10-19)

Release-readiness T7f ([ADR 0038](../decisions/0038-linux-container-tier-is-opt-in.md))
made the container tier opt-in on Linux, so the "default posture" above no longer
includes it: a default Ubuntu 24.04 install with KVM runs every sandbox on the
Firecracker tier, and this profile now serves only hosts that set
`[sandbox] allow_container`. The operator ruled the same day that it stays Gate
RELEASE, to be revisited once the inference that the Firecracker tier creates no
user namespace (so the restriction never blocks it) is measured. Until then the
startup posture line no longer WARNs about the sysctl on a container-off daemon;
`proxenos-doctor sandbox` still reports it.

## What it is

An AppArmor profile, shipped in the Linux package and attached to the
installed `proxd` path, that grants `userns`. This is the pattern Ubuntu
documents for browsers and container runtimes under the 24.04 restriction.
With it loaded, a rootless create on Ubuntu 24.04+ runs like any other host.

## What T7d ships meanwhile

- The posture WARNs at startup on a host with the sysctl set to 1, and
  `proxenos-doctor sandbox` prints the same WARN with both fixes (a profile
  granting `userns`, or the sysctl set to 0). See `backend/host_posture.rs`,
  `Residual::UsernsPresumedRestricted`.
- A create on such a host is NOT refused up front: the sysctl cannot show
  whether a profile already lifts it. If the create then fails inside
  libcontainer, the client gets `unavailable` with a hedged "likely cause:
  AppArmor's unprivileged-userns restriction…" and both fixes
  (`host_posture::apparmor_likely_cause`, option B, operator 2026-10-15). The
  full libcontainer error goes to proxd's log, and where the swap-accounting
  presumption fired too, its note is appended, so both likely causes are named. The decisive probe that would replace the
  label is `docs/future/0279`.

## When this ships, narrow the hint in the same change

The profile lifts the restriction for proxd, but the sysctl stays at 1 (it is
Ubuntu's default). If the hint is left as it is, every create failure on a
packaged Ubuntu install, whatever its cause, still reads "likely cause:
AppArmor…" and points at the wrong fix (`host_posture::apparmor_likely_cause`,
used in `native_linux.rs` `create`). Narrow it in the same change: label only
while proxd runs unconfined, i.e. its own label in `/proc/self/attr/current`
reads `unconfined`, not the shipped profile's name. Or retire the hint where
the profile is loaded. Check that the attr path is the right one for the target
kernel (`/proc/self/attr/apparmor/current` on newer LSM stacking).

## Not known

- Unmeasured on any fleet host: no fleet host runs Ubuntu 24.04, and odin
  (Bazzite) has neither userns sysctl.
- Ubuntu's documented behaviour, as understood here and unverified: under the
  restriction, `unshare(CLONE_NEWUSER)` succeeds but the namespace is confined
  to a profile that denies capabilities. So a check of the fix must exercise a
  capability inside the namespace (a tmpfs mount, say), not just `unshare`.
- How the AppImage vehicle installs and attaches a profile. AppArmor profiles
  attach by path, and the app runs `proxd` from `<state_dir>/bin/proxd` (the
  stable copy, `linux-packaging.md`), so the profile's path, and who loads it
  (it needs root once), is a packaging decision.

## Resolution (release-readiness T7h, 2026-10-21)

The close text, with what shipped, the deviations, the pins and the
measurements, is the T7h block in `docs/prds/release-readiness/README.md`
(record `results/T7h.jsonl`). `docs/future/0279` stays Open.
