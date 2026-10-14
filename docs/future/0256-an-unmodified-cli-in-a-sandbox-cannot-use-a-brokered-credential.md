# future/0256 — An unmodified CLI in a sandbox cannot use a brokered credential

> **Status:** Open
> **Kind:** design-input
> **Blocking:** Not blocking. A tool credential (a `gh` token, a cloud CLI
> key, a package-registry token) reaches a sandbox today only by an operator
> typing it into the guest (future/0145), where it sits in plaintext in the
> harness folder. The operator's direction of 2026-10-13: the guest holds no
> tool credential at all, and the daemon attaches it on the way out. Door 2
> below is a normative change to the egress invariant and does not start
> without a plan and a ruling.
> **Trigger:** future/0145's trigger firing (a sandbox that opens its own PRs,
> a Hermes gateway), or a plan session for the tool-credential track.
> **Related:** [future/0145](0145-a-brokered-recipe-cannot-carry-a-tool-credential.md)
> (the problem this answers),
> [future/0013](0013-mitm-deep-audit-mode.md) (the TLS-termination engine
> spec, whose planned conflict rule door 2 inverts),
> [future/0257](0257-a-sandboxed-harness-has-no-typed-tool-that-can-use-a-brokered-credential.md)
> (the typed-tool door, which reuses this attach point),
> [future/0030](0030-terminal-pane-broker-env.md) (the interactive-broker
> exception), `docs/architecture/invariants.md` §Credentials and §Sandboxing
> (egress; the vsock port bullet).
> **Owner:** founder

## The direction (operator, 2026-10-13)

A brokered tool credential should work the way the inference key and the SSH
agent already do: proxd performs the authenticated operation, and the guest
never holds the secret. The subscription OAuth mount stays as it is, because
brokering a subscription token is against the provider's terms, and it is out
of scope here.

## The shape: one attach point, two doors

One daemon-side attach point (PROPOSED name: the brokered-request engine) is
the only place a tool credential leaves proxd. It leaves only on a TLS
connection proxd opens itself, with full upstream certificate verification, to
a host that credential is bound to. The doors differ only in how the guest's
request reaches the attach point.

```
guest CLI ─► door ─► attach point (proxd) ─► upstream (proxd's own, verified TLS)
 1 reverse-proxy door (base-URL override)    strip client auth at the door
 2 egress, terminated only for bound hosts   match binding {hosts, method/path → allow|ask|deny}
                                             capability check → grant-plane ask on "ask"
                                             attach credential · audit · respond
```

Properties a plan carries over:

- **Client auth dies at every door,** as the inference endpoint strips it at
  ingress today. The guest holds a placeholder only so a CLI agrees to run.
  The placeholder is worthless outside the sandbox, because the per-sandbox
  listener is the identity: the attribution model the egress, inference and
  SSH-agent doors already share.
- **Correct by construction.** A PROPOSED `BrokeredRequest` value is buildable
  only by the attach point, after the capability check and the binding match
  (the `CapabilityCheckPass` pattern), so no door can attach a credential any
  other way.
- **Bindings** are a host set plus method/path rules that resolve to allow,
  ask or deny. "Ask" spends a grant-plane allowance with a human-in-loop
  approval, the way `ssh-signing` does on gortyn/phase-6's Touch ID path. That
  answers future/0145's `api-token` class question.
- **A narrow credential where the provider allows one.** The attach point
  mints a down-scoped, short-lived upstream credential per sandbox (an
  installation token limited to named repositories and permissions; a cloud
  session with a session policy) from the root credential it holds. That is
  the SSH agent's pattern: proxd holds the key, and the guest gets operations.
- **Audit** records method, host, path template and status, attributed to the
  listener. No bodies and no query strings.
- **Mesh.** A binding may name the seat that holds the credential, and that
  seat attaches it, the way a fleet peer attaches its own backend credential
  for mesh inference today. No secret crosses the wire.

### Door 1 — a credentialed reverse proxy

The inference door generalized: a per-sandbox listener that speaks plain HTTP
to the guest over each backend's existing per-sandbox transport, for clients
that accept a base-URL override. It needs no CA and no TLS termination, and
every change is an append: a grant variant, audit kinds, a
`resolve_for_daemon` consumer, and a data-plane justification for the new port
(concurrent HTTP streams, inference's argument). It is a door of its own, not
52002, because the inference door's rules (the single body cap, the model
rewrite as the only body mutation, the `RouterState` balance) are specific to
inference.

### Door 2 — selective TLS termination on the egress channel (NORMATIVE)

Termination applies only to hosts that have a credential binding; every other
CONNECT stays passthrough.

- **The CA is per sandbox.** It is minted at create; its key is held in memory
  only (zeroized, never serialized, never on disk) and dropped with the
  sandbox. That answers future/0013's rationale 1 (a CA key at rest) instead
  of the CA-on-disk sketch there.
- **One trust mechanism for all four backends,** because every Proxenos guest
  is Linux: a CA bundle on the guest tmpfs plus the CA environment variables
  (`SSL_CERT_FILE`, `NODE_EXTRA_CA_CERTS`, `REQUESTS_CA_BUNDLE`,
  `GIT_SSL_CAINFO`). The read-only rootfs is untouched, which answers 0013's
  rationale 3.
- **A pinning client fails closed.** A client that pins certificates or
  bundles its own roots refuses the connection, which is the correct outcome.
- **Upstream verification is unchanged:** 0013's rationale 2 holds as written.

This door is a normative change. The egress invariant reads "CONNECT-passthrough
only … MITM refused (`future/0013`)" in CLAUDE.md and invariants.md, and it
inverts 0013's planned conflict rule (refuse `mitm_enabled` when the spec
carries brokered credentials, the reserved `mitm_with_brokered_credentials`
reason): here, termination exists *for* brokered credentials. Neither changes
without a plan and a ruling, and until then the v1.0/3.9 guardrail stands.
`tokio-rustls` and `rcgen` are already in `Cargo.lock` transitively but are not
direct workspace dependencies; flag them before adding.

### Why not an embedded reverse proxy (nginx or similar)

- **Custody.** An external proxy can attach only a credential it holds, in its
  config (plaintext at rest) or passed to it per request. Either way the secret
  leaves proxd, and the `Secret` and zeroize guarantees end at the process
  boundary.
- **It cannot be the door.** The AVF vsock listener and the HCS socket live
  inside proxd's process, so proxd accepts the connection regardless, and an
  external proxy would only be an extra hop behind it.
- **The work is the policy, not the proxying.** The capability check, the
  binding match, the ask, the audit and the attribution all stay in proxd; an
  external proxy's config would be a second copy of the policy.
- **The parts are already here.** The inference endpoint already serves
  per-sandbox streams (`proxenos-sandbox/src/inference.rs` into
  `proxenos-endpoint`, on `axum` 0.8) and calls upstream over `reqwest` 0.12
  and `rustls` 0.23, all workspace dependencies.

## Hypotheses to measure first

These are the design's hypotheses, not facts:

1. Which target CLIs honour the CA environment variables inside the guest
   (`gh`, `aws`, `npm`, `git`, and Node and Python HTTP clients): the coverage
   door 2 would buy.
2. Whether door 1 alone covers enough of those clients to defer door 2.
3. The latency budget for an "ask" rule on an API call, where a human's
   answer time sits on a per-request path.

## Open rulings

- Door 2 in the per-sandbox, memory-only CA form above, and with it the
  egress invariant change and 0013's inverted conflict rule.
- Whether binding rules stay method and path, or need richer matching (body
  fields, GraphQL operations).
- The grant-class shape for "ask": one `api-token`-style class, or a class
  per binding.
- Which track this lands in.
