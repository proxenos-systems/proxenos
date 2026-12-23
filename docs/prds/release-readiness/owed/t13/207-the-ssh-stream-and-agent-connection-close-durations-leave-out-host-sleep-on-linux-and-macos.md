# owed/release-readiness/t13/207 — The ssh stream and agent connection close durations leave out host sleep on Linux and macOS

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** second-opinion
> **Blocking:** Gate RELEASE (track T13's gate; REL-9): the meaning of a permanent audit field is cheaper to settle before the first release than after it (operator, 2026-12-22).
> **Filed:** 2026-12-22 — found by reading, while building owed/release-readiness/t13/16; number assigned by the orchestrator

## The gap

Two permanent audit kinds record how long a stream or connection was open, and time it with `Instant`. `Instant` leaves out the time the host slept on Linux and macOS and counts it on Windows (`docs/future/0154`), so the same field means two things. It is the gap of `owed/release-readiness/t13/16`, in two more kinds:

- `ssh.stream_closed`, `duration_ms`: the serving seat (`crates/proxenos-mesh/src/ssh.rs`, `CloseGuard`) and the dialing seat (`crates/proxenos-daemon/src/ssh.rs`, `DialedStreamGuard`).
- `agent.connection_closed`, `duration_us`: the sandbox's door (`crates/proxenos-daemon/src/agent.rs`), the forwarding door (`agent/forward.rs`) and the key-holding seat (`mesh_ssh_agent.rs`).

No document says which clock is used. The proto says "open/admission to close" for the first field and nothing for the second. A comment on the serving seat's own type (`SshStreamClosed`) says "Wall-clock life of the splice", which is not true on Linux and macOS.

By reading at 133603835; no run has shown it.

## Bounds

- Only a stream or an agent connection that is open while the host sleeps, and outlives the sleep.
- For a stream between two seats, one seat may sleep and the other not. The two rows then differ by the sleep on Linux and macOS.
- Each row's own timestamp is wall-clock time and right. Neither kind has an opening row with the same id, so the true span cannot be worked out from the row alone, as it can for a tunnel.
- `agent.request` also has a `duration_us`. It times one request, not a connection, and is not part of this item.
- `dial_us` of `ssh.stream_closed` times the dial, and is not part of this item either.

## Candidate fix

Unverified: do what `owed/release-readiness/t13/16` does. Read the wall clock at the open and at the close, record the difference, never below 0, and say so in the proto's comments. A step of the wall clock while the stream is open then moves the value.
