# owed/release-readiness/t8/09 — Off-LAN mesh legs took the relay on both networks measured 2026-11-16
> **Status:** Owed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** cost
> **Filed:** 2026-11-19 — the orchestrator, from a code-read diagnosis and its plan; number assigned by the orchestrator
> **Blocking:** None (the operator's ruling, 2026-11-19): not a release gate. If it is still unfixed when the release is cut, it moves to `docs/future/`.

On 2026-11-16, both off-LAN networks measured (a public Wi-Fi, and a phone
hotspot where plain STUN worked) carried a member's mesh link to another member through the
managed relay. On the hotspot, the seat's network report showed no public address.

The cause is, so far, a code read and not confirmed on a live box: seats ask each relay for
QUIC address discovery (UDP 7842), and agora's embedded relay does not serve it
(crates/proxenos-agora/src/relay.rs:12 and :56-57 at e74c5c74), so no seat learns a public
address from the relay.
