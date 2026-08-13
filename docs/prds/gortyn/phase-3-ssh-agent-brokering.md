# PRD: gortyn/phase-3 — ssh-agent credential brokering

> **Status: OPEN** — scope authored 2026-07-29, vetted against the tree and
> landed 2026-08-08. Owner: DD. Peer deliverable to
> [gortyn/phase-2](phase-2-ssh-stream-bridge.md) (the transport half);
> consumes the `ssh-signing` grant class from
> [gortyn/phase-1](phase-1-capability-grant-model.md).
> **Framing:** This is not a new initiative. Credential brokering is a named
> pillar of the trust model; this PRD is the *interface decision* on committed
> work — adopt the universal ssh-agent socket rather than invent a
> proxd-native credential API that captures zero existing clients.
> `SSH_AUTH_SOCK` is understood by OpenSSH, git, scp, rsync, Ansible, and
> most CI; gpg-agent emulates it. Adoption value = deployed clients × thesis
> fit; this scores maximum on both.

## Thesis

An agent socket materialized inside a sandbox is a capability attached as a
virtual device: grant is attach, revocation is detach, and per-signature
mediation is structural incapacity made tangible — the sandbox provably never
holds the key. OpenSSH 8.9's destination constraints (`ssh-add -h`,
`session-bind@openssh.com`) are the incumbent's own concession that per-key
global trust was wrong; proxd generalizes the idea with a policy lattice that
auto-decides within attenuated scopes and escalates to a human above them.
Demand evidence: Krypton (loved, orphaned by Akamai acquisition), Secretive
(Mac SE keys), 1Password agent — all prompt humans; none serve autonomous
agents. That gap is the differentiator and also the immediate internal need
(sandboxed sessions want `git push` today).

## Locked decisions

1. **Wire format:** ssh-agent protocol per draft-miller-ssh-agent as
   implemented by OpenSSH. proxd speaks it bug-compatibly; no proxd-native
   credential message types on this endpoint, ever.
2. **Sandbox-facing message allow-list:** permit `SSH_AGENTC_REQUEST_IDENTITIES`
   (11), `SSH_AGENTC_SIGN_REQUEST` (13), and `SSH_AGENTC_EXTENSION` (27)
   restricted to `session-bind@openssh.com` and `query`. Everything else —
   add-identity (17/25), remove (18/19), smartcard add/remove (20/21/26),
   lock/unlock (22/23) — returns `SSH_AGENT_FAILURE` (5) and an audit line.
   Refusing the smartcard/PKCS#11 family forecloses the CVE-2023-38408
   pattern (forwarded agent loading provider `.so` → workstation RCE)
   permanently and by construction.
3. **Strict to-be-signed validation (signature-oracle defense):**
   SIGN_REQUEST payloads are parsed and must be one of: (a) a well-formed SSH
   userauth blob — session-id, msg 50, user, service `ssh-connection`,
   `publickey`, TRUE, algo, pubkey — from which policy extracts user +
   service, plus hostname when a valid session-bind preceded it; (b) an
   SSHSIG blob (`SSHSIG` magic) with an allow-listed namespace (initially
   `git`; additions per-grant). Malformed or unrecognized structures are
   refused. proxd never signs opaque bytes.
   - *Amendment (2026-08-09, from the session-bind survey — see the evidence
     note below):* clause (a) as written admits only the classic `publickey`
     method, which **no current OpenSSH client uses**. The validator MUST also
     admit `publickey-hostbound-v00@openssh.com` (OpenSSH 8.9+), whose blob
     appends the **server host key** after the offered public key. That field
     is the strongest destination signal available — it is inside the bytes
     being signed, so it needs no per-connection extension state — and it is
     what the binding's hostname dimension should key on, with session-bind as
     the corroborating second channel.
4. **Verdict model:** the phase-1 tri-state — allow (auto, within an
   attenuated `ssh-signing` grant), prompt (human-in-loop per grant policy),
   deny. Out-of-scope is deny, not prompt; prompt is reserved for grants
   explicitly marked human-in-loop (e.g., production hosts, tag signing).
   **Launch reality (phase-1 decision 4): prompt-marked verdicts answer
   deny-with-named-reason + audit until the live factor channel exists; the
   operator pre-mints standing grants instead.** A desktop-approval dialog
   was considered for the interim and rejected — one verdict semantics,
   arriving with the channel that can carry it.
5. **Increment 1 holds no keys:** filtered, audited passthrough to the
   operator's existing upstream agent (ssh-agent, Secretive, 1Password —
   anything speaking the protocol). proxd's structural incapacity extends to
   this component from day one.
6. **Per-sandbox sockets, per-connection state:** one socket per sandbox
   (0600, sandbox-scoped uid), session-bind state tracked per connection and
   never shared across sandboxes or connections; no ambient agent visible
   anywhere inside a sandbox beyond its own.
7. **Fence:** this door speaks ssh-agent messages only. General secrets, API
   keys, and tokens continue through the existing credential-brokering
   design; any pressure to widen this endpoint is a signal to write a
   different PRD, not to extend this one.
8. **Windows:** named-pipe variant (`\\.\pipe\openssh-ssh-agent`) deferred,
   consistent with the source-only posture until OV signing (and with
   phase-2's Windows-target carve-out: the Windows seat keeps its legacy SSH
   flow meanwhile).

## Producer dependency (gortyn/phase-1)

Full lattice predicates over (key fingerprint × message class × parsed
context) are the phase-1 grant grammar's job. Increment 1 deliberately
requires only static per-sandbox grant tables (key allow-list + host/namespace
allow-list + verdict class) — which under the phase-1 model are **pre-minted
standing `ssh-signing` grants**, nothing more (the draft's
"[CONFIRM: subset expressible in current grant machinery]" is discharged by
phase-1 decision 4). The enforcement site consumes the shared verify path
from the phase-1 spike; no per-consumer verifier fork.

The engine plane still gates the door itself (Principle 16): socket presence
is **recipe-declared** and pre-issued by `recipe_launch` exactly like the
writable-binds axis — a recipe that doesn't declare agent brokering gets no
socket. The existing `git_ssh_auth` credential-operation discriminant
(currently consumer-less in the capability vocabulary) is the natural hook;
the exact grant shape lands at the build session (grant-variant tags 27+,
append-only).

## Evidence note — the session-bind survey (2026-08-09)

Measured before the `ssh-signing` binding encoding locks, because the binding's
hostname dimension is only worth what real clients actually supply. Rig,
method, and honest limits: [`spikes/ssh-session-bind-survey/`](../../../spikes/ssh-session-bind-survey/README.md);
raw evidence in that spike's `results/`. Nine signatures across eight legs, on
a throwaway agent/key/sshd — the four findings that bear on this PRD:

1. **Two binding channels, not one.** Every transport signature from OpenSSH
   10.3p1 (`ssh`, `scp`, `sftp`, `rsync`, `git push`, `git clone`) carried
   *both* `session-bind@openssh.com` *and* the
   `publickey-hostbound-v00@openssh.com` method, naming the same host key with
   zero disagreements.
2. **The hostbound method is the stronger channel** — it is the reason for the
   amendment to locked decision 3. The host key rides inside the signed blob,
   so the parser this PRD already mandates yields the destination directly, with
   no per-connection extension state to track or trust.
3. **Pre-8.9 degrades cleanly, and no worse than assumed.** OpenSSH 8.4p1 sent
   plain `publickey`: no extension, no host key, user + service only. The
   degradation is binary — a client has both channels or neither — which makes
   "record client capability in audit" a two-valued fact rather than a spectrum.
4. **SSHSIG has no destination to bind, on any version.** Git commit signing
   opens no session, so `git`-namespace signatures carry no host context at
   all. Host-shaped binding is structurally inapplicable there; the namespace
   allow-list is the whole control, as this PRD already assumes.

One operational finding, for the phase-2 `proxenos-ssh enable` flow rather than
this phase: a global `IdentityAgent` in `~/.ssh/config` **silently overrides
`$SSH_AUTH_SOCK`** — the survey's first run recorded zero traffic for exactly
that reason. Any host-side brokering flow that assumes the environment variable
suffices is bypassed with no error. (Inside a sandbox the injected socket is
unambiguous; this bites the host-side flow only.)

## Increments and gates

**Increment 1 — sandbox passthrough filter.** Per-backend plumbing, grounded:

- *Container/youki (Linux):* `agent.sock` beside `daemon.sock` and
  `inference.sock` in the per-sandbox control directory (the directory is
  what gets bind-mounted), injected via a `Mount` directive following the
  `InferenceSocket` precedent — platform plumbing, never recipe content.
- *AVF (macOS):* vsock port **52003** — a new data-plane port, carrying the
  documented justification the invariant demands: per-signature
  request/response traffic is a data plane like egress (52001) and inference
  (52002), not a host-mediated control operation, and the guest must expose
  it as a filesystem `SSH_AUTH_SOCK` unix socket, which the control-frame
  oneof cannot be.
- *Firecracker:* mux port **52007** (52003–52006 are the 9p share plane).
- *HCS/Windows:* deferred (decision 8).
- *Guest side:* a minimal `proxenos-*` guest shim bridges a guest-local
  `SSH_AUTH_SOCK` unix socket to the vsock/mux port — a named deliverable
  (base-image addition; the guest image is SHA-256-validated, so this is an
  image rebuild).

New deps, flagged per convention: `ssh-agent-lib` + RustCrypto `ssh-key`
(absent from the lock today; both Apache-2.0/MIT — AGPL-outbound compatible;
through cargo-deny at wiring).

Gates: **G1** unmodified `git clone`/`push` from inside a sandbox with zero
configuration beyond `SSH_AUTH_SOCK`; **G2** every forbidden message type
refused with FAILURE + audit line, validated by an adversarial corpus over
the length-prefixed framing — parsing is the attack surface. In-gate: a
proptest + table-driven twin over the framing/TBS parsers (the house
pattern); deep coverage: a cargo-fuzz corpus as out-of-gate tooling (not in
the tree today; stood up at the build session). Fuzzing is not optional;
its *placement* is the only degree of freedom. **G3** p95 added sign latency
< [target 5] ms local; **G4** auth attempt to a non-granted host from an
OpenSSH ≥ 8.9 client is denied with a hostname-bearing audit line.

**Increment 2 — mesh agent forwarding.** The agent endpoint as an iroh ALPN
tenant — **`proxenos/agent/1`** (registry append; directory service string
`agent`, self-published iff serving): any fleet seat's sandboxes and shells
reach the credential-holding seat's upstream agent through the same policy
plane. This replaces `ForwardAgent yes` — whose classic failure is that
remote root uses your agent silently and without granularity — with
per-signature policy, attribution, and audit across the mesh. Sequencing
note: increments 2 and 3 are independent; 2 is unblocked pure-proxd work, 3
gates on the live factor channel, so their order is decided at the
checkpoint below. Gates: **G5** `git push` from a remote seat brokered
against the workstation's agent, p95 added latency < [target 150] ms; **G6**
revocation (device detach / grant-set omission) takes effect before the next
sign request, verified by test.

**Increment 3 — phone-resident keys.** The iOS app holds an
`ecdsa-sha2-nistp256` key in the Secure Enclave; proxd routes sign requests
to the phone; FaceID tap per policy. **Gated on the live-factor-channel
candidate phase** (phase-1 decision 4): today the phone's bounded egress and
file-based ceremony I/O are load-bearing invariants, and a per-signature
round trip requires the channel that phase designs — its ADR revises the
invariant deliberately or the increment does not ship. Laptop theft becomes
a non-event; the demo is FaceID-prompt-when-CI-signs, aimed at the homelab
demographic. Recovery honesty: SE keys are non-extractable, so
loss-of-device recovery is enroll-new-key + rotate `authorized_keys`, never
escrow — the ADR 0014 "phone loss is re-pair" posture, stated, not softened
(Krypton's orphaning is the cautionary tale for stranding users; ours is
mitigated because the protocol is standard and the upstream agent path
always remains). Gates: **G7** phone-tap round trip p95 < 10 s, inside
default client timeout budgets; **G8** prompt rate-limiting and batching
demonstrated under a deliberately noisy sandbox (no prompt-fatigue DoS).

## Threat model (adversary: compromised sandbox)

Key exfiltration: structurally impossible at every increment — private keys
exist only in the upstream agent (1–2) or Secure Enclave (3); proxd and
sandboxes see messages and signatures only. Unauthorized destination:
bounded by the hostbound userauth method and session-bind hostkey binding for
OpenSSH ≥ 8.9 clients — both measured on 100% of transport signatures from a
current client (evidence note above); for older clients granularity degrades to
user + service, measured at 0% bound on 8.4p1 — compensate with the binding's
`allow_unbound_destination` bit (an operator can refuse unbound requests
outright without enumerating every host), seat-side rate limiting, and
prompt-class defaults, and record client capability in audit (a two-valued
fact: both channels or neither). *Amended gortyn/1.1:* rate limiting is
**seat-side operational policy, not a grant field**. It is a local
denial-of-service control rather than a statement of authorization scope, so
it does not belong in a human-approved, phone-signed, fleet-distributed
artifact — and putting it there would be irreversible, since a limit appended
to the binding after the format freezes cannot be added in place at all: a
non-default binding append is **refused** by every v1 verifier
(`NonCanonicalBinding`, from `decode_binding`'s re-encode byte-compare), so it
would cost a `ssh-signing`-v2 label rather than a field. Signature oracle: locked decision 3. Cross-sandbox confused deputy:
locked decision 6. Prompt-fatigue DoS: G8 (with increment 3). Replay:
userauth signatures bind session-id and SSHSIG binds message hash —
server-side concern; noted, not mitigated here. Related prior record: the
prover's architecture notes record ssh-as-tunnel credential exfiltration
through *policy-allowed* egress as an accepted v1.0 trust-boundary non-goal —
this phase narrows that surface for SSH specifically, because the key never
enters the sandbox and every signature is destination-checked.

## Audit

Verdict and refusal events land as registered append-only `AuditPayload`
kinds with requestor attribution (the standing audit discipline — the
draft's per-message JSONL schema is recast into kinds + payload fields:
sandbox, connection, message type, key fingerprint, parsed context
{kind, user, service, hostkey fp, hostname, namespace, session-bind}, verdict,
rule/grant id, latencies, error). Kind names and payload shapes land with
the implementation (the 4-edit registration checklist + CI doc-count
lockstep). Spike and capstone evidence JSONL stays separate under
`results/` — evidence files, not the audit stream.

## Considered alternatives (recorded to avoid re-litigation)

Proxd-native credential API: zero client capture; rejected. SSH CA issuing
short-lived certificates: moves mediation to issuance time (TTL minutes),
reduces per-sign traffic but forfeits per-operation audit and attenuation —
per-access mediation *is* the thesis; certificates remain a future
enterprise-interop pointer (some fleets require cert auth), spawn a future/
item on demand, do not fold in here. Interim desktop-approval dialog for
prompt verdicts: rejected (decision 4) — deny-only until the live factor
channel, one verdict semantics.

## Data inventory

| Stream | What's in it | Where it flows | Where it's stored | Retention (how long; what ends it) |
|---|---|---|---|---|
| Agent protocol messages | Identity lists, TBS blobs, signatures — key handles, never private keys | Sandbox ↔ proxd ↔ upstream agent (increment 2: across the mesh inside QUIC) | Not stored — transient, in-memory per connection | Connection lifetime |
| Verdict audit rows | Parsed context metadata (user, service, hostname, namespace, key fp), verdict, grant id — never TBS payloads or signatures | Local hash-chained audit log | `audit_entries` | Indefinite (append-only chain) |
| Adversarial parser corpus | Synthetic framing inputs | Developer tooling | Repo (corpus files) | Committed; grows append-only |

## Custody table

| Step | Where it lives | Form | Who can reach it |
|---|---|---|---|
| User private keys (incr. 1–2) | The operator's upstream agent (ssh-agent / Secretive / 1Password) | As that agent holds them — proxd never loads them | The upstream agent's owner; proxd sees signatures only |
| User private key (incr. 3) | Phone Secure Enclave | Hardware-held, non-extractable | FaceID-gated signing only; recovery = re-enroll + rotate |
| Signatures / TBS blobs | proxd memory, per connection | Transient plaintext (public-verifiable material) | The brokering daemon during the request |
| Agent sockets | Per-sandbox control dir / vsock | 0600, sandbox-scoped | The one sandbox; no ambient agent |
| Upstream agent socket | Operator's host session | Untouched — proxd is a client of it | Operator + proxd |

**Disclosure:** no runtime change at landing (docs only). At ship: the
recipe-level agent-brokering declaration is documented with the recipe docs;
the phase close text + release notes disclose the socket's presence and the
allow-list posture.

## License split

Increments 1–2 land in the AGPL core as the adoption driver; org-level
policy distribution and centralized audit are `ee/` candidates (the one-way
edge rules apply; the zero-knowledge floor stays AGPL).

## Open decisions (owned)

Crate/module placement (`proxenos-agentd` vs a daemon module) + the exact
engine-plane grant shape — build session. Final latency targets — after
first baselines. SSHSIG namespace additions — per-grant, as demanded.

## Checkpoint

Dated keep/scale decision [~4 weeks after increment 1 reaches beta]:
brokered sign ops, unique keys, deny counts, latency distributions from the
audit kinds decide the investment order of increments 2 vs 3 (the
live-factor-channel phase's readiness weighs in). Security review of the
parser and policy path is a ship-gate for increment 1, not post-hoc — this
component touches live credential flows and carries fat-tailed estimates;
product-grade or not at all.

## Terminal artifacts

Agent module (or crate — see open decisions); guest vsock shim (base-image
addition); the `ssh-signing` enforcement site on the shared phase-1 verify
path; the recipe-declared socket directive + pre-issued engine grant;
parser proptest + table twin, and the out-of-gate fuzz corpus; the
security-review checklist; audit kinds; FaceID-when-CI-signs demo script
(with increment 3); beta metrics extract for the checkpoint.

## References

draft-miller-ssh-agent; OpenSSH 8.9 release notes (destination constraints,
session-bind); CVE-2023-38408; SSHSIG PROTOCOL.sshsig; Krypton/Akamai
postmortem coverage; Secretive; 1Password SSH agent docs;
[gortyn/phase-1](phase-1-capability-grant-model.md);
[gortyn/phase-2](phase-2-ssh-stream-bridge.md); ADR 0014 (re-pair posture);
conversation 2026-07-29.
