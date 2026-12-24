# owed/release-readiness/t9/174 — a VM guest can grow proxd's memory through its console, and one bad byte ends that console's log

> **Status:** Fixed
> **Kind:** defect
> **Severity:** moderate
> **Owed-because:** cost
> **Blocking:** Before the first build that goes to an outside tester (operator, 2026-12-23; rr-console-reader-4).
> **Filed:** 2026-12-24 — the mesh-door lane and the arbiter, from the reviews of t9/172's fix
> **Fixed:** PR #1064 (2026-12-24) — shipped crates/proxenos-sandbox/src/backend/console.rs::ConsoleLines; deviation the tests feed each backend's reader a made-up console, no real guest was made to write a line without an end, lines per second are not bounded, and a line that is not UTF-8 is left out whole, so its readable rest is lost; pin crates/proxenos-sandbox/src/backend/console.rs::a_console_without_a_newline_costs_a_bounded_buffer; run 20261224-110754Z-64043-000000 MET 0/1; applies when a sandbox runs on a VM tier (Firecracker, AVF or HCS)

## The gap

proxd reads each VM guest's console line by line and logs it. Two things were wrong with the readers.

- **None bounded a line.** Firecracker's two and the macOS one used `lines()`, the Windows one a growing `Vec`. A
  guest that writes to its console without a newline made proxd hold all of it, and proxd serves every sandbox.
- **On Linux and macOS, a line that is not UTF-8 ended the reading for good.** The rest of that guest's console was
  never logged. The kernel cuts its long command line, so a non-ASCII value cut inside a character could do it by
  accident. Windows converted such a line and read on.

## Bounds

- **Who can write there.** On macOS and Windows any program in the sandbox: an exec is guest root, without landlock or
  seccomp (`future/0011`). On Firecracker the kernel and PID 1; landlock gives the harness no console.
- The unbounded line reaches memory only. Nothing leaks, and a restart of proxd ends it.
- Found by reading. No guest was made to do it, and no growth was measured on a real guest.
- Lines per second are not bounded here. A log file's size is t13/208's.

## Candidate fix

- **Shipped in PR #1064:** one line splitter for all four readers, tokio-util's `AnyDelimiterCodec` with a
  limit of 16 KiB (`crates/proxenos-sandbox/src/backend/console.rs`). A longer line is left out whole, with a notice,
  and the next one is logged. The same goes for a line that is not UTF-8: a bad byte could hide a start value (t9/172).
- **Proved** in one batch at 9faa478f7, after the review: five controls pass, and each of 19 runs with a part of the fix
  taken out fails. The run in `Fixed:` has no limit on a line. One more for each reader as it was before (MET, 0/1):
  macOS `20261224-110905Z-67516-000000`, Firecracker's stdout `20261224-110810Z-1028864-000000` and stderr
  `20261224-110829Z-1032256-000000` on native Linux, Windows `20261224-110905Z-5648-000000`. The PR's description lists
  all 24.
- **Not taken:** `FramedRead`, the codec's usual partner. It ends the stream once after an error, which is this gap again.
