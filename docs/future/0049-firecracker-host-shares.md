# future/0049 — Host-visible mounts under the Firecracker micro-VM tier

> **Status:** Open
> **Kind:** deferred-feature
> **Blocking:** Not blocking; the byzantion/phase-8 v1 micro-VM tier is
> RO-rootdisk + tmpfs — Firecracker has no virtio-fs, so host-visible `Bind`
> mounts are structurally absent (Bind recipes stay youki-tier; Bind ×
> VM-floor is a typed refusal). Trigger: a recipe needing host binds AND a
> micro-VM floor; Cloud Hypervisor is the recorded revisit path (ADR 0023
> alternatives).
> **Note:** Recorded at the byzantion/phase-8 kickoff, 2026-07-16. (Original
> Severity:) Feature gap, deliberate — v1 of the tier ships RO-rootdisk +
> tmpfs only (ADR 0023 decision 6; the phase-8 PRD ledger 11).
> **Trigger:** a recipe that needs host-visible `Bind` mounts AND a
> micro-VM floor — today the two are disjoint by construction (Bind recipes,
> e.g. the interactive `claude-code-subscription` config-dir mount pattern,
> stay on the youki tier; Bind × VM-floor is a typed refusal at
> `recipe_launch` and at create).
> **byzantion/8.3 update:** role-based scratch is RESOLVED-for-scratch — a
> VM-floor recipe's `Workspace`/`Harness` role mounts realize as guest-local
> tmpfs (`MountRealization::GuestTmpfs`; 1 GiB/role, VM-ephemeral), so the
> seeded harnesses launch on the tier without host shares. What stays OPEN
> here is exactly **host-visible, persistent** shares: a supplied host path
> for a VM-floor role is a typed `bad_request` naming this note, and
> Bind-pattern recipes (the interactive/subscription runbook) stay
> container-tier. The trigger and options below stand unchanged.

Firecracker deliberately has no virtio-fs, so the micro-VM tier cannot offer
the live host shares the AVF backend maps `Mount::Bind` to
(`docs/future/0037` records the adjacent Windows-guest trade-offs). When the
trigger fires, the recorded options, in rough preference order:

1. **Cloud Hypervisor** — same external-process orchestration shape (a
   near-drop-in behind the same backend structure), WITH virtio-fs. The
   ADR 0023 "Alternatives" entry names it the revisit path; the
   `SandboxKind`/tier naming is deliberately vendor-neutral so a VMM swap is
   not a wire change.
2. **virtiofsd beside Firecracker** — upstream has no support; not a real
   option today, re-check at trigger time.
3. **Block-device or copy-in/out schemes** — no live host view; solves only
   narrow cases (RO reference data); writable-with-writeback is the hard
   case that made v1 defer.

Whatever the mechanism, the `mount.N` cmdline-token path
(`agent-entrypoint/src/linux.rs` — virtiofs-typed) is the guest-side seam.
