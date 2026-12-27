# owed/release-readiness/t13/64 — public relays and the entitlement hosts move to US regions

> **Status:** Owed
> **Kind:** deferred-feature
> **Owed-because:** cost
> **Blocking:** **Gate BETA, outside distribution** (PRD DIST-2): before the first distribution
> outside the PBC (external TestFlight, outside beta bundles), every beta relay runs in a US
> region and the beta entitlement host has moved. Its production part (the production
> entitlement host and relays) closes at the `future/0325` redeploy (Gate RELEASE).
> **Filed:** 2026-11-09 — the rr-owed-filing builder, from the operator's decisions of 2026-11-08 (scope widened that evening by the operator's picks and the arbiter's wording notes); the US-only beta relays by the operator's word of 2026-11-09; number assigned by proxenos-cf

## What is owed

- **Public relays run in Hetzner US regions.** Before the first external TestFlight build, the
  beta relays are US relays only (operator, 2026-11-09).
- **Both entitlement hosts move to the US.** Production moves at the `future/0325` redeploy. Beta
  moves with this item.
- **fsn1 leaves every ring an outside user rides.** After the t13/64 move it is used only for
  development and internal work. It stays the production relay only until production moves to
  the US under t13/64. No beta relay stays outside the US: internal and external TestFlight
  testers alike connect through the US beta relays, since both use the beta bundle and the beta
  ring (operator, 2026-11-09).
- **The new US relays carry the entitlement host's voucher-issuer pin.** Each relay pins the
  issuer, and a pin names no relay.
- **The app's default managed-relay set names the US relays.**
  *(2026-12-26: dropped for the beta, rr-operator-177-180; open for production.)*
- **Each new relay carries the memory limit and the firewall rule.** Its unit has `MemoryMax` and
  `MemorySwapMax` as in `docs/beta/proxenos-agora-beta.service`, read back after the start. Its
  firewall admits no UDP port but 7842, that one with a per-source limit on new flows, and the
  snapshot door's while a door runs; `[coordinator]` has `lan_discovery = false`. When the hosts
  are described as code, these settings move there (operator, 2026-12-22).

## Fixed points

- **The entitlement host names are permanent:** `entitlement.proxenos.systems` and
  `entitlement.beta.proxenos.systems`. The app refuses redirects (beta-2 `ios/README.md:66-73`),
  so a move repoints DNS only and never renames a host.

## Open for the operator (this item's plan): issuer-key custody

Either each new host generates its own issuer key on the box, never copied (beta-2
`docs/prds/release-readiness/README.md:569`), and the relays re-pin to it; or a custody change.
The production key gets the same read at the `future/0325` redeploy.

## The switchover on the enforcement-on seats (mac-dev, odin-dev): a candidate sequence

1. Lower the DNS TTL ahead of the move.
2. Check each seat's entitlement URL and managed relay suffixes.
3. Repoint DNS, then re-pin the relays at once.
4. In the gap, live connections keep working. New relay connections are refused until the seat's
   forced voucher refresh and rebind, each at most once per 10 minutes per relay
   (`FORCED_REFRESH_MIN_INTERVAL_SECS = 600`, `crates/proxenos-mesh/src/supervisor.rs:1122`).
5. A seat that stays stuck gets a proxd restart.

No key overlap, on either ring (operator, 2026-11-09): each relay switches to the new key alone,
and step 4's gap is accepted. Relays could admit two pinned issuers (`issuer_pubs`,
`crates/proxenos-agora/src/config.rs:240-250`; tested at `crates/proxenos-agora/src/access.rs:839-850`),
but that overlap is not used. This matches `future/0325` step 4 (operator ruling, 2026-11-04),
which removes the old key's file, with no overlap, for a possibly exposed key.

## Dated note (2026-11-27): the beta part, bullet by bullet

This item stays Owed: its production part closes at the `future/0325` redeploy
(Gate RELEASE).

- **The beta relays run in the US, and none outside it: shown.** W2
  (2026-11-10 and 11) built the beta relay on a new host in Hetzner's US West
  location (`docs/beta/operator-runbook.md`, "As run in W2: two dedicated US
  hosts"). On 2026-11-27 the operator read in the cloud console that the one
  beta relay runs in a US region (rr-dist2-us-hosts-1), and the orchestrator
  read that public DNS resolves `usw1-1.relay.beta.proxenos.systems` to that
  server.
- **The beta entitlement host moved to the US: shown,** by the same sources;
  public DNS resolves `entitlement.beta.proxenos.systems` to it.
- **fsn1 leaves every ring an outside user rides: shown for the beta relays
  only.** No beta host is built in fsn1 (rr-w2-rehearsal-region-1), and the one
  beta relay is the US one above. The rest of the bullet follows production's
  move.
- **The US relays carry the entitlement host's voucher-issuer pin: NOT
  SHOWN.** No source for it is cited here.
- **The app's default managed-relay set names the US relays: NOT SHOWN.** No
  source for it is cited here. What the tree does show is the beta
  seat-config template: its managed suffix is
  `relay.beta.proxenos.systems` (`docs/beta/seat-config.toml:17`) and its
  coordinator's relay is `https://usw1-1.relay.beta.proxenos.systems` (`:24`).
  Both steps not shown are `owed/release-readiness/t13/107`.
  *(Note, 2026-12-26: settled. The default managed-relay set is dropped, and the
  issuer pin is shown; `owed/release-readiness/t13/107` says how.)*
- **Issuer-key custody ("Open for the operator"): answered for the beta.**
  `future/0325`, filed on the operator's ruling of 2026-11-04, requires of each
  ring's new entitlementd its own `keygen`, an old issuer key file that was
  never copied, and relays that pin only the new public key. The PRD's custody
  table says the beta issuer key is generated on the entitlement host, never
  leaves it and has no backup. The runbook's "As run in W2" note says W2 ran
  Part A's commands, A3's `keygen` among them, on the new host.
