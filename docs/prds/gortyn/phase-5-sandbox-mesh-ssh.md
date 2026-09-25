# PRD: gortyn/phase-5 — sandbox → mesh SSH

> **Status: DRAFT (2026-09-24) — not planned, nothing locked, nothing built.**
> Chosen as gortyn/phase-5 by the operator on 2026-09-24, ahead of the live
> factor channel, which stays the next candidate after it (§Why this phase
> first). This draft turns the Hermes demo's roadmap (its S0 recon §F) into
> numbered items with pinning-test intents and the open calls a planning
> session must decide; that session locks decisions, writes kickoffs, and
> replaces this header. Revised the same day after a Fable design review
> (§Review: 17 findings, two blockers, all dispositioned).
>
> **Related:** [gortyn/phase-2](phase-2-ssh-stream-bridge.md) (the dial door,
> the pin store, admission-v1; decision 8 and §Forward alignment) ·
> [gortyn/phase-3](phase-3-ssh-agent-brokering.md) (the brokered agent, the
> sandbox's ssh client plumbing) · [gortyn/phase-4](phase-4-mesh-agent-forwarding.md)
> (P4-34b, the raw-create precedent) · [ADR 0037](../../decisions/0037-ssh-egress-rides-connect.md)
> (SSH egress rides CONNECT) · [ADR 0031](../../decisions/0031-agent-durable-principal.md)
> (Draft — the agent principal this phase does NOT build) ·
> [`results/hermes-demo.md`](results/hermes-demo.md) (the demo that ran
> against a Docker stand-in because this phase did not exist) ·
> `docs/architecture/invariants.md` §Sandboxing (egress) and §Mesh (the dial
> ladder).

## Thesis

A sandbox cannot reach a fleet seat over SSH today. Every seat's sshd listens
on loopback only (the Windows seats still answer on :22), the only way in is
the `.mesh` dial door (IPC tag 102), and that door is host-only: the sandbox's
one off-box byte path is the CONNECT egress proxy, which resolves names on the
host and dials TCP, and gortyn/phase-2 recorded that the proxy "is not on this path
and is never modified" (decision 8's note). So an agent in a sandbox can SSH
to a Docker sshd on the Mac's loopback (the Hermes demo) and to GitHub, but not
to `odin`, and the dev-sandbox runbook's `remote-gate` cannot run from one.

The phase joins the two existing halves: a recipe declares a seat as
`<uuid>.mesh`, the egress proxy hands a CONNECT to that name to the same
dialer the host door uses, under the same ladder order (with one deliberate
difference: the sandbox verifies pins and never creates one), and the
sandbox's ssh verifies the seat against the host's pin store. Admission at the
target is the dialing seat's `ssh-admission` grant. The signature is the
brokered agent's, and **the per-destination `ssh-signing` record is a control
only where the dialing seat is armed `on`** — at `off` the local door signs
unevaluated and at `audit` advisory (§Risks).

## Why this phase first (decided 2026-09-24)

- **Demand exists.** The dev-sandbox runbook (`harness-recipes.md`
  §`claude-code-subscription`) needs `remote-gate` from a sandbox; the Hermes
  demo's SSH backend reached a stand-in, not a seat. The live factor channel's
  entry gate — the standing-grant workflow demonstrably failing the operator —
  has not fired (the demo's ceremony was ~6 minutes, mostly approval).
- **No frozen surface changes, if raw create stays out** (O8): no wire,
  IPC-tag, capability-tag or audit-kind change, and no proto change under
  O8's proposed answer. The live channel revises Proxenos Root's
  bounded-egress invariant and carries its own ADR (0034).
- **The 2026-09-17 sequencing logic, again.** gortyn/phase-4 ran before the live
  channel because forwarding defined what a prompt must render about the
  requester. This phase adds a requester shape — a sandbox on the seat itself,
  signing for a fleet hop — and its standing per-destination grants are the
  measurement of ceremony toil the live channel's gate asks for.

## The surface (as drafted — to be confirmed at planning)

**Reused unchanged:** the `proxenos/ssh/1` wire (`SshOpenFrame` has only
`target_service`, tag 1; its pump already propagates half-closes); admission-v1
(the dialer is the SEAT — `dialer_device_uuids` + `target_services = ["ssh"]`;
the seq-7 manifest, `results/transcripts/M4.6-ceremony-b-grants-seq7.json`,
admits mac-dev on odin-dev, frigg and fulla, carried into seq 8
byte-identical); the `SshDial` engine grant (tag 27); `MeshSshDialer`;
CONNECT passthrough with `HEAD_READ_DEADLINE`, `MAX_INFLIGHT_EGRESS` (the
permit is held across the dial and the splice) and the per-connection
`NetworkPolicy` re-check; the four `network.*` kinds and their reason set;
the audit envelope's `actor_sandbox` column; the `SshClientFiles` control
frame (tag 17).

**Changes:**
- `proxenos-capabilities`: the `.mesh` shape rule at `NetworkPolicy`
  construction and decode (P5-1).
- `proxenos-kernel`: `recipe_launch` pre-issues `SshDial`; the create core
  and the sandbox's registered-policy entry carry that capability id and the
  owning user; a verify-only pin method (P5-3); `SshDialer::open_ssh` takes
  the requesting sandbox (P5-4).
- `proxenos-sandbox`: the proxy's `.mesh` branch and a sandbox-side dial seam
  (a one-implementer trait, forced by the dependency direction — the kernel's
  own `SshDialer` is the precedent); the pin file joins the `known_hosts`
  derivation sources.
- `proxenos-daemon`: the seam's adapter over the kernel dialer; the flow row's
  `actor_sandbox`.
- Normative text: ADR 0037, phase-2 decision 8's note (superseded by pointer),
  invariants §Sandboxing and §Mesh, and the CLAUDE.md egress headline.

## Numbered items (P5-N; each with its pinning-test intent)

**P5-1 — Declaration, and `.mesh` reserved.** A recipe declares a seat as an
`Ssh` destination `<device-uuid>.mesh`. The shape rule lives in
`proxenos-capabilities` (at `NetworkPolicy` construction and decode, so raw
create, recipes and the CLI share one rule), and a destination whose host
ends in `.mesh` (ASCII case-insensitive, `parse_mesh_host`'s rule) must be:
a single canonical-uuid label; protocols exactly `[Ssh]`; ports `[]` or
`[22]`; never a glob whose apex is `mesh` (`*.mesh` would reach every seat);
never the local seat's own uuid. `recipe_launch` pre-issues
`SshDial{target_device_uuids}` for exactly the declared uuids, beside the
`NetworkPolicy` it already issues — the `AgentBrokering` / `AgentForward`
precedent. A recipe with no `.mesh` row gets no `SshDial`.
`recipe register --ssh <uuid>.mesh` is the CLI shape.
*Pin:* table + proptest over the shape (uuid case, a non-uuid label, `*.mesh`,
port 2222, an `Https`-labelled `.mesh` row, the own-seat uuid — each refused);
a launch test that the pre-issued set equals the declared set (an extra, a
missing and an empty set each fail it).

**P5-2 — The egress branch, ladder split around the audit trail.** The proxy
writes `network.connection_allowed` and the `network_connections` row at step
7, before step 8 opens the upstream, so a refusal after step 7 can only be a
502 with a zero-byte `connection_closed{clean = false}` — the existing
upstream-failure shape. The ladder therefore splits:

- **Pre-dial, between steps 6 and 7 → 403 + `network.connection_denied`:** the
  per-CONNECT `SshDial` check — the same engine `check` the door runs, with
  the required value exactly `SshDial{[that uuid]}` (never empty: the empty set
  is the lattice bottom), `calling_sandbox` set, session-bound like the
  `NetworkPolicy` beside it, its refusal mapped through the proxy's existing
  `denial_reason()` — so no new reason string. The uuid and service rungs are
  vacuous after P5-1 and stay as asserts.
- **At step 8 → 502 + `connection_closed{clean = false}`:** the seam unset
  (mesh off), the pins unset, the dial's own error map, and the verify-only pin
  check (P5-3) — the door's "zero-byte `clean = false` flow row by design".

The proxy claims the whole `.mesh` suffix: whatever the port or label, a
`.mesh` target never reaches the resolver — mesh or refuse (decision 8's
"mesh or nothing"), defence in depth behind P5-1. The seam is late-bound (the
proxies are built before the mesh dialer is installed).
*Pin:* one discriminating test per rung, each proved against a splice that
skips it, including a test that a refused `SshDial` writes `denied`, never
`allowed`; a fake-dialer test that a declared seat splices both ways and an
undeclared one never reaches the dialer; a resolver-never test over a
non-uuid `.mesh`, `.mesh:2222` and an `Https`-labelled `.mesh` host.

**P5-3 — Pins, never trust on first use.** Two halves:
- **The branch verifies and never writes.** `SshPinStore::pin_or_verify` pins
  on first contact — right for the host door, a sandbox-side TOFU here, which
  the invariants forbid. The phase adds a verify-only method
  (`Verified | Mismatch | Unpinned`, never writes); `Unpinned` is refused.
  This is the ladder's ONE deliberate divergence between the two doors: same
  order, one differing rung (unpinned — the door pins and proceeds, the branch
  refuses).
- **Guest ssh sees the same pins.** The pin file (known_hosts format,
  `<uuid>.mesh` lines) joins the operator's `known_hosts` as a derivation
  source, filtered to the declared uuids as for any declared host. An
  unpinned declared seat yields no line and the launch warns, naming the
  remedy: dial it once from the host (`ssh <uuid>.mesh`), which pins it.

This keeps ssh's own host-key layer even under a harness that overrides it:
the Hermes demo showed `accept-new` refusing a CHANGED key when the guest held
a pin, with the grant the only backstop on a first contact (`future/0147`); a
declared seat never has a first contact from a sandbox.
*Pin:* the verify-only method's table (never writes, proved by the file's
bytes); the two-door ladder table with its single divergence row; derivation
(declared seats only; an undeclared pinned seat absent; the warn's text).

**P5-4 — Attribution.** `SshDialer::open_ssh` gains the requesting sandbox,
and `FlowAuditRow` carries it, so the dialer-side `ssh.stream_closed` row has
`actor_sandbox` (`start_flow_audit` passes `None` today). The registered-policy
entry gains the owning user so the branch's row carries `actor_user` as the
door's does. The target still attributes the dialer by device uuid only.
Fold in `future/0150` (the signing `grant.denied` rows' missing
`actor_sandbox`). The `network.*` row and the flow row correlate by sandbox
and time, not by a shared id, and on an errored close the proxy zeroes its byte
counts while the flow row keeps real ones — recorded, not fixed.
*Pin:* the flow row's `actor_sandbox` equals the sandbox, proved against the
`None`; the host door's rows keep it NULL. The trait change updates
`MeshSshDialer` and every test fake.

**P5-5 — Names and users: the minimum only.** Guest ssh runs as root and
defaults the remote user to `root`; the operator or harness types
`user@<uuid>.mesh` (Hermes's `terminal.ssh_user`). Generated
`Host`/`HostName`/`User` stanzas are deferred: a name on the recipe's Ssh row
is a new `AllowedDestination` field, a proto change this phase avoids.

**P5-6 — Grants.** No new class and no format change. One `ssh-signing`
userauth record per target seat — the seat as requester, the key, the remote
user, the seat's sshd host keys as `dest_hostkey_fingerprints`,
`allow_unbound_destination false` — which binds only at `on` (§Risks).
Admission at the target is the dialing seat's existing `ssh-admission` record,
enforced at `off` and `on` alike (only `audit` is advisory).

**P5-7 — A per-sandbox stream bound.** `MAX_INFLIGHT_EGRESS` is daemon-wide,
the served `proxenos/ssh/1` side has no per-peer bound (the agent tenant has
`AGENT_PEER_UPSTREAM_SHARE`), and each admitted stream splices straight to the
target's loopback sshd, whose `MaxStartups` then drops pre-auth connections
for everyone on that seat. A per-sandbox concurrent-`.mesh`-stream constant in
the branch, sized by measurement against `remote-gate` (≥ 4 connections per
run), or an accepted risk with the residual stated. *Open call O9.* A dial to
a dead seat also holds its egress permit for up to `FIRST_FRAME_TIMEOUT` (30
s) — not a regression (`TcpStream::connect` has no timeout today).
*Pin (if built):* the N+1th concurrent stream refused, the Nth served.

**P5-8 — Close semantics.** The branch splices the guest's CONNECT tunnel to
the mesh stream; `copy_bidirectional` shuts down each half on EOF, the dialed
stream's guard forwards the shutdown to the mesh stream, and the target's pump
maps read-EOF to a loopback write shutdown — so half-closes propagate end to
end with no wire change. ssh does not need them anyway (it carries end-of-input
inside its encrypted stream); `future/0146` stays a limitation of the host-side
`dial` for non-ssh drivers.
*Pin:* a remote close ends the guest tunnel and a guest close ends the mesh
stream, each observed through the fake dialer, with the byte-count caveat
(P5-4) asserted rather than hidden.

**P5-9 — Backends.** AVF, Firecracker and the Linux container tier: the branch
lives in the shared proxy, so tiers differ only in the ssh client files'
delivery, which gortyn/phase-3 covers. HCS is out: the proxy's `serve` is
transport-neutral and the Windows loop calls it, so the HCS tier refuses a
`.mesh` destination typed at create (the agent directive's precedent), never
a runtime 502 (the Windows fleet-SSH parity candidate owns it).

**P5-10 — Normative text.** One byte path stays one — the guest's door is
unchanged (in-guest relay → its per-sandbox egress listener), it asserts
nothing, the proxy terminates nothing, and the daemon holds the mesh identity.
But two clauses move — names resolve daemon-side "by DNS" (a `.mesh` name
resolves by membership), and decision 8's "the CONNECT egress proxy is not on
this path" — so invariants §Sandboxing gains a gortyn/4.3-style structural
argument, each reason pinned: spec-declared and gated twice per CONNECT
(`NetworkPolicy` and `SshDial`); the destination is one exact uuid checked as
an identity, never a glob; passthrough; no authority beyond the launcher's
session-bound pre-issue. §Mesh: the ladder runs from two doors in one order
with one differing rung. ADR 0037 gains a dated amendment (*O5*); decision 8's
note is superseded by pointer, not edited; the CLAUDE.md egress headline is
updated in the same commit (≤ 4 lines). `harness-recipes.md`: declaring a
seat.

**P5-11 — Evidence.** A clause-1 record, **the dialing seat armed `on`**: an
AVF sandbox on mac-dev → odin-dev over the mesh — one allowed login, and
refusals for an undeclared seat (403, `denied`), an unpinned declared seat
(502), and an ungranted user (the sign refused) — each with its `network.*`,
`agent.*`, `grant.*` and `ssh.stream_closed` rows; and `remote-gate fast` from
the sandbox (needs rsync in the guest). A Firecracker leg from odin-dev only if
odin-dev is armed `on` for it.

## Open calls (for the planning session)

- **O1 — Is seat-scoped admission acceptable?** Any sandbox on a seat whose
  recipe declares a target reaches it under that seat's admission and signing
  grants; the target cannot tell a sandbox from the operator. The recipe
  declaration and the per-CONNECT `SshDial` are the only per-sandbox scope, and
  any local session holding `RecipeManage` can declare. Per-agent scope is ADR
  0031 (gated on its decision 2) — recorded here, not solved.
- **O2 — Pins host-only?** Drafted as host-only (the branch never writes).
  Cost: a seat must be dialed once from the host before a sandbox can reach it.
- **O3 — Names** — deferred (P5-5); reopen with a recipe-field change.
- **O4 — A `SandboxLifecycle` attenuation axis** ("may declare fleet seats")
  beside the tier set and `allow_writable_binds`, or leave it to
  `RecipeManage`. An axis touches the canonical `Attenuable` order.
- **O5 — ADR 0037 amendment or a new ADR?** Drafted as an amendment.
- **O7 — Lifetime.** The pre-issued `SshDial` is session-bound like the
  `NetworkPolicy` beside it (`future/0073`): a sandbox that outlives its
  launcher loses mesh SSH with its egress. Inherit, or wait for 0073's fix.
- **O8 — Raw create.** Proposed: a raw `SandboxCreateRequest` whose policy
  carries a `.mesh` row is refused `bad_request` (recipe-only this phase). The
  alternative — a supplied tag-27 capability value-checked at create against
  exactly the declared uuids (P4-34b) — needs a field on the create request or
  the spec, a proto change. Also decide whether `recipe.launched` names the
  `SshDial` capability (it names lifecycle, network policy and exec; 4.3 did
  not add the forward capability) or leaves it to `capability.issued`.
- **O9 — The per-sandbox stream bound** (P5-7): a constant, or accepted risk.
- **O10 — Posture.** Warn at launch when a `.mesh` recipe launches on a seat
  not armed `on` (the signing record binds nothing there), or refuse, or
  document only.
- **O11 — Re-approval of standing admission records** (§Approval surface).

(O6, guest scratch tmpfs, was cut at review: it is a platform limitation for
every multiplexing harness, tracked as `future/0151`, not mesh SSH.)

## Deferred (named)

ADR 0031's admission-v2 and `Requestor::Agent` (per-agent scope); target-side
sandbox attribution (an attestation field on `SshOpenFrame`, tag 2 later);
counted ssh budgets; generated ssh_config names (P5-5); the Windows guest;
a devcontainer target (a new `target_service`, `future/0103`); guest scratch
tmpfs (`future/0151`) — a dependency for multiplexing harnesses, not an item.

## Data inventory

| Stream | What's in it | Where it flows | Where it's stored | Retention |
|---|---|---|---|---|
| SSH session bytes | encrypted ssh transport (content invisible to Proxenos) | guest ssh → in-guest relay → egress proxy → mesh stream → target proxd → loopback sshd | not stored | none |
| Egress rows | sandbox, `<uuid>.mesh`, port, decision, reason | daemon audit | `audit_entries` + `network_connections` | permanent (hash chain) |
| Flow rows | stream open/close, bytes, `actor_sandbox` (new) | both seats' audit | `audit_entries` | permanent |
| Sign rows | key, user, destination fingerprint, verdict | dialing seat's broker | `agent.*`, `grant.*` rows | permanent |
| Pins | seat host-key lines | pin store → per-sandbox `known_hosts` (tag 17) | `<state_dir>/ssh/host-pins`; guest tmpfs copy | store: until removed; copy: sandbox life |

## Custody table

No new key material. The signing key stays in the operator's upstream agent
(Bitwarden on mac-dev), reachable only through the brokered socket and — at
`on` — each signature's grant verdict; the mesh identity stays with the
daemon; seat host keys are public and live in the pin store.

## Approval surface

The phase adds records, not formats: per-seat `ssh-signing` userauth records
in an existing class. It also changes what EXISTING records authorize.

| Question | Answer (as drafted) |
|---|---|
| What does the approver see? | The phone's existing card: requester (the seat itself), key, `userauth`, user, and each destination host-key fingerprint. No sandbox, recipe or agent identity: approving one per-seat record authorizes every declaring sandbox launched by any local session holding `RecipeManage`, for the record's window. |
| Can a compromised composer swap what is signed unseen? | No — the binding's fields are the rendered fields (gortyn/1.1's fix). |
| Diff or inventory? | A diff: N added records against the prior set. |
| Where does naming come from? | The weak point. A seat's host-key fingerprint is opaque on the phone; the demo's practice was printing the live key's fingerprint beside the diff, and the composer's pin-store mapping is untrusted. *Open:* a phone-held map from the seat keys it already knows. |
| Does an approved record change meaning at upgrade? | **Yes — every installed `ssh-admission` record.** They were approved when only the operator's host session could dial; after this phase each also admits every declaring sandbox on the dialing seat. *O11:* re-present the standing admission records at the phase's ceremony (a no-op diff is still a conscious re-approval), or record the decision not to. |
| Is the card a control everywhere? | **No — only on a dialing seat armed `on`.** At `off` the local door signs unevaluated; at `audit`, advisory. |

**Disclosure:** changelog (a recipe can declare a fleet seat as an SSH
destination; existing `ssh-admission` records now also admit declaring
sandboxes; the signing record binds only at `on`); the ADR 0037 amendment;
the invariants deltas; the `harness-recipes.md` section.

**Evidence:** P5-11 → clause 1 (live fleet, AVF tier); the phase's ceremony
→ clause 4. Everything else is CI-expressed.

## Size and sessions (hypothesis)

The first estimate (400–700 production lines) predates the review; with the
capabilities shape rule, the registry and create-core threading, the
verify-only pin method, the trait, adapter and fakes, and the stream bound,
plan for roughly **800–1,400**. Sessions: S0 planning (lock O1–O11, kickoffs);
S1 the shape rule, declaration, pins and client files (inert without the
branch) — first push opens the draft PR; S2 the branch, the adapter,
attribution, the bound; S3 ceremony, evidence (after a CI-green push), docs,
close. Budget a fourth if S2 splits.

## Risks

- **The per-destination signing record binds only at `on`.** mac-dev is armed;
  every other seat is `off`, where a declaring sandbox gets any key in that
  seat's agent signed for any user and destination, and this phase gives that
  signature reach to every seat whose admission names the dialer (O10).
- **Seat-scoped grants ride every declaring sandbox** (O1), and standing
  admission records widen at upgrade (O11).
- **Revocation does not cut a live tunnel.** The per-CONNECT checks do not
  interrupt an established splice; a revoked `SshDial` or `NetworkPolicy`
  (session close, `future/0073`) leaves a running ssh session alive until it
  ends — as TCP egress today. The target's sweep reacts only to admission
  revocation.
- **A resolver fallback would make `.mesh` a DNS name** — P5-1's shape rule
  and P5-2's resolver-never pin are the guards.
- **The ladder forks** — two doors, one order, one deliberate divergence;
  pinned by one table run against both.
- **A sandbox can crowd a seat's sshd** (P5-7, O9).

## Review

**Fable design review, 2026-09-24** (read-only, against `808baf53`). Verdict:
the core bet is sound — `<uuid>.mesh` parses today, the seams are where the
draft said, the bounds and the one-byte-path invariant survive, half-close
comes free — but the first draft could not be built literally. Findings and
dispositions (all taken into this revision):

1. **Blocker** — refusals at step 8 would answer 403 after step 7 had written
   `allowed`. → P5-2 splits the ladder: pre-dial 403 + `denied`; step-8 502 +
   `closed{clean = false}`; no new reason string.
2. **Blocker** — the door's pin rung pins on first contact; run verbatim, the
   sandbox would author pins. → P5-3's verify-only method; the ladder's one
   declared divergence.
3. **Major** — `.mesh` not reserved: `*.mesh`, non-uuid labels, other ports
   and `Https` labels parse, and the shape rule was recipe-only. → P5-1's rule
   in `proxenos-capabilities`; P5-2's proxy claims the suffix.
4. **Major** — raw create unaddressed; "no proto change" depended on it. → O8
   (proposed: refuse); §The surface lists the threading.
5. **Major** — the signing record binds only at `on`. → Thesis qualified;
   Risks; P5-11's precondition; O10.
6. **Major** — every approved `ssh-admission` record changes meaning. → the
   approval-surface row; Disclosure; O11.
7. **Major** — no per-sandbox stream bound. → P5-7, O9.
8. **Minor** — the pre-issued `SshDial` at the door's rung: verified, with two
   differences (calling sandbox; no ownership pre-check). → written into P5-2.
9. **Minor** — half-close: verified, stronger than drafted; a byte-count
   disagreement between rows. → P5-8, P5-4.
10. **Minor** — the pin file joins derivation cheaply; the warn must name the
    remedy. → P5-3.
11. **Minor** — attribution feasible; `actor_user` asymmetry. → P5-4.
12. **Minor** — HCS needed a stated behaviour. → P5-9 (typed refusal at
    create).
13. **Minor** — guest scratch and names mis-scoped. → P5-7 (old) cut to a
    dependency; P5-5 minimum only.
14. **Minor** — one path stays one, but the invariant needs the 4.3-style
    argument. → P5-10.
15. **Nit** — bounds and construction order verified; name the trait
    precedent. → §The surface.
16. **Nit** — the seq 7/8 admission claim is not derivable from code. → cited
    to the seq-7 manifest transcript; the size estimate doubled.
17. **Nit** — revocation does not cut a live tunnel. → Risks.
