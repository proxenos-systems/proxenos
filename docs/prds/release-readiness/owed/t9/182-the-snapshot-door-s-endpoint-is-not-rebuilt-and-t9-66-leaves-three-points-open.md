# owed/release-readiness/t9/182 — the snapshot door's endpoint is not rebuilt, and t9/66 leaves three points open

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** later-phase
> **Blocking:** the process's size: the operator's look about once a month (`docs/beta/operator-runbook.md`, B6), nothing else waits for it (rr-operator-3786). The door's rebuild: before a snapshot door is switched on. A seat's endpoint and a long idle: nothing.
> **Filed:** 2026-12-28 — split from owed t9/66 (rr-operator-3105)

## The gap

Owed t9/66 is about the hosted relay's coordinator: its endpoint is replaced after a count of arrivals
(`docs/architecture/invariants.md`). Four things that item named are not part of it.

- **The snapshot door's rebuild** (ADR 0028's door amendment, rule 8). The door's endpoint keeps state for each key that finishes a
  handshake with it, as t9/66 measured. Its bound is a rebuild of the door's endpoint, and no code rebuilds it. The door's endpoint is
  not bound again after it closed by itself either; one error line says so, and the door takes no list until agora is restarted.
- **A seat's endpoint.** Read, not measured: a stranger that reaches a seat is registered before the hook refuses it.
- **The relay's process size.** A replacement frees what the coordinator's endpoint kept, measured in live
  bytes on macOS and Linux. The size that the system shows for the process need not fall with it, and on Linux
  it still grew over many replacements. The cause is not established, no cure is shown, and nothing was measured at the shipped
  count. A restart sets it back. Dec 31, 2026: the service template gives the program one pool for its memory, and a machine
  that comes back counts a 64th. The operator looks at the size about once a month.
- **A long idle.** Whether the state is released after an idle longer than the 13-minute run.

## Candidate fix

- What t9/66 recorded for the build stands: at the door's exact address the old
  endpoint must close before the new one binds (`a_fixed_address_binds_there_and_a_rebind_cannot_move_it`),
  and the rebuild must keep the door's relay mode off. The trigger and the size are proposed with the build.
- One measurement on a seat's endpoint in proxd.
- Related: owed t9/66, the coordinator's part; docs/future/0121, Part C, the upstream side.
