# owed/release-readiness/t13/83 — adding a mesh member needs that member's private keys on the composing machine

> **Status:** Owed
> **Kind:** deferred-feature
> **Owed-because:** later-phase
> **Blocking:** Tester onboarding beyond the operator and the first testers the operator sets up
> by hand. Provisional: the operator confirms or relaxes it when the phone-side compose plan
> returns with a size (rr-compose-path-1). Not a Gate BETA criterion; does not gate W3.
> **Filed:** 2026-11-11 — proxenos-cf, from the operator's ruling rr-compose-path-1 of 2026-11-11
> and the arbiter's reading of the code at beta-2 `bcd2b08d`; number assigned by proxenos-cf

## The requirement

A member can be added to a mesh snapshot without that member's private keys on any composing
machine: the composer takes the member's public identity (transport endpoint id, and a
capability public key where the member needs one) and nothing secret.

## The gap

- **A mesh that uses a paid relay must list the relay's coordinator as a member of its own
  snapshot.** Membership is symmetric admission: the seat's own hook must admit agora, so a
  tenant snapshot names the coordinator as an ordinary member. A voucher alone is not enough
  (`docs/prds/byzantion/phase-10-billing-and-subscription.md:1382-1385`; the test
  `two_meshes_fill_isolated_slots_and_cross_slot_is_refused` states it). Hosted mode refuses to
  start without a coordinator (`crates/proxenos-agora/src/lib.rs:106-117`).
- **The only composer of new members needs their secret files.** `mesh-root compose-request
  --new <name>` demands `--mint` (generate fresh keys on the composing machine) or `--adopt`
  (use keys already copied there) (`spikes/iroh-mesh/src/compose_keys.rs:85-91`, `:144-160`, at
  beta-2 `bcd2b08d`). No path takes public values alone.
- **No other composer adds members.** The desktop app's composer
  (`app/src-tauri/src/ceremony.rs`) never emits a new member. The phone composes nothing, by a
  search of the iOS sources, not a full read; the design session confirms it first.

So an outside tester's mesh cannot name the beta relay's coordinator (agora-beta) without a
private key that lives only on the relay; and adding any running seat copies its private keys to
the composing machine.

## What is owed

1. **End state: phone-side compose** — add a member by its public identity (the relay's
   coordinator included), create a first mesh, and default grants; iOS first, the Android root
   app kept in step. A design session after W3, plan first (rr-compose-path-1, item 1).
2. **Interim, conditional:** a `mesh-root` compose option that takes public values, built ONLY if
   the design plan's size says onboarding would otherwise wait too long (item 4).

## Related

- `owed/release-readiness/t13/64` (PRD DIST-2): the beta relays this dependency is tracked
  against.
- Operator ruling rr-compose-path-1 (the rulings ledger fragment).
