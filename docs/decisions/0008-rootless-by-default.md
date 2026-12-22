# ADR 0008 — Rootless-first native-Linux backend (root as explicit fallback)

> **Status:** Accepted
> **Date:** 2026-06-03
> **Note:** [ADR 0038](0038-linux-container-tier-is-opt-in.md) (Proposed, 2026-10-19,
> release-readiness T7f) makes this container tier opt-in on Linux: off unless
> `[sandbox] allow_container = true` in `<state_dir>/config.toml`.
> **Related:** [ADR 0007](0007-sandbox-session-authority-hardening.md) (sandbox containment), [Amendment 06](../architecture/amendments/06-platform-with-sandboxed-harnesses.md) (sandboxed harnesses), [principles.md](../architecture/principles.md) (Principle 7 containment, least privilege), [architecture/invariants.md](../architecture/invariants.md) (rootless cgroup / rootfs-RO rules), [docs/future/0005](../future/0005-rootless-linux-cgroups.md) (rootless cgroups, Resolved). Follows the 4.9 rootless bring-up (commit landing the live `native_linux` suite).

## Context

Foundation milestone 4.9 made the native-Linux backend run **fully rootless**:
a daemon started as a non-root user creates sandboxes with no privileged
operation. User namespaces, seccomp, landlock, in-userns mounts, the credential
keyring (session bus), and the egress proxy are all unprivileged; cgroups — the
last blocker — now go through youki's systemd cgroup manager over the per-user
session bus (docs/future/0005). The backend already auto-selects its mode from
`host_uid`: non-root → rootless, root → cgroupfs/mount-RO. So *both modes work
today and select automatically*; the open question is which one Proxenos
**recommends and ships as the default**, and how degraded hosts are handled.

The framing left after 4.9 was deliberately neutral ("posture under review"),
because making rootless the default is a security-posture decision, not a flag
flip. The trade is real and worth stating plainly:

- **For rootless (smaller blast radius).** A compromised or escaped *rootful*
  daemon yields **root**; a rootless one yields the daemon's unprivileged uid.
  Proxenos already maps container-uid-0 → daemon-uid, so a sandbox escape lands
  on that unprivileged user either way — but the *daemon itself* running
  unprivileged shrinks the host blast radius to match. For a least-privilege
  substrate, that is the posture that matches the thesis we apply to the
  sandboxes themselves. The daemon remains the audited TCB and legitimately holds
  the authority needed to *provide* isolation (like any runtime/hypervisor);
  rootless is defence-in-depth on that TCB, not a claim that the daemon needs no
  privilege.
- **Against rootless (weaker headline rootfs-RO + a systemd dependency).** A root
  daemon mounts the rootfs read-only at the kernel-VFS layer (`MS_RDONLY`) AND
  layers landlock on top. A rootless daemon cannot mount-RO the rootfs (youki
  0.6.0's root remount drops kernel-locked flags and EPERMs in a user namespace —
  invariants.md, rootless RO), so its rootfs-RO is the **landlock** primitive
  alone, which is **landlock-ABI-dependent**: full parity with mount-RO needs
  `AccessFs::Truncate` (ABI 3 / kernel ≥ 6.2). Below 6.2 a `truncate()` on a
  "read-only" rootfs file is not denied. Separately, rootless cgroups need
  `systemd --user` + a reachable session bus, which not every host has.

## Decision

**Rootless is the default posture; root is the explicit, auto-detected fallback.**

1. **Default = rootless.** The shipped deployment (systemd unit, packaging,
   docs) runs `proxd` as a dedicated **non-root** user. This is the recommended
   and documented production posture.
2. **Root is the fallback, not a second-class path.** A daemon started as root
   continues to use cgroupfs + mount-RO. Root is the right choice for hosts that
   lack `systemd --user` or run a kernel below the landlock-ABI floor — and it
   stays first-class (same test coverage, same invariants) precisely so it is a
   trustworthy fallback. Mode selection remains automatic from `host_uid`.
3. **Degraded hosts warn or require acknowledgement — they do not silently
   downgrade.** When the active mode carries a caveat, the daemon at startup AND
   `proxenos-doctor` must loudly report the active mode and the resulting
   guarantee:
   - **Rootless on kernel 5.19–6.1** (landlock present but no `Truncate`): run,
     but report the rootfs-RO **truncate residual** explicitly.
   - **Rootless with no landlock or no systemd-user/session-bus**: do not run
     unconfined. Fall back to root, or require an explicit operator
     acknowledgement to proceed — never a silent degrade.
   The exact mechanism (warn-and-continue vs require-`--i-understand` ack vs
   auto-fallback) per scenario is settled during the pre-release step below.
4. **Min-kernel is NOT hard-mandated.** We do not refuse rootless below 6.2;
   we surface the residual. A hard floor, if any, is a pre-release decision
   informed by the near-term deployment surface.

Rationale for the shipped-default *value* (founder's call): the near-term target
is modern systemd hosts, where rootless is strictly the better posture. Building
root as a genuine auto-fallback means the systemd/old-kernel constraints become
"that host runs the root fallback" rather than blockers — so they argue for
*building the fallback well*, not for shipping root-default.

*As built (release-readiness T7d, 2026-10-15).*
- **Decision 1:** the shipped units run `proxd` as the logged-in user
  (`systemd --user`), not a dedicated account: the IPC listener admits only the
  daemon's uid, and harness homes are owner-checked against its euid.
- **Decision 2:** root is descoped for this release. A root `proxd` serves root
  clients only, and the one root create on record failed (`future/0248`). It is
  reported unsupported at startup and in the doctor, with `future/0248` +
  `future/0276` as the way back.
- **Decision 3:** as built: one posture line per start; `proxenos-doctor
  sandbox`; typed `unavailable` refusals for no cgroup v2,
  `max_user_namespaces=0` or no `pidfd_open` (either mode), and for no
  Landlock, systemd not
  booted, no session bus, no `busctl` or `unprivileged_userns_clone=0`
  (rootless). The Ubuntu AppArmor restriction WARNs and labels a late failure
  "likely cause" (`future/0278`, `future/0279`). Superseded in part by
  release-readiness T7h, 2026-10-21: the relabel holds unless proxd's label is
  exactly `proxd (unconfined)`, and the hint names the shipped profile, a
  user's own `proxd` profile and the sysctl.
- **Decision 4:** unchanged (no kernel floor).

*As built (release-readiness T7e, 2026-10-18).* The rootless rootfs is a
read-only mount too (`oci_spec::rootfs_ro_mount`, future/0277); the "Against
rootless" weaker-headline-RO argument no longer holds.

## What this change includes vs. defers

**This ADR (now):** records the decision; flips the invariants/CLAUDE.md framing
from "under review" to "rootless-default, root-fallback"; keeps the rootless RO
and cgroup invariants from 4.9.

**Deferred to a pre-release release-engineering step** (see
[release-engineering-followups.md](../release-engineering-followups.md)) — the
founder's "work through the scenarios and ensure coverage for a root mode":

- The daemon-startup + `proxenos-doctor` **mode/guarantee reporting** and the
  per-scenario warn/ack/fallback behaviour of decision #3.
- A **privilege audit** confirming nothing in the shipped deployment shape needs
  root beyond the optional mount-RO layer (believed true; verify explicitly).
- **Coverage for the root mode** on a privileged lane (root's create→exec→destroy
  + mount-RO is currently exercised only by the same `native_linux` suite run
  rootless on the devbox; root-specific behaviour — absolute cgroupfs path,
  `MS_RDONLY` rootfs — needs its own privileged CI run before release).
- The **packaging/systemd-unit** change that actually makes non-root the shipped
  default, plus deployment docs for the root fallback.

Until that step lands, the code already does the right *runtime* thing
(auto-detect + the 4.9 fail-closed landlock); what's deferred is the operator-
facing reporting, the explicit root-mode coverage, and the packaging default.

## Consequences

- The documented **baseline rootfs-RO primitive becomes landlock** (ABI-dependent)
  rather than kernel-VFS mount-RO; the threat model trades a stronger headline RO
  primitive for a smaller daemon blast radius. Stated, not implied.
- Isolation guarantees can vary by host, so they **must be observable** (decision
  #3's reporting) — "what is my rootfs-RO guarantee?" cannot answer "depends".
- The daemon's own trust domain (sandboxes, brokered credentials, audit) is
  **unchanged** between modes; only the host-level blast radius and the rootfs-RO
  primitive differ.
- Root remains fully supported and is the correct, supported choice for
  non-systemd / old-kernel hosts — not a deprecated path.
