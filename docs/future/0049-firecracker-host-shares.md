# future/0049 — Host shares under the Firecracker micro-VM tier: the 9p performance ceiling

> **Status:** Open
> **Kind:** deferred-feature
> **Blocking:** Not blocking. Writable host-visible mounts under the micro-VM
> tier are **RESOLVED as of byzantion/9.3–9.5** — they ride an in-daemon
> 9P2000.L share plane (ADR 0026), not virtio-fs, and the recipe layer chooses
> per role (workspace: shared when a path is supplied; harness: always guest
> scratch). TWO things stay open: **(1) the 9p server refuses symlinks**, so a
> package install targeting a share fails — the harness role sidesteps it by
> staying scratch, but a project's own `npm install` in a SHARED WORKSPACE hits
> it; **(2) the performance ceiling of 9p**, for which Cloud Hypervisor remains
> the recorded virtio-fs revisit path (ADR 0023 alternatives), now behind a
> measured threshold rather than a capability gap.
> **Trigger:** (1) is live now — any operator sharing a workspace and running a
> package manager in it. (2) is the byzantion/9.6 benchmark exceeding its
> recorded threshold on real harness workloads — numbers first, per the
> VM-pooling precedent; the threshold is written into this note at 9.6, and
> until then "9p feels slow" is not a trigger.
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

## §1 — The symlink refusal (measured at byzantion/9.5)

The `p9` crate answers `TSYMLINK` with `EACCES` unconditionally — a one-line
policy in crosvm's server (`// symlinks are not allowed.`), not a protocol
limit and not our Landlock (which grants `from_all`, including `MAKE_SYM`).
`mknod` is refused the same way; `link` (hardlink), `rename_at`, `mkdir` and
ordinary writes all work. The maintained fork `jetstream_p9` carries the
identical code, so a dependency swap does not escape it.

The consequence, measured in `live_fc_share_link_semantics_and_installers`:
**npm and bun BOTH realize `node_modules/.bin` entries as symlinks**, so a
package install onto a share fails. Bun is the worse of the two — it prints
"Failed to install" and still exits 0, so a bun-based `setup_command` would
appear to succeed while leaving a broken sandbox. The harness role sidesteps
this by staying guest scratch (byzantion/9.5); what remains exposed is a
project's own install inside a SHARED WORKSPACE.

Measured and rejected as answers: `--no-bin-links` lets the install through but
leaves a `node_modules` nothing can execute out of (`npm run <script>` → 127),
and because the directory is shared, that override follows the operator back
onto the host. Shadowing `node_modules` with a guest tmpfs is not available at
runtime (an exec'd guest process cannot mount). Image layering removes the
harness install entirely but has no bearing on the user's project.

The recorded shape of a real fix is a patched `p9` implementing `TSYMLINK`,
with QEMU's virtfs **security models** as prior art — QEMU met this exact
"guest plants a link the host follows" concern and answered it with a
`passthrough` / `mapped` / `mapped-xattr` choice rather than a blanket refusal.
Note `mapped` does not serve us: storing symlinks as regular-files-plus-metadata
keeps the host safe but makes host-side tools see garbage, which defeats the
point of sharing. Precedent for routing around instead: WSL (`/mnt/c` symlinks
fail; the standing guidance is to keep projects in the Linux filesystem) and
Crostini (which uses this very server). Neither fixed it — but both had a
native filesystem to retreat to, and our guest is ephemeral, so we do not.

## §2 — What is still deferred on speed

The 9p share plane is a correctness-complete but not performance-optimized
vehicle: every guest filesystem operation is a round trip
over a vsock-framed protocol served by a single-threaded-per-connection,
landlock-confined daemon thread. `cache=mmap` (the byzantion/9.4 verdict) keeps
mmap-exec working and absorbs some read traffic, but metadata-heavy workloads —
`npm install`, a large `git status`, a recursive build — are the shape most
likely to hurt.

When the byzantion/9.6 benchmark says the ceiling is real, the recorded options,
in rough preference order:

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
