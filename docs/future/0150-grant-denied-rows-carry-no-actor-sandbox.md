# future/0150 — Egress-grant verdict rows carry no `actor_sandbox`

> **Status:** Open
> **Kind:** defect
> **Severity:** minor
> **Blocking:** **Gate RELEASE** of the release-readiness PRD
> (docs/prds/release-readiness/README.md, hoisted 2026-10-06). Was recorded as
> not blocking: the attribution is recoverable, just not structural. An egress
> grant verdict's `grant.allowed` / `grant.denied` envelope carries no
> `actor_sandbox`: `EgressOp` (`crates/proxenos-endpoint/src/egress_grant.rs`)
> holds no sandbox, it is built on the unauthenticated serve path, and the
> all-`None` actor shape is pinned by a test in `daemon/src/grants/egress.rs`.
> The invariant is "every consequential audit event carries a requestor"; a
> grant denial is consequential. The signing half of this gap (a sandbox's
> `ssh-signing` verdict rows) was fixed at gortyn/5.3 P5-4; its history, from
> the Hermes demo, is in the body.
> **Trigger:** any tool that reads grant denials per sandbox (the app's
> Grants pane, an evidence validator), or the ADR 0031 `Requestor::Agent`
> work, which threads this same seam.
> **Related:** [future/0040](0040-typed-requestor-and-delegation-attribution.md),
> [future/0107](0107-grant-deny-reasons-per-dimension.md) (the deny reason's
> own legibility), [future/0114](0114-grant-plane-audit-row-lost-to-a-cancelled-caller.md),
> `docs/architecture/invariants.md` §Audit & identity.

## As built (before gortyn/5.3 P5-4)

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

**Seen live (gortyn/5.4, 2026-09-28).** On the fielded head `7d72e465`, the
signing half's rows carry the sandbox. On mac-dev (AVF),
`grant.allowed{ssh-signing-mac-dev-odin-dev-1}` 390479 and the refused
user's `grant.denied{no_matching_grant}` 390515 carry sandbox `18f01680`. On
odin-dev (the container tier), 31995 and 32012 carry `3bc3a63a`
(`results/M5.4-real-fleet.md`). The egress-grant half is unchanged.
