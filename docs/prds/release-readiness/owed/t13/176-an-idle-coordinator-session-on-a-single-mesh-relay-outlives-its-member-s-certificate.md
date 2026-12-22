# owed/release-readiness/t13/176 — An idle coordinator session on a single-mesh relay outlives its member's certificate

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** second-opinion
> **Blocking:** After 1.0 (operator, 2026-12-21).
> **Filed:** 2026-12-21 — the relay-server lane (owed wave 1), from the first review of PR #984 (finding 1)

## The gap

Read from the code, not run. Agora in single-mesh mode serves a coordinator session with `serve_conn`
(`crates/proxenos-mesh/src/coord_server.rs`). Since `owed/release-readiness/t13/111`'s fix it asks whether
the peer is a member at the clock when the session starts, at each install and after each request it reads.
Nothing asks in between. So when a member's certificate lapses while its session is idle, the connection and
its task stay open until that member's next request or the next install.

## Bounds

- The session is served nothing: every request and every notice asks first, and a lapsed peer is closed as
  revoked.
- Only a machine that was a member can hold such a session, and it costs the relay one connection and one
  task.
- Single-mesh agora only. A hosted session is asked again every 30 seconds (`PHASE2_ADMISSION_RECHECK`), and
  a seat's embedded coordinator is covered by the seat's own sweep, which closes a lapsed peer at its tick.
- The relay's sweep closes the member's relay connections at the lapse. This is the coordinator connection
  beside them.

## Candidate fix

None chosen.

- A periodic membership check in `serve_conn`, as the hosted loop has. On a seat it would repeat what the
  sweep does, so it may belong to agora's policy alone.
- A sweep of coordinator sessions in agora's single-mesh run loop, beside the relay sweep.

Related: `owed/release-readiness/t13/111` (the fix), and the agora README's clock section, which states this.
