# future/0181 — A container sandbox's memory limit does not cap swap

> **Status:** Resolved
> **Kind:** hardening
> **Blocking:** **Track linux-parity (T7)** of the release-readiness PRD
> (docs/prds/release-readiness/README.md, hoisted 2026-10-06). The container
> tier sets `memory.max` from the spec's memory limit
> (`oci_spec::build_resources`) and nothing else: the OCI spec carries no
> `memory.swap`, so the sandbox's cgroup keeps the default `memory.swap.max`
> (`max`). On a host with swap, a sandbox can push its anonymous and tmpfs pages
> out past its memory limit, onto host swap that every other sandbox and the
> host share; the limit bounds the sandbox's RAM, not its total memory. The
> Firecracker tier already pins the VMM's slice at `memory.swap.max=0`. #459's
> review (lens 1) found it beside the container `/tmp` tmpfs: tmpfs pages are
> charged to the cgroup and survive an OOM kill until destroy, and #459 caps
> `/tmp` at half the limit, but the swap half is older and was left out of that
> PR.
> **Trigger:** a seat that runs sandboxes on a host with swap configured, the
> next change to `build_resources`, or a measured case of a sandbox swapping.
> **Related:** `crates/proxenos-sandbox/src/backend/oci_spec.rs`
> (`build_resources`, the `/tmp` tmpfs in `build_mounts`),
> `crates/proxenos-sandbox/src/backend/fc_cgroup.rs` (the slice's
> `memory.swap.max`), `.claude/hermes-daily/review-459-linux-findings.md`
> (lens 1, LOW).
> **Resolved:** release-readiness/T7b (2026-10-13) — `memory.swap.max` reads 0 on container
> sandboxes and on the Firecracker VMM's cgroup; OCI `swap = limit + 1`, because libcgroups
> ignores `swap == limit`. See the close at the end.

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

Also shipped (operator ruling, the same day): the Firecracker VMM's cgroup.
This note's "the Firecracker tier already pins the VMM's slice at
`memory.swap.max=0`" was true only of a test; production set no swap.
`fc_cgroup::place_vmm_with_add_task` now sets `swap = ceiling + 1` beside the
memory ceiling.

Framing (operator, 2026-10-13): defense in depth, so the untrusted sandbox
writes nothing outside itself, its memory included; not secrecy from the host
operator. The trade-off between an OOM at the limit and a slow spill into
swap is tracked in future/0177 ("Swap").

Pinned by the `build_spec` unit assertion and the live arms (the container's
and the FC VMM's `memory.swap.max` read 0, rootless on odin); each proved to
discriminate by splicing its line out (reads `max`). The rootless-delegation
check this note asked for: the user-owned scope accepts it, and the FC arm
passed as root too. Deviation: the container arm could not run as root on
odin (container create fails at youki's exec stage with or without this
change, future/0248), so root-mode A1 stays assumed.
