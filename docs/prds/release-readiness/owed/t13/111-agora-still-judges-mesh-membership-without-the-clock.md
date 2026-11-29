# owed/release-readiness/t13/111 — Agora still judges mesh membership without the clock

> **Status:** Owed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** later-phase
> **Blocking:** Fixed before the first public production release (a gate); the aim is a fix while
> the testing releases are still running (a goal, not a gate) (the operator's ruling
> rr-agora-lapse-blocking-1, 2026-11-28).
> **Filed:** 2026-11-29 — the mesh-revocation lane (K1), from its read of agora under `future/0120`'s
> fix (read, not run) and the operator's ruling rr-agora-lapse-blocking-1; number assigned by the
> orchestrator

## The gap

Everything below is READ, not run, at origin/main `980cb43b`. `future/0120`'s fix judges a member at
the seat's clock (`AuthorizedSet::contains_at`) wherever a SEAT judges membership. Agora, a separate
binary, still asks only whether an id is in its installed set (`AuthorizedSet::contains`), in both of
its modes.

**The hosted relay.** The transport gate is `impl MembershipView for SlotRegistry`
(`crates/proxenos-agora/src/slots.rs`): `any_admits` → `admits_session`, true when the slot is not
detached, its entitlement has not lapsed, and the id is a member or the slot is warming. Its clock is
used only for the entitlement and warming terms. "Member" is `MeshSlot::is_member` →
`AgoraState::is_member` → `CoordServerState::is_member` → `AuthorizedSet::contains`
(`store.rs`, `coord_server.rs`). The slot sweep's revocation rule (kill reason `revocation_disconnect`)
uses the same `is_member`. Each slot holds an ordinary `AuthorizedSet`, whose member records carry the
`not_after_unix` that `contains_at` reads, so no new state is needed.

**The single-mesh mode.** Its transport hook is `AdmissionHook::new`, which since the fix refuses a
lapsed member's NEW handshake. Its existing connections are swept by `MeshAccessControl::sweep`
(`crates/proxenos-agora/src/access.rs`), which uses `contains` and stays time-blind.

**What a lapsed member keeps** (read): until a newer member list installs into its slot, the slot's
entitlement lapses, or agora restarts, it stays admitted and unswept at agora. It can hold its
relay connection and its coordinator session there: it keeps receiving the mesh's member lists and
notifies, and can read the slot's directory (the members' endpoint ids, advertised services, relay
URLs and publish times). It reaches no seat: every seat refuses it at the handshake, both ways, and
closes what it has within a tick.

## What is owed

Agora's hosted gate and slot sweep, and its single-mesh sweep, judge membership at the clock as the
seats do (`contains_at` at the callers of `is_member` and in `MeshAccessControl::sweep`), with pins
proved to discriminate in both modes. The fix also moves the test fixtures in `slots.rs` and
`access.rs` that pass a fixed time (around 1,800,000,000) to the real clock, so a time-aware check does
not refuse them once that time has passed.

## Related

- `future/0120` (resolved for the seats) and `owed/release-readiness/t13/92` (a seat's coordinator
  client stops at its coordinator's removal, the same class seen from the seat's side).
- `owed/release-readiness/t13/110` (no warning before the certificates lapse).
- ADR 0028 (the hosted relay's entitlement and RAM-only state).
