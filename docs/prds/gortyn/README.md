# gortyn — generation Γ phase plan (the factor-grant plane + fleet SSH)

> **Status:** Eight phases CLOSED — track opened 2026-08-08. Phases 1–5 authored, vetted
> against the tree, and landed (phases 1–4 recast from the 2026-07-29 /
> 2026-08-06 drafts; phase 4 re-partitioned out of phase 3 on 2026-09-04:
> phase 3 is the sandbox door, phase 4 is mesh agent forwarding + the joint
> demo; phase 5 drafted from the Hermes demo's roadmap on 2026-09-24, phase
> 6 scoped at phase 5's close on 2026-09-28); phases 1–8 CLOSED (`0.24.0` on
> 2026-08-19, `0.25.0` on 2026-09-01, `0.26.0` on 2026-09-15, `0.27.0` on
> 2026-09-23, `0.28.0` on 2026-09-28, `0.29.0` on 2026-10-07, `0.30.0` on
> 2026-10-22, `0.31.0` on 2026-10-23); no phase is
> open. `gortyn/phase-1` is the producer every SSH phase consumes, and each
> consumed it on the real fleet — phase 2's admission class, phase 3's
> signing class under the seq-4 ceremony that first carried `ssh-signing`
> grants, and phase 4's forwarded signing and first live counted budget under
> the seq-5 ceremony, then G6's in-flight revocation under the epoch-24 and
> epoch-25 ceremonies, then phase 5's sandbox-widened admission records and
> the first signing records to serve a sandbox under the epoch-27 / seq-9
> ceremony, then phase 6's first human-in-loop allowances — a Touch ID touch
> at the seat spending a phone-signed budget — under the epoch-29 / seq-11
> ceremony, then phase 8's first two records, for the key that the Windows
> seat holds and for the admission to that seat, under the epoch-30 / seq-12
> ceremony, then phase 7's two allowances and phase 8's other two records, for
> connections from the Windows seat, under the epoch-31 / seq-13 ceremony. The
> full live factor channel (phone approvals; YubiKey-held factor keys became
> phase 7) stays the candidate after it, additive to phase-6; its ADR
> takes gortyn/phase-4's as-built requester model and counted-budget evidence
> as inputs, and gortyn/phase-5's sandbox requester shape.
> **The track is open-ended**: later phases append as they earn a number (the
> byzantion precedent — its README opened with one phase and sketches and grew
> to ten) — phase-6 is NOT the generation close. Stated intent: gortyn stays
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
>
> **Note (2026-11-26):** the mesh ssh-agent tenant these phases built on
> `proxenos/agent/1`, configured by `[mesh].serve_agent`, was renamed
> `proxenos/ssh-agent/1` and `serve_ssh_agent` at release-readiness t13/104.
> These records are left as written. The binary-before-config rollout order
> that gortyn/phase-4 gives for the serving key no longer holds: the key has
> no alias, so a seat's binary and its config change together.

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
                        ├──► phase-4  mesh agent forwarding + the joint demo
                        │             (the shared phase-2/3 capstone artifact)
                        ├──► phase-5  sandbox → mesh SSH (phase-2's dialer and
                        │             pins behind the egress proxy; phase-3's
                        │             brokered signature)
                        │        │
                        │        └──► phase-6  Touch ID runtime approval on a
                        │                      local Mac (phase-1's human-in-loop
                        │                      record, spent at phase-3's door)
                        └──► phase-8  Windows fleet-SSH parity — CLOSED
                                      (phase-3's upstream client and phase-4's
                                      tenant + host door on a named pipe;
                                      phase-2's Windows TARGET)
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

### gortyn/phase-4 — mesh agent forwarding — **CLOSED (`0.27.0`)** ([PRD](phase-4-mesh-agent-forwarding.md))

Phase 3's former Increment 2, carved out on 2026-09-04: the agent endpoint
as the iroh ALPN tenant `proxenos/agent/1`, so any seat's sandboxes and
shells sign through the key-holding seat's upstream agent under the same
per-signature policy — enforcement at the key-holding seat, `ForwardAgent
yes` retired — plus the joint demo phase 2 deferred at its close. Built as
gortyn/4.1–4.6 on one feature branch (`gortyn/phase-4`), closed at `0.27.0` on
2026-09-23 with verdict FINDINGS (G5 RETAINED at 5,482 µs; every hard
criterion met — `results/M4.6.jsonl` + `M4.6-real-fleet.md`).
**4.3a** is a point milestone inserted after 4.3 (the byzantion `M10.5a`
precedent — it renumbers nothing): convert the phase's evidence records to the
referenced schema `M4.3.jsonl` introduced, add their validator
(`tools/evidence` — its own tool, run by CI's `docs-tracker` job and the
pre-push hook, not a panoptest suite), and write down the rule for when a work
item carries a record at all (`docs/plan-template.md` §Evidence). It runs
before 4.4 so the validator exists while 4.4 and 4.5 are written rather than
auditing them afterwards. DONE 2026-09-19; close texts in the PRD.

*Sequencing decided 2026-09-17, on the architecture rather than on volume:
this phase runs BEFORE the live factor channel.* Forwarding is the one case
where the approver is not at the enforcing seat, so it is what defines what a
prompt must render — the requester — and a prompt surface frozen first would
repeat the gortyn/1.1 approval-surface defect; ADR 0034 decision 4 builds on
counted budgets this phase is the first to exercise on the fleet; and G6's
in-flight ordering is the rule a pending prompt needs under revocation. The
forward risk (a `/1` wire that a prompt later invalidates) is closed by five
normative conditions in the PRD's locked decision 1; the reverse risk has no
such fix. No track reshape, so no ADR.

### gortyn/phase-5 — sandbox → mesh SSH — **CLOSED (`0.28.0`)** ([PRD](phase-5-sandbox-mesh-ssh.md); 5.3's [code security review](phase-5-code-security-review.md))

A sandboxed agent reaches a fleet seat over SSH:
- a recipe declares `<uuid>.mesh`;
- the CONNECT egress proxy hands it to the same mesh dialer the host door
  uses, never to the resolver;
- the branch and the sandbox's ssh both verify the seat against the host's pin
  store, and the branch never writes a pin;
- admission stays the dialing seat's `ssh-admission` grant.

Drafted from the Hermes demo's roadmap (2026-09-24, `results/hermes-demo.md`).
Built as gortyn/5.1–5.4 on the integration branch `gortyn/phase-5` (#409),
closed at `0.28.0` on 2026-09-28 with verdict FINDINGS: every hard case
matched on both live legs, and the live peak of 1 keeps the cap at 4;
decision 12's `$HOME`-alias hypothesis failed, and its `-F` form is the
documented answer (`results/M5.4.jsonl` + `M5.4-real-fleet.md`).

*Decisions locked 2026-09-26* (the PRD's §Locked decisions):
- **Surface.** No new wire field, IPC tag, capability tag, audit kind or proto
  field; four appended network reasons (the `mesh_*` refusals).
- **Gating.**
  - Recipe-only: a raw create is refused.
  - Launch is refused unless the dialing seat is armed `on`, so the
    per-destination signing record binds wherever the path exists.
- **Bounds.** A per-sandbox cap of 4 concurrent `.mesh` streams.
- **Grants.**
  - Every standing `ssh-admission` record is re-approved once, at ONE ceremony
    that also carries the certs refresh owed by 2026-10-17.
  - Seat-scoped admission is accepted; ADR 0031 decision 2 is the successor.
- **Milestones.**
  - gortyn/5.1: the declaration, inert.
  - gortyn/5.2: pins.
  - gortyn/5.3: the branch, whose ship gate is a code-complete security
    review.
  - gortyn/5.4: live legs on AVF (mac-dev) and the container tier (odin-dev,
    armed for a window), then the close at `0.28.0`.

*Sequencing decided 2026-09-24, ahead of the live factor channel:* the
dev-sandbox runbook and the Hermes demo are live demand for it, the live
channel's entry gate has not fired, it changes no wire surface, and it adds
a requester shape — a sandbox on the seat itself signing for a fleet hop —
that the live channel's prompt should be designed with in hand, the
2026-09-17 argument again.

### gortyn/phase-6 — Touch ID runtime approval on a local Mac — **CLOSED (`0.29.0`)** ([PRD](phase-6-touch-approval.md); 6.4b + 6.4c's [code security review](phase-6-code-security-review.md))

A sandbox's brokered signature can wait for the operator's finger:
- the phone signs a budgeted `human_in_loop` `ssh-signing` record — an
  **allowance** — through the existing file ceremony;
- when only that record covers a request, proxd shows a Touch ID sheet naming
  the sandbox, the destination and the allowance, and a Secure Enclave key
  behind biometry-only LocalAuthentication signs proxd's challenge;
- each admitted ASK spends one finite-budget use, answered or not;
  unanswered, declined, failed and withdrawn asks deny with their own
  reasons, and at `on` the key-comment pointer tells the agent where to
  read why (`/run/proxenos/agent-refusal`). At `off` and `audit`, comments
  stay plain. An unlimited allowance still asks at `on`, but
  consumes no counted budget; exits before spending consume none either.

Scoped 2026-09-28 at the phase-5 close (a design-partner demo, and
`future/0153`'s recorded demand); planned 2026-09-29, and reviewed the
same day: a Fable design review, the operator's rulings, and four Codex
rounds, all to CLEAR. Built as gortyn/6.0–6.5 on the integration branch
`gortyn/phase-6` (#436), with 6.4b + 6.4c's code-complete security review and
its Codex round to CLEAR; closed at `0.29.0` on 2026-10-07 with verdict PASS:
the nine flagship arms at `on` on mac-dev (AVF), the finite allowance's four
counted asks then `budget_exhausted` with no sheet, and arm 6's approval
refused `grant_expired` by the post-answer check — an approval creates no
authority. The live drain is a limited record (`live_saturated_occupancy =
unproved`); ADR 0034 Accepted (`results/M6.5.jsonl` + `M6.5-real-fleet.md`,
the ceremony in `M6-fleet-ops.md`).

*Decisions locked 2026-09-29* (the PRD's §Locked decisions):
- **Scope.** The Mac's own sandboxes only; the `proxenos/agent/1` tenant and
  host door are unchanged. At `on`, Linux's local door refuses a
  human-in-loop-only request with a legible `prompt_unavailable`; Windows
  has no agent door, and HCS continues to refuse the directive.
- **The factor.** A Secure Enclave key behind `.biometryCurrentSet`, no
  passcode fallback, spawned as the Swift helper `proxenos-approval`; no new
  crate and no new `unsafe`.
- **Surface.** No new audit kind (60), IPC tag or grant format; four
  appended local-only reasons; appended `grant.*` fields; tag 28 gains a
  recipe-declared `deny | prompt` axis (absent = `deny`); a new
  `SandboxControlFrame` tag 18 for the refusal notice.
- **The surfaces.** A ruled edit of the phone's human-in-loop copy, with a
  factor-kind tripwire; `mesh-root allowance new | reissue` and a
  REISSUED row on the phone (standing renewals pair too).
- **Milestones**, in execution order: 6.0 a spike on mac-dev; 6.1 the factor
  (inert); 6.2 legibility; 6.3 the surfaces; 6.4a the verdict vocabulary
  (inert); 6.4b the ask's lifecycle (dark) and 6.4c the live door, whose
  shared ship gate is a code-complete security review; 6.5 the ceremony, a
  text flagship at `on` on mac-dev, and the close at `0.29.0`. About twice
  phase-5's size, ~11 sessions in five waves.

*Sequencing decided 2026-09-28, ahead of the full live channel:* the
screenless tier needs no live channel — the allowance rides the file ceremony
and the touch happens at the seat — and the full channel must stay additive to
it (the PRD's §Additivity walks a YubiKey factor and the phone against every
seam this phase ships).

### gortyn/phase-7 — YubiKey PIV as a screenless factor (Linux and macOS) — **CLOSED (`0.30.0`)** ([PRD](phase-7-yubikey-approval.md); 7.1–7.3's [code security review](phase-7-code-security-review.md))

A seat without a Touch ID sensor gets the same screenless factor: a YubiKey
PIV key in slot 9c (P-256, PIN ALWAYS + touch ALWAYS) signs the same
approval request, spends the same phone-signed allowance and writes the same
rows. No new audit kind (60), IPC tag, grant format or denial reason: the
appends are a factor kind (`yubikey_piv`), a policy (`pin_touch`), six
`factor_failure` strings, three enrollment-rejection strings, enrollment
format 2 for non-Mac kinds, and ONE launch-default config key
`[approval].prefer_factor` (permanent; blocks a rollback below `0.30.0`).
PIN
entry is the OS prompt per platform (macOS: CryptoTokenKit's own dialog
through the existing Swift helper; Linux desktops: askpass + a
`notify-send` banner from the new `proxenos-factor` helper; headless Linux:
no prompt in reach → `pin_required` before `ready`, nothing spent — no
headless mode), never proxd, never disk (two recorded exceptions: the prompt's
register state where the hard core limit is 0 and the crash handler ignores
the limit, and a crash of a prompter the helper does not start
(pinentry-gnome3's gcr-prompter, whose limit is the session's;
`future/0305`)). LOCAL scope only;
installed allowances are not re-presented. Scoped 2026-10-05/06 by the
release-readiness PRD (§T5, on the RELEASE gate); the PRD drafted
2026-10-12 and reviewed to CLEAR before any append: PRD → the 7.0 spike's
GO on mac-dev + odin-dev → 7.1 vocabulary (inert) → 7.2a helper core +
the Linux prompts → 7.2b banner, Mac mode, packaging → 7.3 live, dark
behind a code-complete
security review → 7.4 docs (ADR 0034's one amendment) → 7.5 legs on
odin-dev and mac-dev → the close (`0.30.0`). Windows factors and fleet
scope are later phases.

*Closed 2026-10-22 (gortyn/7.5):* the security review's dispositions landed, and
`SELECTION` flipped `Live` (#722). L1 on odin-dev at its desktop ran its seven arms:
the four that reach the prompt spent one use each, and the three refused before it
spent nothing. L2 on mac-dev ran its four: the token first under `prefer_factor`,
Touch ID on `token_absent`, Touch ID with the preference removed, and one wrong PIN.
macOS re-asks in place, so that arm ends declined, not `pin_wrong`. The security
review's G-item S7 was measured: an orphaned CryptoTokenKit dialog stalls a
token-first seat's next ask, unspent (`future/0315`). Every spend was checked against the chain; the
allowances came from the shared seq-13 ceremony. odin stays at `on`; mac-dev ends
Touch ID first, without the preference. Verdict PASS: `results/M7.5.jsonl`, with the
per-item close texts P7-20–P7-25 in the PRD.

### gortyn/phase-8 — Windows fleet-SSH parity (the key-holding Windows seat) — **CLOSED (`0.31.0`)** (planned 2026-10-12; [PRD](phase-8-windows-fleet-ssh.md); 8.1–8.4's [code security review](phase-8-code-security-review.md))

A Windows seat holding keys in the OpenSSH agent service serves
`proxenos/agent/1` like any other seat, dials `<uuid>.mesh` through a host
named-pipe door, and is loopback-only behind the mesh — gortyn/8.0–8.4, with
no new wire tag, audit kind, grant format, config key or `unsafe`;
*(as built: the new `unsafe` blocks are Windows FFI in `proxenos-ipc` (the
upstream server check and the review's state-dir custody), and mjolnir keeps
LAN `:22`, key-only, beside the mesh (decision 9 as re-amended 2026-10-15))*;
gortyn/8.5 is the close (a code-complete security review of 8.1–8.4, the
real-fleet leg, the minor bump). **Entry gate (RULED 2026-10-05, amending
phase-3 decision 8's "the source-only posture ends (OV signing)"): fleet
source builds; ships in a tagged release only once signing exists.** The
first public release carries it (release-readiness
[REL-7](../release-readiness/README.md)). The HCS sandbox agent door, the
`.mesh` lift for the HCS tier and the Windows factors (YubiKey through the
Smart Card KSP; Windows Hello only after an H0 spike) are a named successor
phase after the first release, each with its own security review.
Candidate recorded 2026-09-17 at the phase-4 planning; mjolnir is the live
seat, saga the `windows` lane.

*Closed 2026-10-23 (gortyn/8.5, `0.31.0`):* the code security review of 8.1–8.4 closed
with no critical or major open (#667, #676). L3 ran on the real fleet with
mjolnir on the phase head and the records of decision 11 at grant seq 13:
- a mac-dev sandbox signed with the key held on mjolnir, and an uncovered
  destination was refused there;
- mjolnir dialed odin-dev through its host pipe door, the signature made at
  mac-dev;
- mac-dev reached mjolnir's sshd through the bridge, and the scanner gate
  passed.

Only mjolnir ran the head: mac-dev and odin-dev ran phase-7's build, so
phase-8's platform-neutral changes rest on the every-lane tests (operator
ruling, 2026-10-22). Found at L3: a Windows `ssh.exe` through the dial bridge
never exits after its session (`owed/phase-8/04`, a Follow-up; *2026-10-29:
found in Win32-OpenSSH's client, promoted to
[`future/0322`](../../future/0322-windows-ssh-exe-never-exits-when-its-stdout-is-a-pipe.md)*), and Defender
flagged two CI-built exes (`release-readiness/owed/t9/05`). Records:
`results/M8.5.jsonl` and `M8.5-real-fleet.md`, with the per-item close texts
P8-1–P8-30 in the PRD.

## Candidate later phases (unnumbered — candidates, not commitments)

- **Live factor channel** (the next candidate after gortyn/phase-6, which
  takes ADR 0034's screenless tier — a Touch ID touch at the Mac spending a
  phone-signed allowance; phone approvals remain here, additive to phase-6;
  YubiKey-held factor keys moved to gortyn/phase-7, planned 2026-10-12, at
  endpoint scope — fleet scope for PIN + touch stays a later decision) — the
  prompt-class / mint-on-demand round trip to the phone. Deliberately NOT
  in phases 1–3: Proxenos Root's bounded egress and file-based ceremony
  I/O are load-bearing invariants, so a live channel
  is its own designed phase with its own ADR. Entry gate: the standing-grant
  workflow demonstrably failing the operator, or scheduling the
  phone-resident-keys increment (retained in the phase-3 PRD, re-homed with
  this phase). *Sequenced AFTER gortyn/phase-4 (decided 2026-09-17); its ADR
  takes gortyn/phase-4's as-built requester model and counted-budget evidence as
  inputs. Gate wording corrected the same day:* the earlier text read
  "prompt-class demand recorded in audit denials", which cannot fire for
  `ssh-signing` under `on` — a key covered only by a prompt-marked record is
  WITHHELD from the identities answer, so a stock client never asks to sign
  with it and the demand shows as `agent.request`'s `identities_withheld`
  count, never as a `prompt_unavailable` denial (the advisory denial does
  record under `audit`). Demand is therefore read from withheld prompt-class
  identities or from the operator's own stated need.
  *Demand recorded 2026-09-25* (`future/0153`): a harness spent the brokered
  agent unprompted in the subscription dev sandbox. ADR 0034's screenless
  (touch) tier needs no live channel — the phone signs the allowance through
  the file ceremony, and the touch happens at the seat — so it may be scoped
  ahead of the standing-egress channel rather than with it.
- **`privileged-command` class** — sudo approval-phase enforcement; designed
  first-class in the phase-1 registry, demand-triggered.
- **Windows fleet-SSH parity** — PLANNED as gortyn/phase-8 (2026-10-12; the
  entry above), CLOSED 2026-10-23 (`0.31.0`). The candidate text recorded 2026-09-17 at the phase-4
  planning — phase 2's Windows-TARGET carve-out, phase 3's decision 8 (no
  named-pipe upstream client), phase 4's keyless Windows seat, phase 5's
  `.mesh` refusal on HCS — is carried in the PRD's §Thesis; its entry gate
  was amended 2026-10-05 (above). The HCS-tier items are the successor phase.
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
`results/` convention. The gortyn capstone — phase 2's deferred joint demo, run
at phase 4's close — is `results/M4.6-real-fleet.md` §The joint demo: from
mac-dev, `ssh <frigg's uuid>.mesh` signed at odin-dev under phase-3 policy,
surviving a Wi-Fi → tether flip; driven by `tools/gortyn-m46/demo.sh`,
recorded as `results/transcripts/M4.6-demo.cast` (+ the rendered
`M4.6-demo-typescript.txt`).
