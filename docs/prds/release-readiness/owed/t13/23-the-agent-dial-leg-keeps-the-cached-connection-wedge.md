# owed/release-readiness/t13/23 — the agent dial leg keeps the awake-move cached-connection wedge

> **Status:** Fixed
> **Kind:** defect
> **Severity:** moderate
> **Owed-because:** later-phase
> **Blocking:** after 1.0: After an awake network move, the first SSH-agent forward to a peer over
> a cached agent connection can wait the full 30 s, once; the awake wedge was not reproduced on
> the ssh leg even before its fix (`README.md` Close texts, the t13/12 entry's arm 1; lines
> 3179-3181 at 6926b8cf), and the post-sleep half already shipped
> (rr-owed-bulk-1117-1).
> **Filed:** 2026-10-29 — release-readiness t13-12 builder (#779's review round 1, a summary-only finding at `crates/proxenos-mesh/src/ssh_agent.rs` `dial`; the number assigned by the release-readiness coordinator). Narrowed the same day to the awake half: the post-sleep half landed in #779 by the operator's ruling of 2026-10-29 (rr-t13-12-16).
> **Fixed:** PR #1015 (2026-12-22) — shipped crates/proxenos-mesh/src/ssh_agent.rs::cached_exchange; deviation the silence test is one helper shared with the ssh leg (crates/proxenos-mesh/src/ssh.rs, wait_heard), and after a miss the request goes back to the supervisor once and shares the peer's one fresh dial, and a second connection that does not answer ends the request, and a connection that is heard but opens no stream in 30 s is replaced too, and a dead path that still receives datagrams waits 30 s as before, and on a throttled relay a live connection silent for 10 s is replaced with every agent stream on it (owed t13/20), and the fault itself was read in the code and not reproduced; pin crates/proxenos-mesh/src/ssh_agent.rs::a_silent_cached_agent_conn_is_given_up_at_ten_seconds; run 20261222-121836Z-46006-000000 MET 0/1; applies when an agent request finds a cached connection to its peer

## The gap

owed/release-readiness/t13/12 fixed the `proxenos/ssh/1` dial leg in two ways:
- **After a host sleep longer than the QUIC idle timeout,** the mesh supervisor retires the cached
  outbound connections (`retire_dial_caches_after_sleep`).
- **While the host is awake,** the leg falls through to a fresh dial once the cached exchange has
  heard nothing from its peer through `ssh::CACHED_ANSWER_TIMEOUT` (10 s; `MeshConn::rx_datagrams`).

The agent half of the first already landed: the supervisor retires the cached `proxenos/agent/1`
connection too, with an `agent-cache-stale` close.

**This item is the second, the awake case.** The agent dial leg (`agent.rs` `dial`) bounds only
the cached stream open (gortyn/4.6 F-56). After an awake network move, a cached connection whose
paths died can still open a stream locally, and `handshake` then waits the full
`FIRST_FRAME_TIMEOUT` (30 s) for a decision that never comes.

## Bounds

- **An awake network move only,** while a cached agent connection is held. A sleep past 30 s is
  covered on macOS and Linux (on Windows: owed/release-readiness/t13/26).
- **It lasts until the connection's paths recover or QUIC's idle timeout closes it.** t13/12's
  awake hotspot arm saw paths recover in seconds; the long wedge needed a sleep.
- **The inference leg has no cached arm** and is not affected.

## Candidate fixes

- **Apply t13/12's silence test to the agent leg's cached exchange,** with the same reset,
  fall-through and "a heard connection is never cut" rules. Ideally it would be one helper that
  both legs share; the agent leg's frames and refusal handling differ, so that is a design step,
  not a copy.
- **Carry t13/12's caveats over:** the silence test can be defeated when a dead path still
  receives datagrams (#779 :976, seen after a sleep), and the 10 s bound can cut a live connection
  on a throttled relay (owed t13/20).
