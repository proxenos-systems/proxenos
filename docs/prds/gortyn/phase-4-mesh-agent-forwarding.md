# PRD: gortyn/phase-4 — mesh agent forwarding

> **Status: PLANNED** — carved out of
> [gortyn/phase-3](phase-3-ssh-agent-brokering.md) on 2026-09-04 (the
> re-partition before phase 3's build): phase 3's Increment 2 (mesh agent
> forwarding, gates G5–G6) moved here verbatim, together with the joint demo
> [gortyn/phase-2](phase-2-ssh-stream-bridge.md) recorded as "Increment 2 —
> joint demo with the agent phase" and deferred at its close (2026-09-01,
> `0.25.0`). Not scheduled: the entry gate was the phase-3 close (gortyn/3.4)
> plus a sequencing decision against the live-factor-channel candidate phase
> — the one open decision below. *The first half is MET (2026-09-15,
> gortyn/phase-3 CLOSED at `0.26.0`, verdict PASS); the sequencing decision
> stands open, and the phase-3 close's ruling is that it is decided on the
> architecture rather than on volume — 7 brokered sign operations is no
> sample (phase-3 §Checkpoint). Five deferrals arrive from that close as
> LEADING entry items for this phase's planning session, not as optional
> follow-ups:* (1) **`Requester::Peer` is inert** — the door passes
> `SelfSeat` everywhere and nothing builds a peer requester; supplying it
> from the mutually-authenticated connection is this phase's first
> structural task, and the enforcement-at-the-key-holding-seat rule below
> is what it must satisfy. (2) **The presence grant is a `UnitGrant`** —
> tag 28 cannot be attenuated to a subset of sandboxes, so a forwarded
> agent's scope is carried by the `ssh-signing` binding alone. (3)
> **Counted `ssh-signing` budgets have never spent on the fleet**; a
> forwarding design that leans on them is leaning on an untested path. (4)
> **The prompt verdict refuses rather than prompts** (`prompt_unavailable`
> when a record sets `human_in_loop`) until the live-factor-channel phase
> exists — so no phase-4 policy may assume a human can be asked. (5)
> **Firecracker has no fleet line** (its G1 is the M3.3 rig record) and
> **Windows/HCS has no tier at all**, so "every tier" claims in this phase
> start from Linux-container and AVF only.
> The locked decisions below are PROPOSED
> until this phase's own planning session locks them; the hard-requirement
> blocks are carried so nothing here is authored from scratch later. Owner:
> DD. Consumes phase 3's protocol core and daemon door unchanged, the
> `ssh-signing` class's `requester_device_uuids` dimension (a phase-1 v1
> field), and phase 2's ALPN-tenant, sweep and pin patterns.
> **Framing:** `ForwardAgent yes` is the incumbent, and its classic failure
> is that remote root uses your agent silently and without granularity. This
> phase replaces it with the agent endpoint as an iroh ALPN tenant —
> `proxenos/agent/1` — so any fleet seat's sandboxes and shells reach the
> key-holding seat's upstream agent through the same policy plane, per
> signature, attributed and audited. Enforcement lives at the KEY-HOLDING
> seat (the mirror of phase 2's "admission authority lives on the target"):
> the requester is `Requester::Peer(<device_uuid>)` resolved from the
> mutually-authenticated connection, never asserted; the remote seat's own
> filter is defense in depth. A forwarded agent channel is never the vehicle
> — phase 3's forwarding taint stands here too; this structurally attributed
> path IS the legitimate cross-seat case.

## Thesis

Per-signature policy across the mesh: a signature made for a remote seat's
sandbox is the same verdict phase 3 computes locally, with the requester
named by the connection. Revocation is grant-set omission or device detach,
and takes effect before the next sign request. The key never leaves the
key-holding seat's upstream agent; the remote seat, its sandboxes, and every
relay on the path see messages and signatures only.

## Locked decisions (proposed — lock at this phase's planning)

1. **ALPN tenant.** `proxenos/agent/1` joins the append-only ALPN registry;
   offered iff a handler is configured (the `serve_ssh` fail-closed idiom —
   an unconfigured service is unreachable, not merely refused); directory
   service string `agent`, self-published iff serving, decided against the
   phase-2 precedent that `ssh` needed none.
2. **Enforcement at the key-holding seat.** The seat whose upstream agent
   signs evaluates `ssh-signing` with `Requester::Peer(<dialer device_uuid>)`
   resolved from the connection through the installed snapshot; the dialing
   seat's own filter (phase 3's, applied to its sandbox) is defense in depth,
   never the authority.
3. **No forwarded binds, ever.** Phase 3's forwarding taint is inherited: the
   remote seat's sandbox reaches the tenant through its own brokered socket,
   never through an `ssh -A` channel.
4. **Revocation by the phase-2 sweep pattern.** Agent connections register
   `ConnKind`-scoped in the supervisor registry; a grant-set install
   triggers the immediate sweep and the poll tick is the backstop; a
   revoked requester's connection closes, not merely its next request.
5. **Audit is metadata-only with peer attribution.** The phase-3 kinds gain
   the requester as an append-only payload field (the ADR 0031 decision-8
   shape) — never a new kind; content stays invisible by construction.
6. **The attestation slot.** `proxenos/agent/1` is designed with the
   principal-attestation slot named, or `/2` pre-declared — the phase-1
   close's scheduled duty (ADR 0029 decision 2's typed-principal repair
   window is this phase's).

## Producer dependency

Phase 3 (the protocol core and the daemon door, unchanged); phase 1
(`requester_device_uuids` and the `allow_self_requester` rule — "any
requester" is never the default); phase 2 (the tenant/sweep/pin patterns and
the loopback-only seats the demo runs against); ADR 0031 (sandbox-level
agent attribution via `Requestor::Agent` — unbuilt; this phase attributes to
the SEAT, and inherits ADR 0031's "born at v2?" question, answered
negatively for phase 2).

## Increments and gates

**Increment 1 — the forwarding tenant.** Moved verbatim from the phase-3 PRD
(its "Increment 2", 2026-09-04; the sequencing sentence describes the
pre-partition state and is retained as written):

> **Increment 2 — mesh agent forwarding.** The agent endpoint as an iroh ALPN
> tenant — **`proxenos/agent/1`** (registry append; directory service string
> `agent`, self-published iff serving): any fleet seat's sandboxes and shells
> reach the credential-holding seat's upstream agent through the same policy
> plane. This replaces `ForwardAgent yes` — whose classic failure is that
> remote root uses your agent silently and without granularity — with
> per-signature policy, attribution, and audit across the mesh. Sequencing
> note: increments 2 and 3 are independent; 2 is unblocked pure-proxd work, 3
> gates on the live factor channel, so their order is decided at the
> checkpoint below. Gates: **G5** `git push` from a remote seat brokered
> against the workstation's agent, p95 added latency < [target 150] ms; **G6**
> revocation (device detach / grant-set omission) takes effect before the next
> sign request, verified by test.

Gate numbers travel unchanged: G5 and G6 are this phase's. Brackets are
proposed from this phase's first baselines and ratified or retained at its
close (the phase-2 house rule).

**Increment 2 — the joint demo.** Moved verbatim from the phase-2 PRD (its
"Increment 2", deferred at the 2026-09-01 close):

> **Increment 2 — joint demo with the agent phase.** From a remote seat:
> `ssh <target>.mesh`, the signature approved per phase-3 policy, session
> survives a network flip. Shared capstone artifact for both phases; also the
> shipped feature the public write-up stands next to. (The FaceID-tap variant
> of this demo belongs to phase-3 increment 3 and gates on the live factor
> channel.)

The FaceID-tap variant stays with the phone-resident-keys increment (retained
in the phase-3 PRD, gated on the live factor channel).

## Threat model (delta over phase 3)

Remote root using your agent: per-signature policy at the key-holding seat,
with the requester named by the connection — the `ForwardAgent yes` failure
is structurally absent. A compromised remote seat is bounded by the grants
whose `requester_device_uuids` name it; it cannot widen its own scope and it
cannot reach the key. Relay traffic analysis: an agent exchange is a short
request/response flow between a known pair — timing and volume, never
content — inside ADR 0012's conceded metadata envelope (the phase-2 N10
posture). The key-holding seat's proxd compromised is a local attacker at
the operator's own agent socket — no worse than baseline.

## Audit

The phase-3 kinds, with the requester as an append-only payload field
(`Requester::Peer` → the dialer's `device_uuid`), on the key-holding seat;
the dialing seat records its own local verdicts. Fleet-readable under the
threat-model review's N5 posture.

## Considered alternatives

`ForwardAgent yes` (the incumbent; no granularity, no attribution, silent).
SSH CA short-lived certificates (phase 3's rejection carried: per-access
mediation is the thesis).

## Data inventory

| Stream | What's in it | Where it flows | Where it's stored | Retention (how long; what ends it) |
|---|---|---|---|---|
| Agent protocol messages over the mesh | Identity lists, TBS blobs, signatures — key handles, never private keys | Remote seat's sandbox ↔ remote proxd ↔ (`proxenos/agent/1` inside QUIC) ↔ key-holding proxd ↔ upstream agent | Not stored — transient, in-memory per connection | Connection lifetime |
| Verdict audit rows (requester-attributed) | Parsed context metadata + the requester `device_uuid`; never TBS payloads or signatures | Key-holding seat's hash-chained audit log; fleet-readable (N5) | `audit_entries` | Indefinite (append-only chain) |
| G5/G6 evidence | Latency samples, revocation timings, path attribution | Committed JSONL | `results/` | Committed capstone evidence |

## Custody table

Unchanged from phase 3: user private keys stay in the key-holding seat's
upstream agent; the remote seat, its sandboxes and the relay hold signatures
and public material only; nothing new is generated, backed up, or recovered.

**Approval surface:** unchanged — `requester_device_uuids` is a v1 field of
the `ssh-signing` binding, rendered by phase 1's ceremony exactly as phase 3's
grants are; no new signed format.

**Disclosure:** no runtime change at landing (docs only). At ship: release
notes for the new ALPN and for `ForwardAgent yes` being replaced; the
`proxenos-ssh enable` stanza's reserved `IdentityAgent` line becomes real
for a host-side shell on a remote seat (today
`crates/proxenos-ssh/src/enable.rs` still says "phase-3" — a code+test
change for this phase's build).

## License split

AGPL core (the adoption driver, with phase 3).

## Open decisions (owned)

Sequencing against the live-factor-channel candidate phase — decided at the
phase-3 close from the 3.4 audit extract. Whether a directory-service string
`agent` is needed (phase 2 answered "none" for `ssh`). Whether to be born at
an `ssh-signing-v2` profile carrying `Requestor::Agent` (ADR 0031's question)
or to attribute to the seat and add the agent dimension later, as phase 2
did. The host-side `IdentityAgent` write in `enable` (this phase's, decided
with the joint demo's client docs — phase 2's ControlMaster guidance rides
the same docs).

## Checkpoint

Keep/scale after G5/G6 on the real fleet: cross-seat sign ops, requesters,
deny counts by reason, latency distributions.

## Terminal artifacts

The tenant and its sweep registration; the requester-attributed audit
fields; the `enable` stanza's `IdentityAgent` line + client docs; the joint
demo script (the gortyn capstone, shared with phases 2 and 3);
`results/M4.x.jsonl`.

## References

[gortyn/phase-1](phase-1-capability-grant-model.md);
[gortyn/phase-2](phase-2-ssh-stream-bridge.md);
[gortyn/phase-3](phase-3-ssh-agent-brokering.md); ADR 0029 (decision 2's
scheduled window); ADR 0031; the [threat-model review](threat-model-review.md)
G3 / N10; OpenSSH `ForwardAgent` documentation; planning session 2026-09-04.
