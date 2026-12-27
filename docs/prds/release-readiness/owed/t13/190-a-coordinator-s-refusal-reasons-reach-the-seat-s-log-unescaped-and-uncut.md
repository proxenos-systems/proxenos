# owed/release-readiness/t13/190 — a coordinator's refusal reasons reach the seat's log unescaped and uncut

> **Status:** Owed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** cost
> **Blocking:** None (operator, 2026-12-22)
> **Filed:** 2026-12-22 — mesh-client, the local review of the PR for t13/116; read in the code, not run

## The gap

A coordinator can refuse a seat's snapshot fetch, its snapshot publish or its directory publish, and each refusal
carries a reason. The seat logs that text as it came, in three lines of `crates/proxenos-mesh/src/coordinator.rs`:
"coordinator fetch refused" and "reconciliation publish refused" at WARN, "node_addr publish refused" at DEBUG. Only
the coordinator protocol's frame limit bounds it, 4 MiB (`crates/proxenos-mesh/src/coord.rs`, `MAX_FRAME_LEN`).

proxd logs through `tracing_subscriber::fmt()` with its defaults (`crates/proxenos-daemon/src/main.rs`). Version
0.3.23, the one in `Cargo.lock`, escapes terminal codes in a line's message, not in a field like this one
(its `src/fmt/format/mod.rs`, `record_debug`). So a line break in the reason starts a new log line, which can look
like one of proxd's own, and a terminal code reaches the terminal of whoever reads the log.

Since 2026-12-26 the directory publish's reason is cut and escaped ("own directory entry refused", at WARN the first
time). The other two lines are as described.

## Bounds

- Who can send one: a current member of the mesh that the seat uses as a coordinator, or the configured coordinator
  before the first snapshot is installed (`coordinator.rs`, `admitted`).
- The log only: no decision reads the text.
- Our own coordinators send short reasons. Some carry an error's text ("decode: ...", "verify: ..."), epoch numbers,
  or a size limit (`supervisor.rs`, `try_install`; `coord_server.rs`, `directory_publish`).
- The `cause` field the same client writes when a session ends is escaped and cut at 64 bytes (`REASON_SHOWN`).

## Candidate fix

Unverified: write the three reasons as `cause` is written, escaped and cut, with one test over a reason that holds a
line break and a terminal code and is too long.
