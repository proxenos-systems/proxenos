# Milestone brief — v1.0/8r: review remediation + multi-seat seam hardening

> **Status:** Ready for execution. A **cleanup milestone** landing after `0.8.0`
> (phase-8 closed) and *before* the bugfix/polish stage. It does two things:
> (1) resolves the verified Fable-5 post-0.7.0 review findings, and (2) hardens
> the forward-compat seams that the future **multi-seat (Option B)** product
> depends on — because this milestone's refactors touch exactly those seams, so
> the right time to fence them with invariants is *now, before the refactor*,
> not after.
>
> **Version:** stays **`0.8.0`** unless a commit warrants a patch bump; no
> migration, no proto-tag/grant/template change, audit kinds stay **43**.
> **Branch suggestion:** `v1.0-8r-cleanup`.
>
> **Two prior planning inputs are folded in here:**
> - The Opus-4.8 re-verification of the seven review findings (verdicts adopted
>   below, with the two corrected framings kept).
> - The multi-seat architecture decision (Option B): individuals run dedicated
>   single-user `proxd`; shared infrastructure runs `proxd` serving multiple
>   remote users with quota/RBAC, attributing each request to a **verifiable
>   remote principal**. This milestone does **not** build that — it ensures the
>   platform won't have to be re-architected to host it.

---

## Part 0 — verdict on the review-remediation plan (adopted)

The re-verification was sound and is adopted wholesale. Re-confirmed first-hand
against the tree at `0.8.0`:

| # | Finding | Verdict | Action |
|---|---------|---------|--------|
| A | Host listener: no auth/Origin/CORS | **Real, low-severity.** Not a Principle-2 control-plane violation (listener mints nothing, runs no capability check, client creds die at ingress). Sharp part: the phase-8 app's `ensure_default_config` (launchd.rs) writes `http_listen` with an "endpoint on" comment → default-on for app installs **while unprotected and invisible**, confirmed. (The fix is to make it *protected + visible*, not off — see Part 2.) | **Code fix** (Tier 1) |
| B | Cross-host capability checkpoint orphaned | **Doc-only.** Struct derives `Debug, Clone` only — no node/audience/`Serialize`, confirmed. The grant has a stable protobuf form; the v2 gap is a *signed envelope*, not serializability. Orphaned by the phase-7 pivot. | **Doc** (Tier 2) + see Part 1 |
| C | Prover doesn't model L7-bypass exfil | **Doc-only.** CONNECT-passthrough confirmed; the residual (tunnel to an *allowed* in-scope host) is an accepted non-goal in network-policy.md. | **Doc** (Tier 2) |
| D | Distributed audit ordering unspecified | **Refuted.** Amendment 03 §38 + §86 already pick the easy fork (per-node chains, content-blind aggregation). Residual: mechanism not yet written down. | **Doc** (Tier 2) |
| E | God-files / hot-path reads / landlock fail-open | **3 of 4 confirmed; landlock REFUTED.** `linux.rs` fails *closed* for the rootless default (`NotEnforced && !rootfs_ro → Err → exit(64)`), confirmed. The `landlock.rs` comment states the opposite — *that stale comment is the bug*. dispatch.rs (4707 lines), ~820-line `main()`, 3+N uncached reads confirmed. | **Doc fix now** (Tier 1b) + **defer refactors** (Tier 3) |
| F | Org-shaped concerns entangled in AGPL core | **Doc-only.** Seams are clean additive extension points. The "daemon refuses >1 user without a license" mechanism **does not exist** and contradicts the committed model (monetize the v2 mesh/seat tier, not single-machine seats). | **Doc** (Tier 2) + Part 1 |
| G | Phase-8 surfaces (PTY/jobs/AVF) | **No issue.** | None |

Both corrected framings stand: A is a hardening gap (not a Principle-2 breach),
E's landlock fails closed (the comment is wrong). The one finding that matters
most for the *next* product phase is **B**, for the reason in Part 1.

---

## Part 1 — why this milestone is also a multi-seat checkpoint

The future product (per the locked Option-B decision) is: a request crossing the
mesh from a user's dedicated daemon to **shared `proxd` on common infrastructure**
must be attributed to a **verifiable remote principal**, and quota/RBAC enforced
against that principal. First-hand verification of the foundation's readiness:

**Good news — the identity spine already supports it.** The audit envelope
carries `actor_user: Option<UserId>` (+ session/task/sandbox) as first-class,
threaded fields — `UserId` is already distinct from the local operator and from
session. **And the `Requestor` enum is already `#[non_exhaustive]` with `FleetPeer`
named as the reserved v2.0 variant** (invariants.md line 71). Your past self
designed the exact seam: the verified remote principal is `Requestor::FleetPeer`,
the enum is shaped to receive it, and the invariant already says routing "must
accept and propagate `Requestor` as a non-optional parameter." Adding multi-seat
is an *additive* layer, not an identity-model rewrite. This is confirmed, and it
is the single most important fact for the monetization roadmap.

**Two seams to watch — and this milestone touches both:**

1. **The inference path currently attributes via a context *string*, not the
   principal.** HTTP inference dispatch sets `requestor: SessionId(Uuid::nil())`
   and rides `route.decided`'s `requestor_context` (a string like
   `host-loopback`/`sandbox:ID`). Correct for single-user v1. But B needs this
   path to bind to a real `actor_user`/`Requestor::FleetPeer`. **The Tier-3
   dispatch split touches exactly this path** — so the risk is that a refactor
   cements the session-less/context-string pattern, making the future mesh
   ingress reuse it instead of threading a principal.

2. **Per-seat quota/RBAC keyed off `UserId` is genuinely absent** (today's
   metering is per-credential-handle for hosted providers; local-inference
   consumption is not metered per-user). That's *correct* — it's the commercial
   layer you'll build, keyed off the `actor_user` that already exists. **The
   Tier-3 snapshot cache touches the routing/enforcement path** where that
   metering will eventually hook in.

**Conclusion:** the cleanup is safe to do, but the dispatch split and snapshot
cache must be done in a way that *preserves and makes explicit* the FleetPeer
seam rather than eroding it. That is what Part 4's invariant additions fence.

---

## Part 2 — Tier 1: the one real code security fix (Finding A)

Goal: close the only cross-trust-boundary threat (a DNS-rebinding browser), and
make the listener **safe-and-visible-by-default** rather than gated — without
deleting the sanctioned host-side-harness ingress.

**No bearer token — and not merely because it's unnecessary; it is the wrong
primitive.** A host-listener token authenticates "someone who can read a token
file," which on any node is the local operator — it structurally cannot tell one
seat from another. In the Option-B architecture the real per-principal auth
boundary lives at the **mesh ingress** (a verified `FleetPeer` identity carried
by the signed envelope), not at the loopback listener: on a shared node, seat
traffic arrives over the mesh/UDS, never the HTTP listener; on an individual's
dedicated node there is one user. So a token is either redundant with the mesh
boundary or the operator gating themselves — a second, weaker lock on a door
nobody walks through. The need a token *seems* to address (per-seat attribution)
is real but lives elsewhere and is served by a different primitive (`future/0022`
signed envelope). This is a **stable** conclusion across all topologies, not a v1
convenience that v2 revisits. The per-sandbox channel is likewise token-less by
the same logic — the channel is the identity.

What remains for the host listener in *every* topology is the narrow,
non-authentication problem of a DNS-rebinding browser reaching a loopback socket
— answered by the Origin/Host allow-list below, full stop.

1. **Origin/Host allow-list guard** in `crates/proxenos-endpoint/src/lib.rs`
   (the shared `serve_connections` seam), as an `axum::middleware::from_fn` /
   tower layer applied **only to the `HostLoopback` attribution path**:
   - Reject (403, pre-dispatch) any request carrying a browser `Origin` header
     (legitimate SDK/CLI clients never send one).
   - On `HostLoopback`, reject any `Host` that is a non-loopback DNS name
     (rebinding rides a hostname). Allow `localhost`, `127.0.0.0/8`, `[::1]`,
     each with optional `:port`. Reject missing `Host`, and decide the
     unexpected-port case deliberately.
   - **Do not touch `Attribution::Sandbox`** — the per-sandbox channel must keep
     serving. Test against real Claude Code / OpenAI client header shapes so no
     legitimate loopback/in-sandbox client is 403'd.
2. **Accept-time loopback assertion** (cheap defense-in-depth, recommended add):
   on the `HostLoopback` listener, assert the accepted peer address is actually
   loopback at accept time and refuse otherwise — guards a future `0.0.0.0`
   misconfiguration independently of the startup string check.
3. **Make the listener safe-and-visible-by-default — do NOT gate it behind an
   on-toggle.** The launchd finding was never "the listener is on"; it was "the
   listener is on *and* unprotected *and* invisible." Steps 1–2 remove the
   *unprotected*. The residual is purely *awareness*, which is solved by
   disclosure, not by a switch the operator flips on every install (a gate you
   always pass is annoyance, not security). Therefore:
   - **Keep the listener enabled for app installs.** The launchd commit must
     **not** remove `http_listen` from the written config; pointing a harness at
     the endpoint is the whole point of the app. The fix is that the listener it
     enables is now the *allow-listed* one (steps 1–2) — the danger was the
     unprotected version, not the on-by-default-ness.
   - **Surface it as visible status in the Settings pane**, e.g. "Inference
     endpoint: listening on 127.0.0.1:8645 (loopback only; browser-origin
     requests refused)." It must never be a surprise that a local TCP socket is
     listening.
   - **Provide an OFF switch, not an ON gate.** The rare operator who runs no
     local harness can turn it off in one deliberate action. The common case
     (always want it) is zero-click and on; the uncommon case is one click; and
     nobody is ever *unaware*. This inverts the friction correctly versus a
     per-install confirmation.
   - *(Rationale for the change from an earlier draft: the "default-off + explicit
     on-toggle" recommendation predated the allow-list in steps 1–2. Once the
     rebinding hole is structurally closed, default-on is safe, so the right
     pattern is visible-default-on with an escape hatch — which also avoids
     taxing the operator with a click they will always make.)*
4. **Doc reconciliation:** one explicit clause in invariants.md (~1044) and
   endpoint.md (42-43, 252-261) recording that the host listener performs **no
   caller authentication** by design (and *why*: the per-principal boundary is
   the mesh ingress, not the listener — a token would be the wrong primitive,
   not a deferred TODO), that the Origin/Host allow-list is its browser defense,
   and that it is **enabled-and-visible by default, safe because allow-listed**.
   New `docs/future/0021-host-listener-disclosure-and-non-loopback.md`
   (Severity: low) capturing the remaining revisit triggers — non-loopback/TLS
   listening (would reintroduce real auth needs), and the explicit note that the
   host listener is a **single-operator convenience that does NOT carry into
   multi-tenant contexts** (the IMDS lesson: the v1-benign default must not
   silently propagate into the seat-serving world; shared nodes authenticate at
   the mesh ingress via `FleetPeer`, never via this listener). *Note: this 0021
   is no longer a "deferred bearer-token" note — the token question is resolved
   (wrong primitive), so 0021 tracks disclosure + the non-loopback trigger, not a
   future token.*

**Tests:** foreign `Origin` → 403 (no `route.decided` emitted); no-`Origin` +
loopback `Host` → passes; `Host: attacker.com` on the host path → 403;
sandbox-channel request → still serves. App test: `ensure_default_config` **still
writes** `http_listen` (default-on is intended) and the Settings pane exposes the
listener status + an off-switch; assert the enabled listener path goes through
the Origin/Host guard. Manual: fresh install + launch-at-login leaves the
endpoint **on and visible**, and a rebinding-style `Host`/`Origin` request is
refused.

---

## Part 3 — Tier 1b: security-relevant doc correction (Finding E, landlock)

Fix `crates/proxenos-sandbox/src/backend/landlock.rs` (the stale ~28-34 comment).
Replace the "logs and continues … graceful-skip, not a hard error" narration
with the actual `0.8.0` behavior: the entrypoint applies the ruleset and **fails
closed** — rootless default (`NotEnforced` + writable rootfs) → `Err` →
`exit(64)`; a non-enforced ruleset is tolerated only when a root daemon's
read-only rootfs mount provides the FS backstop (`rootfs_is_read_only()`,
`linux.rs:267-280`). Also correct the kernel-floor narration (ABI V2 floor is
5.19; drop the `<5.13` and dangling `4.4b` references). Doc-only but normatively
important: the comment currently contradicts the security posture the code
enforces.

---

## Part 4 — invariant additions/updates for multi-seat (the new, important part)

These fence the seams Part 1 identified, written in invariants.md's existing
style (bold rule + rationale + enforcement/where), each with **exactly one
matching line** added to the CLAUDE.md checklist per the file's maintenance
procedure. **No new audit kinds, no schema change** — these are *protective*
invariants over existing structure, several of which strengthen invariants that
already exist (lines 71, 187) rather than inventing new guarantees.

### 4.1 — strengthen the existing requestor invariant (line 71) [Audit & identity]
The current invariant says routing must propagate `Requestor` non-optionally and
reserves `FleetPeer`. **Add a clause:** *the inference/endpoint request path is
attribution-bearing — its structural attribution (`route.decided`'s
`requestor_context` today) is a v1 single-user representation of the principal,
and any refactor must keep a threading path for a real `Requestor` through to the
routing decision and audit envelope. The session-less `SessionId(Uuid::nil())`
on the HTTP path is a single-user convenience, NOT a license to attribute
inference without a principal; it must remain trivially replaceable by a
`Requestor::FleetPeer` without restructuring the dispatch path.* Rationale: the
shared-node multi-seat product (Option B) binds quota/RBAC to the per-request
principal; the dispatch split in this milestone touches this exact path.
Enforcement: the routing entry point takes `Requestor` as a parameter (not a
constant); reviewers reject any refactor that hardcodes the requestor or routes
attribution solely through the context string with no principal seam.

### 4.2 — new invariant: additive identity boundary [Audit & identity / Capabilities]
*The `(actor_user, actor_session, actor_task, actor_sandbox)` tuple is a
first-class, threaded principal on every consequential record; no code path may
collapse it to "the local operator" or assume a single user exists. `UserId` is
the seat/principal abstraction; multi-seat is an additive layer over it and must
require zero schema migration (Principle 1).* Rationale: confirmed that the
audit envelope already carries `actor_user: Option<UserId>`; this invariant
prevents a cleanup refactor from silently defaulting/eliding it on any path.
Enforcement: refactors that replace a threaded `UserId`/`actor_user` with a
hardcoded operator identity, or that introduce a global "current user," are
structural violations.

### 4.3 — new invariant: the seat boundary is the mesh ingress, not the host listener
*Per-principal authentication for shared/multi-seat deployments lives at the
mesh ingress (v2, via `Requestor::FleetPeer` carrying a verifiable remote
identity — the signed envelope of `docs/future/0022`), NOT at the host
inference listener. The host listener performs no caller authentication **by
design, because no listener-local primitive can**: a token/secret on a loopback
socket proves only "a process that could read it," which is the local operator,
never a specific seat — per-seat attribution is structurally impossible at this
layer and belongs to the mesh ingress. The host listener must therefore never be
extended with token/seat/RBAC logic; multi-seat infrastructure disables it in
favor of mesh/UDS channels.* Rationale: prevents the IMDSv1 trap — a
single-tenant-adequate local listener carried into a seat-serving role where it
cannot attribute — and forecloses the recurring "just add a token to the
listener" suggestion by recording *why* it is the wrong primitive, not merely
unneeded. Ties Finding A's listener scope to the Option-B architecture
explicitly. Enforcement: no token/seat/RBAC logic on the host listener path;
multi-seat attribution code targets the (future) mesh ingress; the listener's
only access control is the Origin/Host browser guard (Finding A).
*(2026-12-24, rr-operator-http-key-1: the host listener now asks every caller
for one key. The key names no caller. See `future/0179`.)*

### 4.4 — preserve harness-neutrality under refactor (reaffirm line 187) [Capabilities]
No change to the rule; **add a one-line note** that the dispatch-module split
(Tier 3 / `future/0023`) must preserve harness-neutral, principal-driven
attribution — the per-subsystem extraction must not introduce
caller-type or recipe-id branching into the attribution path. Rationale: the
split is the most likely place such a branch could creep in.

> **Checklist discipline:** add one line per new/updated invariant to CLAUDE.md's
> "Normative invariants (checklist)" under the matching subsystem grouping; do
> not grow any multi-paragraph block back into CLAUDE.md.

---

## Part 5 — Tier 2: doc reconciliation + forward-compat notes (B, C, D, F)

- **B** — add `docs/future/0022-cross-host-capability-token.md` (Severity:
  deferred-feature/v2.0) converting the orphaned phase-2 checkpoint into a
  tracked v2 deferral: the v2 need is a **signed Ed25519 envelope carrying
  issuing-node + audience**, not basic serializability (the grant already has a
  stable protobuf form). Add its index row to `docs/future/README.md`. Correct
  the imprecise "serialisable enough"/"Phase 7" framing in capabilities.md
  (~267-273) and neutralize the orphaned "Verify during Phase 7 design" pointer
  in `phase-2-capability-system.md` (~778) with a light correcting pointer (not
  a history rewrite). **Explicitly cross-reference 0022 from invariant 4.3** —
  the envelope is the primitive that makes `FleetPeer` attribution
  non-forgeable, i.e. it is on the critical path for the seat product, not
  optional polish. Optional trivial commit: remove the dead `serde` dep in
  `crates/proxenos-capabilities/Cargo.toml` (zero `.rs` uses). **Do NOT** reserve
  a `node_id`/audience column or proto tag now — the v2 envelope is a new wrapper
  message, not a grant field; recording the seam keeps the option open at zero
  cost.
- **C** — add a "Deliberate non-goals (v1)" bullet to `proxenos-prover/
  ARCHITECTURE.md` + a scope sentence in its README: the reachability query
  models destination-host-pattern reachability only, **not** L7-bypass exfil
  where an allowed binary tunnels data through a policy-allowed, in-scope host.
  State the residual in **threat terms** (name the `ssh`/`git-remote-https`
  tunnel path), not just "accepted non-goal," so a v2 multi-seat reviewer
  re-derives the risk when "the operator chose the recipe" stops being true.
  Cross-link network-policy.md (~31-38).
- **D** — add a short forward-compat subsection to amendment 03 under the
  Principle-9 statement specifying the v2 mechanism concretely: (1) each node
  keeps its genesis-anchored single-writer chain unchanged; (2) origin
  attribution added at aggregation time (a `node_id` wrapper or append-only
  column), **never stamped into the hash** (that would need `audit_entries_v2`
  per the permanent-layout invariant); (3) the control plane re-verifies each
  node's chain independently, metadata-only; (4) cross-node order is best-effort
  by timestamp, explicitly **not** a global tamper-evident sequence. Pair with
  the planned `Requestor::FleetPeer { node_id }` audit-attribution note —
  connecting D's aggregation story to 4.1/4.3's principal seam.
- **F** — add a "Forward-compat: the additive boundary" subsection to
  licensing-and-contribution.md naming the dormant additive seams (audit actor /
  `Requestor` `#[non_exhaustive]`; `NodeId` + cross-node backend view;
  `BindingTarget::User`; the `UserStatus`/`AuthMethod`/`RoleBinding` substrate;
  IPC-only service→core surface) and stating the boundary is **additive, never
  subtractive**. Annotate (don't delete) the inaccurate seat-gate claim in
  `docs/prds/v1.0/proxenos-review-handoff.md` (~212-222) as *not implemented / no
  committed ADR* — monetization is the v2 mesh/seat tier, not single-machine
  seats — so the false finding stops re-spawning on future review passes. Keep
  the annotation dated and pointing at ADR-0009 + Amendment 03 by name.
  - **As-built (v1.0/8r):** the founder chose to *freeze* the handoff doc rather
    than annotate it, and — once every finding was integrated into the tree — to
    remove `proxenos-review-handoff.md` from the repo. So the seat-gate
    reconciliation lives **only** in `licensing-and-contribution.md` (the "What
    is NOT in the core" paragraph), stated generically (it does not name the
    handoff doc); the review doc is intentionally absent. This is the
    plan-sanctioned "leave the review doc frozen and capture the reconciliation
    only in the licensing deep-dive" option.

---

## Part 6 — Tier 3: defer with note (Finding E refactors) — done WITH the invariants above

Add `docs/future/0023-endpoint-snapshot-cache-and-dispatch-split.md` (Severity:
low / maintainability) and **do not implement the refactors in this milestone**.
The note must:
- **Snapshot cache:** a cache in `EndpointState` guarded by a generation counter
  bumped on **every** pool/alias/class-override writer — enumerate them exactly
  (`reconcile_pools`/`record_backend_probe`, `register_backend`, `remove_backend`,
  `set_pool_enablement`, `set_class_override`, alias CRUD); a missed bump is a
  silently-stale-routing bug. **Add the actual phase-8 app refresh cadence to the
  note** (commit 5b1e315 shipped an auto-refresh setting): if the app polls
  pools/routing every ~2s, the 3+N reads run every 2s per pane, so the "defer"
  decision should be revisited against that measured number rather than
  rubber-stamped.
- **dispatch.rs / `main()` split:** extract each `match client_frame::Body`
  arm-group into `dispatch/<subsystem>.rs` behind a thin dispatcher; pull
  startup/listener/accept-loop helpers out of `main()`. Pure behavior-preserving
  moves. **The note must reference invariants 4.1 and 4.4:** the split must
  preserve the `Requestor` threading seam and harness-neutral attribution — i.e.
  when the split happens, it is the moment to *thread `Requestor` cleanly through
  the extracted inference handler*, not to cement the session-less pattern.

---

## Part 7 — commit breakdown (one logical unit each; show messages before committing)

1. `fix(v1.0): host-listener Origin/Host guard + accept-time loopback assert +
   endpoint status/off-switch (safe default-on)` — Tier 1 code + A docs +
   `future/0021`.
2. `docs: correct landlock module doc to the fail-closed reality` — Tier 1b.
3. `docs(invariants): multi-seat seam invariants — FleetPeer threading,
   additive identity boundary, seat-boundary-is-mesh` — Part 4 (+ matching
   CLAUDE.md checklist lines). *Lands before the refactor-deferral note so the
   fences exist first.*
4. `docs: reconcile review findings B/C/D/F + forward-compat notes` — Part 5
   (+ `future/0022`); optionally split F if the handoff-doc edit is contentious.
5. `docs(future/0023): defer endpoint snapshot cache + dispatch split` — Part 6,
   referencing invariants 4.1/4.4.
6. *(optional, trivial)* `chore: drop dead serde dep in proxenos-capabilities`.

Order: 1–2 are security-relevant; **3 lands the invariants before 5 records the
deferred refactor** so the seam fences precede the refactor note; 4 is pure docs.

---

## Part 8 — verification

- **Acceptance gate (all four green; full crates, NOT `--lib`):**
  `cargo fmt --all -- --check`;
  `cargo clippy --workspace --all-targets -- -D warnings`;
  `cargo test --workspace`;
  `RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --workspace`.
- **Finding A:** new `proxenos-endpoint` tests pass (foreign-Origin 403
  pre-dispatch; loopback/no-Origin passes; foreign-Host on host path 403;
  sandbox-channel still serves); `proxenos-app` test asserts
  `ensure_default_config` **still writes** `http_listen` (intended default-on)
  and that the enabled listener path is guarded + surfaced with an off-switch in
  Settings. Manual: fresh install + launch-at-login leaves the endpoint **on and
  visible**; a rebinding-style `Host`/`Origin` request is refused; toggling it
  off stops the listener.
- **Invariants:** the invariant-guard tests (`docs_cite_current_*`,
  `proto_audited_markers_match_registered_kinds`) still pass — audit-kind count
  stays **43**, workspace stays `0.8.0`, no migration; proto tags
  50 / 91 / 92-95 / 13-16 each assigned once, never renumbered. Each new/updated
  invariant has exactly one matching CLAUDE.md checklist line under the right
  subsystem grouping.
- **Doc tiers:** grep confirms the stale landlock phrases (`logs and continues`,
  `graceful-skip`, `not a hard error`, `4.4b`, `<5.13`) are gone; each
  `future/0021-0023` exists with a `Severity:` header and a README index row;
  the prover docs cross-link network-policy.md and state the residual in threat
  terms; amendment 03 carries the four-point audit-aggregation note with
  `GENESIS_HASH` / `HashInput` / `compute_entry_hash` untouched.

## Explicitly out of scope (do not start)

The dispatch split and snapshot cache *implementations* (0023 records them); the
signed-envelope primitive (0022 designs it); any `node_id`/audience column or
proto-tag reservation; any `Requestor::FleetPeer` *implementation* (v2 — this
milestone only protects its seam); **any token/seat/RBAC logic on the host
listener** (resolved as the wrong primitive, invariant 4.3 — not a deferred
item); TLS / non-loopback listening; any egress/CONNECT change; any `app/` change
beyond the launchd safe-default-on fix (status surface + off-switch); any proto
change.
