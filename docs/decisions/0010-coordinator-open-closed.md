# ADR 0010 — Coordinator open/closed: the zero-knowledge boundary as the licensing line

> **Status:** Accepted
> **Date:** 2026-06-23
> **Note:** ee/ scaffolding created at byzantion/2.1 (own workspace, no
> crates); the base coordinator shipped AGPL in-workspace at byzantion/2.1–2.2
> as decided.
> **Amends:** [ADR 0009](0009-agpl-open-core-and-cla.md) decision point 2 (the
> mesh/RoT control plane as a *separate, fully-closed* repository) — see
> Consequences. The rest of 0009 (AGPL core, the HA-CAA assignment, the §2.3
> "any terms" outbound selection, the commercial dual-license) is unchanged and
> load-bearing here.
> **Related:** [ADR 0005](0005-defer-mesh-to-v2.md) (mesh is v2),
> [ADR 0002](0002-no-local-tcp-boundary.md),
> [architecture/licensing-and-contribution.md](../architecture/licensing-and-contribution.md),
> [architecture/invariants.md](../architecture/invariants.md) ("Licensing &
> contribution"), the mesh architecture threads (the three-plane E2EE sketch +
> the Fable 5 review), `future/0022` (cross-host capability token).

## Context

ADR 0009 established AGPL open-core and located the commercial moat in *"the
proprietary mesh / root-of-trust control plane (a separate repo),"* with decision
point 2 keeping that control plane **fully closed** in a **separate repository**,
shielded by copyright ownership + mere aggregation. The subsequent mesh
architecture review (Fable 5) reached the opposite conclusion — AGPL-everywhere-open
is correct, with the commercial line at the multi-user/enterprise features rather
than a closed coordinator. The coordinator's open/closed status thus sat between an
Accepted decision (closed) and a later recommendation (open), and the drift was
flagged as a one-way door requiring resolution **before any coordinator code is
written**. This ADR resolves it.

The decision is not binary "open vs closed coordinator." The coordinator is several
jobs at different trust depths. The **base coordination** — cert distribution,
discovery/signaling, DERP-style relay — handles only metadata and opaque-encrypted
relay traffic, and is exactly what a self-hoster runs. The **multi-user/enterprise
layer** — org→user→device hierarchy, per-seat, advanced policy, multi-user audit,
observability — is commercial value-add that never touches plaintext. The real
question is *where the open/closed line falls* across those jobs.

Two product requirements frame it: (1) prosumer/self-host users must be able to run
the coordinator and get a good local mesh experience with **no** commercial
license; (2) multi-user features and advanced multi-user policy/audit/observability
must be reserved **behind** the commercial license.

## Decision

**The open/closed line is the zero-knowledge boundary.**

1. **The base coordinator is `AGPL-3.0-only` and lives in this repository.** Cert
   distribution, discovery/signaling, and relay — everything a self-hoster needs,
   and everything whose openness the zero-knowledge claim depends on — is AGPL, in
   the main workspace, auditable. A prosumer self-hosts the full personal mesh with
   no commercial license. Because it carries the same license as the core, there is
   no separation rationale and no mere-aggregation question; it is simply part of
   the AGPL workspace.

2. **The multi-user/enterprise layer is the commercial tier: source-available in an
   `ee/` directory in this same repository, under `COMMERCIAL-LICENSE.md`, and
   entitlement-gated.** The org→user→device hierarchy, per-seat seats, advanced
   policy, multi-user audit, and observability live under `ee/` (excluded from the
   default workspace build), carry a `LicenseRef` commercial SPDX header (not
   AGPL), and activate only against a valid entitlement JWT. This is the
   Bitwarden/GitLab pattern — the strongest David-vs-Goliath prior art, already
   cited in 0009.

   > ⚠ **As built under ADR 0028 (2026-07-22):** the first `ee/` crate,
   > `proxenos-entitlementd` (byzantion/10.3), is the entitlement service
   > itself. ADR 0028 decision 4 deliberately did not build the activation-gate
   > machinery (gating the entitlement source on itself is circular), so
   > `future/0039` stays Open and the activation check waits for the second
   > `ee/` crate. The relay entitlement shipped as a signed voucher (P-256, in
   > `proxenos-mesh-cert`; ADR 0028 decision 3), not a JWT. This decision's text
   > is unchanged.

3. **The zero-knowledge boundary is a hard floor on what stays open.** No feature
   whose openness is necessary to verify the coordinator cannot see plaintext (or
   cannot forge mesh trust) may move into the commercial tier, regardless of how
   sellable it is. Product-tiering happens only *above* that floor — on
   metadata-level orchestration, management, and convenience. This is the
   load-bearing rule: it is what distinguishes this decision from a plain
   product-tier split, and what keeps the security thesis from being eroded for a
   sale.

4. **The hosted service is a separate revenue stream** (running the base
   coordinator + the `ee/` layer for customers), independent of source licensing —
   the convenience floor, with self-hosted relays as the free alternative.

## Consequences

- **Amends ADR 0009 decision point 2.** The mesh/RoT control plane is no longer a
  *separate, fully-closed* repository. Its base is AGPL in this repo; its
  commercial layer is a source-available, commercial-licensed `ee/` directory in
  this repo. Of 0009's two shields, only the one that still applies is retained —
  **copyright ownership** (you can license your own work under multiple licenses;
  the HA-CAA assignment from 0009 is precisely what makes the in-repo dual-license
  sound). The *mere-aggregation* shield and the *separate-repository* +
  *cross-repo-invariants* structure are retired and replaced by **intra-repo
  license-boundary invariants**: `ee/` is commercial-licensed and excluded from the
  default build, the AGPL tree never depends on `ee/`, and the `deny.toml`/SPDX
  gates extend to the boundary. 0009 keeps its number and `Accepted` status with an
  `Amended by: 0010 (decision point 2)` pointer.
- **The zero-knowledge claim becomes verifiable rather than asserted.** The
  component that handles certs/discovery/relay is auditable, so "the coordinator
  cannot read your inference data / cannot forge trust" is a checkable property —
  the strong form of the pitch 0009's own rationale rests on (*"auditable openness
  is itself the trust pitch"*).
- **Full self-hostability for prosumers.** AGPL base coordinator + AGPL core = a
  fully self-hostable personal mesh, on-thesis for a sovereignty product, and it
  forecloses the Tailscale-forces-Headscale dynamic (the control plane the
  community would otherwise reimplement is already open).
- **The commercial moat is the `ee/` layer + the hosted service**, reserved by
  AGPL's network clause + the commercial license + entitlement-gating; the
  phone-rooted trust, the brand, and the hosted operation are the durable
  differentiators. Closing the base coordinator would have protected the one
  component that is *not* the differentiator, at the cost of the auditability
  above.
- **Source-available EE is a deliberate, revisable tradeoff.** The `ee/` source is
  visible, not a trade secret. For the open-positioning thesis this is on-brand
  (Bitwarden does exactly this for a zero-knowledge security product) and keeps the
  tree transparent; the cost is that the EE implementation is not secret. A
  specific EE feature that ever needs trade-secret protection can be carved into a
  separate private repo as a **scoped exception**; the default is in-repo
  source-available.
- **`future/0022` (the cross-host capability token) is the primitive that makes the
  open base coordinator safe to federate** — capability-bounded sharing is enforced
  by the signed Ed25519 grant envelope (issuing-node + audience), not by closing
  the coordinator.
- **Downstream updates triggered:** `architecture/licensing-and-contribution.md`
  (the in-repo `ee/` boundary replaces the separate-repo model),
  `architecture/invariants.md` (the intra-repo license-boundary invariants), the
  `deny.toml`/SPDX gates (extend to the `ee/` boundary), the `0009`
  `Amended by` pointer, and the mesh PRDs (the coordinator is built in-repo: base
  AGPL + `ee/` commercial).

## Alternatives considered

- **A — Affirm 0009 (whole control plane closed, separate repo).** The cleaner,
  more direct moat: no one can run an identical control plane, no
  Headscale-for-Proxenos. Rejected because it closes the one component whose
  openness the zero-knowledge claim most depends on — "trust us, our closed
  coordinator is zero-knowledge" is precisely the posture the AGPL decision was
  meant to avoid — and because AGPL + the commercial-EE license already reserve the
  differentiated value, so the closure protects the base coordination logic (not
  the differentiator) at the cost of auditability and self-hostability.
- **B — Open, product-tier line only (the literal Fable 5 read).** Open base
  coordinator + commercial EE, but with the line drawn purely by product tier and
  no hard zero-knowledge floor. Rejected as *under-specified rather than wrong*: it
  produces the same split as this decision for every feature considered today, but
  without the floor it would permit closing a future zero-knowledge-touching
  feature if that feature happened to be enterprise-tier — eroding the security
  thesis for a sale. This decision is B plus the zero-knowledge floor (point 3),
  the guardrail that makes the split principled and durable.
- **Fully-closed EE in a separate private repo (instead of in-repo `ee/`).**
  Stronger trade-secret protection for the EE implementation. Rejected as the
  *default* because it reintroduces the separate-repo/aggregation complexity for
  the entire EE layer and cuts against the transparency thesis; retained as a
  per-feature scoped exception if a specific feature ever warrants it.
