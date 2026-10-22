# future/0256 — An unmodified CLI in a sandbox cannot use a brokered credential

> **Status:** Open
> **Kind:** design-input
> **Blocking:** Not blocking. A tool credential (a `gh` token, a cloud CLI
> key, a package-registry token) reaches a sandbox today only by an operator
> typing it into the guest (future/0145), where it sits in plaintext in the
> harness folder (on Firecracker and HCS since 2026-10-20, the recipe's
> harness image). The operator's direction of 2026-10-13: a tool credential
> never reaches the guest; the daemon attaches it on the way out. The design's
> residual risk: a binding that allowed a credential-issuing endpoint would
> return a real credential to the guest, and the proposed default refuses such
> rules. Both doors are normative changes: door 1
> (a credentialed reverse proxy) adds a per-sandbox listener and an off-box
> path that need their own recorded invariant, and door 2 (selective TLS
> termination on egress) reverses the egress invariant's "MITM refused"
> rule. Neither starts without a plan and a ruling.
> **Trigger:** the HTTP-API half of future/0145's trigger, "the dev-sandbox
> runbook needing `gh` (PR work from a sandbox)", or a plan session for the
> tool-credential track. A Hermes deployment wanting its gateway stays
> future/0145's trigger alone; this note does not answer that half.
> **Related:** [future/0145](0145-a-brokered-recipe-cannot-carry-a-tool-credential.md)
> (the problem this answers),
> [future/0013](0013-mitm-deep-audit-mode.md) (the TLS-termination engine
> spec, whose planned conflict rule door 2 inverts),
> [future/0257](0257-a-sandboxed-harness-has-no-typed-tool-that-can-use-a-brokered-credential.md)
> (the typed-tool door, which reuses this attach point),
> [future/0030](0030-terminal-pane-broker-env.md) (the interactive-broker
> exception), `docs/architecture/invariants.md` §Credentials and §Sandboxing
> (egress; the vsock port bullet),
> [future/0166](0166-a-target-cannot-tell-which-sandbox-opened-an-ssh-stream.md)
> (attribution at a seat a peer dials), ADR 0034 (runtime human approval).
> **Owner:** founder

## The direction (operator, 2026-10-13)

A brokered tool credential should work the way the inference key and the SSH
agent already do: proxd performs the authenticated operation, and a tool
credential never reaches the guest. (The design's residual risk on
credential-issuing endpoints, under the properties below, is not part of the
direction.) The subscription OAuth mount stays as it is, because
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
  The placeholder is worthless outside the sandbox, because the daemon
  attributes each request to its sandbox and the guest asserts nothing, as on
  the egress, inference and SSH-agent doors today (on the Linux container
  tier, egress by a peer lookup on its shared socket, not at a per-sandbox
  listener).
- **Correct by construction.** A PROPOSED `BrokeredRequest` value is buildable
  only by the attach point, after the capability check and the binding match
  (the `CapabilityCheckPass` pattern), so no door can attach a credential any
  other way.
- **Bindings** are a host set plus method/path rules that resolve to allow,
  ask or deny. "Ask" spends a grant-plane allowance with a human-in-loop
  approval, the way `ssh-signing` does on gortyn/phase-6's Touch ID path. That
  is a normative change of its own on either door: the grant plane has exactly
  three enforcement points today (invariants.md §Factor-signed grant plane),
  and gortyn/phase-6's decision 7 keeps `ssh-signing` the only class a touch
  approves. It takes up future/0145's `api-token` class question (the class
  shape is an open ruling below).
- **A narrow credential where the provider allows one.** The attach point
  mints a down-scoped, short-lived upstream credential per sandbox (an
  installation token limited to named repositories and permissions; a cloud
  session with a session policy) from the root credential it holds. The guest
  gets operations, never the credential, as with the SSH agent; unlike the SSH
  agent, whose keys stay in the operator's upstream agent and never enter
  proxd (sandboxing.md), the attach point holds the root credential itself,
  as the credential broker holds an inference key today.
- **No redirect is followed with a credential attached.** The attach point's
  upstream client follows no redirect: a 3xx goes back to the guest as it
  came, and the guest's re-request to a host with no binding passes through
  with no credential. Under door 1, a `Location` naming the bound host itself
  is a direct upstream URL the guest can reach only through egress, holding
  the placeholder, so that re-request fails; whether door 1 rewrites such a
  `Location` to its own base URL is an open question. The precedent is the
  probe clients' rule that no probe client follows a redirect (CLAUDE.md
  §Backends, pools & recipes).
- **Responses return to the guest unfiltered** (bodies and headers, a
  redirect's `Location` included). So a binding that allowed a
  credential-issuing endpoint (an installation-token endpoint, `npm token
  create`'s endpoint, a cloud STS call) would return a real bearer credential
  that works outside the sandbox. The proposed default, an open ruling below,
  refuses such rules: minting stays daemon-only (the attach point's own
  per-sandbox down-scoped minting is its one caller), and binding validation
  refuses a rule that covers a known credential-issuing endpoint. A broad rule
  on a host whose issuing endpoint is not on that list remains a residual
  risk.
- **Audit** records method, host, path template and status, attributed to the
  listener. No bodies and no query strings; a credential carried in the path
  is redacted from the template (an open ruling below).
- **Mesh.** A binding may name the seat that holds the credential, and that
  seat attaches it, the way a fleet peer attaches its own backend credential
  for mesh inference today. No secret crosses the wire. The same residual
  risk applies as on one machine: a binding that allowed a credential-issuing
  endpoint would return a real credential, here across the wire, and the
  proposed default refuses such rules. Two properties above do not carry over
  as they stand. Attribution: the attaching seat sees the dialing seat, not
  the sandbox, as on the ssh path today (future/0166), an open ruling below.
  "Ask" (the operator's ruling of 2026-10-21): a binding attached at another
  seat carries no "ask" until its attribution carries the sandbox's identity
  to the holding seat, because until then the holder's human could not tell
  what they approve. Until then such a binding is standing (allow or deny) or
  nothing, per ADR 0034 decision 6, which puts one seat approving another
  seat's act at fleet scope, PIN + touch (gortyn/phase-6 decision 2 rejected
  cross-seat Touch ID on that ground). Today a `human_in_loop` record is
  spendable only at the local agent door of the seat holding the factor, and
  the `proxenos/agent/1` tenant never prompts (invariants.md §Factor-signed
  grant plane). Any approval of a remote sandbox's request, whether routed to
  another seat's human or given by the credential's owner at their own seat,
  is an EE-track feature, not part of the open product before release (the
  operator's directions of 2026-10-15 and 2026-10-21).

### Door 1 — a credentialed reverse proxy

The inference door generalized: a per-sandbox listener that speaks plain HTTP
to the guest over each backend's existing per-sandbox transport, for clients
that accept a base-URL override. It needs no CA and no TLS termination. Most
of what it adds is an append: a grant variant, audit kinds, a
`resolve_for_daemon` consumer, and a data-plane justification for the new port
(concurrent HTTP streams, inference's argument). It is a door of its own, not
52002, because the inference door's rules (the single body cap, the model
rewrite as the only body mutation, the `RouterState` balance) are specific to
inference. As proposed, it forwards whole HTTP requests only and refuses
`CONNECT` and any `Upgrade` (a WebSocket included), so it never becomes a
tunnel: the structural reason its recorded invariant would rest on.

Door 1 is still a normative change, a smaller one than door 2, though not
because inference set an egress-exception precedent. The inference door is
not the egress invariant's named exception (invariants.md §Sandboxing,
"Network egress is the sole BYTE-STREAM off-box path", whose forwarding agent
door is "the ONE exception"): invariants.md records it in its own §Inference
endpoint section as dedicated plumbing, with CONNECT-only standing for
egress. What makes door 1 normative is what made inference normative. It adds
a new per-sandbox data-plane listener to every backend (a new port on the VM
tiers), which needs the documented justification the vsock-port bullet
demands, and it is a new guest-reachable off-box path that proxd opens on the
guest's behalf. Door 1
needs its own recorded invariant, either a section parallel to §Inference
endpoint or a second named exception in the egress invariant (the form
the agent-forward door got at gortyn/4.3). Which form is part of the ruling.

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
  `GIT_SSL_CAINFO`). A variable may replace a client's roots rather than add
  to them, so the bundle is the guest image's system roots plus the
  per-sandbox CA, which is correct either way. A bundle holding only the
  per-sandbox CA would break every unbound passthrough host for a client whose
  variable replaces. The read-only rootfs is untouched, which answers 0013's
  rationale 3.
- **Getting the CA into the guest is a cost and an open question.** How the
  certificate (public, not secret) and the trust variables reach each tier,
  and what a failed delivery does, is for the plan. One rule holds: both are
  in place before the channel is exposed to exec, so no process starts with
  a trust variable naming a file that does not exist. Constraints, by
  reference only: the VM tiers' command-line budget (future/0144, whose HCS
  ceiling is unmeasured), and the post-handshake control-frame precedent
  `CredentialEnv` follows.
- **A pinning client fails closed.** A client that pins certificates or
  bundles its own roots refuses the connection, which is the correct outcome.
- **Upstream verification is unchanged:** 0013's rationale 2 holds as written.

This door is a normative change. The egress invariant reads "CONNECT-passthrough
only … MITM refused (`future/0013`)" in CLAUDE.md ("v1.0 egress is
CONNECT-passthrough only; MITM deep-audit is … refused at sandbox-create" in
invariants.md §Sandboxing), and it
inverts 0013's planned conflict rule (refuse `mitm_enabled` when the spec
carries brokered credentials, the reserved `mitm_with_brokered_credentials`
reason): here, termination exists *for* brokered credentials. Neither changes
without a plan and a ruling, and until then the v1.0/3.9 guardrail stands.
The egress channel's no-handshake rule also names MITM as a trigger ("Add a
handshake only if … egress becomes secret-carrying (e.g. MITM, v1.x)",
invariants.md §Sandboxing), so whether door 2 needs that handshake is part
of its ruling.
`tokio-rustls` and `rcgen` are already in `Cargo.lock` transitively (0.26 and
0.14 as of 2026-10-13) but are not direct workspace dependencies; flag them
before adding.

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
   (`gh`, `aws`, `npm`, `git`, and Node and Python HTTP clients): the
   coverage door 2 would buy.
2. Whether door 1 alone covers enough of those clients to defer door 2.
3. The latency budget for an "ask" rule on an API call, where a human's
   answer time sits on a per-request path.

## Open rulings

- Door 1's recorded invariant: a section parallel to §Inference endpoint, or
  a second named exception in the egress invariant.
- Door 2 in the per-sandbox, memory-only CA form above, and with it the
  egress invariant change, the egress channel's handshake trigger and 0013's
  inverted conflict rule.
- Door 2's delivery of the certificate and the trust variables to each tier,
  and what a failed delivery does.
- The credential-issuing-endpoint default above: minting daemon-only, and
  binding validation refusing rules that cover known issuing endpoints.
- Whether door 1 rewrites a `Location` naming the bound host to its own base
  URL.
- A credential carried outside a header: a token in the URL path (Telegram's
  `/bot<token>/…`) needs path substitution, and the audit's path template must
  redact it. future/0145's messaging-gateway half (long-lived WebSockets,
  credentials that are not a per-request HTTP header) is not answered here.
- Whether binding rules stay method and path, or need richer matching (body
  fields, GraphQL operations).
- The grant-class shape for "ask": one `api-token`-style class, or a class
  per binding.
- "Ask" at the attach point: a fourth grant-plane enforcement point and an
  askable class beyond `ssh-signing` (the bindings bullet above).
- A mesh binding's attribution and scope at the attaching seat, which sees
  the dialing seat only (future/0166).
- Whether a credential binding on a brokered recipe is an exception to "a
  brokered recipe takes no credential" (future/0030 is the one today).
- Which track this lands in.
