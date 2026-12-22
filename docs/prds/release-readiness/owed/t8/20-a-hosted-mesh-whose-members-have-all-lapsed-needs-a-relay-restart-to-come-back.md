# owed/release-readiness/t8/20 — A hosted mesh whose members have all lapsed needs a relay restart to come back

> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** cost
> **Blocking:** After 1.0 (operator, 2026-12-21).
> **Filed:** 2026-12-21 — the relay-server lane (owed wave 1), from t13/111's plan; the operator accepted the limitation and asked for this item (rr-agora-lapsed-mesh-1)

## The gap

Read from the code, not run. Since `owed/release-readiness/t13/111`'s fix, agora judges a member at the
clock, so a member whose certificate has lapsed is refused. When EVERY member of a hosted mesh has
lapsed, nobody is left who can publish the renewed member list there:

- `MeshSlot::admits_session` (`crates/proxenos-agora/src/slots.rs`) refuses every lapsed member, and a
  machine only the renewed list names is not a member yet.
- `MeshSlot::is_warming` needs an empty membership. The slot still holds the lapsed list, so its warming
  window does not open again.
- `SlotRegistry::prune` drops an idle slot once its entitlement horizon is `PRUNE_SLACK_SECS` (7 days)
  past. `admit_entitlement` (`access.rs`) moves that horizon forward for every valid voucher before it
  asks about membership, so machines that keep trying with fresh vouchers keep the slot from being dropped.

It matters when one ceremony minted a mesh's certificates, because they then lapse together.

**What a restart costs.** It drops every other mesh's connections on that relay, and clears every mesh's epoch floor.

## Bounds

One member still current is enough: it can publish. A boot-seeded mesh comes back with a
newer boot file and SIGHUP. The snapshot door (`[relay.entitlement.door]`) can take the list from a
machine that list names, but it is off by default and no relay runs it before its security review. Every
machine of such a mesh needs the renewed list copied onto it in any case, because the machines refuse one
another too.

## Candidate fix

A way for one fully lapsed hosted mesh to take its renewed list without a restart and without touching
any other mesh, with a pin that a mesh with one current member is unaffected.

Candidates, none chosen:

- Run the snapshot door, once it has had its security review. It already does this; no new mechanism.
- An operator action on the relay box that drops one named slot, so that it starts empty and warms.
- Let a fully lapsed slot warm again by itself. This reopens the relay to any holder of that mesh's
  voucher at every full lapse, for `warming_secs` at a time. It was put to the operator as option B on
  2026-12-21 and not picked.

Related:

- `owed/release-readiness/t13/111` (the fix that made this visible) and `t13/110` (no warning before the
  certificates lapse, which would make a full lapse rarer).
- ADR 0028 and its door amendment; the agora README's clock section, which lists the ways back.
