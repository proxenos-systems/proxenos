# Licensing & contribution

How Proxenos is licensed, why the AGPL open core and the in-repo commercial `ee/`
tier can coexist in one repository, and the license-boundary rules that keep them
cleanly separated (ADR 0010). This is
the design narrative; the normative rules live in [`invariants.md`](invariants.md)
→ "Licensing & contribution", and the decisions are recorded in
[ADR 0009](../decisions/0009-agpl-open-core-and-cla.md) (AGPL open-core + CLA) and
[ADR 0010](../decisions/0010-coordinator-open-closed.md) (the coordinator open/closed
line, which amends 0009's separate-closed-repo model to the in-repo `ee/` boundary
described below).

## Open core

This repository is the **open core**, licensed **AGPL-3.0-only**. It is genuine
OSI/FSF open source: anyone may use, modify, and self-host it, including
commercially. AGPL's network-use clause (§13) closes the "SaaS loophole" — a
party that runs a *modified* core as a network service must offer that service's
users the corresponding source — which keeps a larger competitor from running a
closed, improved fork as a service.

The monetized **mesh / root-of-trust control plane** lives in **this same
repository**, split at the zero-knowledge boundary (ADR 0010). Its **base
coordinator** — cert distribution, discovery/signaling, DERP-style relay,
everything a self-hoster needs and everything whose openness the zero-knowledge
claim depends on — is **AGPL-3.0-only** in the main workspace, so a prosumer
self-hosts the full personal mesh with no commercial license. Its **multi-user /
enterprise layer** — org→user→device hierarchy, per-seat, advanced policy,
multi-user audit/observability — is the commercial tier: source-available under an
**`ee/` directory**, carrying a commercial `LicenseRef` SPDX header (not AGPL),
excluded from the default workspace build, and activated only against a valid
entitlement JWT (the Bitwarden/GitLab open-core shape). Revenue comes from that
`ee/` layer plus the hosted service and a commercial license (below); the core's
job is adoption, auditability, and trust. (`ee/` is in the tree as its own cargo
workspace; its first crate, `proxenos-entitlementd`, is ADR 0028's entitlement
service.)

## Why the commercial `ee/` layer can live in-repo — the copyright-ownership shield

A common worry: "if the `ee/` layer ships in the same repository as AGPL code,
doesn't AGPL force it open too?" No. AGPL's obligations are conditions on the grant
to *licensees*; the copyright holder is not its own licensee, so the copyleft does
not bind the holder's use of its own code. This is the legal basis on which the
project licenses the *same* tree two ways — the AGPL crates to the public, the
`ee/` directory under a commercial `LicenseRef` — and it holds only for code the
project *owns*, which is why the CLA (below) consolidates ownership of every
contribution. Copyright ownership is the one shield that survives the move in-repo.

The older model (ADR 0009) leaned on a *second* shield — **mere aggregation**, the
doctrine that copyleft reaches derivative/combined works but not *separate*
programs that merely communicate — to keep a closed control plane in its own
repository. ADR 0010 retires that shield along with the separate repo: with the
coordinator in-repo and dual-licensed under the project's own copyright, there is
no separate-work line to defend and no aggregation question to answer. The `ee/`
directory is simply a differently-licensed part of a tree the project owns.

**The zero-knowledge boundary is the line, and it is a hard floor.** What stays
AGPL is not a matter of taste: every component whose openness the zero-knowledge
claim depends on — cert distribution, discovery/signaling, relay — is AGPL in the
main workspace, so "the coordinator cannot read your inference data and cannot
forge mesh trust" is a *checkable* property rather than an asserted one. No
zero-knowledge-critical code may move into `ee/`, regardless of how sellable it is;
product-tiering happens only *above* that floor, on metadata-level orchestration,
management, and convenience (ADR 0010, decision point 3).

## Dual-licensing, and why it requires the CLA

Because the project controls the copyright, it can license the *same* core under
**both** AGPL-3.0-only (to the public) **and** a **commercial license** (to
organizations that cannot meet AGPL — embedders, closed-service operators,
AGPL-averse enterprises; see [`COMMERCIAL-LICENSE.md`](../../COMMERCIAL-LICENSE.md)).

This only works if the project owns/controls *all* contributed copyright — you
can only license what you own. Hence **every contribution requires a signed CLA**
that grants the project the right to license the contribution under any terms. A
**DCO** sign-off is *not* sufficient (it certifies provenance under the existing
license but grants no relicensing right).

## The CLA: HA-CAA now, with a relax path — and the §2.3 trap

Proxenos uses the **Harmony Contributor Assignment Agreement (HA-CAA)**:
contributors assign copyright to the project (with a license-back so they keep
full use of their own work). This is deliberately the *strict* end:

- It is the **reversible direction.** Relaxing later to the lighter **HA-CLA**
  (a license + relicensing grant) is clean — assignment is sticky in the
  project's favor, so changing the CLA for *future* contributors never un-assigns
  what is already assigned. The reverse (license → assignment) would require
  re-papering every prior contributor, so we start strict.
- The **protective invariant is CLA *coverage***, not the flavor. The app records
  each contributor's individual agreement, and an employer's entity agreement is
  filed by hand before that person's pull request merges, so the flavor may evolve
  (on evidence of contributor friction — PR sign-off drop-off) without ever
  leaving a gap. Trigger on data, not anticipation.

**The load-bearing selection (§2.3 "Outbound License").** Harmony separates *who
owns* the contribution (the assignment, §2.1/2.2) from *what the project promises
contributors it will do with the aggregate* (§2.3). These are orthogonal. If §2.3
is set to "OSI/FSF-approved licenses only," the project owns every line **and
still cannot** place it in the commercial `ee/` tier or sell a commercial license —
it has contractually promised otherwise. Proxenos therefore selects the **§2.3
"any terms"** option (the project may license under any terms, including
proprietary), and **carries that selection forward identically** if it relaxes to
HA-CLA (whose §2.3 has the same trap). This is the one CLA detail that is
make-or-break; everything else is hygiene.

## Intra-repo license-boundary rules (normative — enforced as invariants)

The full rules are in [`invariants.md`](invariants.md); in summary, the in-repo
`ee/` layer (in the tree; its first crate is `proxenos-entitlementd`) must:

- carry the commercial **`LicenseRef`** SPDX header (not AGPL) on every authored
  file, and be **excluded from the default workspace build** (the AGPL workspace
  builds, tests, and ships without it);
- respect a **one-way dependency edge** — `ee/` may depend on AGPL crates, but
  **no AGPL crate may depend on `ee/`** (the open core builds and runs with `ee/`
  entirely absent);
- never hold **zero-knowledge-critical** code — cert distribution, discovery, and
  relay stay AGPL in the main workspace and never move into `ee/` (the hard floor
  of ADR 0010).

When `ee/` is first created, the license gates extend to the boundary: `deny.toml`
accepts the commercial `LicenseRef` for `ee/` paths while the AGPL tree keeps
requiring the `AGPL-3.0-only` header, the dependency-license gate stays green for
both, and the one-way dependency edge is enforced. The copyright-ownership shield
(the CLA) is what keeps the in-repo dual-license sound.

## Forward-compat: the open-core boundary is additive, never subtractive

The v1.0 single-machine core deliberately pre-builds the multi-user / mesh /
org-shaped seams as **dormant additive extension points**, so the commercial
boundary is an architectural fact, not a later subtractive retrofit that would
cripple the open core and burn self-hoster goodwill. The load-bearing seams (all
already present and stable at `0.8.x`):

- **The audit actor model** — every consequential record carries the
  `(actor_user, actor_session, actor_task, actor_sandbox)` tuple; the `Requestor`
  enum (Amendment 03's design, not yet a code type — the as-built seam is the
  tuple + a threaded requestor parameter) arrives `#[non_exhaustive]` at the v2
  mesh ingress so the `FleetPeer` variant lands non-breaking (the cross-node
  audit-aggregation seam — see Amendment 03, `future/0022`).
- **`NodeId` + `CrossNodeBackendView`** — the sole cross-node projection, which
  structurally omits node-local `endpoint_url`; v1.0 never builds these (single
  node).
- **`BindingTarget::User` + `owner_user`** ("capabilities never cross users") —
  the team-credential-brokering arm.
- **The `UserStatus` / `AuthMethod` (`#[non_exhaustive]`, "future SSO/WebAuthn") /
  `RoleBinding` substrate** — the multi-user identity substrate (Principle 1).
- **Additive, never subtractive — the org-shaped value lands in `ee/`** (ADR-0009
  + ADR-0010): cross-node audit aggregation, team credential brokering, SSO, and
  fleet policy are built ON TOP in the in-repo `ee/` layer, which may depend on the
  AGPL crates (the one-way edge; no AGPL crate depends on `ee/`) — never carved OUT
  of the core. The IPC wire remains the runtime boundary the daemon already
  exposes; ADR 0009's "separate repo, IPC-only, no linking" requirement is retired
  by ADR 0010.

**What is NOT in the core, and is not planned to be.** There is no runtime
license key, seat count, active-user counter, tenant gate, or entitlement check
anywhere in the daemon (verified at `0.8.0`). The only single-user enforcement is
`IdentityError::AutoCreateRefused` — a structural refusal to silently
auto-provision a second OS identity — which is identity hygiene, **not** a
license check. Monetization per ADR-0009 / ADR-0010 / Amendment 03 is the **v2.0
mesh / hosted coordination tier** — the in-repo `ee/` layer plus the hosted
service (cross-machine inference + fleet coordination; paid tiers tied to mesh
infrastructure costs), **not** a single-machine per-seat gate;
v1.0 single-machine is genuinely free and multi-user-capable by design. (This
reconciles a recurring mis-statement — that "the daemon refuses >1 active user
without a license" — which has no committed ADR and is not implemented.) If a
single-machine seat licence ever became a chosen direction it would be a NEW gate
added ON TOP of the existing `UserId` / `SessionId` tuple + the
`AutoCreateRefused` path, requiring zero carve-out from the core.

## Mobile app licensing (decision)

> Decided 2026-07-03. This is the canonical statement; the iOS/Android app plan
> (forthcoming) references it, and the CAA corollary is mirrored in
> [`CONTRIBUTING.md`](../../CONTRIBUTING.md).

The iOS and Android apps ship AGPL-3.0-only, same as core. Source-available is
rejected: it forfeits F-Droid, reads as a tell on precisely the most
trust-sensitive component, and buys nothing the platforms don't already provide —
App Store terms are incompatible with (A)GPL obligations (VLC precedent), so a
third party cannot lawfully distribute this code through Apple's store regardless.
The dual-license reservation for managed hosting is enforced by copyright plus
platform terms, not by a restrictive license.

Corollary, load-bearing: HA-CAA is a distribution prerequisite for the app repo,
not merely relicense optionality. Our own App Store build is clean only while
Proxenos Systems PBC holds complete copyright in the app; a single unassigned
outside patch makes the store binary an infringement of the contributor's rights —
the exact VLC failure. No outside contribution merges without an executed HA-CAA;
enforce in CI alongside SPDX checks.

Auditability is delivered by engineering, not license text: reproducible builds
and published build attestation mapping each store binary to its tagged source are
first-class deliverables of the app plan.

Managed-tier build gate: the coordinator may require first-party signed/attested
builds (App Attest / Play Integrity, key attestation) for the managed mesh tier
only. The sovereign tier pairs any client by design; a user knowingly running a
fork against their own relay is out of scope. This scope line is deliberate —
narrowing it later would be the tivoization drift this product exists to oppose.

Anti-clone weight in the stores rests on the PROXENOS mark (unchanged: file before
private beta) and copyright standing, not the license.

## Per-file headers and the dependency gate

Every authored `.rs` under `crates/` begins with an SPDX header
(`// SPDX-License-Identifier: AGPL-3.0-only` + a copyright line), so a file copied
out of the repo carries its license with it — making contamination visible.
`third_party/` keeps its upstream license and is never AGPL-headered (see
[`NOTICE`](../../NOTICE)). Dependencies must be redistributable under AGPL
outbound (permissive, or GPL/AGPL-compatible); `deny.toml` (`cargo deny check
licenses`) is the gate.

## Pre-release

The relicense shipped the CLA, commercial-license, and security docs as
*scaffolds* (drafts + placeholders + a wired-but-unarmed CLA bot). The CLA
texts are now final (the Harmony HA-CAA with Section 2.3 Option Five); arming
the CLA at the flip, through the hosted CLA Assistant app, and the other
go-public steps are tracked in
[`docs/release-engineering-followups.md`](../release-engineering-followups.md) →
"Licensing & legal go-public items".
