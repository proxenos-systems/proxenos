# PRD: gortyn/phase-1 — Capability grant model (factor-signed grant records)

> **Status: CLOSED (2026-08-19 — gortyn/1.1 Chunk E, the ceremony-v5 phone
> increment; workspace `0.24.0`).** Scope authored 2026-08-06, vetted against
> the tree and landed 2026-08-08; spike-closed at `0.23.0` (Chunk D, ADR 0029
> Accepted on G1–G5); phase-closed at `0.24.0` on the real-fleet ceremony —
> grant set seq 1 installed fleet-wide at epoch 19, G6's human-mediated
> baseline EVALUATED at 17.3 minutes (`results/M1.1-d.jsonl`,
> `results/transcripts/M1.1-e-*`). Chunk-E per-item close texts: the second
> block at the end of §Spike gates. Deferred, named (honest-close): the live
> factor channel (its own phase; the <10 s budget lives there), stale-ack
> grace, scoped-set UX, recipe-hash words, the tag-99 spent-count read (its
> trigger re-recorded in M7), the grant-wire acceptance proptest twin
> (`future/0076`), and a Rust-side consumer for the committed render fixture
> (the Swift suite consumes it today). Owner: DD.
> [ADR 0029](../../decisions/0029-factor-signed-grant-records.md) is
> **Accepted** (ratified 2026-08-18 at spike close — increment 0's gates
> executed, `results/M1.1-d.jsonl`; designs are hypotheses until executed,
> and this one was) and carries the architecture decisions.
> **Read first:** `docs/architecture/invariants.md` §Capabilities (the engine +
> Principle 16), §Mesh (the v2 format freeze, the voucher precedent, the
> ceremony discipline, bounded phone egress);
> [ADR 0019](../../decisions/0019-mesh-cert-format-v2-relay-set-and-domain-separation.md);
> [ADR 0028](../../decisions/0028-relay-entitlement-and-subscription-tiering.md).
> **Framing:** Both SSH PRDs reference grants they do not define — the stream
> bridge's per-node ALPN admission grants and its revocation gate
> ([phase-2](phase-2-ssh-stream-bridge.md)); the agent PRD's static grant
> tables now and lattice predicates later
> ([phase-3](phase-3-ssh-agent-brokering.md)). Inference gating is the third
> launch class and has no standalone PRD — its consumer row below IS its spec.
> This PRD defines the one grant grammar every enforcement point checks, so
> the spike implements one mechanism three times rather than three mechanisms
> once.

## The three authorization planes (context)

This phase adds the third plane. Stating the map once, because every
enforcement decision below composes them:

1. **The capability engine** (foundation/phase-2): in-daemon
   `CapabilityGrant`s — session-scoped, store-backed, checked by
   `CapabilityEngineImpl::check`, unforgeable in-process
   (`CapabilityCheckPass` has no public constructor). Mediates every IPC
   door (Principle 16).
2. **The capability envelope** (byzantion/phase-3): seat-signed presentation
   of an engine grant across the mesh — Ed25519 capability key, verified
   against the installed `AuthorizedSet`, deliberately nonce-less and
   ledger-less (multi-use within TTL; replay is bounded by mutually
   authenticated QUIC + audience binding).
3. **Factor-signed grant records** (this phase): human-rooted authorization —
   a signature by the mesh root factor over a bounded operation class,
   verified offline at the enforcement point, optionally spent against a
   seat-local ledger. Where the engine answers "may this *session*?" and the
   envelope answers "may this *seat*?", a grant record answers "did a
   *human* authorize this?"

The planes compose, never substitute: a new IPC door still names an
engine-plane grant; a mesh enforcement point still sits behind membership
admission; the factor grant is the additional, human-rooted condition at the
enforcement points that warrant one.

## Locked decisions

1. **The grant object.** A grant record is a signature by a qualifying
   enrolled factor over {grant id, subject user (`UserId`), seat scope
   (`device_uuid`), capability class, class-specific binding, not-before,
   TTL, optional use-count}. It is carried as the next **parallel
   `LABEL||payload` root-signed artifact family** in the v2 discipline (ADR
   0019 pattern; the relay voucher — ADR 0028 decision 3, the fourth family —
   is the precedent for adding one with no format break), with **per-class,
   per-version domain labels** (append-only label constants, never edits).
   The freeze discipline applies: the encoding locks before launch;
   behavioral policy (defaults, budget heuristics, prompt UX when it exists)
   stays revisable.
   - *Seat scope is `device_uuid`*, the cert-bound fleet-unique identity
     (the fleet view is `device_uuid`-keyed precisely because an
     `EndpointId` is not fleet-unique), resolved to the live `EndpointId`
     through the installed snapshot at verify time — grants survive
     transport-key rotation. Hostnames never appear in a grant: naming is
     advisory by invariant.
   - *The grant id* is the ledger key and the revocation reference — an
     identity, not a replay nonce. Contrast recorded: the envelope is
     deliberately nonce-less because it needed no counting; budgets do, so
     grant records get an id and (where present) a counted ledger entry. Its
     wire grammar is `[a-z0-9]+(?:-[a-z0-9]+)*`, a positive renderer-stable
     profile for an approval-visible ledger key.
   - *The subject user* is encoded as `UserId`'s canonical lowercase,
     hyphenated UUID display form. Alternate but parseable UUID spellings are
     not valid signed bytes; the Rust and Swift encoders must converge before
     the phone signs them.
   - *`device_uuid` carries the canonical UUID grammar* (ADR 0030 decision
     10, adopted after the epoch-18 re-enrollment): every position a grant
     carries it in — `seat_device_uuid`, `scope_device_uuid`, and the binding
     dialer/requester sets — validates the 36-byte lowercase-hex canonical
     form at mint and independently at verify. On these positions the UUID
     grammar subsumes the frozen renderability rule (Unicode 17.0 `Cf ∪
     Default_Ignorable_Code_Point`, plus `Cc`, plus U+2028/U+2029; decision
     11) and closes the confusable class that rule deliberately left open.
     The scalar rule itself is unchanged and remains the normative rule for
     the genuinely free-form grant strings.
   - *Use-count is optional*: absent = unbounded uses within TTL (the
     standing-authorization shape); present = a counted budget.
2. **Courier-never-authority, restated at grant scope.** No daemon, relay, or
   seat component can mint, widen, or extend a grant. Possession of every
   proxd private key on every machine yields denial of service, never
   authorization. Outside a factor ceremony, only verification code paths
   touch grants.
3. **Offline verification at the enforcement point.** Every check is local:
   grant signature against the pinned root anchor, subject-seat resolution
   and factor currency from the installed snapshot, the installed grant-set
   (decision 6), and the seat-local ledger. No network round trip may sit on
   the verify path; the phone round trip exists only at mint time. (This is
   the established posture: `proxenos-mesh-cert` is a pure crate — pinned
   anchors + caller-supplied time, no I/O.)
4. **Verdict model = grant-existence front-end.** The tri-state resolves as:
   **allow** = a standing grant covers the operation; **prompt** = no
   standing grant, and policy permits mint-on-demand — a ceremony mints a
   (typically single-use) grant and the operation then proceeds through the
   *ordinary* verify path; **deny** = out of scope, no ceremony offered. One
   enforcement semantics everywhere; policy only decides which of the three
   states applies. **Launch reality: allow/deny only.** The prompt class is
   registered from birth but defers to the *live factor channel* candidate
   phase — today's mint transport is the file/AirDrop ceremony gesture
   (compose → AirDrop → phone signs → export), whose isolation is a
   load-bearing invariant (Proxenos Root's egress is bounded to exactly two
   origins). Until that phase, prompt-marked policy answers **deny with a
   named reason + audit line**, and the operator pre-mints. This discharges
   the phase-3 PRD's `[CONFIRM]`: its increment-1 static grant tables are
   pre-minted standing grants under this model, nothing more.
5. **Grants are seat-scoped; use-count ledgers are seat-local.** The tuple's
   seat scope makes the decrement question local by construction — no
   distributed counter, no coordination, no consensus. A "fleet-wide"
   authorization is N seat-scoped grants minted in one ceremony (the same
   arithmetic as a membership ceremony covering N members). Per-seat budgets
   are accepted for launch; fleet-aggregated metering is a future/ item —
   entry gate: a user asks for cross-seat budgets.
6. **Grants distribute as root-signed grant-sets; revocation is omission.**
   Grant records travel inside a **grant-set artifact** — root-signed, with a
   monotonic sequence, installed under the caller-owned install-iff-greater
   rule and distributed exactly like snapshots (file, and coordinator
   publish with the immediate sweep). The signing device owns this sequence:
   its baseline starts at zero and advances by exactly one, while the format
   accepts only the nonzero JSON-safe range. The finite wire ceiling is
   transport hardening, not a substitute for that stateful rule; its largest
   accepted value is necessarily terminal under install-iff-greater.
   **Revoking a grant = omitting it from the next grant-set** — the same
   discipline the cert plane
   uses (retiring a cert is omitting it from the next snapshot;
   resurrection-by-replay is blocked by monotonicity). Device-scoped
   revocation and TTL expiry are the other two invalidation paths; all three
   are offline-verifiable at the seat. This deliberately adds **no new
   revocation namespace** (the
   byzantion/1.2 freeze declined one, naming presentation-based verification
   as the revisit trigger — this design answers that trigger without
   reopening it) and **no snapshot change** (ADR 0019: any
   authorization-semantic snapshot field is a version bump; the grant-set is
   a parallel artifact instead, the voucher precedent). Live-connection
   teardown (phase-2 decision 5, its G4) is an enforcement-point *duty
   triggered by* grant-set install and the sweep tick — not a separate
   mechanism.
7. **Attenuation is narrow-only and happens at mint, at launch.** Each class
   binding defines its own partial order (host/target subset, key×context
   subset, model/provider subset, budget ≤). A single factor signature
   cannot express holder-to-holder delegation chains, so at launch
   "derivation" means the root minting a narrower grant — narrow-only by
   construction at the mint comparison, with no chain and therefore no depth
   parameter to bound. Holder delegation (chained grants) is deferred with
   the recorded `future/0006` / `future/0033` triggers. proxenos-prover
   obligation: model each class's binding order (new predicates beside
   `host_leq`, with a differential proptest against the Rust order — the
   `host_leq_matches_is_subset_of` pattern) and prove narrow-only closure
   before that class ships.
8. **The class registry is an open, domain-separated enum.** Launch classes:
   **`ssh-admission`** and **`ssh-signing`** as two classes (decided at
   ingestion: distinct objects at distinct enforcement points with distinct
   bindings and partial orders — the three-layer non-collapse stays
   structural), plus **`inference-egress`**. Designed-not-implemented:
   **`privileged-command`** (sudo approval-phase; demand-triggered), kept
   first-class in the registry so the class stays a citizen of the model.
   The phase-2 three-layer non-collapse is promoted to a model invariant:
   admission grants and signing grants are distinct objects at distinct
   enforcement points, and native sshd authorization is never materialized
   from grants.
9. **Grants carry no secrets.** No key material, tokens, or credentials
   inside grant records — structural incapacity extends into the grant
   plane. A leaked grant-set is an authorization-metadata leak, never a
   credential leak.
10. **Version evolution is profile-based and reader-first.** Launch is
    uniformly v1, but record compatibility is keyed on the exact
    `(class, format_version)` pair. Profile identities and meanings are
    append-only and never reused. `ALL_GRANT_PROFILES` and
    `ALL_GRANT_SET_PROFILES` retain those identities and labels after
    retirement so cross-family collision coverage cannot shrink. The
    reader-first active registry
    (`SUPPORTED_GRANT_PROFILES`) may remove an old pair only at the retirement
    gate below; a separate mint-current registry
    (`MINT_CURRENT_GRANT_PROFILES`) has exactly one profile per class. The
    grant-set has its own `SUPPORTED_GRANT_SET_PROFILES` active registry,
    `MINT_CURRENT_GRANT_SET_PROFILE`, version namespace, and label, independent
    of every nested record profile. Version `0` and `u32::MAX` are permanently
    reserved in both namespaces.
    - Record resolution is version first, then the closed class vocabulary,
      then the exact pair. A reserved or wholly absent version returns
      `UnsupportedVersion`; a known version plus unknown class returns
      `UnknownClass`; a known version and class whose pair is absent returns
      `UnsupportedProfile`. All precede signature parsing. The set has no
      class dimension and returns `UnsupportedVersion` for a reserved or
      absent version. Verification and assembly accept historical registered
      profiles, but minting and external signing-byte construction require the
      exact current entry and return `ProfileNotMintCurrent`
      (`profile_not_mint_current`) for an accepted noncurrent profile before
      serialization or signing. New composition resolves the current record
      profile with `resolve_mint_current_grant_profile(class)` and the current
      set profile with `mint_current_grant_set_profile()`; callers do not pin
      launch-v1 profile constants.
    - For a new record profile, upgrade every reader for that class before the
      phone mints it. Then publish one atomic replacement set: omit the old
      record and insert the new profile under a distinct `grant_id`. Never
      overlap semantically equivalent old/new records. The same id makes the
      duplicate rule drop both; distinct ids can double a counted budget.
      Mixed profiles in one set are allowed only for genuinely distinct
      authorizations. Retire old-profile reads only after the replacement set
      has reached every affected seat and the final old validity window has
      elapsed.
    - For a new set version, upgrade readers fleet-wide before first mint. An
      old reader refuses the whole unknown container, including its
      revocations; retire the old set reader only after every seat has
      installed the new version.
    - The profile/version registry selects the domain label and signature
      suite. The payload never selects an `alg`, and there is no generic
      `critical_extensions` mechanism: semantics an old reader must understand
      require a new profile or set version. Private synthetic v2 profiles and
      labels in launch-v1 tests are nonnormative architecture rehearsals for
      unknown-version refusal and reader-first transition/retirement; the
      future adopting class defines and vectors its real v2 label, binding,
      and semantics together.

## Launch factor reality (root-only)

The launch "qualifying enrolled factor" is **the mesh root itself** — the
phone's Secure-Enclave P-256 key, pinned on every seat as `root-pub.sec1`.
Certs are frozen at `chain_depth` 1 and the cert `role` field is a reserved
string nothing enforces, so there is no second factor the verifier could
qualify today. Consequences, stated rather than implied:

- Grant-set signatures verify directly against the pinned anchor; "epoch
  currency of the signing factor's cert" is vacuous until non-root factors
  exist. What the installed snapshot contributes at verify time is **subject
  resolution** (seat `device_uuid` → live `EndpointId`, membership currency
  of the subject seat).
- Enrolled non-root factors (second phone, hardware token, org authority)
  arrive only with depth ≥ 2 chains — a future cert `format_version` plus
  `future/0038` — at which point factor-cert currency joins the verify
  inputs. The tuple and verifier are designed so that lands as an extension,
  not a rework.
- Minting rides the existing ceremony rail: a ceremony-request schema
  extension (v4: a grant block + its replay-digest contribution, the same
  discipline as the v3 relay block), the grant-set assembler through the
  signing-bytes FFI, phone-side diff rendering, and cross-language vectors.
  **This phone-side increment is the critical path to dogfooding on the real
  fleet** — the fleet runs `Production` permanently, so there is no
  software-root shortcut outside the spike rig.

## Consumers and enforcement points (requirements matrix)

- **`ssh-admission`** ([phase-2](phase-2-ssh-stream-bridge.md)): binding =
  dialer-seat **set** × target-service **set**; the record's own seat scope is
  the target, so the binding never restates it. Enforced at `proxenos/ssh/1`
  ALPN accept on the target seat, behind membership admission; teardown duty
  on grant-set install (phase-2 G4). *Amended gortyn/1.1:* the service
  dimension is **present in v1 and pinned to `["ssh"]`** rather than deferred
  — phase-2's deferral was of the second service, not of the field. A checked
  field admitting an unknown value denies (fail-closed); the same dimension
  appended once a second service exists cannot be added in place at all,
  because a binding append does **not** behave the way a record-payload append
  does — `decode_binding`'s re-encode byte-compare **refuses** a non-default
  append (`NonCanonicalBinding`), and an all-default one is byte-identical to
  v1 and so invisible. The dimension is therefore v1 or an admission-v2
  reissue.
- **`ssh-signing`** ([phase-3](phase-3-ssh-agent-brokering.md)): binding =
  requester × key-fingerprint set × message kind × parsed context. Enforced
  per SIGN_REQUEST at the seat holding the upstream agent; the prompt class is
  the deferred live-factor-channel work (phase-3 increment 3 inherits the
  gate). *Amended gortyn/1.1, from the threat-model review:*
  - a **requester dimension is required** (G3) — a self-scope bit plus a
    requesting-`device_uuid` set, at least one set, so "any requester" is
    inexpressible;
  - the destination dimension binds a **host-key fingerprint set, never a
    hostname** (G4) — the wire protocol carries no hostname. The enforcement
    point supplies a destination only when it is cryptographically
    established: the `publickey-hostbound-v00@openssh.com` to-be-signed blob's
    host key, **or** a `session-bind@openssh.com` whose host-key signature
    over the session id verified. Keying on the hostbound blob alone would
    deny every sandboxed `git push`, since git front ends and any sshd < 8.9
    never negotiate that method — a modern client then sends session-bind to
    the agent and classic `publickey` on the wire;
  - "any destination" and "unbound destinations permitted" are **separate
    affirmative bits**, so the operator can refuse pre-8.9-shaped unbound
    requests without also having to enumerate every host.
- **`inference-egress`** (no standalone PRD — this row *is* its consumer
  spec; spawn a full PRD only if this row outgrows a page): binding =
  a **per-provider** model subset (a list of provider scopes, each carrying
  its own model set — never a flat provider × model cross-product, which reads
  to an approver as a pairing while authorizing every model through every
  provider, aggregators included) × request class (class semantics are
  DYNAMIC — the resolved time-semantics decision in §Open decisions: the
  model dimension is what bounds a grant over time); **use-count doubles as
  request budget** at **one use per dispatched request** (a streamed response
  is one request — the dispatch unit, where `RouterState` counters already
  balance). Enforced in the endpoint's serve path (`serve_resolved`) when
  the selected pool's backend is hosted, under the `endpoint_dispatch`
  consumer only — **not** at the listener (the host listener performs no
  caller auth by design and never gains any; this check is source-agnostic
  egress budgeting on the seat itself, which is what keeps it clear of the
  IMDSv1 trap). Out of scope by construction: `mesh_dispatch` (hosted pools
  are never offered cross-node), `backend_probe` (non-generative), and
  `pool_calibrate` (hosted throughput is never measured — `trigger_bench` is
  Unsupported on hosted adapters). Prompt-class escalation on budget
  exhaustion inherits the decision-4 deferral: deny-with-reason at launch.
  *(2026-12-24, rr-operator-http-key-1: the host listener now asks every
  caller for one key. The key names no caller. See `future/0179`.)*
- **`privileged-command`** (designed only): binding = argv pattern × binary
  hash; enforced at the sudo approval phase. Demand-triggered.

Every new door the consumer phases add (the dial RPC, the agent-socket
attach, pin-store reads) also names an **engine-plane** grant per Principle
16 — factor grants gate the privileged operation, never replace the IPC
capability check. The consumer PRDs carry those specifications.

## Component placement

- **`proxenos-mesh-cert`**: the grant-record and grant-set formats, domain
  labels, signature verify — pure and offline, with committed test vectors
  and freeze-table rows (the cross-language conformance contract; the
  external-mint signing-bytes surface gains the grant-set assembler).
- **`proxenos-grants`** (new crate): the class registry, per-class binding
  codecs and partial orders, the verdict logic, and the ledger trait — the
  literal "one shared verify path" of G1. No store or mesh dependency;
  kernel wires it.
- **The kernel/daemon**: enforcement handlers (the inference-handler
  pattern — `proxenos-mesh` keeps its zero store/audit edges), the ledger's
  store backing (additive migration), grant-set install beside snapshot
  install (one install-gate idiom, immediate sweep), and the audit kinds.
- **The ledger persists across daemon restart.** A restart that reset
  use-counts would silently re-arm spent budgets — that is a named defect
  class, not an accepted limitation. (The local-root honesty below is a
  different, accepted statement.)

## Spike gates (increment 0)

**G1** One shared verify path exercised by all three launch enforcement
points — no per-class verifier forks. The spike stands up the three call
sites in stub form (an `proxenos/ssh/1` accept-gate stub, a sign-verdict
function, the endpoint hosted-arm hook) so the shared path is real without
the consumer features existing yet.
**G2** Verification succeeds with seat networking disabled — the offline
invariant demonstrated, not asserted.
**G3** Revocation via grant-set advance invalidates a standing grant before
the next operation and tears down a live stubbed SSH stream within phase-2's
G4 budget (install-triggered sweep; the poll tick is the backstop).
**G4** Use-count race: N parallel operations against a count-of-1 grant
yield exactly one allow (ledger correctness under concurrency), **and** a
daemon restart between operations does not re-arm a spent count (ledger
persistence).
**G5** A deliberately widened mint is refused at the mint-comparison
(narrow-only closure holds outside the prover too).
**G6** The standing-mint ceremony round trip — compose → AirDrop → phone
sign → export → seat install — measured end-to-end as the baseline. This is
a human-mediated file gesture (minutes, not seconds); the <10 s interactive
budget belongs to the live-factor-channel phase and is NOT a spike gate.

The spike runs on a `dev_software` `MeshRoot` rig under the explicit
`AllowDevSoftware` verifier policy (the standing spike idiom); G6 uses the
real phone if the ceremony-v5 increment is ready, else records the simulated
gesture and says so.

> **CLOSED — the spike is EXECUTED (2026-08-18, gortyn/1.1 Chunk D).**
> Evidence: `results/M1.1-d.jsonl` — 8 evaluated criteria PASS + G6's
> human-mediated baseline deferred (trigger: ceremony-v5's grant block,
> Chunk E); verdict mechanically computed (the jq line is in the record's
> notes); 7 transcripts beside it. ADR 0029 flipped Accepted on this
> evidence (its criterion is G1–G5). Per-gate close texts:
>
> - **G1** — recorded, not rebuilt (structurally done by PR-2): the three
>   call sites (`GrantEgressAuthorizer::authorize_egress`,
>   `KernelSshHandler::admit`, `signing_verdict`) all through `GrantPlane`,
>   none assembling a `VerifyCtx`; pinned by the `GRANT_ENFORCEMENT_POINTS`
>   vocabulary, the CI grant-plane dependency guard (proxenos-endpoint
>   stays free of grants/mesh-cert edges), and the per-site in-file suites
>   whose discrimination proofs are in PR-2's commit bodies
>   (`0c0729a..08adac0`). No deviation.
> - **G2** — demonstrated, not asserted: the lifecycle test
>   (`g2_the_verify_chain_answers_and_revokes_with_seat_networking_disabled`
>   — grant → allow → revocation-by-omission → deny, every input local) plus
>   the four G4 pins executed INSIDE `unshare -rn` on odin: the namespace's
>   only interface a DOWN loopback, `ip link`/`ip addr` in the transcript,
>   5/5 green. Proved to discriminate by two hand-splices at the plane's
>   install gate: the swap removed (Installed reported, old set kept) →
>   fails at the allow assert; first-install-works-later-refused → fails at
>   the revocation assert specifically. No deviation.
> - **G3** — the ONE build deviation of the spike, named: as of PR-2 nothing
>   wired grant-set install to the mesh sweep, so the install-triggered
>   teardown this gate's wording (and locked decision 6, and ADR 0029 d4)
>   promises was tick-bounded — unreachable ≤ 2 s on the 5 s default
>   cadence. Chunk D built the wake (`install_grant_set` →
>   `GrantSweepClient` → `Event::GrantSetInstalled` → immediate `sweep()`,
>   operator-approved at plan review), paired with an immediate retention
>   recheck after `SshAdmitted` is recorded so either event ordering closes,
>   and THEN measured: a live parked
>   `proxenos/ssh/1` stream between two real iroh endpoints, production
>   `KernelSshHandler`, posture `on` (an `audit` seat never grant-sweeps),
>   torn down 3,872 µs from the start of the revoking install with the poll
>   tick parked at an hour — an event-driven recheck is the only cause. The
>   backstop measured independently: 195 ms on a 500 ms tick with the wake
>   absent. Pinned by
>   `g3_an_installed_revocation_tears_down_a_live_parked_stream_without_a_tick`
>   + `g3_backstop_the_poll_tick_tears_down_without_the_wake` (daemon
>   `grants/spike.rs`) and the supervisor-side
>   `a_grant_set_install_wake_sweeps_immediately_without_a_tick` +
>   `an_install_wake_before_ssh_admitted_is_closed_by_the_admission_recheck`;
>   the two deterministic tests discriminate the normal and inverse event
>   orderings respectively by splicing out their corresponding `sweep()`.
> - **G4** — both clauses at BOTH layers: the ledger
>   (`g4_concurrency_…`/`g4_persistence_…`, Chunk B) and the verdict path
>   over a SIGNED count-of-1 grant
>   (`g4_verdict_path_a_signed_count_of_one_admits_exactly_one_of_32`: 32
>   racers → exactly one Allow + 31 `budget_exhausted`;
>   `g4_verdict_path_a_restart_does_not_rearm_the_spent_count`). Deviation,
>   named: the "daemon restart" is the store lifecycle (`Store::close` →
>   reopen, plane rebuilt, same signed set redelivered) — `Store::open` is
>   the only lock/migration path and the verdict doors are unreachable over
>   IPC without an armed `[mesh]` rig, so a full-process restart adds
>   plumbing and no claim. Proved to discriminate by splicing `verify`'s
>   `try_spend` limit to `u32::MAX`: both twins fail (32 allows; Allow
>   after restart).
> - **G5** — the mint comparison refuses end-to-end from SIGNED bytes:
>   `g5_a_root_signed_widened_child_is_refused_at_the_mint_comparison` (the
>   widened child root-signed and ACCEPTED by the set verifier — widened is
>   well-formed, the comparison is the control — payloads decoded back out
>   of the signed bytes, `BindingWiden`), beside the every-axis
>   `mint_compare_refuses_every_widening_axis`, the Z3 closure theorems and
>   the differential proptests (narrow-only holds outside the prover).
>   Proved to discriminate by splicing the binding-order arm out of
>   `mint_compare` (fails at the exact assert). Honesty note: `mint_compare`
>   has NO production caller yet — its intended seat is the ceremony-v5
>   composer (Chunk E); G5 ratifies the comparison, not a wired mint gate.
> - **G6** — the SIMULATED leg, per this section's own fallback (ceremony
>   v5's grant block is Chunk E, so no phone can sign a grant set yet):
>   compose → dev-root sign (FaceID stand-in) → export → file move (AirDrop
>   stand-in) → the REAL `GrantSetPoller` installs → read-back; mechanical
>   floor 9.3 ms, recorded `simulated: true` with the descope named in the
>   artifact itself
>   (`g6_simulated_standing_mint_ceremony_round_trip_installs_and_reads_back`).
>   The human-mediated baseline (minutes, not seconds) is the deferred
>   criterion, never averaged into the simulated number.

> **CLOSED — the phase (2026-08-19, gortyn/1.1 Chunk E, `0.24.0`).** The
> ceremony-v5 phone increment shipped whole — all three record classes, no
> descopes (the pre-named descope candidate, ssh-signing composition, was
> not needed) — and the runbook executed against the REAL fleet. Per-item:
>
> - **G6 (the deferred leg) — EVALUATED on the real phone:** compose t0
>   2026-08-18T23:35:22Z → the compose host's `grant.set_installed` row
>   23:52:41Z = **17.3 minutes**, one clock, one machine; cross-seat spread
>   recorded separately (+76 s / +110 s; snapshot RAM-convergence via
>   coordinator push +2 s). First real-SE + Face-ID exercise of the grant
>   path; the M5c restore gate fired on-device (witness absent over
>   pre-witness records) and was resolved by its designed both-floors
>   reconciliation — inside the measured span. Evidence:
>   `transcripts/M1.1-e-g6-grant-ceremony.txt` + the four PNGs + the
>   verify/tag-98 JSONs; the M1.1-d.jsonl edit kept every other byte
>   identical and both verdict-predicate forms were re-run (commit
>   `d26eb28`).
> - **M1 — `canonical_endpoint_host` + the external-seam proptests**
>   (`proxenos-grants`; commit `81cf85b`): the arming-runbook §2 triple as
>   ONE shared fn; spliced (lowercase arm removed) and the proptest failed.
> - **M2 — the spike composer's v5 grant block + `mint_compare`'s
>   production seat** (`17305a2`): the narrow-only edit rule enforced at
>   compose (in-place edit ⇒ `mint_compare`; widening ⇒ omit + new id) —
>   this discharges the G5 honesty note above: the comparison now HAS its
>   intended production caller. Spliced (the call removed) and the refusal
>   test failed.
> - **M3 — the app composer stays `{"op":"none"}`** (`96ba746`; operator
>   decision 1): ceiling-only composition, structurally grant-less.
> - **M4/M5a — the FFI grant surface + Swift wrappers** (`b7cd3af`,
>   `92dcdae`): marshaling-only per the standing shim invariant;
>   `keyBindingWords` beside the words policy.
> - **M5b — v5 decode + the grant replay-digest contribution** (`54e3545`):
>   signer-owned fields refuse by presence; spliced (the digest fold) and
>   the pin failed.
> - **M5c — baseline / engine / `GrantDiff`** (`848511d`): the signer owns
>   seq (floor refuse-never-skip-ahead), the approver owns the diff;
>   `revokedIDs` added beyond the plan's field list for the
>   previously-revoked-at-seq duty; the restore gate demands BOTH human
>   floors. Both named splices RAN (seq-rule; removed-rows) — recorded in
>   the commit body.
> - **M5d — the approval surface** (`262f830`): three PRD-verbatim duties
>   pinned; LONG-LIVED = over half the class ceiling and non-ASCII =
>   red-highlighted verbatim + warning escape row (both operator-reviewed);
>   `render(preimageOrigin:)` routes BOTH word families. Its deferred
>   real-device visual evidence is discharged by M8's phone screenshots.
> - **M6 — Swift conformance vectors** (`aee94df`): the frozen corpus
>   re-derived ON-PHONE and byte-identical (146 tests, 145 pass + the
>   producer's env-gated skip); the new Rust default gate
>   `swift_grant_v1_set_is_byte_identical_and_production_valid`; the render
>   fixture passed first run; the corpus stays exactly 39 `grant-*.bin`.
> - **M7 — the grant-ceremony runbook + `verify_grant_set`** (`fa1cd24`):
>   written BEFORE any fleet touch; `GrantDiff.swift` joined the
>   bounded-egress pin set (nine files); the invariants/CLAUDE.md v5 lines;
>   `future/0076` recorded.
> - **M8 — the ceremony + close** (`d26eb28` + this commit): runbook
>   errata found by execution fixed as-built (§3's `not_before_unix: 0`
>   example refused by the composer's own ceiling lint; `query-audit`'s
>   oldest-first order). Follow-up noted, not shipped here: the app Grants
>   pane's "no enforcement point is wired" copy is stale since Chunk C.
>   Read-back on the three stopped seats (mac/odin/mjolnir) is deferred to
>   their next start — their staged binaries predate the plane.

## Threat model

Compromised daemon: deny-only (decision 2). Stolen grant-set: bounded by
seat scope, TTL, use-count, class binding; contains no secrets (decision 9).
Prompt storms: not applicable at launch (no prompt channel); the deferred
phase inherits phase-3's G8 rate-limiting obligation. Ledger tampering by
local root: honest statement — the local root can reset a seat-local ledger;
the control's floor is that of every host-resident control. Document, don't
oversell: the ledger bounds *remote* and *sandboxed* actors, and makes local
tampering an auditable act, not an impossible one.

## Data inventory

| Stream | What's in it | Where it flows | Where it's stored | Retention (how long; what ends it) |
|---|---|---|---|---|
| Grant-set artifacts | Authorization records: ids, subjects, seat scopes, classes, bindings, validity, counts — no secrets | Phone → files/AirDrop → seat; optionally coordinator publish → member seats | `<state_dir>/mesh/` beside the snapshot; RAM installed set; phone keeps per-epoch exports. *Amended (2026-12-26):* the seat also keeps the newest set it installed, byte for byte, in `<state_dir>/mesh/grant-set.kept.bin` | Until superseded by a higher-seq set or operator deletion; phone exports are operator-managed. *Amended (2026-12-26):* the seat's kept copy outlives the deletion of the delivered file; a newer install replaces it, and `proxd leave` or removal by hand ends it |
| Seat-local use ledger | Grant id → remaining count, last-use timestamps | Local only (never leaves the seat) | `proxenos-store` SQLite (additive migration) | Rows live while the grant is unexpired + an accounting tail; pruned after expiry |
| Audit rows (new `grant.*` kinds) | Install/verify/deny events with requestor attribution; grant ids, classes, reasons — never bindings' free text beyond bounded fields. **Fleet-readable** (threat-model N5): `audit_entries` is served to peers through `QueryAudit` under a `SystemMetadata` envelope, so these rows leave the seat by design | Local hash-chained audit log; readable by fleet peers holding that envelope | `audit_entries` | Indefinite (append-only chain — the standing audit posture) |
| Installed-grants read (IPC tag 99, gortyn/1.1) | The installed set projected to a local IPC client: set metadata, drop diagnostics, and every verified record — ids, classes, signed subject/seat, windows, counts, `human_in_loop`, and binding bytes for records inside their validity window. A fleet-wide set means this includes OTHER seats' records | Local IPC only, on request — deliberately NOT on the a2a vocabulary; onward to the Grants pane — the first surface on which decoded binding FIELDS cross from the Tauri Rust core into WebView/JS memory (same machine throughout; nothing leaves the box) | RAM only, no disk: projected from the RAM-only plane, and the pane holds one response frame in the WebView's memory | Per request; the pane's frame lives until a successful refresh replaces it, or the session is replaced, the pane unmounts, or the app exits |

## Custody table

| Step | Where it lives | Form | Who can reach it |
|---|---|---|---|
| Factor (root) private key | Phone Secure Enclave | Hardware-held, non-extractable | The operator via FaceID ceremony only |
| Root public anchor | `root-pub.sec1` on each seat | Plaintext public key | Seat-local processes (public material) |
| Grant records / grant-sets | Phone exports, seat state dir, RAM | Signed public material — no secrets by decision 9 | Anyone holding the files (authorization metadata only) |
| Use ledger | Seat SQLite store | Plaintext rows (counts, ids — no secrets) | Local root (honesty statement above) |
| Tag-99 response frame (gortyn/1.1) | The app's WebView process, RAM only — never written to disk | Decoded public authorization records, incl. binding contents | Whoever is at the running app; it dies with the pane, the session, or the process |

**Disclosure:** the PRD landed docs-only; implementation increments disclose
via their PRD close text + commit bodies. **As of gortyn/1.1 Chunk C the phase
ships runtime behaviour**, all of it additive and none of it able to refuse a
request: the `[grants]` table (default `off`), grant-set install and its
poller, the ledger prune sweep, three `grant.*` audit kinds, the tag-99
read, and the **Grants pane** that renders it — a new always-present entry
in the app's nav, and the first surface on which decoded binding FIELDS
cross from the Tauri Rust core into WebView/JS memory (same machine
throughout; nothing leaves the box). The first shipped ENFORCEMENT point
is what changes an outcome,
and it adds a user-facing note in the phase close. **That note, as of
gortyn/1.1 Chunk C PR-2 + Chunk D (the spike close):** the three
enforcement points exist (hosted-inference egress, `proxenos/ssh/1`
admission, ssh signing) and CAN refuse — but only on a seat whose operator
arms `[grants].enforce` per the arming runbook; every seat ships `off`,
byte-identical to a daemon built before the plane existed. Chunk D's one
behaviour delta on top: a strictly-newer grant-set install now wakes the
mesh sweep immediately (ADR 0029 decision 4 as-built), so
revocation-by-omission tears down live ssh streams in milliseconds rather
than within a poll tick — a latency improvement to enforcement that
already existed, in the always-on path, disclosed here and in the 0.23.0
versioning row.

## Non-goals

Distributed use-count consensus; grant escrow or transfer; holder-to-holder
delegation chains (deferred, triggers recorded); materializing native
authorizations (`authorized_keys`, sudoers) from grants; any online decision
service anywhere in the verify path; any live phone channel (a candidate
phase of its own); any snapshot format change.

## Open decisions (owned)

- ~~Whether the A3 matrix gains canonical-encoding refusal stems~~ —
  **RESOLVED 2026-08-13 (operator-ratified at the A3-cut plan review)**: the
  frozen set gains THREE stems — one more than this entry's minimum two —
  covering rules 1/4/5 and all three failure granularities in the
  version-refusal family's mould:
  `grant-ssh-admission-v1-nonminimal-varint-refused` (rule 1, record-level
  hard refusal), `grant-set-v1-reordered-fields-refused` (rule 4 — the
  deliberate dialect a protobuf-spec-derived implementation accepts by
  default, the one stem acceptance coverage can never replace; set-level hard
  refusal), and `grant-set-v1-with-duplicated-tag-record` (rule 5 inside a
  valid set, pinning the drop granularity: mutant dropped,
  `dropped_unverifiable = 1`, revocations still install). All three carry
  VALID RFC-6979 signatures over their mutated payloads, so each required
  result is provably the wire scan's — after signature verification — never a
  signature error. Frozen, never regenerated; validated under the
  `binding_refusal_vectors_are_executable` regime this entry named (re-derived
  from committed acceptance bytes, byte-compared before the refusal/drop
  assert, prost-accepts pinned beside the production refusal). Exact
  constructions and required results: the manifest's §"Frozen
  canonical-encoding artifacts"
  (`crates/proxenos-mesh-cert/tests/vectors/README.md`); the cut totals
  became twelve stems / 36 files, then thirteen / 39 with the same-day
  decode-granularity completion stem (`grant-set-v1-with-undecodable-record`,
  the Sol post-cut review's finding 1 — additive, never a recut).
- ~~Engine-plane grant shapes for the new doors (tags 27+ / IPC 99+ append-only
  inventory)~~ — **DECIDED-WITH-TRIGGERS 2026-08-14 (gortyn/1.1 Chunk C)**:
  IPC **99** is spent on `QueryInstalledGrants`, the seat's own factor-grant
  plane — a LOCAL read, gated on the EXISTING `SystemMetadata` (the
  `QueryAudit` twin at tag 13) behind a single `require_grant_read` wrapper,
  and deliberately absent from the a2a vocabulary. The response shape was
  operator-ratified at a schema checkpoint after two fresh-context external
  review passes (Codex GPT-5.6 Sol).

  **No capability tag is spent.** The narrower `GrantObserve` is recorded but
  neither minted nor numbered — naming a tag this read does not mint would hold
  a slot nothing has reserved. This SUPERSEDES the Chunk-C kickoff's provisional
  "tag 27" reservation, on the reviewer's recommendation rather than by
  independent operator decision; the mint takes whichever tag is free at the
  time.

  Two triggers mint it, and either one fires ⇒ mint BEFORE the change lands:
  (1) a second local principal appears — today `get_or_create_local_user`
  refuses one, so the boundary protects nobody, but the delta it would buy is
  SUBSTANTIAL: the three set-lifecycle `grant.*` kinds carry only set metadata
  plus the ids of revoked and duplicated grants, with no class, subject,
  validity window, budget or per-operation denial reason, so tag 99 adds all of
  those AND the bindings — naming which peer seats may dial SSH in and which
  providers and models are authorized. It is the whole authorization graph;
  (2) **anyone proposes a grant-read op on the a2a
  vocabulary** — the sharper trigger, and it FAILS OPEN, because `a2a.rs`'s
  rule that each op's envelope must dominate the same grant its local gate
  demands would mechanically hand such an op `SystemMetadata`, handing every
  peer already holding a `query_audit` envelope the peer seat's binding graph
  with no new authorization decision anywhere.

  The trigger text lives in three places besides this entry: the tag-99
  handler's doc comment (the point where someone would add the a2a op), the
  `## Factor-signed grant plane` section of `docs/architecture/invariants.md`,
  and the CLAUDE.md checklist line pointing at it. The response shape is an
  INVENTORY, never a verdict — see that invariants section for the full rules.
- Whether the installed-grants read should carry a grant's SPENT count —
  deferred at the same checkpoint, not rejected. The most useful fact for an
  operator is "3 of 10 uses left", and only the ledger has it, but reading it
  widens the Chunk-B-frozen `GrantLedger` seam with a method whose rustdoc
  would have to carry a load-bearing "advisory only; `verify` must never call
  this, because read-then-spend is precisely the race `try_spend` exists to
  prevent". *The original revisit trigger ("once the spike has exercised the
  seam") FIRED at the Chunk-D spike close — the counted-budget legs drew the
  ledger down live — and the deferral was RE-AFFIRMED at the Chunk-E plan
  review (operator decision 3, 2026-08-18): the spike read its spend evidence
  from the audit rows, which is exactly the advisory surface the seam-widening
  argument says should carry it. NEW trigger: the first counted grant ARMED on
  the real fleet — expected at gortyn/phase-2's counted ssh budgets, where "3
  of 10 uses left" stops being a curiosity and becomes the number an operator
  sizes a working day around.*
  *RE-DEFERRED 2026-09-17 (the gortyn/phase-4 planning session, operator
  decision).* gortyn/phase-2 armed no counted ssh budget, so the trigger
  first fires at gortyn/phase-4, whose close exercises one counted
  `ssh-signing` record on the real fleet. It stays deferred there for a new
  reason: the operator also wants AMOUNT budgets (a dollar limit on
  API-routed inference, in integer money), which widen the same frozen
  `GrantLedger` seam — so the seam is widened ONCE, for uses and amounts
  together. gortyn/phase-4's evidence reads its spend from the audit rows, as
  the spike did. Re-homed with its new triggers
  to [`future/0119`](../../future/0119-amount-budgets-integer-money-and-the-spent-count-read.md).
- Final latency/size targets — set after first spike baselines (house rule).
- Ceremony-request grant-block exact schema + digest block (**v5** — ADR 0030
  renumbered it: the device-identity `existing`/`new` split takes v4 and lands
  first) — owner: the phone-side increment; mirrors the v3 relay-block
  discipline. Carries the dynamic-pointer rendering duty from the resolved
  `inference-egress` decision below.
- ~~`inference-egress` request-class time semantics~~ — **RESOLVED 2026-08-10
  (operator-ratified)**: dynamic delegation stands, bounded by the model
  dimension. A class resolves against the seat's live model-class table at
  request time (as built: `binding_covers` requires the model dimension AND
  the class dimension to cover, and an unclassified model fails any
  class-constrained grant). The widening hazard closes compositionally: the
  composer's default shape is explicit `models` ∩ `request_classes` — the
  approved model set is the authorization and the class is the swappable
  pointer within it, so a relabel re-points among approved models and can
  never pull in a model the approver did not name. The `any_model` +
  class-constrained shape — coverage riding entirely on the seat's table —
  must render on the phone as a visually distinct dynamic-pointer row
  ("models this seat now or later labels *Small*"), never a plain model
  list; that rendering duty rides the grant-block increment above. No wire
  change: both dimensions and both wildcard bits already exist in the
  binding.
- Grant-set staleness: the signer-declared refresh cadence (G6) — **RESOLVED
  2026-08-10 (operator-ratified)**: `GrantSetPayload` gains an OPTIONAL
  `refresh_interval_secs` — the next appended tag, landed BEFORE A3 cuts the
  set vectors, because appending it after the freeze would fail open (old
  verifiers drop unknown tags and fall back to local config, which is the
  widening direction). Each seat is to enforce `min(signer_declared,
  locally_configured)` — narrow-only: a signer can tighten a seat, never
  loosen one. The seat-side posture halves stay revisable post-freeze and are
  decided at the enforcement increment, carrying the memo's recommendation:
  advisory below the threshold, deny-with-ack at it (bounded to one audited
  window), the default tightening when coordinator carriage is enabled; and
  that the mesh sweep's `covered()` consult staleness, skipping only the ledger.
  *That last item was a RECOMMENDATION for the enforcement increment, and it
  is now **CLOSED 2026-08-17 (operator-ratified) the other way**: the sweep
  does NOT consult staleness. The code's stance became the decision, on the
  reasoning the recommendation did not weigh — freshness and budgets gate NEW
  operations, so tearing down a live stream because a courier is late is an
  availability loss with no authorization gain. The teardown triggers stay
  revocation-by-omission, TTL expiry, and membership loss *(2026-12-25,
  coordinator-roles part 1: and a lost capability key)*. `covered()` skips
  staleness deliberately and says so (`proxenos-grants/src/verify.rs`,
  "Staleness is the other deliberate skip"); a sweep that later wants
  frozen-courier teardown must compare `set.issued_at_unix()` against its own
  ceiling BEFORE calling, which keeps that choice at the caller rather than
  buried in the shared predicate.*
  *Wire half SHIPPED 2026-08-11 (session F): `refresh_interval_secs` is tag 7,
  `optional uint64`, present ⇒ nonzero (`ZeroRefreshInterval`, the
  `use_count` reasoning — a zero cadence is born stale) — enforced in
  `check_set_shape` and mirrored at `verify_grant_set` via the shared
  `is_valid_refresh_interval` helper (the `is_valid_scope` pattern), with a
  `VerifiedGrantSet::refresh_interval_secs` accessor for the enforcement
  increment to read. Pinned by
  `a_declared_refresh_interval_survives_the_round_trip` (both mint seams,
  byte-identical), `an_undeclared_refresh_interval_is_absent_not_zero`, and
  the three single-purpose refusal tests
  `a_zero_refresh_interval_is_refused_at_{mint,the_external_seam,verify}`;
  splice-proved (S1: helper call removed from `check_set_shape` → the mint
  AND external-seam tests both fail while verify's passes; S2: the mirror
  arm removed from `verify_grant_set` → the verify test fails while the mint
  tests pass). The rendering duty — the phone showing "this set declares a
  refresh cadence of N" — rides the grant-block increment with the
  dynamic-pointer row duty above.*
  *Seat-side half SHIPPED 2026-08-17 (Chunk C):
  `GrantPlane::effective_staleness_secs` applies `min(signer_declared,
  locally_configured)` and is the ONLY writer of
  `VerifyCtx::max_set_staleness_secs`, so no enforcement point can pass the
  configured ceiling where the effective one belongs; pinned by
  `verify_narrows_the_staleness_ceiling_to_the_signer_declared_cadence`
  (killed by both the configured-ceiling splice and `.min()`→`.max()`).
  The POSTURE HALVES ship with it and differ from the memo's recommendation in
  one place. Advisory below half the effective ceiling: one `grant.set_aging`
  row per installed set, driven from the poller tick so idle seats are covered,
  in every posture including `off`, with a second trigger for the seat's own
  cert lapsing inside the same window. Past the ceiling, a plain DENY audited
  once per class per ceiling-length window — **not** the recommended
  deny-with-ack, because the stale-ack grace window stays DEFERRED rather than
  shipped-and-defaulted-off: a grace window that exists and is merely off is
  one config edit away from disabling the freshness gate entirely. The default
  tightening when coordinator carriage is enabled is untouched and still rides
  that carriage. Full text: ADR 0029 decision 4's 2026-08-17 amendment.*
  *(Dated note, 2026-10-30, release-readiness/T13h: `future/0150` keys the stale
  row per requesting sandbox within the class; ADR 0029 carries the current
  wording. This text stands as the decision at the time.)*
- ~~A `device_uuid` enrollment grammar~~ — **RESOLVED by ADR 0030
  (2026-08-09)**: device identity returns to ADR 0011's phone-minted canonical
  UUID at cert/snapshot v3, dissolving the grammar question into the identity
  model; the fresh ceremony and grant-v1 UUID adoption are sequenced BEFORE A3
  (the ADR's decision 12 is the hard gate).
- ~~Typed acting principals (agents) in the grant subject~~ — **RESOLVED
  2026-08-11 (operator-ratified; the typed-principal decision memo)**: the
  record's `subject_user` stays the untyped human `UserId` **permanently** —
  no typed subject, no reserved discriminant, the record tuple untouched. The
  typed principal is a POST-A3, per-class, three-state **acting-principal
  dimension** inside the binding: exercisable interactively / by named
  content-bound agent principals (the canonical hash of the launching
  recipe's authority-relevant serialization — never the operator-editable
  recipe *name*, which would recreate the identifier-reuse failure ADR 0030
  closed for devices) / by principals the enforcing seat cannot attribute.
  "Any agent" is deliberately inexpressible (the dialer-set precedent), and
  "any principal" vs "unattested principal" are distinct authorizations (the
  `allow_unbound_destination` precedent, one dimension over). It lands per
  adopting class as `format_version = 2` records under that class's `…-v2\0`
  label — the designed evolution path: a launch-v1 verifier refuses at
  `UnsupportedVersion`; a reader that knows version 2 for another class but
  lacks this exact pair refuses at `UnsupportedProfile`. Both results precede
  signature checking, and within a mixed set the record drops individually
  while the set — and its revocations — still install. Rollout follows locked
  decision 10: readers first, atomic
  replacement with a distinct id and no semantically equivalent overlap, and
  no v2 bytes treated as normative until the adopting class defines and vectors
  its real binding semantics. Scheduled to the
  **phase-3 increment-2 window** (cross-seat
  brokering): a shipped-scope repair of that phase's collapsed per-sandbox
  grant tables, not an unscheduled someday. v1 semantics stays "any principal
  of `subject_user`," knowingly — that is what the approver approves, and
  phase-3's launch thesis (sandbox-originated signing) depends on it; seats
  may always narrow locally, the relay-ceiling pattern. ADR 0029 carries the
  architecture addenda (decisions 1, 2, and 8).
  *Duties recorded so they are not rediscovered: the v5 ceremony renders a v1
  grant's subject row as "user U — any principal, including agents," never a
  human-only line (rides the grant-block increment beside the two rendering
  duties above); `proxenos/agent/1` is designed with the
  principal-attestation slot named, or `/2` pre-declared; phase-3 increment 1
  persists the launch recipe's content hash in sandbox metadata + audit from
  birth (without it, every sandbox alive at the dimension's arrival is
  unattributable and seat-local narrowing has nothing to key on); first
  approval of a composer-carried recipe hash renders a ≥ 64-bit verification
  string — the 4-word form is reserved for hashes already in the phone's
  baseline, because a composer-authored preimage makes a 32-bit rendering
  grindable. NOT shipped: everything — this entry is the decision record; the
  wire shape, validation, prover predicate, and differential proptest land
  with the adopting class per ADR 0029 decision 7.*
- ~~Grant-set scoping granularity (one set per fleet vs per seat scope)~~ —
  **RESOLVED 2026-08-18 (operator-ratified at spike close, from the
  install/sweep ergonomics as this entry required): ONE SET PER FLEET is the
  composed default**, and Chunk E's phone UX builds for it. What the spike
  runs showed: every leg composed a fleet-scoped (`scope` absent) set
  without friction — one signer counter (the anti-brick `last_signed_seq +
  1` control, exactly the membership-epoch shape), one courier drop per
  change, and fleet-wide revocation-by-omission in ONE ceremony, where
  per-seat sets would need N signatures + N deliveries with each seat's
  teardown waiting on its own courier (the 3.9 ms install→teardown holds
  per seat either way; DELIVERY is what multiplies). Authority is per-seat
  regardless — each record carries its own `seat_device_uuid`.
  **Per-seat scoping is the format's RETAINED escape hatch, not removed**:
  `scope_device_uuid` stays optional, the verifier's scope enforcement
  stays pinned (`a_set_composed_for_another_seat_is_refused_by_name`), and
  the named adoption trigger is at-rest metadata exposure — a grant-set is
  authorization metadata, never secrets (decision 9), but a fleet set puts
  the WHOLE binding graph on every seat's disk (the same sensitivity the
  tag-99 triggers flag), so a deployment whose seats sit in third-party
  custody composes seat-scoped sets at that point's cost.

## Terminal artifacts

Grant record + grant-set schema (parallel v2-discipline family) with test
vectors and freeze-table rows; the `proxenos-grants` crate (registry, binding
codecs, partial orders, verdict logic, ledger trait); the seat-local ledger
migration; grant-set install + sweep wiring; prover model additions per
class; **a read surface for installed grants** (an IPC read plus an app pane —
added gortyn/1.1); the ceremony-v5 + phone assembler increment; spike JSONL
evidence for G1–G6 under `results/`.

The read surface is listed as a terminal artifact rather than left to the
consumer phases because without it an operator cannot enumerate what is
INSTALLED on a seat — which is precisely what makes a mis-owned sequence
(G2), a reused member name (G5), and a frozen grant-set (G6) undetectable in
practice. (Installed, not authorized: a fleet-wide set carries other seats'
records, and applicability additionally needs seat, subject, class,
membership, binding coverage, posture, freshness and budget.) It is an
ordinary read in the Fleet-pane mould: no new authority, RAM only and never
written to disk, and it is where set freshness surfaces to a human. The pane
does hold one response frame in the WebView's memory while it is open — see
the data-inventory and custody rows.

## References

[phase-2-ssh-stream-bridge.md](phase-2-ssh-stream-bridge.md) (2026-07-29);
[phase-3-ssh-agent-brokering.md](phase-3-ssh-agent-brokering.md)
(2026-07-29); ADR 0019 (v2 per-type domain separation); ADR 0028 (the
voucher — parallel-artifact precedent); ADR 0029 (this model's decisions);
ADR 0014 (hardware root; re-pair posture); `docs/architecture/invariants.md`
§Capabilities + §Mesh; conversations 2026-07-27, 2026-07-29, 2026-08-06.
