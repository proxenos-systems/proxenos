# owed/release-readiness/t9/184 — The Windows guest has not run since its start program lost the container's way in

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** **The first published Windows build** (operator, 2026-12-27): the run below is done before it ships.
> **Filed:** 2026-12-27 — the PR that removes the Linux container's code (ADR 0039)

## The gap

`proxenos-agent-entrypoint` is the first program in every guest. The PR that removes the Linux
container's code takes the container's way to reach proxd out of it: the Unix sockets, and the
identity from the environment. The Firecracker and macOS guests were built again and run with that
change. The Windows guest was not.

## Bounds

- The Windows guest runs the same x86_64 program as the Firecracker guest.
- What differs on Windows is one word on the kernel's command line (`hvsock` for `vsock`), and that
  a sandbox with shared folders mounts them after its hello. The change touches neither, and both
  have unit tests.

## Candidate fix

Build the Windows guest (`assets/windows-guest/build.sh`, on a Linux host with podman) from a tree
that holds the change, and run the live Windows sandbox tests with it once.
