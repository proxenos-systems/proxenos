# future/0150 — `grant.denied` rows for a sandbox's sign carry no `actor_sandbox`

> **Status:** Open
> **Kind:** defect
> **Severity:** minor
> **Blocking:** Not blocking; the attribution is recoverable, just not
> structural. When the agent broker refuses a sandbox's sign, it writes two
> rows: `agent.request{outcome refused, reason no_matching_grant,
> sandbox_id …}` and `grant.denied{ssh-signing, no_matching_grant}`. The
> `grant.denied` envelope's four actor columns are all empty, so the denial
> joins to the sandbox only by sequence adjacency to the `agent.request` row.
> Seen on every refusal in the Hermes demo (S1, S2, and S3 beat 4B:
> `grant.denied` 244355 beside `agent.request` 244356). The invariant is
> "every consequential audit event carries a requestor"; a grant denial is
> consequential, and the requestor is known at the site.
> **Trigger:** any tool that reads grant denials per sandbox (the app's
> Grants pane, an evidence validator), or the ADR 0031 `Requestor::Agent`
> work, which threads this same seam.
> **Related:** [future/0040](0040-typed-requestor-and-delegation-attribution.md),
> [future/0107](0107-grant-deny-reasons-per-dimension.md) (the deny reason's
> own legibility), [future/0114](0114-grant-plane-audit-row-lost-to-a-cancelled-caller.md),
> `docs/architecture/invariants.md` §Audit & identity.

## As built

`crates/proxenos-daemon/src/grants/signing.rs` builds the `GrantDeniedPayload`
and passes `None` for all four actor arguments of `build_event`. The same
shape holds at the egress (`grants/egress.rs`), ssh-admission
(`daemon/src/ssh.rs`) and mesh-agent (`mesh_agent.rs`) sites; on the mesh
plane the payload's `peer_device_uuid` and `presenting_endpoint_id` carry the
remote requester, but the local sandbox is never named.

## The shape of a fix

Thread the requesting sandbox into the verdict call (the signing door already
knows it: the listener is per-sandbox, and the `agent.request` row carries
it) and stamp `actor_sandbox` on the envelope — an envelope column that
exists, so no payload, kind or hash-format change. Check the egress site the
same way: its `grant.allowed`/`grant.denied` rows may have the same gap. The
pinning test: a refused sandbox sign writes a `grant.denied` whose
`actor_sandbox` equals the sandbox id, proved to fail against the `None`.

## Seen again: the signing site's `grant.allowed` too (2026-09-25)

The subscription dev-sandbox run (`harness-recipes.md` §`claude-code-subscription`)
logged three served GitHub signatures from sandboxes. Each `grant.allowed{ssh-signing,
ssh-signing-mac-dev-github-2}` row (257436, 257719, 257739) has an empty
`actor_sandbox`; the adjacent `agent.request{served, userauth}` names the sandbox. So
the gap covers allowed verdicts at the signing site as well as denials, and the fix
above should stamp both.

## The signing half is fixed; the egress half stays open (gortyn/5.3, 2026-09-27)

gortyn/phase-5 P5-4 threads the requesting sandbox through the signing site:
`SigningRequest.sandbox` → the verdict's attribution → both `build_event`
calls, so a sandbox's `grant.allowed` and `grant.denied{ssh-signing}` rows now
carry `actor_sandbox` (the local door passes its listener's sandbox; the mesh
tenant passes none, its requester being a peer seat). Pinned by
`a_sandboxs_signing_verdict_rows_carry_its_sandbox` (daemon `agent::tests`).

The egress-grant half is NOT threadable the same way, so this entry stays
open for it. `EgressOp` (`crates/proxenos-endpoint/src/egress_grant.rs`)
carries no sandbox; it is built on the unauthenticated serve path, and the
all-`None` actor shape is pinned by a test in `daemon/src/grants/egress.rs`.
A fix there first has to carry the sandbox into the op, which is a change to
the endpoint crate this phase does not make. The ssh-admission and mesh-agent
sites attribute a REMOTE requester in-payload by design and are not part of
this gap.
