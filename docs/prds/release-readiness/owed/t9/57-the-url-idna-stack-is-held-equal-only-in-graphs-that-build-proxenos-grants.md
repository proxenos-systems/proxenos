# owed/release-readiness/t9/57 — the url/IDNA stack is held equal only in graphs that build proxenos-grants

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** second-opinion
> **Blocking:** None — the arbiter's default: no door runs on a divergent stack today
> **Filed:** 2026-11-17 — rr-relay-inputs, from the certified review of #862 (its `crates/proxenos-mesh-cert/Cargo.toml` finding), on the arbiter's ruling rr-862-triage-1; number assigned by proxenos-cf

Anchors: `release-readiness/beta-2` at `9fafe50d`; `scripts/check-lockfiles.sh` and the
`idna_adapter` pin as of #862's head.

## The gap

The relay input rule in `proxenos-mesh-cert` (`relay_entry_input_error`, #862) accepts an address
only in the spelling `url::Url` serializes it to, so that its host is the one
`proxenos_grants::canonical_endpoint_host` derives on a seat: the same parser and the same IDNA
stack. The `idna_adapter` pin's manifest edge lives in `proxenos-grants` alone, and
`scripts/check-lockfiles.sh` holds a lock to the root's url/IDNA stack only when that lock builds
`proxenos-grants` (`IDNA_STACK`).

Locks that build `proxenos-mesh-cert` without `proxenos-grants` resolve a different adapter,
measured at #862's head: `ee/Cargo.lock` 1.2.1 (ICU4X), `crates/proxenos-mesh-cert/fuzz/Cargo.lock`
and `spikes/context-delta/Cargo.lock` 1.2.2; the root and every other lock resolve 1.1.0.

No door runs on a divergent stack today. Every graph that runs one builds `proxenos-grants` and is
checked: the root (mint, the app, the seat), `ios/mesh-cert-ffi` (the phone) and
`spikes/iroh-mesh` (the spike's composer). None of the three divergent graphs calls the rule or a
snapshot builder (searched at #862's head). The gap is a future door built in a graph without
`proxenos-grants`.

## The fix, proposed

Move (or duplicate) the `idna_adapter` edge into `proxenos-mesh-cert`'s manifest, and extend the
`IDNA_STACK` check to every lock that builds `proxenos-mesh-cert`. That re-resolves the three
locks above (`ee/` drops ICU4X), and it changes the normative headline that the pin's edge lives
in `proxenos-grants` (`docs/architecture/invariants.md`, `.claude/rules/docs-tracker.md`), so it
is its own PR, with the operator's approval of the new wording.
