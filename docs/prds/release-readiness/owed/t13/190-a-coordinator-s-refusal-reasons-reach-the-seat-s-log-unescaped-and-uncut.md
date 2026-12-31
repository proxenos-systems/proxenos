# owed/release-readiness/t13/190 — a coordinator's refusal reasons reach the seat's log unescaped and uncut

> **Status:** Fixed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** cost
> **Blocking:** None (operator, 2026-12-22)
> **Filed:** 2026-12-22 — mesh-client, the local review of the PR for t13/116; read in the code, not run
> **Fixed:** 07b2fe238d7c808a3190608630bc16af9b301685 (2026-12-31) — shipped
> crates/proxenos-mesh/src/coordinator.rs::shown; deviation the cut is at 128 characters and not at
> the 64 bytes of `cause`, because a hosted relay's longest fixed reason has 77, and
> 56a917fd004a7bc57a9aa53087252d48e04b1fc3 adds two things that the item does not name: the relay
> address in "relay_hint_stripped" goes through the same function, and a refused fetch is a warning
> once for each reason and no longer at every poll; pin
> proxenos-mesh::the_reason_of_a_refused_fetch_and_of_a_refused_list_is_cut_and_escaped; run
> 20261231-141656Z-31701-000000 MET 0/1; applies when always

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

**Proof runs** (2026-12-31, macOS, at 56a917fd004a7bc57a9aa53087252d48e04b1fc3; each fault is one patch, and every
test chosen for it failed). Control `20261231-141633Z-30843-000000` VIOLATED, 9 passed. A fetch's reason as it came,
the close line's run. By the same test: a list's reason as it came, `20261231-141650Z-31526-000000` MET 0/1, and, with
`a_hosted_relays_longest_reason_is_shown_whole`, the cut at 64, `20261231-141702Z-31867-000000` MET 0/2.
By `a_fetch_refused_for_good_is_one_warning_until_one_is_taken`: each refused fetch is a warning,
`20261231-141707Z-32045-000000` MET 0/1, and the end of the refusals unsaid where a list is asked for,
`20261231-141713Z-32219-000000` MET 0/1. By `a_relay_address_that_is_left_out_reaches_the_log_cut_and_escaped`: a
coordinator's address as it came, `20261231-141719Z-32388-000000` MET 0/1, and another peer's,
`20261231-141726Z-32583-000000` MET 0/1.
