# owed/release-readiness/t7/30 — libcontainer changes proxd's working directory during a create, and nothing keeps two creates apart

> **Status:** Owed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** cost
> **Blocking:** After 1.0 (operator, 2026-12-23).
> **Filed:** 2026-12-23 — the libcontainer 0.7.0 bump (`owed/release-readiness/t7/03`), found by the local check of PR #1041's review fixes; number assigned by the orchestrator

## The gap

libcontainer reaches a container's `notify.sock` by a short name. To do that it changes the working directory of the whole process to the container's state folder, and then changes it back (`notify_socket.rs`). It does so twice per create: when it makes the socket, in `build()`, and when it connects to it, in `start()`. proxd holds no lock around either call. This was read in the source of libcontainer 0.7.0, not run. 0.6.0 does the same.

1. **Two creates at the same time can disturb each other, with no fault anywhere.**
   - One create connects to the other's `notify.sock`. Its own container never starts, and the other one can start before proxd has checked its cgroup.
   - One create makes its socket in the other's folder.
   - One create takes the other's folder for the directory to go back to. When that folder is removed, proxd stands in a directory that no longer exists, and every later create fails when libcontainer asks for the working directory, until proxd restarts.
2. **One failed step is enough for the last case.** The directory is changed back only on success. When the connect or the bind fails, for example because proxd is out of file descriptors, proxd stays in the state folder, which the failed create then removes.

A second, smaller point from the same check: when proxd has no free file descriptor for more than 5 s, a refused container's process is killed, but the one attempt to remove its state fails. Its folders stay, and in root mode its cgroup, and no row names them, so no start of proxd removes them. A `build()` that fails in that state can leave a process as well: libcontainer's own cleanup stops it only by removing its cgroup, and with either cgroup driver that needs a file descriptor. Read, not run.

## Bounds

- Only the Linux container tier, which is off unless the owner turns it on. The micro-VM tiers do not use libcontainer's create.
- A restart of proxd cures the lost working directory.
- Nobody has reported any of this, and no test makes two containers at once: the live tests run one after another (`docs/future/0009`).

## Candidate fix

One process-wide lock from `build()` to the end of `start()`, and the working directory put back on every way out, a failure included. For the second point: try the removal again within a bound, or look at start for state folders that no row names.

What a test must show:

- Two creates at the same time both give a running container, each in its own cgroup, and proxd's working directory is the same after as before.
- After a create whose connect fails, the working directory is the same as before, and the next create succeeds.
