# owed/release-readiness/t13/23 — the agent dial leg keeps the cached-connection wedge

> **Status:** Owed
> **Kind:** defect
> **Severity:** moderate
> **Owed-because:** later-phase
> **Filed:** 2026-10-29 — release-readiness t13-12 builder (#779's review round 1, a summary-only finding at `crates/proxenos-mesh/src/agent.rs` `dial`; the number assigned by the release-readiness coordinator)

## The gap

owed/release-readiness/t13/12 fixed the `proxenos/ssh/1` dial leg. After a network move, a
cached connection whose paths died can still open a stream locally, because QUIC needs no round
trip for that, and then nothing answers. The ssh leg now falls through to a fresh dial once the
cached exchange has heard nothing from its peer through `ssh::CACHED_ANSWER_TIMEOUT` (10 s;
`MeshConn::rx_datagrams`).

The `proxenos/agent/1` dial leg (`agent.rs` `dial`) reuses its cached connection the same way,
and it bounds only the stream open (gortyn/4.6 F-56). On a dead path the open succeeds, and
`handshake` waits the full `FIRST_FRAME_TIMEOUT` (30 s) for a decision that never comes. Every
forwarded ssh-agent request to that peer fails until QUIC's idle timeout closes the old
connection: about 2 min in t13/12's A6.

## Bounds

- A seat that moves networks while it holds a cached agent connection: a laptop forwarding its
  ssh agent to a key-holding seat.
- It lasts until QUIC's idle timeout. Nothing has to restart.
- The inference leg has no cached arm and is not affected.

## Candidate fixes

- **Apply t13/12's silence test to the agent leg's cached exchange,** with the same reset,
  fall-through and "a heard connection is never cut" rules. Ideally it would be one cached-exchange
  helper that both legs share; the agent leg's frames and refusal handling differ, so a shared
  helper is a design step, not a copy.
- **Whatever t13/12's repro arm 2 learns about the signal goes with it:** for example, whether
  path-probe datagrams read as "heard" in the wedge (#779's open finding at `ssh.rs` `wait_heard`).
