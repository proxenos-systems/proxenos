# owed/release-readiness/t9/184 — The Windows guest has not run since its start program lost the container's way in

> **Status:** Fixed
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** **The first published Windows build** (operator, 2026-12-27): the run below is done before it ships.
> **Fixed:** PR #1173 (2026-12-29) — shipped crates/proxenos-sandbox/tests/integration/native_windows_vm.rs::vm_create_exec_destroy_round_trip; deviation the run was made on 2026-12-28 with a guest built from main at f5fc10b7 and tests from an earlier state of this PR's branch, and the live tests cover the sandbox crate and not a recipe launch by proxd; pin none the item is one owed run and no fix, the tests that ran exist, and no CI lane has a Windows host with HCS to run them; run none; applies when the Windows guest is built from a tree without the container's code
> **Filed:** 2026-12-27 — the PR that removes the Linux container's code (ADR 0039)

## The gap

`proxenos-agent-entrypoint` is the first program in every guest. The PR that removes the Linux
container's code takes the container's way to reach proxd out of it: the Unix sockets, and the
identity from the environment. The Firecracker and macOS guests were built again and run with that
change. The Windows guest was not.

Done on 2026-12-28. The guest was built on a Linux host from main at f5fc10b7, with kernel
6.18.70 and a new root disk. All eleven live HCS tests of `native_windows_vm.rs` passed with it in
one run on a Windows 11 host, none skipped and no VM left behind. Four of them share folders, so
the word for mounts after the hello ran too. Not shown: proxd's own way on Windows, a recipe launch
there, and the kernel's version in the test of a folder that is closed to the user, whose VM never
starts. Three later changes are not in the run: sqlx 0.9, which left the SQL text in
`crates/proxenos-sandbox/src/store.rs` as it was; the log lines in `control_host.rs` for a sandbox
that waits for its key store; and four inotify calls that the guest's start program now allows.

## Bounds

- The Windows guest runs the same x86_64 program as the Firecracker guest.
- What differs on Windows is one word on the kernel's command line (`hvsock` for `vsock`), and that
  a sandbox with shared folders mounts them after its hello. The change touches neither, and both
  have unit tests.
