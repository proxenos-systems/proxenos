# owed/release-readiness/t7/29 — Move libcontainer and libcgroups from 0.7.0 to 0.9.x or later

> **Status:** Fixed
> **Kind:** hardening
> **Owed-because:** later-phase
> **Blocking:** Before 1.0 (operator, 2026-12-23).
> **Filed:** 2026-12-23 — the libcontainer 0.7.0 bump (`owed/release-readiness/t7/03`), on the arbiter's ruling rr-t7-03-plan-1; number assigned by the orchestrator
> **Fixed:** e05ac1bcb42b19b21cad10c457a4f9bdc2c60142 (2026-12-27) — shipped
> crates/proxenos-sandbox/src/registry_impl.rs::HOST_NATIVE_KIND; deviation by removal, not by a
> fix: the Linux container and libcontainer are gone (ADR 0039), so there is no version left to
> move to; pin none the code that had the fault is gone, so nothing is left that a test could
> reach; run none; applies when always

## The gap

`t7/03` stopped at 0.7.0, because 0.8.0 changes how libcgroups places a process, and at that time it placed the micro-VMs too. Later versions fix these faults that 0.7.0 still has. All of them were there before the bump:

- libcgroups never closes its D-Bus socket. Each stop and delete of a container sandbox leaks such sockets in proxd. 0.8.0 fixed it. Micro-VM placement did too, until PR #1055 took it off libcgroups.
- A container's init can hang for ever when another thread of proxd reads the environment at the moment of the clone. Container tier only. Read, not run: the create then never returns, one of proxd's worker threads stays blocked, and proxd may not end by itself when it is stopped. 0.9.0 fixed it (youki #3901).
- libcontainer ignores a failed `no_new_privileges` call. Our entrypoint checks the flag itself and exits, so this does not reach a user. 0.8.0 fixed it.

## Bounds

What the bump costs, read in the source of 0.8.0:

- With the `systemd` feature, which we need, libcgroups attaches an eBPF device filter to every cgroup it makes.
- It builds `libbpf`, which needs `libelf` and `zlib` on every Linux build host. Whether proxd would need them at run time is not known.
- One API change: `build()` returns a tuple.

Not a cost of that bump, because 0.7.0 already does it and 0.6.0 did not: when proxd is uid 0 inside a user namespace, the cgroupfs driver, which only root mode uses, goes on after one refusal.

- The kernel refuses to make the sandbox's cgroup: the create still fails, because the limits are then written into a folder that is not there.
- The cgroup is made, and the kernel refuses to move the container's process into it (no permission, or a read-only file system): 0.6.0 failed, 0.7.0 goes on, and the process stays in its parent's cgroup without its limits. proxd now reads the process's cgroup before it starts the container, and refuses the create if that is not the sandbox's own.

The refused move was read in the library's source, not run. A test hands proxd a wrong cgroup instead.

## Candidate fix

Bump to the newest 0.9.x or later as a security review of its own. A trial with real micro-VMs comes first (rr-t7-29-upgrade-1): run the Firecracker live suite with the new version.

For the hang alone there is a smaller fix, read and not run: 0.7.0 lets proxd pass an executor of its own (`with_executor`), which can carry upstream's `setup_envs`.
