# future/0006 — bounding capability-issuance authority for non-root principals

> **Status:** Open
> **Kind:** hardening
> **Severity:** minor
> **Blocking:** Not blocking v1 (ADR 0007 D1 closes the reachable escalation;
> only the host owner=root holds `CapabilityIssue`). Load-bearing once v2/v3
> non-root principals can hold issue authority
> **Note:** Design problem deferred to v2/v3. Minor in v1 (not a live gap —
> see below); becomes load-bearing the moment a non-root principal can hold
> `CapabilityIssue`.
> **First flagged:** ADR 0007 (2026-06-01), during the sandbox-session authority
> hardening, when a strict delegation-bound was implemented and then dropped.
> **Owner:** founder

## Summary

`CapabilityIssue` is an **unbounded** mint primitive. A session holding it can
issue (`IssueCapability` RPC → `CapabilityEngineImpl::issue`) a fresh **root**
capability carrying **any** grant, with no check that the issuer holds subsuming
authority — the AWS-IAM `PutUserPolicy` shape (holding the issue authority is
sufficient to mint *any* authority for yourself). `handle_issue_capability`
(`proxenos-kernel/src/dispatch.rs`) only verifies the caller *holds*
`CapabilityIssue`, then mints whatever grant the request carries.

## Why it is NOT a v1 problem

1. **The reachable escalation is closed by ADR 0007 D1.** A compromised
   in-sandbox agent cannot open a daemon session at all (its only daemon
   byte-path is a control-channel-only listener), so it can never reach the
   `IssueCapability` RPC.
2. **The only v1 holder of `CapabilityIssue` is the host owner.** It is seeded
   owner-only, and only host processes running as the owner UID can open an owner
   session. The owner is the trust root of its own single-host daemon — it
   already has full daemon authority and host root. Self-issuance is not an
   escalation for it. (This is where the IAM analogy breaks: IAM principals are
   *not* root, so policy-editing is true escalation; the Proxenos owner *is*
   root.)

## Why it can't just be "delegation-bounded"

The obvious fix — "issue only a grant `⊑` a capability you already hold" — was
implemented and **reverted**, because it is incompatible with the deliberate
design of `CapabilityIssue` as the primitive for minting **scoped, per-resource**
capabilities the issuer does *not* hold:

- The **credential broker** mints a `CredentialUse` capability per handle
  (`CredentialUse` is intentionally never template-seeded; the owner holds
  `CredentialManage`, not `CredentialUse`). A strict bound denies this, breaking
  credential-handle issuance — a shipped phase-3 flow.
- **4.8** mints a `SandboxExec` per sandbox the same way (the owner is seeded
  `SandboxLifecycle`, not `SandboxExec`).

A naive subsumption check conflates "issuing more authority than you hold"
(escalation) with "issuing authority orthogonal to what you hold" (legitimate
scoped minting), and forbids both.

## The real fix (v2/v3)

When non-root principals can hold issue authority — v2 fleet peers, v3+ planner/
executor sub-agents — issuance needs a coherent delegation model, roughly:

- **Delegate-only-what-you-hold** for amplifiable grants (you cannot hand out
  authority strictly more permissive than your own), **plus**
- **scoped per-resource minting** for the "issue a fresh capability bound to a
  resource I control" case (a credential I manage → a `CredentialUse` on it; a
  sandbox I own → a `SandboxExec` on it), authorized by holding the *managing*
  capability for that resource (e.g. `CredentialManage` authorizes minting a
  `CredentialUse` scoped to credentials it covers).

That is a design problem (which grants are "mintable from a managing grant", how
the resource binding is checked), not a one-line subsumption check. It should be
designed alongside the v2/v3 hierarchical-orchestration capability-attenuation
work, not bolted onto v1.

## Touch-points (must move together when this lands)

- `proxenos-kernel/src/dispatch.rs::handle_issue_capability` — the wire entry
  point; the bound would live here.
- `proxenos-capabilities/src/engine.rs::issue` — the unbounded primitive (keep
  it internal; its doc-comment records this contract).
- `proxenos-capabilities/src/seed.rs` — role templates; informs which grants a
  role may mint.
- `docs/architecture/capabilities.md`, `docs/architecture/credentials.md` — the
  scoped-minting flows the bound must not break.
