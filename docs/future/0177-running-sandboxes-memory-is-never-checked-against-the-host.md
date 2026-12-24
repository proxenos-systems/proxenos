# future/0177 — Running sandboxes' memory is never checked against the host's

> **Status:** Open
> **Kind:** limitation
> **Blocking:** Not blocking. No daemon path checks the sum of the running
> sandboxes' `memory_bytes` against the host's memory, and no VM backend
> attaches a memory balloon. A VM guest that fills its page cache during a long
> build grows toward its whole allocation and keeps it until it exits, so
> several large sandboxes can together commit more memory than the host has.
> The app warns before its own launches that would go over host − reserve.
> The daemon still checks nothing, so the CLI and strategos are not covered.
> Read from the code; host memory pressure has not been measured.
> **First flagged:** the recipe editor's memory list (operator ruling on the
> host reserve, 2026-10-01).
> **Trigger:** the first measured host memory pressure in the hermes-daily
> S2–S4 runs, or two or more large sandboxes running at once.
> **Owner:** founder.

## What the code does

**No admission check.** A recipe's `limits` reach the backend unchanged:

- `HarnessRecipe::validate` checks no limit.
- Launch copies `recipe.limits` into the spec (`crates/proxenos-recipes/src/launch.rs`).
- Sandbox create refuses no resource limit: `InvalidLimits` has no producer.
  The guest kernel command-line ceiling refuses as `InvalidSpec`
  (`crates/proxenos-sandbox/src/backend/mod.rs`; corrected 2026-10-15 by
  release-readiness T7c, which found no `pids_max` refusal at its base).

The daemon reads no host memory total anywhere. Only the app does: the Pools
pane's `hw.memsize`, and the recipe editor's list.

**No balloon on any VM backend:**

- **AVF (macOS).** `config.setMemorySize(spec.memory_bytes)`
  (`crates/proxenos-avf/src/config.rs`), with no balloon device.
  `objc2-virtualization` generates
  `VZVirtioTraditionalMemoryBalloonDeviceConfiguration`, but `proxenos-avf`
  neither enables nor calls it.
- **Firecracker (Linux VM tier).** `create` issues five API PUTs:
  `/machine-config`, `/boot-source`, `/drives/rootfs`, `/vsock` and
  `/actions`. There is no `/balloon`. `fc_cgroup.rs` already records the
  consequence: "the balloonless VMM's RSS is effectively monotone and guest
  page cache (npm installs…) faults ~all guest RAM". That is why the per-VM
  `memory.max` is `memory_bytes + VMM_MEMORY_OVERHEAD_BYTES`.
- **Windows (HCS).** The compute-system document sets
  `Memory { SizeInMB, AllowOvercommit: true }`
  (`crates/proxenos-hcs/src/document.rs`), with no balloon or
  dynamic-memory setting. How much of a guest's memory overcommit gives back
  to the host has not been measured.

The Linux container tier is different. A sandbox's page cache is the host
kernel's, charged to its cgroup `memory.max` and reclaimable under pressure,
so a container does not hold memory the way a VM guest does. The sum across
sandboxes is still unchecked there too.

## What it costs

On this 128 GiB Mac the editor offers up to 96 GB per sandbox: host − reserve
is 116 GiB, and the largest step under that is 96. Two 48 GB sandboxes fit
that budget (96 ≤ 116). A third does not. The app warns before launching it,
but nothing refuses it.
Because the guests are balloonless, each one's resident memory rises toward
its full allocation over a long build, and none of it comes back before the
sandbox exits. Past the host's memory, macOS compresses and swaps. On Linux,
each VMM is held to its own `memory.max`, but the per-VM ceilings add up to
more than the host has. Neither outcome has been measured with proxd's
sandboxes.

## What it would take

1. **Admission at launch.** Refuse, or warn, typed, when the new sandbox's
   `memory_bytes` plus the running sandboxes' would exceed the host total less
   the reserve. The reserve is counted ONCE against the host, not per sandbox.
   - A refusal is a consequential event, so it needs an audit decision: a new
     reason on an existing kind or a new kind. Both sets are append-only, and
     the kind count is CI-checked.
   - The refusal also needs a wire code. `unavailable` fits ("the request is
     well-formed; the host lacks the room"), as for `ResourceUnavailable`.
2. **The reserve as a `<state_dir>/config.toml` key.** That file is the ONE
   sanctioned daemon-behaviour addition, and it holds launch defaults only
   (CLAUDE.md §Audit & identity; `docs/architecture/invariants.md`
   §Control-plane app + distribution). The app writes only an enumerated set
   of its keys. A reserve key widens that normative surface, so it needs a
   design ruling, not a quiet add. The natural default is the editor's steps:
   4 GiB on hosts up to 32 GiB, 8 GiB up to 64 GiB, 12 GiB above that.
3. **Optionally, a balloon.** It would let long-lived VMs give memory back:
   AVF's traditional balloon through `proxenos-avf` (a new call), or Firecracker's `/balloon`.
   This interacts with the Firecracker `memory.max` headroom reasoning above,
   and needs a guest-side driver check for each image.

## Swap: a sandbox's memory limit is its whole memory (2026-10-13)

Since release-readiness T7b, no container sandbox and no placed Firecracker
VMM swaps: `memory.swap.max` reads 0 on both (future/0181). For a container
it is set as one byte over the limit through libcgroups, which the kernel
keeps as zero pages. For the VMM proxd asks systemd for a limit of 0 (PR
#1055); a VMM that runs without a scope, with a warning, has none. Two
things follow, and they pull against each other:

- **A workload that used to fit by spilling into host swap now stops at its
  limit.** It is OOM-killed and recorded `MemoryLimitExceeded` instead of
  slowing down. On a zram host (Fedora's default) that also ends the quiet
  stretch compressed swap gave a sandbox.
- **No sandbox gets slow by leaning on swap**, and the sandbox's memory is
  never written to host storage. That is defense in depth against an
  untrusted sandbox writing anything outside itself, not secrecy from the
  host operator, who may inspect a sandbox at will.

This was the operator's correct-by-construction call (2026-10-13), with
both kinds of complaint named. Reopen it when either arrives:

- **Reports of `MemoryLimitExceeded` on workloads that used to fit**: the
  answer is first a larger `memory_bytes` (the editor's steps above), and
  only then a measured swap allowance — a new limits field, so a recipe
  and wire change that needs its own ruling.
- **Reports of swap-driven slowness**: none should come from a sandbox now;
  one that does points at host pressure from outside proxd, which item 1
  (admission) is the place for.

The AVF and HCS tiers are unchanged: their guests' RAM is the host VM
process's, under the host OS's own memory policy.

## Related

- The recipe editor's reserve (`memory_reserve` in
  `app/src-tauri/src/recipes.rs`) bounds ONE sandbox's size at host −
  reserve.
- The app's pre-launch check (`memory_budget_check`, same file) stands in
  until item 1 lands. Before a launch from the app's launch dialog, it sums
  the user's running sandboxes plus the recipe against host − reserve,
  counted once. Over that, it warns with the numbers and offers "Launch
  anyway"; it never refuses. Its view is the owner-scoped sandbox list, so
  another user's sandboxes on a multi-seat host, and a launch still in
  flight, are not counted. Launches from the CLI and strategos never reach
  it. The daemon still checks nothing; item 1 is that check, for every
  caller.
