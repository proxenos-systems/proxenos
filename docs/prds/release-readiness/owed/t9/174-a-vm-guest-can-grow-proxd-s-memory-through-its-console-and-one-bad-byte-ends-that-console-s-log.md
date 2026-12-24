# owed/release-readiness/t9/174 — a VM guest can grow proxd's memory through its console, and one bad byte ends that console's log

> **Status:** Owed
> **Kind:** defect
> **Severity:** moderate
> **Owed-because:** cost
> **Blocking:** Before the first build that goes to an outside tester (operator, 2026-12-23; rr-console-reader-4).
> **Filed:** 2026-12-24 — the mesh-door lane and the arbiter, from the reviews of t9/172's fix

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
- A bad byte inside one of proxd's start-value tokens hides that token, and a line without another whole one is logged
  with its values. Windows did so before; Linux and macOS stopped reading there. A guest that wants to can also print a
  value without a token (t9/172).
- The unbounded line reaches memory only. Nothing leaks, and a restart of proxd ends it.
- Found by reading. No guest was made to do it, and no growth was measured on a real guest.
- Lines per second are not bounded here. A log file's size is t13/208's.

## Candidate fix

- **In the PR that files this item:** one line splitter for all four readers, tokio-util's `AnyDelimiterCodec` with a
  limit of 16 KiB (`crates/proxenos-sandbox/src/backend/console.rs`). A longer line is left out whole, with a notice,
  and the next one is logged. A byte that is not UTF-8 is shown as a replacement character.
- **Still owed: Windows.** Its test runs in CI's Windows job; that it fails without the fix is not yet shown there.
- **Not taken:** `FramedRead`, the codec's usual partner. It ends the stream once after an error, which is this gap again.
