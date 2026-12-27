# docs/decisions/

Architectural Decision Records (ADRs). Each ADR captures a specific decision and the reasoning behind it.

## Format

Each ADR is a markdown file named `NNNN-<short-slug>.md` where `NNNN` is a zero-padded sequence number (`0001`, `0002`, etc.). The slug is a few words describing the decision.

Standard sections:
- **Status:** `Draft | Proposed | Accepted | Superseded | Deprecated` — a single
  token; narrative (ratification detail, implementation notes) goes in other
  header fields (`Ratified:`, `Note:`, …) or the body
- **Date:** when the decision was made, as a bare `YYYY-MM-DD`
- **Superseded-by:** `ADR NNNN` — required when Status is `Superseded`
- **Context:** what problem we're solving
- **Decision:** what we decided
- **Consequences:** what follows from this decision
- **Alternatives considered:** what else we looked at and why we rejected it
- **Related / Supersedes:** pointers to related ADRs and amendments

The header format (H1 + the Status/Date fields) is machine-read: it drives the
generated index below and the GitHub tracking issues (ADR 0025), and is
enforced by `node tools/tracker/tracker.mjs lint` in CI. See
[`tools/tracker/README.md`](../../tools/tracker/README.md) for the exact grammar.

## ADRs vs. amendments vs. PRDs

- **ADRs** are tactical: a single decision with a clear rationale.
- **Amendments** (`docs/architecture/amendments/`) are strategic: they refine the principles that govern the system.
- **PRDs** (`docs/prds/` and `docs/foundation/`) are constructive: they specify what to build.
- **Rulings** ([`rulings.md`](./rulings.md)) are operational: one decision on one question raised during the work, cited by id in commit messages (`Ruling: <id>`); one ledger, newest first, entries immutable.

When the same change touches all three, write the ADR first (decision + rationale), then update the principles via amendment if needed, then update affected PRDs.

## Index

The index between the markers is generated from the ADR files by
`node tools/tracker/tracker.mjs index` — edit the files, not the index. Each
entry reads: ID and title — status. The hidden placeholder lines hold the IDs
not yet filed, so PRs filing ADRs at the same time don't conflict
(`tools/tracker/README.md`).

<!-- tracker:index:begin -->

**[0001](./0001-language-rust.md)** Language choice: Rust — Accepted.

**[0002](./0002-no-local-tcp-boundary.md)** No local TCP boundary, ever — Accepted.

**[0003](./0003-inference-backends.md)** Inference backend selection: oMLX, Lemonade, vLLM — Accepted.

**[0004](./0004-v1-product-pivot-fleet-orchestration.md)** v1 product pivot: fleet orchestration — Accepted.

**[0005](./0005-defer-mesh-to-v2.md)** Defer mesh to v2.0; ship single-machine v1.0 first — Accepted.

**[0006](./0006-platform-with-sandboxed-harnesses.md)** Platform-with-sandboxed-harnesses positioning; agent-OS as continuous evolution — Accepted.

**[0007](./0007-sandbox-session-authority-hardening.md)** Sandbox-session authority hardening: structural sandbox isolation — Accepted.

**[0008](./0008-rootless-by-default.md)** Rootless-first native-Linux backend (root as explicit fallback) — Accepted.

**[0009](./0009-agpl-open-core-and-cla.md)** AGPL open-core licensing + strict contributor assignment (CLA) — Accepted.

**[0010](./0010-coordinator-open-closed.md)** Coordinator open/closed: the zero-knowledge boundary as the licensing line — Accepted.

**[0011](./0011-device-cert-format-and-trust-chain.md)** Device certificate format and trust chain — Accepted.

**[0012](./0012-zero-knowledge-boundary.md)** The zero-knowledge boundary — Accepted.

**[0013](./0013-windows-native-hcs-uvm-backend.md)** The Windows-native sandbox backend: HCS Linux-UVM (the AVF twin) — Accepted.

**[0014](./0014-trust-posture-and-recovery-reservation.md)** Trust posture: hardware-rooted v2 launch, seed-escrow recovery reserved — Accepted.

**[0015](./0015-mesh-transport-iroh.md)** Mesh transport: iroh / dial-by-EndpointId — Accepted.

**[0016](./0016-cert-format-multi-authority-reservations.md)** Certificate format reservations for multi-authority, multi-provenance roots — Accepted.

**[0017](./0017-fleet-inference-data-plane.md)** The fleet inference data plane (`proxenos/inference/1`) — Accepted.

**[0018](./0018-cross-node-model-namespace.md)** The cross-node model namespace (native IDs verbatim, alias-mediated) — Accepted.

**[0019](./0019-mesh-cert-format-v2-relay-set-and-domain-separation.md)** Mesh-cert format v2: the authorized relay set + signature domain separation — Accepted.

**[0020](./0020-embedded-coordinator-serving-in-proxd.md)** The embedded coordinator: the coord serving half in proxd, under the ZDR guard — Accepted.

**[0021](./0021-fleet-ui-daemon-contract.md)** The fleet UI's daemon contract: the mesh-status read + file-mediated relay selection — Accepted.

**[0022](./0022-context-delta-transport.md)** Hash-anchored context-delta transport as a negotiated `proxenos/inference/1` capability — Draft.

**[0023](./0023-linux-microvm-firecracker-backend.md)** The Linux micro-VM sandbox backend: Firecracker (the third VM twin) — Accepted.

**[0024](./0024-no-principles-memory-for-planning.md)** No principles-doc memory for planning sessions — Accepted.

**[0025](./0025-docs-as-source-of-truth-tracker.md)** Docs as source of truth; GitHub issues as a generated mirror — Accepted.

**[0026](./0026-writable-host-mounts-across-vm-tiers.md)** Writable host mounts across the VM tiers: 9p as the share transport (Firecracker daemon-served over vsock; Windows host-served Plan9) — Accepted.

**[0027](./0027-9p-symlink-creation-containment.md)** 9p symlink creation under a target-containment policy (the vendored `p9` TSYMLINK patch) — Accepted.

**[0028](./0028-relay-entitlement-and-subscription-tiering.md)** Relay entitlement & subscription tiering: the voucher trust model (subscription-or-nothing, IAP-first, the AGPL gate / `ee/` source split) — Accepted.

**[0029](./0029-factor-signed-grant-records.md)** Factor-signed grant records (the third authorization plane) — Accepted.

**[0030](./0030-device-identity-returns-to-uuid.md)** Device identity returns to the phone-minted UUID — Accepted.

**[0031](./0031-agent-durable-principal.md)** The agent as a durable principal — Draft.

**[0032](./0032-continuous-capabilities.md)** Continuous capabilities as a second grant class — Draft.

**[0033](./0033-off-box-audit-attestation.md)** Off-box audit attestation — Draft.

**[0034](./0034-runtime-human-approval.md)** Runtime human approval as an authority source — Accepted.

**[0035](./0035-organization-root-of-trust.md)** Organization root of trust as a ceiling authority — Draft.

**[0036](./0036-org-entitlement-and-seat-licensing.md)** Org entitlement and seat licensing: billing an organization without learning who its seats are — Draft.

**[0037](./0037-ssh-egress-rides-connect.md)** SSH egress rides the CONNECT path; the protocol label is a declaration — Accepted.

**[0038](./0038-linux-container-tier-is-opt-in.md)** The Linux container tier is opt-in — Superseded.

**[0039](./0039-every-sandbox-is-a-virtual-machine.md)** Every sandbox is a virtual machine — Accepted.

<!-- ADR 0040: unfiled -->

<!-- ADR 0041: unfiled -->

<!-- ADR 0042: unfiled -->

<!-- ADR 0043: unfiled -->

<!-- ADR 0044: unfiled -->

<!-- ADR 0045: unfiled -->

<!-- ADR 0046: unfiled -->

<!-- ADR 0047: unfiled -->

<!-- ADR 0048: unfiled -->

<!-- ADR 0049: unfiled -->

<!-- ADR 0050: unfiled -->

<!-- ADR 0051: unfiled -->

<!-- ADR 0052: unfiled -->

<!-- ADR 0053: unfiled -->

<!-- ADR 0054: unfiled -->

<!-- ADR 0055: unfiled -->

<!-- ADR 0056: unfiled -->

<!-- ADR 0057: unfiled -->

<!-- ADR 0058: unfiled -->

<!-- ADR 0059: unfiled -->

<!-- ADR 0060: unfiled -->

<!-- ADR 0061: unfiled -->

<!-- ADR 0062: unfiled -->

<!-- ADR 0063: unfiled -->

<!-- ADR 0064: unfiled -->

<!-- ADR 0065: unfiled -->

<!-- ADR 0066: unfiled -->

<!-- ADR 0067: unfiled -->

<!-- ADR 0068: unfiled -->

<!-- ADR 0069: unfiled -->

<!-- ADR 0070: unfiled -->

<!-- ADR 0071: unfiled -->

<!-- ADR 0072: unfiled -->

<!-- ADR 0073: unfiled -->

<!-- ADR 0074: unfiled -->

<!-- ADR 0075: unfiled -->

<!-- ADR 0076: unfiled -->

<!-- ADR 0077: unfiled -->

<!-- ADR 0078: unfiled -->

<!-- ADR 0079: unfiled -->

<!-- ADR 0080: unfiled -->

<!-- ADR 0081: unfiled -->

<!-- ADR 0082: unfiled -->

<!-- ADR 0083: unfiled -->

<!-- ADR 0084: unfiled -->

<!-- ADR 0085: unfiled -->

<!-- ADR 0086: unfiled -->

<!-- ADR 0087: unfiled -->

<!-- ADR 0088: unfiled -->

<!-- ADR 0089: unfiled -->

<!-- ADR 0090: unfiled -->

<!-- ADR 0091: unfiled -->

<!-- ADR 0092: unfiled -->

<!-- ADR 0093: unfiled -->

<!-- ADR 0094: unfiled -->

<!-- ADR 0095: unfiled -->

<!-- ADR 0096: unfiled -->

<!-- ADR 0097: unfiled -->

<!-- ADR 0098: unfiled -->

<!-- ADR 0099: unfiled -->

<!-- ADR 0100: unfiled -->

<!-- tracker:index:end -->

ADRs 0001–0003 were backfilled from conversation history during the 2026-05-21 PRD-package assembly; they capture decisions made earlier in the project's lifetime that hadn't been written up as files until then. The other three were authored during the May 2026 docs-workspace rebuild.

## Numbering policy

ADR numbers are append-only; once assigned, an ADR's number doesn't change. Superseded ADRs keep their original number with the status header updated to `Superseded` and a `Superseded-by:` pointer.
