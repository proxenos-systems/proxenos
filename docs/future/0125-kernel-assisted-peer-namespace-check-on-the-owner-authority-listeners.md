# future/0125 — a kernel-assisted peer-NAMESPACE check on the owner-authority listeners

> **Status:** Resolved
> **Resolved:** release-readiness/T7 (2026-12-27) — by removal, not by a fix: the Linux container
> is gone ([ADR 0039](../decisions/0039-every-sandbox-is-a-virtual-machine.md)), the one kind of
> sandbox that shared the host's kernel. On Firecracker and macOS a guest was measured
> (2026-12-26) not to reach a host's socket through a shared folder. The text below is as it was
> filed.
> **Kind:** hardening
> **Blocking:** Not blocking. The class it would close is closed today by
> LOCATION (gortyn/4.4): the host agent door lives beside the IPC socket, in
> the daemon's runtime directory. While the door is configured, startup refuses
> a runtime directory lexically at or under the state dir; an alias of either
> directory is not seen. N12 warns on any bind that covers that directory. This is
> the defence-in-depth layer behind an operator who binds the runtime directory anyway.
> **First flagged:** gortyn/4.4 S5d, 2026-09-20 — the socket-location decision's
> option (f), costed and deferred with triggers.
> **Owner:** founder

## What

The IPC listener and the host agent door both admit a peer on **uid equality**
(`SO_PEERCRED` / `LOCAL_PEERCRED`). On the Linux container tier that cannot
tell the operator from a sandbox: the user namespace and its id mapping are
unconditional (`oci_spec.rs`), so container-root IS the daemon's uid, and a
socket inode seen through a bind mount is the host's live listener. Measured
2026-09-20 (the 4.4 block's M1 line): a sandbox with a READ-ONLY state-dir bind
was admitted by the door at its old location and answered under the owner's
pair.

4.4 closed that by moving the door, not by looking harder at the peer — the
peer genuinely presents this uid, and classifying it at accept from userland
evidence (pid, cgroup path, `/proc`) is the detect-and-reject shape ADR 0007 D1
rejected by name: a seam that races, and a branch that can be forgotten.

The kernel can answer the question without that seam. `SO_PEERPIDFD` (Linux
6.5) hands the listener a pidfd for the peer taken AT CONNECT, and pidfs'
`PIDFD_GET_USER_NAMESPACE` ioctl (Linux 6.11) returns that process's user
namespace — comparable, by inode, with the daemon's own. A peer in a different
user namespace is not the operator's shell, whatever uid it maps to.

## Why it is not done now

- **Linux ≥ 6.11 only.** No macOS analogue exists (and macOS has no
  shared-kernel tier, so no need). Older kernels would have to fall back to
  today's behaviour, so it can only ever be an additional refusal, never the
  boundary.
- **Door-only would be theatre.** Since 4.4 the door is the IPC socket's
  sibling: anything that reaches the door's directory reaches the IPC socket
  too, which carries the OWNER's whole authority, arming the door included. The
  check belongs on the IPC listener FIRST, and then the door inherits it.
- It is a new `unsafe` ioctl in `proxenos-ipc` and a new fail-closed branch on
  the daemon's front door: a security review of its own, not a rider on a
  location fix.
- It is a HYPOTHESIS. Nothing here has been executed: whether `SO_PEERPIDFD`
  survives the rootless youki path, what a pidfd for an already-exited peer
  returns, and how a legitimately namespaced host client (a Flatpak'd terminal,
  `unshare -U` tooling, a devcontainer) should be treated are all open.

## Triggers — re-open when any of these is true

1. An operator workflow needs a sandbox to hold a bind that covers the daemon's
   runtime directory (today: N12 WARNs and the operator owns the consequence).
2. A second shared-kernel tier appears (today only the youki container tier
   shares the host kernel; ADR 0023 §4 keeps it first-class).
3. The IPC listener gains any other reason to classify its peer (the
   `docs/future/0020` liveness probe does not count — it probes the listener,
   not the peer).
4. The fleet's minimum supported kernel reaches 6.11, which removes the
   fall-back arm and with it most of the design cost.

## Shape when it lands

One function in `proxenos-ipc` beside `read_peer_info`, returning a typed
"same user namespace | different | unknown (kernel too old)"; refused on
`different` at BOTH listeners; `unknown` admits exactly as today and says so
once at startup. A live container-tier leg in the mould of
`sandbox_live_e2e::host_door::live_host_door_is_unreachable_from_a_state_dir_bind`,
binding the RUNTIME directory this time, is the pin — it must go red first.
