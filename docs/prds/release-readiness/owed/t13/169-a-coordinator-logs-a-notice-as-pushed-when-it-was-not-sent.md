# owed/release-readiness/t13/169 — a coordinator logs a notice as pushed when it was not sent

> **Status:** Fixed
> **Kind:** defect
> **Severity:** trivial
> **Owed-because:** second-opinion
> **Blocking:** None
> **Filed:** 2026-12-17 — agora-deadline, the review of #961; read in the code, not run
> **Fixed:** PR #1001 (2026-12-21) — shipped crates/proxenos-mesh/src/coord_server.rs::send_notify; deviation none; pin crates/proxenos-mesh/src/coord_server.rs::a_single_mesh_notify_is_logged_as_pushed_only_when_it_was_written; run 20261222-045348Z-32796-000000 MET 0/1; applies when a seat serves coordination or agora runs a single mesh

## The gap

After an install, `serve_conn` (`crates/proxenos-mesh/src/coord_server.rs`) opens a stream to the member, writes a
notice, and logs `notify_pushed` at info. It logs the same line when the stream could not be opened. It also logs it
when the write failed, because `send_notify` drops the write's error. A person asking why a seat did not fetch at once
is told that the notice went out.

## Bounds

- One wrong log line. No audit row, no answer and no state depends on it.
- A seat that missed a notice still fetches at its next poll, or when it connects again.
- The single-mesh loop only. The hosted loop does not log this line.
- Older than #961, which kept it.

## Candidate fix

Unverified: return the write's result from `send_notify`, and log `notify_pushed` only after a notice was sent. Keep the
line's name: agora's log tests read it.

The cited run is for a stream that did not open. The same pin was proved for a failed write (20261222-045403Z-55520-000000) and for a sent notice that is not logged (20261222-045414Z-69628-000000), both MET 0/1.
