# ADR 0039 — Every sandbox is a virtual machine

> **Status:** Accepted
> **Date:** 2026-12-27
> **Supersedes:** [ADR 0038](0038-linux-container-tier-is-opt-in.md)
> **Amends:** [ADR 0008](0008-rootless-by-default.md) (what it says of containers ends; proxd
> runs as the user, never as root, stays) and
> [ADR 0023](0023-linux-microvm-firecracker-backend.md) (decision 4: Firecracker is no longer the
> second Linux tier, it is the only one).

## Context

Linux had two tiers: a container on the host's own kernel, off unless switched on, and a
Firecracker micro-VM. macOS and Windows have only ever had virtual machines. The container tier
shared the host's kernel, so a kernel bug was enough to leave it. It needed libseccomp on every
Linux machine, an AppArmor profile on Ubuntu, a second root file system inside proxd, and a
second copy of most sandbox rules and tests. Nothing has been released yet, so nobody depends on
it.

## Decision

1. On Linux a sandbox is a Firecracker micro-VM. There is no other tier.
2. A request for a kind of sandbox that does not exist is refused `bad_request` on every
   platform, after the capability checks. It is never turned into a virtual machine silently.
   The container is such a kind now. A request that names no kind means the virtual machine.
3. A host that cannot run the micro-VM refuses with the reason and, where there is one, the
   fix. The rest of proxd does not depend on it. proxd never runs a sandbox unconfined.
4. proxd runs as the logged-in user. Root is unsupported.
5. The container's number in a request is retired and never used again. Stored rows, audit data
   and stored grants still decode. Audit kinds and error codes do not change.
6. There is no upgrade path.

## Consequences

- Linux without `/dev/kvm` has no sandbox: many rented servers, some virtual machines, WSL2 as
  far as it gives no KVM. The micro-VM has not been measured in WSL2 or on a rented server.
- A folder cannot be shared read-only on Linux until the file server has a read-only mode (owed
  t7/06). (Note, 2026-12-27: it has one now, and such a folder is shared:
  [ADR 0026](0026-writable-host-mounts-across-vm-tiers.md), decision 5.)
- In a virtual machine the guest's root can forge the file that explains a refusal. No decision
  rests on that file.
- Once the tier's code is out, proxd needs no libseccomp, no libcontainer and no AppArmor
  profile.
- A return would need an ADR of its own. gVisor ([`future/0050`](../future/0050-gvisor-middle-tier.md)) would bring its own launcher.

## Alternatives

- Keep the tier behind its key: two of everything, for users who had to switch it on.
- Keep it for hosts without KVM only: the same cost, for the hosts where the weaker tier is the
  only one.
