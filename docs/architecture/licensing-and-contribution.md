# Licensing & contribution

How Proxenos is licensed, why the open core and the commercial service can
coexist, and the rules that keep the two from contaminating each other. This is
the design narrative; the normative rules live in [`invariants.md`](invariants.md)
→ "Licensing & contribution", and the decision is recorded in
[ADR 0009](../decisions/0009-agpl-open-core-and-cla.md).

## Open core

This repository is the **open core**, licensed **AGPL-3.0-only**. It is genuine
OSI/FSF open source: anyone may use, modify, and self-host it, including
commercially. AGPL's network-use clause (§13) closes the "SaaS loophole" — a
party that runs a *modified* core as a network service must offer that service's
users the corresponding source — which keeps a larger competitor from running a
closed, improved fork as a service.

The monetized **mesh / root-of-trust control plane** is a *separate, proprietary*
product that lives in its **own repository**. It reaches the core only over the
core's existing IPC / control-channel boundary — a separate process across a
general interface — never by linking the core into a proprietary binary or
vendoring its source. Revenue comes from that service plus a commercial license
(below); the core's job is adoption, auditability, and trust.

## Why the proprietary service is not "infected" by AGPL — two shields

A common worry: "if my service builds on AGPL code, doesn't AGPL force me to open
it?" No — for two independent reasons, either of which suffices:

1. **Ownership.** AGPL's obligations are conditions on the grant to *licensees*.
   The copyright holder is not its own licensee, so the copyleft does not bind
   the holder's use of its own code. This is the legal basis on which every
   open-core company runs a closed service on its own AGPL core. It holds only
   for code the project *owns* — which is why the CLA (below) consolidates
   ownership of every contribution.
2. **Mere aggregation.** Even setting ownership aside, copyleft reaches
   *derivative/combined* works, not *separate* programs that merely communicate.
   A service running as its own process and talking to the core over a general
   IPC interface is an independent work; AGPL §13 only ever compels disclosure of
   *the core's* corresponding source, never the separate service's.

Ownership is the primary shield for the project's own service; separation is the
backup (and the shield that also protects third parties and future
contributions). Proxenos's daemon-plus-IPC architecture already sits on the clean
side of the "separate work" line, so the separation shield costs no
re-architecting.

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
- The **protective invariant is CLA *coverage***, not the flavor. The bot records
  per-contributor which agreement was signed, so the flavor may evolve (on
  evidence of contributor friction — PR sign-off drop-off) without ever leaving a
  gap. Trigger on data, not anticipation.

**The load-bearing selection (§2.3 "Outbound License").** Harmony separates *who
owns* the contribution (the assignment, §2.1/2.2) from *what the project promises
contributors it will do with the aggregate* (§2.3). These are orthogonal. If §2.3
is set to "OSI/FSF-approved licenses only," the project owns every line **and
still cannot** place it in the proprietary service or sell a commercial license —
it has contractually promised otherwise. Proxenos therefore selects the **§2.3
"any terms"** option (the project may license under any terms, including
proprietary), and **carries that selection forward identically** if it relaxes to
HA-CLA (whose §2.3 has the same trap). This is the one CLA detail that is
make-or-break; everything else is hygiene.

## Cross-repo rules (normative — enforced as invariants)

The full rules are in [`invariants.md`](invariants.md); in summary, the future
service repository must:

- live in a **separate repository** (never added to this workspace);
- talk to the core **only over the IPC boundary** (separate process, general
  interface) — never link the core as a library, never vendor or copy core
  source;
- and the **core never depends on the service** (the dependency arrow is
  service → core, over the wire; the core builds and runs with the service
  absent).

No proprietary (non-AGPL) code belongs in this repository. These rules protect
the separation shield and keep the option to take core contributions clean.

## Per-file headers and the dependency gate

Every authored `.rs` under `crates/` begins with an SPDX header
(`// SPDX-License-Identifier: AGPL-3.0-only` + a copyright line), so a file copied
out of the repo carries its license with it — making contamination visible.
`third_party/` keeps its upstream license and is never AGPL-headered (see
[`NOTICE`](../../NOTICE)). Dependencies must be redistributable under AGPL
outbound (permissive, or GPL/AGPL-compatible); `deny.toml` (`cargo deny check
licenses`) is the gate.

## Pre-release

The relicense ships the CLA, commercial-license, and security docs as
*scaffolds* (drafts + placeholders + a wired-but-unarmed CLA bot). The
finalize-and-arm steps before going public are tracked in
[`docs/release-engineering-followups.md`](../release-engineering-followups.md) →
"Licensing & legal go-public items".
