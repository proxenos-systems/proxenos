# owed/release-readiness/t13/207 — The ssh stream and agent connection close durations leave out host sleep on Linux and macOS

> **Status:** Fixed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** second-opinion
> **Blocking:** Gate RELEASE (track T13's gate; REL-9): the meaning of a permanent audit field is cheaper to settle before the first release than after it (operator, 2026-12-22).
> **Filed:** 2026-12-22 — found by reading, while building owed/release-readiness/t13/16; number assigned by the orchestrator
> **Fixed:** PR #1053 (2026-12-23) — shipped crates/proxenos-mesh/src/ssh.rs::wall_ms; deviation none; pin proxenos-mesh::a_served_close_counts_wall_time_the_process_did_not_see; run 20261224-013813Z-92683-000000 MET 0/1; applies when always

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

**Shipped in PR #1053**, as `t13/16` did it. The moment each duration starts did not move. The proto's comments say what each field means, in words that the operator approved by name (`rr-stream-durations-1`).

- **One pin for each of the five places,** red when that place alone reads the start as now: the serving seat (above), the dialing seat (`20261224-013822Z-95531-000000`), the sandbox's door (`20261224-013835Z-4309-000000`), the forwarding and host doors (`20261224-013845Z-9330-000000`) and the key-holding seat (`20261224-013857Z-15596-000000`).
- **With the floor of 0 changed,** the pins that use that helper are red: milliseconds `20261224-013925Z-26669-000000` and `20261224-013933Z-27437-000000`, microseconds `20261224-013909Z-22546-000000`. Controls, all green: `20261224-013547Z-32042-000000` and `20261224-013649Z-57922-000000`.
- **An agent door serves 32 connections at a time.** The wait of a further one for its place was never in `duration_us` and is not now; the comment says so. Read in the code, held by no test.
- **Not measured:** a real host sleep with the fix in. The pins move the start back an hour in its place.
- **A step of the wall clock** moves the value on Windows too, where it did not before. Without an opening row, the audit log alone does not show that it happened.
- Rows written by 0.31.1 or earlier keep their old meaning.
- Its row in `docs/security-posture.md` leaves with the next docs PR.
