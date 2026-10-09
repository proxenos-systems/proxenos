# future/0181 — A container sandbox's memory limit does not cap swap

> **Status:** Open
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
