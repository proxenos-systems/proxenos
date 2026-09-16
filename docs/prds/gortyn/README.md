# gortyn — generation Γ phase plan (the factor-grant plane + fleet SSH)

> **Status:** OPEN — track opened 2026-08-08. Phases 1–3 authored, vetted
> against the tree, and landed (recast from the 2026-07-29 / 2026-08-06
> drafts); phases 1–3 CLOSED (`0.24.0` on 2026-08-19, `0.25.0` on
> 2026-09-01, `0.26.0` on 2026-09-15), phase 4 PLANNED (re-partitioned out of
> phase 3 on 2026-09-04: phase 3 is the sandbox door, phase 4 is mesh agent
> forwarding + the joint demo). `gortyn/phase-1` is the producer both SSH
> phases consume; both consumed it on the real fleet — phase 2's admission
> class and phase 3's signing class, the latter under the seq-4 ceremony that
> first carried `ssh-signing` grants; phase 4 is next, and its entry gate's
> first half is met.
> **The track is open-ended**: later phases append as they earn a number (the
> byzantion precedent — its README opened with one phase and sketches and grew
> to ten) — phase-3 is NOT the generation close. Stated intent: gortyn stays
> materially smaller than byzantion.
>
> **Related:**
> [ADR 0029](../../decisions/0029-factor-signed-grant-records.md) (Accepted —
> the grant plane's architecture decisions; ratified 2026-08-18 at spike
> close, `results/M1.1-d.jsonl`) ·
> [ADR 0019](../../decisions/0019-mesh-cert-format-v2-relay-set-and-domain-separation.md)
> (the v2 `LABEL||payload` + domain-label discipline the grant family extends) ·
> [ADR 0028](../../decisions/0028-relay-entitlement-and-subscription-tiering.md)
> (the relay voucher — the parallel root-signed-artifact precedent) ·
> [`docs/architecture/invariants.md`](../../architecture/invariants.md)
> §Capabilities + §Mesh (the frozen rules the plane composes with) ·
> [ADR 0014](../../decisions/0014-trust-posture-and-recovery-reservation.md)
> (hardware-rooted trust; phone loss is re-pair).

## What gortyn is

Gortyn (Γόρτυς — the polis of the Gortyn Law Code, the oldest Greek legal
inscription) introduces the **factor-signed grant plane**: root-signed,
offline-verifiable authorization records — signed law — checked locally at
every enforcement point, with no online decision service anywhere on a verify
path. It is the third authorization plane beside the in-daemon capability
engine (foundation/phase-2) and the seat-signed capability envelope
(byzantion/phase-3): where the engine mediates *sessions* and the envelope
mediates *seats*, the grant plane carries **human-rooted** authorization from
the phone's hardware root to the exact operation.

The launch consumers are **fleet SSH** — the stream bridge (transport half)
and ssh-agent brokering (credential half), whose composition replaces the
operator's rsync+ssh fleet flow while dogfooding proxd — plus
**inference-egress** budgets (specified as a consumer row in the phase-1 PRD;
it spawns its own PRD only if it outgrows a page). SSH is the differentiator
bet against Tailscale SSH / Tailscale Lock: proxd becomes only the wire
(stock ssh ↔ stock sshd, both native trust anchors intact) rather than
becoming the SSH server.

## Sequencing

```
phase-1  capability grant model  (producer: record family, verifier, ledger, registry)
   │
   ├──────────────► phase-2  SSH stream bridge   (consumer: ssh-admission class)
   └──────────────► phase-3  ssh-agent brokering (consumer: ssh-signing class)
                        │
                        └──► phase-4  mesh agent forwarding + the joint demo
                                      (the shared phase-2/3 capstone artifact)
```

Phase-1's increment-0 spike (gates G1–G6) proves one shared verify path across
all three launch enforcement points before either consumer builds on it.
Phases 2 and 3 are independent of each other and may proceed in either order
or in parallel. Phase 4 depends on both (re-partitioned 2026-09-04).

## Phase plan

### gortyn/phase-1 — Capability grant model — **CLOSED (`0.24.0`)** ([PRD](phase-1-capability-grant-model.md))

The one grant grammar every enforcement point checks: factor-signed grant
records as the next parallel `LABEL||payload` artifact family, distributed as
root-signed grant-sets (revocation = omission), verified offline, spent
against a seat-local ledger. Launch classes: `ssh-admission`, `ssh-signing`,
`inference-egress`; `privileged-command` designed-only.
[ADR 0029](../../decisions/0029-factor-signed-grant-records.md) carries the
architecture decisions. Two operator documents sit beside the PRD: the
gortyn/1.1 B4
[transition-ceremony runbook](phase-1-transition-ceremony-runbook.md)
(ADR 0030) for the fleet's one-time move to phone-allocated UUID identity,
and the [grant-arming runbook](phase-1-grant-arming-runbook.md) for taking a
seat from the default `enforce = "off"` to `"on"` — audit mode first as a
REQUIRED step, the `endpoint_host` composition contract, and the four
rollback tiers. Two reviews bracket the phase's format work:
the design-level [threat-model review](threat-model-review.md) (2026-08-09,
pre-format) and the code-complete
[code security review](phase-1-code-security-review.md) (2026-08-12, pre-A3).
The [A3 cut review brief](phase-1-a3-cut-review-brief.md) is the
self-contained instruction set for the independent pre-freeze pass, to be run
immediately before the golden vectors are cut. The resulting independent
[A3 cut review](phase-1-a3-cut-review.md) records the exhaustive polarity audit,
splice evidence and freeze findings.

### gortyn/phase-2 — SSH stream bridge over mesh — **CLOSED (`0.25.0`)** ([PRD](phase-2-ssh-stream-bridge.md))

`ProxyCommand` dial-and-splice over a fresh bidi stream on `proxenos/ssh/1`
to a loopback-only stock sshd on the target seat. proxd never terminates SSH;
admission is dark-by-default via the `ssh-admission` grant class; host-key
pinning rides `KnownHostsCommand`; audit is metadata-only by construction.

### gortyn/phase-3 — ssh-agent credential brokering — **CLOSED (`0.26.0`)** ([PRD](phase-3-ssh-agent-brokering.md))

The universal ssh-agent socket as the credential door: a filtered, audited,
per-sandbox `SSH_AUTH_SOCK` whose per-signature verdicts are `ssh-signing`
grant decisions. The phase holds no keys (passthrough to the operator's
upstream agent), built as gortyn/3.1–3.4 (re-partitioned 2026-09-04); mesh
agent forwarding is phase 4; phone-resident SE keys stay gated on the live
factor channel. The protocol core carries its own code-complete
[code security review](phase-3-code-security-review.md) (2026-09-06, run on
PR #299 before the merge that freezes the reason/detail vocabularies and the
driver API): forty adjudicated clusters over the crate and its fuzz package,
thirty-two addressed across seven commits, three handed to gortyn/3.2.

### gortyn/phase-4 — mesh agent forwarding — **PLANNED** ([PRD](phase-4-mesh-agent-forwarding.md))

Phase 3's former Increment 2, carved out on 2026-09-04: the agent endpoint
as the iroh ALPN tenant `proxenos/agent/1`, so any seat's sandboxes and
shells sign through the key-holding seat's upstream agent under the same
per-signature policy — enforcement at the key-holding seat, `ForwardAgent
yes` retired — plus the joint demo phase 2 deferred at its close. Not
scheduled: the entry gate is the phase-3 close and a sequencing decision
against the live factor channel.

## Candidate later phases (unnumbered — candidates, not commitments)

- **Live factor channel** — the prompt-class / mint-on-demand round trip to
  the phone. Deliberately NOT in phases 1–3: Proxenos Root's bounded egress
  and file-based ceremony I/O are load-bearing invariants, so a live channel
  is its own designed phase with its own ADR. Entry gate: the standing-grant
  workflow demonstrably failing the operator (prompt-class demand recorded in
  audit denials), or scheduling the phone-resident-keys increment (retained
  in the phase-3 PRD, re-homed with this phase).
- **`privileged-command` class** — sudo approval-phase enforcement; designed
  first-class in the phase-1 registry, demand-triggered.
- **Ceremony transport** — the rail is file-based today and AirDrop is only the
  convenient Mac delivery, so emailing an attachment already works from a Linux
  or Windows seat; this phase would be about *ergonomics*, not capability. The
  design constraint that decides it: integrity is already handled (the phone
  verifies and the operator approves a diff, so the transport is untrusted by
  construction), but **confidentiality is not** — a ceremony request carries
  fleet topology and proposed authorization changes. So no third party may hold
  the payload, the same reasoning that made coordinator carriage default-off in
  the [threat-model review](threat-model-review.md)'s G7. Stated precisely, the
  rule is that **no third party may hold the payload in a form it can read** —
  holding ciphertext it cannot decrypt is fine, and that distinction is what
  opens the design space. Three tiers, by how much egress they cost:

  1. *No new egress.* A **URL that carries the payload itself** (custom scheme,
     or a universal link whose fragment never leaves the client), or **animated
     multi-frame QR** — the air-gapped standard from the hardware-wallet world
     (BC-UR, as used by Foundation Passport and Keystone) for payloads past one
     code's capacity. Proxenos Root is architecturally a hardware wallet, so
     that prior art transfers directly. Shareable, not conversationally short.
  2. *Narrow, one-shot egress.* A **rendezvous service** at a separate host
     (`get.proxenos.systems`) brokering an encrypted one-shot transfer. This is
     the only tier that buys a genuinely SHORT code, and the mechanism matters:
     a short code is safe iff it is a **PAKE password** (the magic-wormhole /
     croc model — SPAKE2 over the code, one guess, a wrong guess burns it),
     never a lookup key into a stored blob. A simpler variant that needs no new
     primitive and no simultaneity: a ~128-bit key in the URL **fragment** plus
     a one-shot ciphertext mailbox, giving ~22 shareable characters and
     compose-now-sign-later, which matches how a ceremony actually happens.
     Two constraints, both non-negotiable: it must **not** be the entitlement-
     gated relay, whose admission rule is the singular predicate with NO exempt
     path (ADR 0028) and whose parties are by definition already members —
     ceremony parties are not-yet-members, so a free lane there would carve the
     exempt path the invariant forbids; and **"only ceremony files" cannot be
     enforced**, because a server that cannot read the payload cannot check its
     format, so the real controls are a hard size cap (KB-scale payloads, so a
     low-hundreds-of-KB ceiling is ample for the use and useless for a general
     file service), rate limiting, and a short TTL. Concede the metadata: the
     rendezvous learns that a pairing happened, both IPs, timing, and size.
  3. *Standing egress.* The live factor channel — see the next candidate.

  Tiers 2 and 3 both revise the bounded-egress invariant, but by very different
  magnitudes: tier 2 is one-shot, operator-initiated, to a known origin,
  carrying an opaque blob, and may deserve a narrower ADR of its own rather than
  waiting on the live channel. Entry gate: the file rail measurably annoying the
  operator on a non-Mac seat.
- **Live factor channel + browser P2P transport** — recorded together
  deliberately. An iroh-over-WASM browser transfer and the mint-on-demand
  prompt-class round trip both want a **standing** channel from the phone, which
  revises the **bounded-egress invariant** (Proxenos Root reaches exactly two
  origins, asserted by `ios/tools/assert-bounded-egress.sh`), so whichever lands
  first pays that cost — and the live channel is by far the larger prize. Scope
  them as one decision rather than two phases. Note this is a *standing* channel
  and therefore a strictly wider change than the ceremony-transport candidate's
  tier 2, which is one-shot and operator-initiated; do not let the two be
  conflated into "we already broke bounded egress."

## Capstone evidence

Recorded milestone evidence lands under `results/` as
`M<phase>.<milestone>.jsonl` with raw transcripts beside it — the byzantion
`results/` convention.
