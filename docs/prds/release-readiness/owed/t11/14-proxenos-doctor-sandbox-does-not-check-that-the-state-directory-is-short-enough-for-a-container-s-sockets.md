# owed/release-readiness/t11/14 — proxenos-doctor sandbox does not check that the state directory's path is short enough for a container's sockets

> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** second-opinion
> **Blocking:** After 1.0 (operator, 2026-12-21): On a state directory of 43 bytes or
> more `proxenos-doctor sandbox` reports the container tier's prerequisites as met while proxd refuses
> its creates. The tier is off unless opted in, proxd's startup log and its refusals name the cause and
> the fix, and the default directory is that long only for a user name of 15 characters or more.
> **Filed:** 2026-12-21 — release-readiness owed wave, lane linux-sandbox, local review round 1 of the t7/07 fix, narrowed after the review of #1000; by reading the code, not by a run

## The gap

Linux binds a Unix socket at a path of at most 107 bytes, and each sandbox's sockets are under
proxd's state directory. Since t7/07's fix proxd refuses a container create when that directory's
path is over 42 bytes (over 39 for a sandbox with the inference channel).

`proxenos-doctor sandbox` does not check it: it takes no state directory, and reports every container
prerequisite as met on such a host. The micro-VM half is closed: `proxenos-doctor virtualization`
checks that tier's limit through the function proxd uses.

## Bounds

- A wrong "met" only: nothing runs unconfined, and proxd refuses with the cause and the fix.
- The default, `.local/share/proxenos` in the user's folder under `/home`, is 28 bytes plus the user
  name: over 42 from 15 characters, over 39 from 12. By arithmetic, not measured.
- `docs/architecture/linux-packaging.md` says that this command does not check it.

## Candidate fix

Move the container's longest socket name from `native_linux.rs` into `host_posture.rs`, as the
micro-VM's was, and give `proxenos-doctor sandbox` a `--state-dir` option with the daemon's default.
The line it prints is new text a user sees, so it is the operator's to approve.
