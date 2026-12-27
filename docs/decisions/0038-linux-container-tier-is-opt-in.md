# ADR 0038 — The Linux container tier is opt-in

> **Status:** Superseded
> **Date:** 2026-10-19
> **Superseded-by:** ADR 0039
> **Amends:** [ADR 0008](0008-rootless-by-default.md) (the container tier stays rootless-first;
> it is no longer on by default) and [ADR 0023](0023-linux-microvm-firecracker-backend.md) (the
> micro-VM tier becomes the Linux default wherever Proxenos writes the request).
> **Related:** [`future/0237`](../future/0237-should-the-container-tier-be-opt-in-on-linux.md)
> (the question, resolved by release-readiness T7f);
> [`future/0278`](../future/0278-ship-an-apparmor-profile-granting-userns.md) (its scope narrows
> to opt-in users); `docs/architecture/invariants.md` §Sandboxing (the rootless bullet, the
> VM-floor bullet, the launch-defaults config bullet).

## Context

On Linux a sandbox runs on one of two tiers. The container tier (youki, rootless) shares the
host kernel: harness code that escapes seccomp, Landlock and the user namespace through a kernel
bug lands on the host as the daemon's uid. The Firecracker micro-VM tier puts a guest kernel and
the KVM boundary in between. Rootless operation (ADR 0008) shrinks what an escape yields; it does
not remove the shared kernel. T7d and T7e hardened the container tier, but that residual is
structural.

Until this decision the container tier was the Linux default in three places: a raw create that
names no tier or `Native`, the `recipe register` shape and its `--interactive` variant (pinned
`Native` since byzantion/8.3), and the app's "Require virtualized" switch when off. Every Linux
release user therefore reached the shared kernel without choosing it, although the release
AppImage ships the pinned `firecracker` binary and proxd embeds the guest. macOS and Windows have
no container tier: both kinds run the platform VM.

## Decision

1. **A key.** `[sandbox] allow_container` in `<state_dir>/config.toml`: a bool, absent ⇒
   `false`, file-only (no flag, no env, no app write surface), read once at start. It is parsed on
   every platform so one config serves every seat, and inert off Linux. It fits the launch-defaults
   config rule: a launch default, effective on restart, no RPC, no live reload.
2. **The gate is at the shared create door.** In the `Native` arm of
   `SandboxRegistryImpl::create`, on Linux, a daemon without the key refuses `TierUnavailable`
   (`unavailable` on the wire), naming the key, the config file and `--tier virtualized`. The
   capability checks run first (the registry is handed a `CapabilityCheckPass`), so an
   unauthorized caller still reads `permission_denied`. Only create is gated: exec, attach,
   destroy and list on an existing container row are untouched. The wire, the eight error codes,
   the audit kinds and `tier_of` do not change. It is never a silent upgrade to the VM tier.
3. **Proxenos requests the VM tier by default** wherever it writes the request: every recipe
   builder (the seeds and both `recipe register` shapes) sets `NativeVm`; the CLI's `--tier`
   defaults to `virtualized` and `sandbox create --kind` to `native-vm`; the app's new recipes
   start with "Require virtualized" on (a display default; the app gains no config write surface,
   Principle 17).
4. **A host without the VM tier, key off:** the existing no-VM refusal also names the opt-in. A
   read-only bind, which the Firecracker tier cannot serve, refuses there with the same pointer
   (or a read-write bind).
5. **Posture.** With the key off the startup posture line is one line saying the container tier
   is off and naming the opt-in (INFO; WARN when the daemon runs as root, which is unsupported
   whatever the tier); the container caveats move to `proxenos-doctor sandbox`, which prints the
   rule without reading `config.toml`.

## Consequences

- **Accepted cost (operator ruling, 2026-10-19):** on Linux's Firecracker tier the harness role is
  guest tmpfs, so an `--interactive` subscription login lasts one launch until harness images
  land. The key plus `--tier container` buys persistence back.
- **Accepted cost on Windows (operator ruling, 2026-10-20):** decision 3's defaults apply on every
  platform, and the key alone is inert off Linux. On Windows both kinds run the same HCS VM, but
  they realize the harness role differently: `NativeVm` as guest tmpfs, `Native` as the recipe's
  managed harness folder (`launch_realization`). So a new `--interactive` or app recipe there
  also logs in on each launch until harness images land; `--tier container` (no key needed)
  restores the managed folder. macOS realizes both kinds alike, so nothing changes there.

> **Since the harness image (release-readiness, 2026-10-20):** on Linux Firecracker and Windows
> HCS (both kinds) the harness role is the recipe's harness image, kept across launches, so the
> two accepted costs above end. On Windows `--tier container` no longer changes the harness form.

> **Amended (release-readiness t7/13): off Linux the container tier is refused.** macOS and Windows
> have no container backend, so a request that names the container kind is refused `unavailable`
> there, at the shared create door and, for a recipe, before anything is minted. The key in
> decision 1 changes nothing off Linux: it neither enables nor disables anything there. A request
> that names no kind gets the platform's own sandbox: the VM on macOS and Windows, the container
> tier with this ADR's gate on Linux. So on macOS and Windows a capability limited to the
> container tier no longer covers such a request, which is refused `permission_denied`. A stored
> container recipe is refused at launch until it is changed to virtualized in the app or registered
> again; a recipe stored without a kind before this change is stored as a container recipe and is
> refused the same way. Three statements above no longer hold: that on macOS and Windows both kinds
> run the platform VM (Context), that on Windows `--tier container` is accepted and restores the
> managed folder, and that macOS realizes both kinds alike.

- **Who needs the key:** KVM-less hosts (VPSes without nested virtualization, VT-x off, a user
  outside the `kvm` group, WSL2), read-only binds, login persistence, and stored container-tier
  rows from earlier releases, which refuse at launch until the key is set or the row is
  re-registered as virtualized.
- **Rollback hazard:** under `deny_unknown_fields` an older proxd refuses to start on a file that
  contains the key. Remove it before downgrading.
- **Relaxing later is the cheap direction:** flipping the default to `true` is a one-line change
  that breaks nobody; tightening after release would break every user's recipes on upgrade.

## Alternatives considered

- **Defaults only, no key:** stored rows, the app's switch-off and any client naming no tier
  would still reach the shared kernel silently, so it is not opt-in.
- **The capability attenuation axis** (`SandboxLifecycle.allowed_tiers`): it authorizes
  (`permission_denied` plus a `capability.denied` row) but cannot route a default, and making the
  owner template config-dependent would edit an append-only template. It stays complementary.
- **A CI-only cargo feature:** removes a backend from released bytes and leaves KVM-less users
  nothing.
- **A new wire value** for the container request: a permanent append-only tag, and the key is
  still wanted.
- **Silently upgrading `Native` to the VM:** rewrites an explicit choice, and surfaces read-only
  binds and lost login persistence as stranger errors.
- **An enum key** (`off | on | when_no_kvm`): room for a narrower relaxation without a second
  key; the bool is smaller now (operator ruling).
