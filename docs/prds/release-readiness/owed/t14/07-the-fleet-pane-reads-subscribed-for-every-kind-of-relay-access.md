# owed/release-readiness/t14/07 — the Fleet pane reads "subscribed" for every kind of relay access

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** later-phase
> **Blocking:** None: the label tells nobody to buy anything. It belongs with the free relays' work (T8).
> **Filed:** 2026-12-27 — the desktop half of t14/06, found in its plan; number assigned by the orchestrator

## The gap

In the desktop app's Fleet pane, a relay's Health column reads "subscribed" whenever this machine holds a valid voucher for the Proxenos relays, and the hover text speaks of a "subscription voucher". The pane does not look at what kind of access it is (`FleetRelays.svelte`, `{#if b.tier}` and `{#if eff && eff.tier}`).

- A mesh that was given access without a purchase reads "subscribed".
- A mesh on the free relays would read it too, once those give out vouchers of their own tier (BASIC).

The label "no access" has a similar gap. A mesh that has access reads it too while its machine holds no valid voucher: none yet, or an expired one.

## Bounds

Display only. The relay decides on admission from the voucher itself, and the label changes nothing there.

A voucher names its tier, PREMIUM or BASIC, and the pane already receives that number. It does not say whether the access was bought or given, so the pane cannot tell those two apart.

## Candidate fix

A label that is true for each tier, "has access" for example, with a hover text that names the tier and the end date. The words are the operator's. A test pins the label for each tier and for a number that the app does not know.

The same change decides whether a missing or expired voucher gets a label of its own.

To mend in the same change: twelve places outside the app still call the pane's banner the "subscribe banner", or say that an `entitlement:` refusal "may suggest subscribing". Since t14/06 the banner says that the relays refused the mesh, and suggests no purchase. The behaviour they describe is right; only the name is old. The phase records keep it.

- `crates/proxenos-mesh/src/supervisor.rs`: six comments (lines 1304, 2690, 4860, 9260, 9378 and 20029 at the filing; two of them break the line inside the name).
- `crates/proxenos-agora/tests/coord/local_twin.rs`: two comments (39, 987) and the text of one assertion (382).
- `proto/ipc.proto`: two comments (380, 404).
- `tools/m105a/stand-up.sh`: one comment (13, over the line break).
