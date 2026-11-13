# owed/release-readiness/t13/82 — on Windows a dial can end a session with a `stdout:` error line and exit 255

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** cost
> **Blocking:** none (operator ruling rr-dial-leak-fix-6). It gates no bundle and no release, and
> no fix is scheduled.
> **Filed:** 2026-11-10 — proxenos-cf, from the rr-dial-leak-fix builder's measurement for #843's review and the operator's decision of 2026-11-10; number assigned by proxenos-cf

## The gap

On Windows, when the driver of a `proxenos-ssh dial` closes both the dial's stdin and the read end
of its stdout, the dial ends in one of two ways:

- **Exit 0, no stderr.** Stdin's end is the relay's end on Windows
  (`crates/proxenos-ssh/src/dial.rs:488-489`, `:379`), and no write to stdout failed.
- **Exit 255 and one stderr line**, `proxenos-ssh: stdout: The pipe is being closed. (os error
  232)`. A write of the target's bytes to stdout failed (`dial.rs:369`). The worker that writes
  stdout keeps draining its queue after the relay has ended (the worker's loop, `dial.rs:287-293`;
  the relay joins it after its own end, `:307-317`), so the failed write can come before or after
  the relay notices stdin's end.

Which of the two a session gets depends on timing, and on whether bytes from the target are on
their way to stdout at the close: a failed write needs a byte to write (from the code).

On Unix the same event is silent since #843: a broken pipe on a stdout pipe prints nothing when
the relay ended because its reader went away or the target closed cleanly (rr-dial-leak-fix-3,
-4, -5). Windows was left as it was (rr-dial-leak-fix-5): there the relay treats stdout as not a
pipe (`dial.rs:302-303`), so the silent arm never applies. The race predates #843.

## Measurement

2026-11-10 12:03:45-12:04:01 PST on mjolnir (Windows, rustc 1.98.0). The real `proxenos-ssh dial`
built from 473cbf7a (#843's final head) ran against a stub daemon on a named pipe that streamed
64 KiB output chunks. Its parent was a Rust test process holding std anonymous pipes. After
256 KiB had reached the parent, the parent closed the dial's stdout reader and its stdin. Six
arms, 100 trials each. The probe and its output are not committed. The probe was a test file
added to the crate's tests for the run and removed after it; its source and output files are kept
by the coordinator outside the repository. Their sha256 values: the output,
`834f4939a06e1d6c3abc06d77d0ae7aee21116f213a16c940a468437db7420eb`; the probe,
`7a8ea3910f0521f82cee4b0bce3839e11317b04417f8059ad5d69f649a826573`. A fix that needs the Windows
measurement re-runs or replaces it.

Trials that printed the line, of 100, by the order of the two closes:

- **A reader that stops reading before it closes:**
  - stdout, then stdin: 1.
  - stdin, then stdout: 2.
  - both released at one instant by a barrier: 25.
- **A reader that keeps reading until it drops stdout** (assumed the nearer stand-in for
  `ssh.exe`, whose own behaviour is not measured):
  - stdout, then stdin: 3.
  - stdin, then stdout: 0.
  - "together": 0. This arm has no barrier: stdin's close is issued first and the reader drops
    stdout only after its read in flight returns, so it is a second stdin-first arm in effect.

Across the 600 trials:

- The line printed 31 times. Each of those exited 255; every exit 0 had an empty stderr. No
  other stderr text and no other exit code was seen.
- No dial hung: each exited within 9.6 ms of the close (median 2.0 ms, the probe's 2 ms polling
  floor).

## What was not measured

- **Win32-OpenSSH itself.** The order in which `ssh.exe` closes the two pipes, its timing, and
  the kind of pipe it gives a ProxyCommand. The probe measures the relay's own race under a Rust
  parent, not a real session.
- **How often a real session prints the line**, and whether `ssh.exe` at that point still shows
  the ProxyCommand's stderr or reads its exit status.
- **A keep-reading reader that closes both pipes at one instant.** That arm was not run, so the
  two zeros above are a lower bound.
- **Whether the dial was blocked in a write at the close.** The stalled reader was meant as the
  upper bound, but on the stdout-first order it printed less often (1) than the keep-reading
  reader (3).
- A target that is silent at the close.

## Bounds

- Windows only.
- The session has already ended when the line prints. Nothing lingers: no trial hung, and the
  dial's end on Windows does not depend on this race (stdin's end ends the relay).
- At most one stderr line and a 255 in place of a 0, at the end of a session.

## For a fix (unverified)

- Detecting on Windows that stdout is a pipe would let `relay_exit` treat this end as it does on
  Unix. Whoever adds that also decides one arm the Unix table cannot reach: the relay ending on
  local stdin's end while the stdout worker fails with a broken pipe on a pipe. Today that
  pairing falls through to exit 0 with no line (`dial.rs:367`, then `:379`); it is unreachable
  while Windows passes not-a-pipe, and `relay_exit_table` has no row for it (#843's third review
  round).
- Whether the end should be silent on Windows at all is a decision: on Unix it rests on a
  measurement that OpenSSH closes the pipe at every normal exit (rr-dial-leak-fix-3), and the
  matching Windows measurement is the first item under "What was not measured".

Line references in this item are as of a544eb1d.
