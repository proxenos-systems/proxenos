# ADR 0009 — AGPL open-core licensing + strict contributor assignment (CLA)

> **Status:** Accepted
> **Amended by:** [ADR 0010](0010-coordinator-open-closed.md) (decision point 2)
> **Date:** 2026-06-03
> **Related:** [ADR 0005](0005-defer-mesh-to-v2.md) (the mesh is the future proprietary surface), [architecture/licensing-and-contribution.md](../architecture/licensing-and-contribution.md), [architecture/invariants.md](../architecture/invariants.md) ("Licensing & contribution"), [architecture/landscape.md](../architecture/landscape.md), and the root `LICENSE`, `CONTRIBUTING.md`, `CLA-individual.md` / `CLA-entity.md`, `COMMERCIAL-LICENSE.md`, `NOTICE`, `deny.toml`.

## Context

Proxenos shipped its foundation phases under the **Functional Source License 1.1 (Apache-2.0 future)** — source-available, non-OSI, converting to Apache after two years. As the project moves toward a product, the licensing has to support three things FSL does not:

1. **Genuine OSI/FSF open source.** Proxenos is a *security substrate*; auditable openness is itself the trust pitch, and the market position against the incumbent agent-sandbox stacks (MS MXC, NVIDIA OpenShell — see `docs/architecture/landscape.md`) is "the rigorous *open* one." A source-available license undercuts that and is procurement/foundation-hostile.
2. **A moat against a larger competitor running a closed competing service.** AGPL's network-use clause (§13) closes the SaaS loophole that plain GPL leaves open: a party running a *modified* core as a service must offer that service's users the corresponding source.
3. **A sellable commercial exception.** The revenue model is the proprietary mesh / root-of-trust control plane (a separate repo) plus a commercial license for organizations that cannot meet AGPL. This is the open-core shape with the strongest David-vs-Goliath prior art (Bitwarden, Grafana, MongoDB-Atlas).

The open-core model only holds if the project controls the copyright in every contribution — you can only dual-license what you own, which a DCO does not provide.

## Decision

1. **The core (this repository) is licensed `AGPL-3.0-only`.** The full FSF text is in `LICENSE`; the SPDX `license` field carries it in Cargo metadata (`license.workspace = true`, never `license-file`); every authored `.rs` gets an SPDX header.
2. **The proprietary mesh/RoT service is a separate repository** that communicates with the core only over the IPC boundary (separate process, general interface). It stays closed by two independent shields — the project's copyright ownership (copyleft binds licensees, not the owner) and mere aggregation — encoded as cross-repo invariants. **(Amended by [ADR 0010](0010-coordinator-open-closed.md): the control plane is now in-repo — an AGPL base coordinator in this workspace plus a source-available, commercial-licensed `ee/` layer split at the zero-knowledge boundary; the separate-repository + mere-aggregation structure is retired, and only the copyright-ownership shield is retained.)**
3. **Contributions require a strict CLA: the Harmony Contributor Assignment Agreement (HA-CAA)** — contributors assign copyright (with a license-back so they keep full use of their own work). We start at assignment because it is the *reversible* direction: relaxing later to the lighter HA-CLA never un-assigns prior contributions, whereas the reverse would require re-papering every prior contributor. The protective invariant is CLA *coverage*, not the flavor.
4. **The Harmony §2.3 "Outbound License" option is "any terms," never OSI/FSF-approved-only.** This is distinct from — and load-bearing beyond — the assignment: §2.3 is the project's promise to contributors about *outbound* licensing of the aggregate, and the OSI-only variant would bar the commercial dual-license and the proprietary service *despite full ownership*. The selection is carried forward identically if the CLA relaxes to HA-CLA.
5. **A commercial dual-license** is offered to AGPL-averse embedders/operators (`COMMERCIAL-LICENSE.md`).

## Alternatives considered

- **Keep FSL, or move to BSL / PolyForm-NC.** Source-available, not OSI open source — fails (1), with procurement/foundation friction and a weaker community signal. PolyForm/BSL gate *commercial use*, which monetizes the core directly at the cost of the adoption that feeds the network effects — the opposite of the "core = adoption fuel, moat = service" thesis.
- **MPL-2.0 / LGPL.** File-/library-scope copyleft — too easy to embed in a proprietary product without reciprocity; a weaker moat than AGPL.
- **GPL-3.0.** No network-use trigger — leaves the SaaS loophole AGPL closes; fails (2).
- **Permissive (Apache/MIT) open-core (the Tailscale shape).** Viable; chosen against because AGPL's copyleft + auditable-openness fits a *security* product better and preserves the commercial-exception revenue from the can't-take-copyleft crowd.
- **DCO only.** Certifies provenance but grants no relicensing right — cannot back the commercial dual-license. Insufficient.
- **HA-CLA (license grant) from the start.** Equally hole-free for dual-licensing, but forecloses an easy later upgrade to assignment; start strict since loosening is the reversible direction.

## Consequences

- Every authored `.rs` under `crates/` carries a `// SPDX-License-Identifier: AGPL-3.0-only` header; `third_party/` keeps its upstream license (`NOTICE`), and a restored MIT/Apache text closes the prior arcbox attribution gap.
- A `deny.toml` license gate enforces that all dependencies are AGPL-outbound-compatible (`GPL-2.0-only` and SSPL/BUSL/NC variants excluded).
- Contributions are gated by a CLA bot; reviewers must not merge uncovered contributions; the §2.3 "any terms" selection must be preserved across any flavor change.
- Cross-repo invariants protect the open/proprietary boundary: separate repo, IPC-only, no linking/vendoring of core source, core-never-depends-on-service, no proprietary code in this repo.
- The founder/project must retain copyright control for the model to hold; an IP assignment to the project entity (the Delaware PBC) happens at its formation. *(Status 2026-07-09: happened as planned — effected at formation by the founder RSPA's §2 IP-assignment clause, executed 2026-06-22, rather than a standalone assignment agreement; headers flipped to Proxenos Systems PBC at `0.16.1`.)*
- The CLA, commercial-license, and security docs ship as scaffolds (drafts + placeholders + a wired-but-unarmed CLA bot); the finalize-and-arm steps before going public are tracked in `docs/release-engineering-followups.md` → "Licensing & legal go-public items".
