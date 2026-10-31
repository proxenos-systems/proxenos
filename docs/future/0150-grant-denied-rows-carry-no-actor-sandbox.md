# future/0150 — Egress-grant verdict rows carry no `actor_sandbox`

> **Status:** Resolved
> **Resolved:** release-readiness T13h (2026-10-30) — the egress half; the signing
> half was fixed at gortyn/5.3 P5-4. docs/prds/release-readiness/README.md, the T13h
> close text.
> **Kind:** defect
> **Severity:** minor
> **Blocking:** **Gate RELEASE** of the release-readiness PRD
> (docs/prds/release-readiness/README.md, hoisted 2026-10-06). Resolved at T13h
> (see the as-built at the end). Before it, an egress grant verdict's
> `grant.allowed` / `grant.denied` envelope carried no `actor_sandbox`:
> `EgressOp` (`crates/proxenos-endpoint/src/egress_grant.rs`) held no sandbox,
> and the all-`None` actor shape was pinned by a test in
> `daemon/src/grants/egress.rs`. Since T13h a verdict a sandbox's channel drew
> names that sandbox.
> The invariant is "every consequential audit event carries a requestor"; a
> grant denial is consequential. The signing half of this gap (a sandbox's
> `ssh-signing` verdict rows) was fixed at gortyn/5.3 P5-4; its history, from
> the Hermes demo, is in the body.
> **Trigger:** any tool that reads grant denials per sandbox (the app's
> Grants pane, an evidence validator), or the ADR 0031 `Requestor::Agent`
> work, which threads this same seam.
> **Related:** [future/0040](0040-typed-requestor-and-delegation-attribution.md),
> [future/0107](0107-grant-deny-reasons-per-dimension.md) (the deny reason's
> own legibility), [future/0114](0114-grant-plane-audit-row-lost-to-a-cancelled-caller.md),
> `docs/architecture/invariants.md` §Audit & identity.

## As built (before gortyn/5.3 P5-4)

`crates/proxenos-daemon/src/grants/signing.rs` builds the `GrantDeniedPayload`
and passes `None` for all four actor arguments of `build_event`. The same
shape holds at the egress (`grants/egress.rs`), ssh-admission
(`daemon/src/ssh.rs`) and mesh-agent (`mesh_agent.rs`) sites; on the mesh
plane the payload's `peer_device_uuid` and `presenting_endpoint_id` carry the
remote requester, but the local sandbox is never named.

## The shape of a fix

Thread the requesting sandbox into the verdict call (the signing door already
knows it: the listener is per-sandbox, and the `agent.request` row carries
it) and stamp `actor_sandbox` on the envelope — an envelope column that
exists, so no payload, kind or hash-format change. Check the egress site the
same way: its `grant.allowed`/`grant.denied` rows may have the same gap. The
pinning test: a refused sandbox sign writes a `grant.denied` whose
`actor_sandbox` equals the sandbox id, proved to fail against the `None`.

## Seen again: the signing site's `grant.allowed` too (2026-09-25)

The subscription dev-sandbox run (`harness-recipes.md` §`claude-code-subscription`)
logged three served GitHub signatures from sandboxes. Each `grant.allowed{ssh-signing,
ssh-signing-mac-dev-github-2}` row (257436, 257719, 257739) has an empty
`actor_sandbox`; the adjacent `agent.request{served, userauth}` names the sandbox. So
the gap covers allowed verdicts at the signing site as well as denials, and the fix
above should stamp both.

## The signing half is fixed; the egress half stays open (gortyn/5.3, 2026-09-27)

gortyn/phase-5 P5-4 threads the requesting sandbox through the signing site:
`SigningRequest.sandbox` → the verdict's attribution → both `build_event`
calls, so a sandbox's `grant.allowed` and `grant.denied{ssh-signing}` rows now
carry `actor_sandbox` (the local door passes its listener's sandbox; the mesh
tenant passes none, its requester being a peer seat). Pinned by
`a_sandboxs_signing_verdict_rows_carry_its_sandbox` (daemon `agent::tests`).

The egress-grant half is NOT threadable the same way, so this entry stays
open for it. `EgressOp` (`crates/proxenos-endpoint/src/egress_grant.rs`)
carries no sandbox; it is built on the unauthenticated serve path, and the
all-`None` actor shape is pinned by a test in `daemon/src/grants/egress.rs`.
A fix there first has to carry the sandbox into the op, which is a change to
the endpoint crate this phase does not make. The ssh-admission and mesh-agent
sites attribute a REMOTE requester in-payload by design and are not part of
this gap.

**Seen live (gortyn/5.4, 2026-09-28).** On the fielded head `7d72e465`, the
signing half's rows carry the sandbox. On mac-dev (AVF),
`grant.allowed{ssh-signing-mac-dev-odin-dev-1}` 390479 and the refused
user's `grant.denied{no_matching_grant}` 390515 carry sandbox `18f01680`. On
odin-dev (the container tier), 31995 and 32012 carry `3bc3a63a`
(`results/M5.4-real-fleet.md`). The egress-grant half is unchanged.

## As built (release-readiness/T13h, 2026-10-30)

The seam shape is rr-audit-attribution-13 (b): the requester rides on the op, and
the trait is unchanged.

- `EgressOp` gains `requester: Option<SandboxId>`. It is for the verdict's audit row
  only: no binding names a sandbox and the verdict never reads it, so the attribution
  can never become an authority. `SandboxId` is `proxenos-types`, already an endpoint
  dependency; the endpoint stays free of `proxenos-grants`.
- `ServeConsumer::EndpointDispatch` carries the requester. The axum path
  (`forward_chain`) sets it from the ingress's `Attribution::sandbox()`: the
  per-sandbox channel's sandbox, or `None` from the host listener, which authenticates
  no caller BY DESIGN (`future/0021`). `ServeConsumer` and `serve_resolved` are
  `pub(crate)`, and `serve_target`, the mesh door, passes `MeshDispatch` itself. Naming a
  consumer from another crate does not compile. The guarantee is the visibility, and
  `serve_target`'s two `compile_fail` doctests are tripwires for a root re-export and a
  public module. The endpoint arm stays reachable through its two public doors (the residual
  below).
  The endpoint-arm tests go through the real HTTP path. Review twice caught an
  overstatement on the way here: while the door took a consumer from its caller, the
  daemon's literal could name a sandbox and relabel `credential.resolved` with every test
  green, and a `pub` test-only door guarded by a source scan left dodges open.
- `GrantEgressAuthorizer::record` stamps the requester as `actor_sandbox` on both
  `grant.allowed` and `grant.denied`, on every path that records: the spawned verdict,
  the panicked-task denial and the host-less URL denial. `actor_user`,
  `actor_session` and `actor_task` stay `None`.
- invariants.md's grant-plane verdict bullet is reworded (W1, approved by the
  operator) to state the channel rule; it was already false for signing since P5-4.

No audit kind, payload field, reason string, hash format, migration, wire tag or
config key changes. Filling `actor_sandbox` changes the rows' hash values, not the
format.

**The stale window is per sandbox (rr-audit-attribution-25 (c), the operator).** The
limiter was keyed on class alone, so a stamped row would name whichever sandbox drew it
first, and a per-sandbox read of the chain would show the others as never refused.
`GrantPlane::should_audit_stale_denial` now keys on (class, requesting sandbox) within
the window; egress and signing pass the requester, and ssh admission passes `None`. A
request with no local sandbox shares its class's one row. A denial in a new window clears
that class's keys, so a clock step one class sees leaves the others' alone.

- **Signing's rows change knowingly.** Signing has stamped `actor_sandbox` since P5-4
  under the class-keyed window, so its stale rows named the first sandbox. Since this
  change a stale seat writes more signing rows, one per sandbox, and never fewer.
- **The bound.** One row and one limiter key per distinct sandbox refused during the
  window, destroyed sandboxes included, only while the seat is stale. The window is the
  effective ceiling (90 days by default). Rows are written only while the seat is
  stale. The keys persist until that class's next stale denial in a later window, or
  a restart, bounded to one window's worth per class (the operator's wording,
  rr-audit-attribution-31; no code change, the rate rule unchanged). A guest cannot
  inflate it: the id is structural, so more rows take more
  sandboxes. A seat that runs many sandboxes while stale is an unmeasured residual:
  no cap and no measurement item, by the operator's ruling.
- **A restart.** The docs said a restart cannot reset the rate. The limiter is RAM-only,
  so a restart adds at most one row per key; invariants.md and ADR 0029 now say so.
- The refusal itself still happens every time; later refusals by the same sandbox in
  the window stay unrecorded, as before.

**Pins.**
- Endpoint: `the_egress_op_carries_the_ingress_sandbox` (the channel's sandbox, and
  none from the host listener, through the full axum path);
  `the_egress_gate_is_endpoint_dispatch_only` and
  `consumer_discriminant_threads_to_credential_resolved` (the mesh door's consumer).
- Daemon: every verdict test's row goes through `RecordingAudit::sole`, which now
  asserts `actor_sandbox == Some(SANDBOX)` (the channel rule) in place of the
  all-`None` pin, and `a_host_loopback_verdict_row_names_no_sandbox` covers the
  `None` half on both kinds.
- The stale window: `a_stale_denial_audits_once_per_sandbox_and_a_new_window_clears_the_keys`
  (kernel), `a_stale_set_records_one_row_per_requesting_sandbox` (egress) and
  `a_stale_set_records_one_signing_row_per_requesting_sandbox` (signing).
  `a_stale_set_never_withholds_a_row_that_records_a_spend_or_an_approval` now writes
  both sandboxes' keys first; its claim is unchanged.
- The arms and doors around them: `a_host_less_url_denial_names_the_sandbox`,
  `a_panicked_verdict_task_denies_and_names_the_sandbox`,
  `stale_admissions_share_the_class_row` (ssh admission's shared row) and the
  `actor_sandbox` assert in `channel_request_dispatches_with_sandbox_attribution`
  (`route.decided`'s envelope, through real SQLite).
- Discrimination: splices by a non-author verifier; run ids in the T13h close text.

**Residuals, stated, not pinned (rr-audit-attribution-27, -37, -38).**
- *The doctests are tripwires, not the guarantee.* A renamed re-export gets past both, and
  stable rustdoc does not check their error codes, so any compile error passes them (the
  operator's ruling, 2026-10-30).
- *The endpoint arm is reachable through its public doors,* `serve_connections` and
  `router` with an `Attribution` extension, with whatever sandbox id the caller passes. No
  test pins against a mesh handler using them: a rough reroute (X9) compiles and fails the
  mesh tests only incidentally, and a tidier one would pass. (2026-10-30, the operator: a
  type-level guard is a design question, `owed/release-readiness/t13/39`.)
- *"Never matched" holds by structure.* `ClassOperation` has no requester field, and
  `requester` reaches only `record`. A splice tailored to refuse some sandbox ids
  (X2b) survives every test; a test could only catch that tailored mutant.
- *No test puts a stamped verdict row through the store's `actor_sandbox` foreign key
  to `sandboxes(id)`*: the verdict tests use a recording double. Standing in for it:
  `route.decided` meets the same key with the same id at the same ingress, asserted
  through real SQLite, and signing's stamped rows were seen live (gortyn/5.4,
  above). If that reasoning is wrong, the row is lost and `append_or_log` logs an
  ERROR; the verdict still stands.
