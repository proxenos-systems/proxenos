# future/0181 — A container sandbox's memory limit does not cap swap

> **Status:** Resolved
> **Kind:** hardening
> **Blocking:** Nothing: resolved in release-readiness T7b (track linux-parity,
> T7). Where the host accounts swap per cgroup, a container sandbox's cgroup
> and the Firecracker VMM's both read `memory.swap.max` 0, so a sandbox's
> memory limit is its whole memory (elsewhere RAM only, warned at startup). As
> filed (2026-10-06), the container tier set `memory.max` only, so a sandbox
> could spill past its limit onto host swap; the note's claim that the
> Firecracker slice already pinned swap was true only of a test.
> **Trigger:** a seat that runs sandboxes on a host with swap configured, the
> next change to `build_resources`, or a measured case of a sandbox swapping.
> **Related:** `crates/proxenos-sandbox/src/backend/oci_spec.rs`
> (`build_resources`, the `/tmp` tmpfs in `build_mounts`),
> `crates/proxenos-sandbox/src/backend/fc_cgroup.rs` (the slice's
> `memory.swap.max`), `.claude/hermes-daily/review-459-linux-findings.md`
> (lens 1, LOW).
> **Resolved:** release-readiness/T7b (2026-10-13) — where the host accounts swap per cgroup,
> `memory.swap.max` reads 0 on container sandboxes and on the Firecracker VMM's cgroup (elsewhere
> RAM only, warned at startup); OCI `swap = limit + 1`, because libcgroups ignores
> `swap == limit`. See the close at the end.

## What the fix looks like

- Set the OCI `linux.resources.memory.swap` so the cgroup v2 swap ceiling is
  zero (or a stated, measured allowance). In OCI terms `swap` is memory plus
  swap, so `swap == limit` means no swap; libcontainer translates that to
  `memory.swap.max = 0` on cgroup v2.
- Check the rootless path: a systemd-delegated user slice must allow the
  write (the memory controller is delegated there already, or `memory.max`
  would not apply).
- A live test reads `memory.swap.max` from inside or beside a container
  sandbox, as the Firecracker lane reads its slice.

## Close (release-readiness T7b, 2026-10-13)

Shipped, with a different spelling than sketched. The sketch's `swap == limit`
is a no-op in libcgroups 0.6.0 on both drivers: the cgroupfs path computes a 0
delta and skips the write (`libcgroups-0.6.0/src/v2/memory.rs:101-103`), the
systemd path sets no `MemorySwapMax` (`systemd/memory.rs:105-106`). So
`oci_spec::build_resources` sets `swap = limit + 1`: written as `1` or
`MemorySwapMax=1`, which the kernel keeps in whole pages, so it reads 0.
Writing `memory.swap.max=0` beside the container instead was measured and
rejected: systemd reset it to `max` on `daemon-reload` (odin, 2026-10-13).

Since the move to 0.7.0 (2026-12-23, `owed/release-readiness/t7/03`; read in its
source): the systemd path now writes 0 for `swap == limit`, while the cgroupfs
path still skips it. `limit + 1` serves both and stays.

Also shipped (operator ruling, the same day): the Firecracker VMM's cgroup.
This note's "the Firecracker tier already pins the VMM's slice at
`memory.swap.max=0`" was true only of a test; production set no swap.
`fc_cgroup::place_vmm_with_add_task` now sets `swap = ceiling + 1` beside the
memory ceiling.

Since 2026-12-23 (PR #1055) the VMM's scope no longer comes through libcgroups,
and that function is gone. Where the host accounts swap per cgroup, proxd asks
systemd for a swap limit of 0 with the scope, and refuses the create when
`memory.swap.max` is not 0 within 5 s. A VMM without a scope has no swap
limit: when proxd runs as root, which is unsupported, or when the placement fails
before systemd is asked and the create goes on with a warning. Containers keep
`limit + 1`.

Hosts without per-cgroup swap accounting (#625's review, a MAJOR, ruled
option (a) by the operator): on a kernel booted with `swapaccount=0` or
`cgroup.memory=noswap`, or built without swap, no cgroup has
`memory.swap.max`, and libcgroups opens it without creating it
(`libcgroups-0.6.0/src/common.rs:229-233`), so the unconditional setting would
have failed every root-mode container create and FC placement (both use the
cgroupfs driver). proxd now probes once (`host_has_cgroup_swap_accounting`: a
memory-enabled first-level cgroup with `memory.swap.max`; no evidence means
yes) and sets the swap ceiling only where it exists. On such a host this
note's claim cannot hold: the kernel accounts no swap per cgroup, so a
sandbox's memory limit caps RAM only, and proxd says so in one WARN at startup.
Whether systemd (the rootless driver) tolerates a `MemorySwapMax` it cannot
write there is assumed, not verified; the probe skips it there too.

Framing (operator, 2026-10-13): defense in depth, so the untrusted sandbox
writes nothing outside itself, its memory included; not secrecy from the host
operator. The trade-off between an OOM at the limit and a slow spill into
swap is tracked in future/0177 ("Swap").

Pinned by the unit tests `the_swap_ceiling_follows_the_hosts_swap_accounting` and
`the_swap_accounting_probe_reads_a_memory_enabled_cgroup`, and the live arms (the container's
and the FC VMM's `memory.swap.max` read 0, rootless on odin); each proved to
discriminate by splicing its line out (reads `max`). The rootless-delegation
check this note asked for: the user-owned scope accepts it, and the FC arm
passed as root too. Deviation: the container arm could not run as root on
odin (container create fails at youki's exec stage with or without this
change, future/0248), so root-mode A1 stays assumed.
