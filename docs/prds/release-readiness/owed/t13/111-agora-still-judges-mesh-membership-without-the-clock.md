# owed/release-readiness/t13/111 — Agora still judges mesh membership without the clock

> **Status:** Fixed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** later-phase
> **Blocking:** Fixed before the first public production release (a gate); the aim is a fix while
> the testing releases are still running (a goal, not a gate) (the operator's ruling
> rr-agora-lapse-blocking-1, 2026-11-28).
> **Filed:** 2026-11-29 — the mesh-revocation lane (K1), from its read of agora under `future/0120`'s
> fix (read, not run) and the operator's ruling rr-agora-lapse-blocking-1; number assigned by the
> orchestrator
> **Fixed:** PR #984 (2026-12-21) — shipped crates/proxenos-mesh/src/coord_server.rs::member_at; deviation the directory listing filters by the clock too, which the item did not name, a hosted mesh whose members have all lapsed is shut out of the relay until one of the README's ways back is used (rr-agora-lapsed-mesh-1, with owed t8/20 for a way back that needs no restart), an idle single-mesh coordinator session of a lapsed member stays open and is served nothing until its next request or the next install (owed t13/176), the single-mesh handshake check in proxenos-ipc still admits a listed member when the clock cannot be read and the coordinator then closes that connection at its start, and no live relay was used; pin crates/proxenos-mesh/src/coord_server.rs::a_membership_ends_with_its_certificate_and_fails_closed; run 20261222-014854Z-36771-000000 MET 0/1; applies when always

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
lapsed member's NEW handshake. Its relay's access control does not: `MeshAccessControl::on_connect`
(`crates/proxenos-agora/src/access.rs`) admits a new relay connection when `contains` holds, so a
lapsed member can still open one. Its existing connections are swept by `MeshAccessControl::sweep`,
which also uses `contains` and stays time-blind.

**A seat's embedded coordinator.** A seat with `serve_coordinator` on serves the coordinator half
from the same code agora uses (`crates/proxenos-mesh/src/coord_server.rs`):
`CoordServerState::is_member` (the per-connection re-check and the directory publish) and
`prune_directory` use `contains`. The seat's own transport gate and sweep judge at the clock, so a
member that lapses between installs has its coordinator connection closed within a tick, and no
member dials it. Until the next install, though, its directory entry stays listed to every member,
and before that tick it can still publish one. No row reaches a non-member. The same code has no
check on the HOST seat's own membership: when that seat's certificate lapses, or a newer member list
without it installs there, its coordinator keeps serving the members still connected to it until
each member's own sweep closes that connection, within a tick of that member's clock passing the
lapse, or when that member installs the newer list (read, not measured). Left unchanged by the
operator's pick (2026-11-29), and scoped here because the fix is in the same shared code.

**What a lapsed member keeps** (read): until a newer member list installs into its slot, the slot's
entitlement lapses, or agora restarts, it stays admitted and unswept at agora. It can hold its
relay connection and its coordinator session there: it keeps receiving the mesh's member lists and
notifies, and can read the slot's directory (the members' endpoint ids, advertised services, relay
URLs and publish times). It reaches no seat: every seat refuses it at the handshake, both ways, and
closes what it has within a tick.

## What is owed

Agora's hosted gate and slot sweep, and its single-mesh relay admission and sweep, judge membership
at the clock as the seats do (`contains_at` at the callers of `is_member`, in
`MeshAccessControl::on_connect` and in `MeshAccessControl::sweep`), and so do the shared
coordinator's `CoordServerState::is_member` and `prune_directory`, for agora and a seat's embedded
coordinator alike, with pins proved to discriminate in both of agora's modes and on a seat. The fix also moves the test fixtures in `slots.rs` and
`access.rs` that pass a fixed time (around 1,800,000,000) to the real clock, so a time-aware check does
not refuse them once that time has passed.

## Related

- `future/0120` (resolved for the seats) and `owed/release-readiness/t13/92` (a seat's coordinator
  client stops at its coordinator's removal, the same class seen from the seat's side).
- `owed/release-readiness/t13/110` (no warning before the certificates lapse).
- ADR 0028 (the hosted relay's entitlement and RAM-only state).

The other pins and their runs are in PR 984's body: ten pins, S1 to S13, for both of agora's modes and the coordinator code a seat shares, with two controls.
