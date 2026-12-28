# owed/release-readiness/t13/212 — a cloned child can wait for ever on stdout's lock while it makes a container

> **Status:** Fixed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** second-opinion
> **Blocking:** None (operator, 2026-12-22)
> **Filed:** 2026-12-22 — found by reading, in the review of proxd's log file (t13/208); number assigned by the orchestrator
> **Fixed:** e05ac1bcb42b19b21cad10c457a4f9bdc2c60142 (2026-12-27) — shipped
> crates/proxenos-sandbox/src/registry_impl.rs::HOST_NATIVE_KIND; deviation by removal, not by a
> fix: the Linux container and libcontainer are gone (ADR 0039); pin none the code that had the
> fault is gone, so nothing is left that a test could reach; run none; applies when always

## The gap

On Linux, `libcontainer` makes a container by cloning proxd: the clone holds one thread and a copy of all memory, locks
included (`start_container` in `crates/proxenos-sandbox/src/backend/native_linux.rs`). The clone logs through proxd's own
`tracing` subscriber, which writes to std's `Stdout`, and that takes a lock for each line. If another proxd thread is
writing a log line at the moment of the clone, the copied lock is held by a thread that the clone does not have. The
clone's first line then waits for ever, and so does the create that waits for the clone.

With `--log-file` the clone's lines go to stderr without a lock, so only a proxd that logs to stdout has this. That is
every Linux daemon today.

## Bounds

- By reading (`libcontainer` 0.6.0, `tracing-subscriber` 0.3.23, std 1.98); no run has shown it.
- Only the Linux container tier, which is off unless opted in (`[sandbox] allow_container`). The VM tiers clone nothing.
- At the default log level the clone logs only when a step of making the container fails or warns. Such a create then
  hangs instead of failing. At `debug` it also logs on the way to a good start.
- The window is the time one other thread takes to write one line.
- The clone also allocates memory, which can take locks too. That is `libcontainer`'s own design, and not this item.

## Candidate fix

Unverified: give stdout the same writer rule as the log file. A line from a process other than the one that set up the
log goes to stderr with one raw write, no lock. That rule tells the clone by its process id, so it does not see it if
proxd itself is PID 1 in a container. The test the log file has for this fakes the process id.
