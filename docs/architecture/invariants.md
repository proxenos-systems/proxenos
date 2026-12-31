# Normative invariants

These are the load-bearing "do not quietly change this" rules for Proxenos. They
cannot be altered without a deliberate review; if a normative spec looks wrong,
**stop and ask before changing it.**

## How to maintain this file

- This doc is the **complete** normative-invariants reference. `CLAUDE.md` carries
  only a **one-line rule per invariant** under its "Normative invariants
  (checklist)" section, plus a pointer here.
- When you add or change an invariant: write it **here, in full** (rule +
  rationale + enforcement/where), and add (or update) **exactly one line** in the
  CLAUDE.md checklist. Never grow a multi-paragraph invariant block back into
  CLAUDE.md — that is the bloat this split exists to prevent.
- Keep the checklist order in CLAUDE.md aligned with the subsystem grouping below.
- Each subsystem cross-links to its narrative architecture doc; the narrative docs
  explain the *design*, this doc fixes the *rules*.

---

## Audit & identity

See also `docs/architecture/identity.md`, `crates/proxenos-audit/`,
`docs/foundation/phase-1-summary.md`.

- **Normative specs are normative.** SQL schemas, Rust public type signatures, and
  `.proto` definitions in `docs/foundation/phase-*.md` are normative.
  Implementation details (helper types, error-conversion traits, internal module
  shape) are at the agent's discretion.
- **Migrations are append-only.** Migrations under
  `crates/proxenos-store/migrations/` are append-only. Never edit a committed
  migration. Add a new one.
- **A migration's recorded checksum never depends on line endings.** sqlx
  records each applied migration's checksum as the SHA-384 of the embedded SQL
  bytes and compares it exactly on every open. Before this rule, the hosted
  Windows runner (autocrlf) embedded CRLF SQL, and the 0.29.0 Windows bundle's
  stores and every LF build refused each other ("migration N was previously
  applied but has been modified"); every Windows bundle since the producer
  existed (2026-08-22) stamped the same way. So `Store::open` builds its
  migrator with each checksum computed by sqlx's own `Migration::new` over the
  SQL with every `\r` dropped (the SQL that runs is unchanged): the semantics of
  sqlx 0.9's `[migrate] ignored-chars = ["\r"]`, so adopting that on an upgrade
  changes no recorded checksum, and LF-stamped stores keep theirs. Before the
  migrations run, a recorded checksum that is a CRLF checkout's raw hash is
  healed to that value in one transaction, with one WARN; equality with the CRLF
  form of the exact embedded SQL is the whole proof, so no version bound
  applies. The heal is all or nothing, and an open the recorded rows already
  condemn (a checksum that differs in another way, an applied version this build
  does not embed, a failed migration) writes nothing; a pending migration that
  fails after a heal leaves the heal committed. The transaction is deferred, so
  an open with nothing to heal takes no write lock. The heal is one-way: every
  Windows bundle built before this rule (releases through 0.29.0, pre-merge and
  branch bundles) refuses a healed store. A healed store keeps CRLF in its
  stored schema text (`sqlite_master.sql`): never compare schema text across
  seats byte for byte. Dropping `\r` is safe only while no migration breaks a
  line inside a string literal (a test pins it; write `char(10)` instead).
  `.gitattributes` also pins `*.sql text eol=lf`, so the embedded bytes are the
  same everywhere. Pinned by the `proxenos-store` unit tests and
  `tests/integration/line_ending_checksum_{table,proptest}.rs`.
- **Migrations were squashed into `0001_initial.sql` at the 0.0.1 → 0.0.2
  boundary.** The append-only invariant resets there. Future schema changes
  (Phase 4+) ship as new migrations on top of `0001_initial.sql`. Existing dev
  `state.db` files (only on the dev mac; no prod state existed pre-release) need to
  be wiped and re-created — daemons re-seed from scratch.
- **The audit hash format is permanent.** The hash format in
  `crates/proxenos-audit/src/hash.rs` is permanent. The doc comment above
  `compute_entry_hash` is the sole source of truth for the byte layout. If a new
  format is ever needed, introduce an `audit_entries_v2` table — never modify this
  function.
- **GENESIS_HASH stays in lockstep with the genesis literal in
  `0001_initial.sql`.** `proxenos_audit::GENESIS_HASH` and the hex literal in
  `0001_initial.sql` (`X'1b6b...c98b'`; migration 0002 until the 0.0.1 → 0.0.2
  squash) must stay in lockstep. The unit test `genesis_hash_matches_computation` enforces it at
  build time; the startup check in `SqliteAuditLog::open` panics on mismatch.
- **Every `// AUDITED: kind = "..."` marker has a matching `AuditPayload` impl,
  and vice versa.** In `proto/audit_events.proto` ↔ `proxenos-audit`. The test
  `proto_audited_markers_match_registered_kinds` enforces it. The registered total
  grew 9 (Phase 1+2) → 16 (Phase 3, +`credential.*`/`handle.*`) → 25 (Phase 4,
  +9 `sandbox.*`) → **29** (+4 `network.*` from the network-policy work) → **36** (+7
  `backend.*`/`pool.*` from the v1.0/phase-1 pool registry) → **38** (+2
  `recipe.registered`/`recipe.removed` from the v1.0/phase-4 recipe registry) →
  **39** (+`recipe.launched` with its emitter, `recipe_launch`, v1.0/4.3) →
  **40** (+`credential.resolved` with its emitter, `Broker::resolve_for_daemon`,
  v1.0/5.2) → **42** (+2 `route.alias_set`/`route.alias_removed` from the
  v1.0/phase-6 route-alias registry, v1.0/6.1) → **43** (+`route.decided`, the
  per-decision kind, with its kernel emitter in `route_dry_run`, v1.0/6.3) →
  **46** (+3 `mesh.snapshot_installed`/`mesh.snapshot_rejected`/
  `mesh.peer_removed`, byzantion/2.1 — the daemon's audit pump off the
  supervisor's `MeshEvent` feed; the `mesh.snapshot_*` pump events are
  kernel-initiated (all-`None` actors — they ARE kernel work);
  `source ∈ {file, coordinator, publish, reevaluate, kept, peer}` append-only (`publish`
  joined at byzantion/5.4 — an inbound coord publish that installs is the
  seat's own trust-state transition, the SAME kinds; `reevaluate` joined at
  release-readiness T8.3: the seat's same-epoch ceiling heal, on installed
  rows; on rejected rows since T8 D2(b): a refused re-evaluate, at most one
  per epoch; `kept` joined at release-readiness t13/215: the seat's own kept
  list, offered at start, on installed and rejected rows; `peer` joined at
  `future/0102`: a list that another member handed over, on installed and
  rejected rows); payload growth is append-only
  so requestor enrichment stays additive) → **49** (+3
  `mesh.a2a_requested`/`mesh.a2a_served`/`mesh.envelope_denied`,
  byzantion/3.2 — the a2a kinds carry the requestor: `mesh.a2a_requested`
  rides real local actors, `mesh.a2a_served` carries `Requestor::FleetPeer`
  via append-only payload fields (actor columns stay reserved for local
  principals), `mesh.envelope_denied` reasons are append-only; the `op`
  discriminant set is append-only, currently `query_audit`) → **51** (+2
  `mesh.inference_served`/`mesh.inference_denied`, byzantion/4.3 — the
  fleet inference data plane's per-STREAM serving record (the
  `mesh.a2a_served` FleetPeer-in-payload shape, never coalesced) and its
  per-event denial, whose reason vocabulary is the envelope strings + the
  four fast-rejects, append-only from birth; the requester side
  deliberately adds NO kind — `route.decided` already fires per request
  with the remote attribution fields) → **54** (+3
  `grant.posture_resolved`/`grant.set_installed`/`grant.set_rejected`,
  gortyn/1.1 — the factor-grant plane's SET-LIFECYCLE kinds, all
  kernel-initiated (all-`None` actors, the `mesh.snapshot_*` shape):
  `grant.posture_resolved` fires EVERY boot in every posture including
  `off`, which is what puts a disarm on the tamper-evident chain rather
  than only in a rotating log; `grant.set_rejected`'s `reason` is
  append-only from birth (the nineteen `GrantError::reason()` strings +
  `decode` + `rollback_refused`, then `custody_refused` + `read_failed`
  for a polled file that is there but was never read, gortyn/phase-8's
  Astra round, then `same_seq_other_content` for another root-signed set at
  the installed one's sequence, `future/0102`) and its two sequence fields
  are populated ONLY on `rollback_refused` and `same_seq_other_content`, the
  two arms where the candidate is authenticated; `grant.set_installed`
  carries the pinned
  `authority_key_hex` it verified against and the `revoked_grant_ids` the
  install omitted — revocation is BY OMISSION, so the diff is the
  `mesh.peer_removed` obligation discharged as a field, keeping one signed
  statement to one row; a PARKED delivery (no snapshot binds this seat yet)
  emits nothing, and the poller's unchanged-bytes memo holds the chain to
  one row per delivered artifact rather than one per tick (an unread file,
  which has no bytes, to one row per refused file: the failure plus the
  file's modification time and length);
  `source ∈ {file, coordinator, publish, kept}` append-only, the
  `mesh.snapshot_*` vocabulary) → **57** (+3
  `grant.allowed`/`grant.denied`/`grant.set_aging`, gortyn/1.1 — the grant
  plane's VERDICT kinds, all-`None` actors with attribution IN-PAYLOAD (the
  `mesh.inference_denied` discipline: two of the three enforcement points act
  for a foreign principal the actor columns cannot express, and the third sits
  on a listener whose one key names no caller) (since gortyn/5.3 P5-4 and
  `future/0150`, a verdict a local sandbox's request drew carries that sandbox
  in `actor_sandbox`; see §grant plane); `enforcement_point`
  (`inference_egress` | `ssh_admission` | `ssh_signing`) is ONE append-only
  field rather than three kinds — the verdict is the event, the point is where
  it happened; `grant.denied`'s `reason` is exactly the
  `DenyReason::as_str()` strings (twelve at gortyn/1.1; sixteen since
  gortyn/phase-6 appended its four local-only approval outcomes; seventeen
  since `future/0284` appended `target_service_unverified`; eighteen since
  coordinator-roles part 1 appended `no_capability_key`), mirrored as
  `proxenos_audit::GRANT_DENIAL_REASONS` and pinned set-equal to
  `proxenos-grants`'s own match arms by a source-reading tripwire, so a new
  variant cannot ship unregistered; `advisory` is on BOTH verdict payloads so
  an `enforce = "audit"` record can never be read as a refusal that happened;
  one row per authorized OPERATION, so a failover chain writes one per
  candidate it walks; `grant.set_aging` fires from the poller tick in every
  posture including `off`, latched once per band entry and reset on install,
  with `ceiling_source ∈ {signer, local}` append-only) → **58** (+1
  `ssh.stream_closed`, gortyn/2.1 — the stream bridge's metadata-only flow
  record, one row per ACCEPTED stream per END at close (drop-guard
  exactly-once, teardown included — an accepted stream that never spliced,
  dead sshd or teardown mid-registration, reports a zero-byte `clean = false`
  row by design): peers, direction
  (`dialed`/`served`, closed two-string vocabulary), byte counts, duration,
  `path_kind` (the `path_report` vocabulary), `clean`, and — gortyn/2.3
  P2-13, appended field 9 — `dial_kind` on DIALED rows only (`warm` |
  `cold`, defined by the observable, never the cache mechanism: the
  stream rode a connection to the peer that already existed vs a
  connection was dialed for this stream, alone or shared with others that
  waited for the same dial; a stale-cache fall-through, a coalesced-loser
  dial and a request that waited for the peer's one shared dial are all
  `cold`; `""` on served rows; the
  two-string vocabulary is append-only; the dial's cost in µs is a
  tracing-line datum on the dialing seat, deliberately NOT an audit
  field) — NEVER content, the
  phase-2 PRD's decision-1 structural incapacity carried into audit; the
  serving seat writes all-`None` actors with the dialer in-payload (the
  `grant.denied` doctrine), the dialing seat carries its real local session
  in the actor columns with the target in-payload) → **60** (+2
  `agent.request` and `agent.connection_closed`, gortyn/3.2 — parsed request
  metadata and connection termination, never protocol bodies). gortyn/phase-6
  added NO kind (the total stays 60): it appended fields to `grant.allowed`
  and `grant.denied` (§Factor-signed grant plane, the verdict-kinds bullet) → **61** (+1
  `recipe.updated`, release-readiness T13: the diff of an in-place recipe update; no verdict
  field) → **63** (+2 `mesh.stoa_requested` and `mesh.stoa_served`, release-readiness t13/104:
  the fleet operations' request and serving records on `proxenos/stoa/1`, the a2a pair's
  payloads field for field; `mesh.a2a_requested` and `mesh.a2a_served` RETIRED, still registered
  and counted). New kinds extend the registry; they never rename or renumber. A RETIRED kind
  stays registered and counted, so rows that carry it still decode, and the audit log refuses
  to write it (`AuditError::RetiredKind`, test
  `append_refuses_a_retired_kind_and_leaves_the_chain_unchanged`); the source scan
  `retired_audit_kinds_are_never_constructed` is the early warning; a retired kind's name never
  takes a new meaning.
- **Mounts are audited facts on both carrying payloads (byzantion/9.1, ADR 0026
  decision 7).** `SandboxCreatedPayload.mounts` (tag 8 — backend truth, emitted at
  all three backend create sites) and `RecipeLaunchedPayload.mounts` (tag 7 —
  launch intent, `role` filled and the realization following the chosen
  `MountRealization`) carry `repeated MountRecordProto`, the proto file's ONE
  marker-less shared sub-record — NOT a payload, so no new kind (the registered
  count stays 51). The `realization` strings (`bind` | `virtiofs` | `9p` |
  `tmpfs` | `image`; `image` is the harness image on both carrying payloads,
  `host_path` the image file, `read_write` true) and `role` strings (`workspace` | `harness`) are append-only
  discriminants. `DaemonSocket`/`InferenceSocket`/`AgentSocket` (gortyn/3.2)
  are channels, not filesystem mounts — never recorded (pinned by
  `mount_records_maps_binds_and_tmpfs_and_skips_channels`). Legacy blobs decode
  to an empty list (pinned by
  `legacy_blobs_without_mounts_decode_to_empty_mount_lists`); host paths in the
  operator-local audit log are accepted (the FC refusal-detail precedent).
- **IPC error code strings are append-only.** In `proxenos_proto::ipc::Error.code`
  — never rename one after it ships. The current set is eight strings:
  `unauthenticated`, `bad_request`, `session_expired`, `not_found`, `unavailable`,
  `internal` (Phase 1) plus `permission_denied`, `revoked` (Phase 2). No new wire
  codes were added in Phase 3 or Phase 4; every `CredentialError`/`SandboxError`
  variant maps onto these eight via the `map_*_error_to_wire` functions in
  `proxenos-kernel/src/dispatch/`. `IdentityError::AutoCreateRefused` (a peer the
  transport admitted whose OS identity is not the store's owner) answers
  `unauthenticated`, before any session, naming neither identity.
- **`auth_methods.parameters` is canonical JSON** serialized from a
  `BTreeMap<&str, &str>` for byte-stable `UNIQUE(kind, parameters)` matching.
  Don't change the producer.
- **The owner is created by the first connection from the daemon's own
  account, never at startup, and the create-or-refuse decision is
  serialized.** The dispatch door compares the peer's OS identity with the
  daemon's own (the uid on Unix, the process token's user SID on Windows).
  Only an equal peer may create the owner, through
  `get_or_create_local_user`. Any other peer is only looked up
  (`local_user`, which never writes), so on an empty table it is refused
  like a second identity's (`AutoCreateRefused`, WARN), LocalSystem
  included, though the host pipe's DACL admits it. A peer that carries a
  vsock, HvSocket or mesh identity never creates the owner, nor does any
  peer when the daemon's own identity cannot be read. A daemon that itself
  runs as LocalSystem (`S-1-5-18`) creates no owner: who owns such a seat is
  not decided (`docs/future/0028`). An owner already stored is served
  whatever account the daemon runs as.
  `get_or_create_local_user` looks the peer's identity up without a lock
  (every later connection by the owner's identity ends there); only a miss
  takes the write lock (`BEGIN IMMEDIATE`) and repeats the lookup and the
  empty-table check under it, so two first connections cannot both become
  owner, and the same identity twice gets one user. A refusal logs the
  stored and presented identities (WARN). Pinned by `proxenos-identity`'s
  `two_first_connections_*` tests, which hold the write lock so both first
  connections reach the decision together, and by `proxenos-kernel`'s
  `only_the_daemons_own_account_may_create_the_owner_table`,
  `a_foreign_peer_on_an_empty_store_creates_nothing` and
  `a_foreign_peer_racing_the_daemons_account_never_becomes_owner`.
- **Every consequential audit event carries a requestor.** Per
  `docs/architecture/amendments/03-fleet-product-v1.md` (Principle 14), no code
  path produces a consequential audit event without recording who the immediate
  requestor was. As built, the requestor rides the audit envelope's
  `(actor_user, actor_session, actor_task, actor_sandbox)` tuple plus a threaded
  requestor parameter.
  The `Requestor` enum IS a type in the code as of byzantion/3.2
  (`Session`/`Kernel`/`FleetPeer`, `#[non_exhaustive]`; `Task`/`Sandbox`
  stay v3+); it wraps the threading seam — the actor tuple stays first-class,
  FleetPeer enrichment is append-only payload fields, and the routing entry
  point's requestor parameter is the enum. The invariant is unchanged: no
  consequential audit event without a threaded requestor (the
  delegation/on-behalf-of attribution story: `future/0040`). The
  IPC, broker, and routing surfaces must all accept and propagate the requestor
  as a non-optional parameter. **The inference/endpoint request path is
  attribution-bearing (v1.0/8r):** its structural attribution
  (`route.decided`'s `requestor_context` today) is the single-user v1
  representation of the principal, and the session-less `SessionId(Uuid::nil())`
  on the HTTP path is a single-user *convenience*, NOT a licence to attribute
  inference without a principal. Any refactor must keep a threading path for a
  real principal through to the routing decision AND the audit envelope, so the
  v2 shared-node multi-seat product can bind quota/RBAC to a verified
  `Requestor::FleetPeer` without restructuring dispatch (the Tier-3 dispatch-module
  split — `docs/future/0023` Part B, done — preserved this: it relocated the
  `handle_*` handlers into per-subsystem submodules without touching the
  attribution threading). The routing entry point takes the requestor as a
  parameter, never a hardcoded constant.
- **The `(actor_user, actor_session, actor_task, actor_sandbox)` identity tuple
  is first-class and threaded on every consequential record; no code path may
  collapse it to "the local operator" or assume a single user exists**
  (Principle 1; v1.0/8r). `UserId` is the seat/principal abstraction — multi-seat
  is an *additive* layer over it and must require zero schema migration. A
  refactor that replaces a threaded `UserId`/`actor_user` with a hardcoded
  operator identity, or introduces a global "current user", is a structural
  violation. v1 has exactly one user; the structure does not assume it.
- **Windows state-dir custody: nothing in the state directory is trusted
  before it is judged** (gortyn/phase-8 review W44; Astra round A8-01,
  A8-02, A8-05).
  - The state directory must be owned by the daemon's account. Its DACL is
    protected and grants exactly that account and `LocalSystem`, each by an
    entry carrying `OI` and `CI` with `NO_PROPAGATE` clear.
  - An existing directory out of custody is refused. Only an EMPTY one the
    account, SYSTEM or Administrators could have made is adopted.
  - `state.db`, its `-wal`, `-shm` and `-journal`, `config.toml` and the join's
    settings file are judged by the file rule before SQLite or the config layer
    uses them.
    Under the file rule, the owner is the account, SYSTEM or Administrators,
    and allow entries name only the account and SYSTEM.
  - `config.toml`, the join's settings file, the mesh root, the snapshot, the
    kept member list, the
    grant set, the kept grant set and `ssh\host-pins` are judged on the handle
    they are read through. The six mesh and ssh files' containing directory
    takes the file rule too (the kept list's and the kept set's is always the
    state directory's `mesh` folder),
    and for an absent one so does its first existing ancestor; `config.toml`'s
    and the join file's directory is the state directory, which `Store::open`
    then judges by the
    directory rule.
  - Only NotFound is absent. In the store's check, a file that the first
    look found may be taken as absent afterwards only if it is `-wal` or
    `-shm`, and only when the read and a second look, which follows no link,
    both give Windows' error 2. That check reads by name: a junction in a
    file's place is judged itself, not what it leads to (`future/0309`). A
    refusal at startup refuses startup. At a
    later poll it keeps the last verified set and WARNs once per refused
    file, and a refused grant set appends `grant.set_rejected` (reason
    `custody_refused`); if that append fails, a later poll that still
    refuses the file WARNs and appends it.
  - `http-listen.key`, the key of the host listener (`future/0179`), is judged
    by the file rule on the handle it is read through. A refusal keeps that
    listener shut with a WARN and does not refuse startup; no start replaces the
    file.
  - The relay voucher's cache is checked too, but never refused: a loose file
    is replaced and a WARN says so, because the voucher opens nothing in the
    seat. If it cannot be replaced, it is deleted, and the WARN says that
    instead; proxd goes on using the voucher it has read.
  - Enforced by: `proxenos-ipc` `dir_custody` (the rule, platform-neutral
    tables), `file_acl` (the Windows readers), `proxenos-store`
    `Store::open`, `proxenos-daemon` `entitlement` (the voucher's cache,
    tests `windows_custody`), and their Windows rigs.
- **A mesh snapshot, kept member list, grant set or kept grant set that exists
  but cannot be read refuses startup on every OS** (the Astra round's
  pre-check). Only an
  absent file means "none yet". On Windows a sharing violation at boot is retried,
  boundedly (~1 s), first. At a later poll such a grant set is not
  installed: it WARNs and appends `grant.set_rejected` (reason
  `read_failed`) once per refused file, and again only when the failure or
  the file's version (modification time and length) changes from the last
  reported, re-armed when the file reads or is absent again, except that a
  Windows sharing or lock violation counts only when the file is still held
  at the next poll. A row whose append fails is not counted: a later poll
  that still finds the file unread WARNs and appends it.
- **A start never goes back behind the newest member list the root signed**
  (release-readiness t13/215). The seat reads `snapshot_path` and its own kept
  list. A file the installed root did not sign is ignored with a WARN. Of those
  it signed, only the one with the higher number is offered to the install
  gate; at an equal number, the kept one. If the gate refuses it, no older list
  is used: the seat starts with no members. That number is a floor for the
  whole run: a list below it is refused as a rollback, whatever source it comes
  from. The rule does not hold across a state folder restored as a whole, a
  proxd that ends before an installed list is written, a kept list removed by
  hand or one that the root did not sign, a leave followed by a new join, a
  root switched away and back, or a downgrade to a build before it: the start
  then knows only of the lists that it finds, and these can be older.
- **A start never goes back behind the newest grant set the seat had
  installed.** The seat keeps the newest set it installed, byte for byte, in
  `<state_dir>/mesh/grant-set.kept.bin`, and a start reads it and the
  operator's file at `[grants] set_path`. Of the sets that the pinned root
  signed for this seat (a file's set with a number outside the range the gate
  accepts does not count), only the one with the higher number is offered to
  the install gate; at an equal number the kept one, unless both files hold the
  same bytes; a file that holds the kept set's number with other content is
  then refused at the gate, unless the gate refused the kept set. That number
  is a floor for the whole run, also while no set is in force: a set below it
  is refused as a rollback, whatever source it comes from, and if the gate
  refuses the newest set, no older one comes in. Nothing is judged before a
  member list names the seat, and a start makes no choice while the file at
  that path is there but cannot be read. A kept set of another root (its
  signature verifies under the key it names), or one signed for another seat,
  is ignored with a WARN, and the next install replaces it. A kept set whose
  signature does not verify under the key it names refuses startup and names
  the remedy: unlike a damaged kept member list it is not skipped, since a set
  that is skipped quietly puts a revoked grant back in force. The rule does not
  hold across a state folder restored as a whole, a proxd that ends before an
  installed set is written, a kept file removed by hand, a leave followed by a
  new join, a root switched away and back, or a downgrade to a build before it:
  the start then knows only of the sets that it finds, and these can be older.
  Nor does it hold for a seat to which the root gave a new name, if it starts
  on an older member list that still has the former name: a kept set signed for
  the new name is then ignored as another seat's, and once the newer list
  arrives, an older set for the new name can install. Pinned in the daemon by
  `a_restart_does_not_go_back_behind_the_set_it_had_installed`,
  `the_kept_set_stays_when_the_file_holds_its_number_with_other_content`,
  `a_newer_file_at_a_start_installs_alone_and_is_saved`,
  `the_newest_set_waits_until_a_list_names_the_seat`,
  `a_kept_set_of_another_root_is_ignored_and_replaced`,
  `a_set_for_another_seat_holds_back_nothing`,
  `a_newest_set_that_the_gate_refuses_lets_no_older_one_in`,
  `a_number_the_gate_can_never_accept_is_no_floor_table`,
  `a_start_makes_no_choice_while_the_file_is_there_but_unread_table` and
  `only_an_absent_or_verifying_kept_set_starts_table`, and in the kernel by
  `nothing_below_the_floor_installs_table` and the property test
  `the_gate_never_installs_below_the_floor_and_never_goes_down`.
- **proxd's wait for its blocking jobs after the drain is bounded** by
  `RUNTIME_SHUTDOWN_BOUND`, W52's dial bound of 2.025 s. The bound holds on
  a normal return and on an unwind, and stays under launchd's 5 s grace. A
  stalled blocking job never holds the exit that W14's fail-stop restart
  depends on (Astra A8-04).

---

## Capabilities

See also `docs/architecture/capabilities.md`,
`docs/architecture/amendments/05-capability-framework-as-foundation.md`,
`docs/decisions/0007-sandbox-session-authority-hardening.md`.

- **The capability framework is the architectural keystone.** Per Amendment 05
  (Principle 16), every consequential operation in the daemon must be mediated by
  an unforgeable, attenuable, audit-attributed capability. Adding a new operation
  without a capability check is a structural violation, not a missing feature. New
  PRDs that add consequential operations must specify the capability grant that
  gates them.
- **`CapabilityCheckPass` has no public constructor.** The fields are
  `pub(crate)`. No `pub fn new`, no `From` impl, no `#[derive(Default)]` ever. The
  only constructor lives inside `CapabilityEngineImpl::check`. A `compile_fail`
  doctest on the type catches the most common regression (E0451 when an external
  struct literal is attempted). Reviewers must reject any PR that adds a public
  constructor or a `From` impl — the structural defense is the only guarantee the
  type provides.
- **ONE check site runs with no calling session, and no code path mints
  without one (gortyn/4.4).** `CheckContext.calling_session` is
  `Option<SessionId>`; the ONLY caller that passes `None` is the host agent
  door's capability site (`agent.rs`), checking the OWNER's live User-bound
  pair — `agent_brokering` (28) then `AgentForward` covering exactly the
  configured seat (29) — per REQUEST. Authority is the SET of qualifying
  halves: the next request on an already-open connection refuses once either
  family has no live member. With only one pair, revoking either half suffices;
  a deliberate second pair keeps the door open
  (`a_second_deliberate_pair_keeps_the_door_open`). Owner-capability revocation
  does not sweep host-door connections: each serves its requests serially and
  re-checks EVERY one, so a revoke stops the next request and an idle
  connection re-checks when its next arrives — but the request already
  admitted has no timed cutoff, so it may complete arbitrarily late. The one
  deadline on the path does not bound it: `proxenos-mesh`'s `GAP_TIMEOUT`
  (60 s) is the DIALER's gap timer, reset by any recognized frame including a
  `Progress`, so it detects a silent PEER — never client inactivity and never
  total signing duration. The bound is
  STRUCTURAL, not temporal: at most one admitted request per driven
  connection, and `proxenos_sandbox::agent::AGENT_DRIVEN_LIMIT` (32) of those.
  An ordinary revoke is therefore not an emergency stop; stopping proxd
  cancels these connections. A session-bound
  capability checked with `None` answers `binding_mismatch`; every SESSIONED caller's rows are
  byte-unchanged (`a_user_bound_capability_checked_with_a_session_is_unchanged`);
  the session-less rows carry the owner user and an empty `calling_session`
  (`a_user_bound_capability_checked_with_no_session_passes_attributed_to_its_owner`,
  `the_host_doors_check_rows_name_the_owner_and_no_session`). The pair is
  selected by the store's index-matched `list_live_user_bound` — unrevoked,
  User-bound, kind-filtered BEFORE decode so one undecodable row of another
  kind cannot brick the door
  (`list_live_user_bound_filters_kinds_before_decoding_anything`,
  `list_live_user_bound_excludes_task_and_session_bound_rows`) — and ownership
  is enforced in exactly ONE place, that query's `owner_user` bind; the engine
  stays the judge of coverage. **Issuance needs an issuing session everywhere**:
  the engine requires one and `issued_by_session` is `NOT NULL`, so the daemon
  crate calls none of `issue` / `issue_from_template` / `attenuate`
  (`no_daemon_code_path_mints_a_capability`); the door is ARMED by the owner
  through the ordinary `IssueCapability` door
  (`proxenos-test-client cap arm-agent-forward <seat>`, per HALF, never reusing
  a half that carries an expiry) and disarmed by the ordinary revoke. An
  already-armed refusal lists every qualifying half, not just the selected
  pair (`an_already_armed_refusal_lists_every_qualifying_half`). The
  `ListCapabilities` scope string gains ONE accepted value, `"user:live"` —
  unrevoked and User-bound, expired rows INCLUDED (expiry is a clock read the
  caller can make) — not a proto field, so an older daemon answers the typed
  `bad_request` instead of silently ignoring it; `GRANT_KIND_STRINGS` is
  append-only in lockstep with `grant_kind_str`
  (`the_grant_kind_string_table_is_the_whole_match`).
- **The `Attenuable` partial order is canonical.** Reflexivity and transitivity
  are proptest-verified per grant kind; cross-variant pairs are never comparable.
  Any change to the match arms requires updated property tests AND the
  table-driven unit tests in lockstep. (`attenuate` IS bounded — child `≤` parent —
  and stays so.)
- **`SandboxLifecycle` carries the allowed-isolation-tier bound (byzantion/8.3,
  ADR 0023 D4).** The grant is `SandboxLifecycle { allowed_tiers:
  Vec<IsolationTier>, allow_writable_binds: bool }` — `IsolationTier {
  Container, SeparateKernel }`, a
  self-contained capability-domain enum (the crate cannot see
  `SandboxKindRequest`; the kernel's `tier_of` bridges: `NativeVm` ⇒
  `SeparateKernel`, everything else ⇒ `Container`). Since ADR 0039 nothing that needs
  `Container` runs: a grant that allows only that tier allows nothing that starts. The
  value stays in `IsolationTier::all()` and on the wire, because stored grants hold it,
  and it is never reused. Attenuation is set-subset; the
  EMPTY set is the lattice bottom — it authorizes creating no tier, while
  destroy/signal build the empty *required* transient (tier-agnostic, ⊆ any held
  grant). Create's required grant names exactly the requested tier, so a grant
  attenuated to `{SeparateKernel}` makes the VM floor MANDATORY for its holder;
  under-floor is the standing `grant_exceeded` → `permission_denied` denial (no
  new reason string). **Wire:** the tiered grant is oneof tag **26**
  (`sandbox_lifecycle_tiered`); tag 6 (`UnitGrant sandbox_lifecycle`) is
  RETAINED decode-only — a pre-8.3 blob decodes to the MAXIMAL set (the legacy
  unit grant was unrestricted), distinguished from an explicit-empty (bottom)
  grant by TAG NUMBER, never by overloading empty (an explicit empty stays
  expressible — the delegation-safety property a tag-6 in-place swap would have
  destroyed). An unknown tier value fails decode closed. `IsolationTier::all()`
  and the codec's two tier maps are the three compile-tripwires a future tier
  must extend together (the `all_contains_every_isolation_tier` guard +
  `roundtrip_sandbox_lifecycle_tiered` / `legacy_unit_sandbox_lifecycle_decodes_to_all_tiers`
  pin this; attenuation proptest + table carry the lattice).
- **`SandboxLifecycle` carries the writable-binds axis (byzantion/9.11).**
  `allow_writable_binds: bool` is the grant's second attenuation axis — whether
  the holder may CREATE a sandbox carrying a **writable host bind mount**
  (`Mount::Bind { readonly: false }`, the sandbox→host write window opened by
  ADR 0026). Boolean lattice `true ≥ false`, AND'd with the tier subset (the
  axes are independent; giving one up never buys back the other). The gate
  covers ONLY writable `Bind`s — tmpfs, read-only binds, and socket mounts open
  no host write surface and pass regardless. The create core's required grant
  claims the axis iff the spec actually carries a writable `Bind` (mirroring
  the tier: computed from the request, never caller-asserted); the refusal is
  the standing `grant_exceeded` → `permission_denied` idiom, fired BEFORE the
  backend-availability guard. `recipe_launch` pre-issues the axis from the
  RESOLVED spec (a tmpfs-realized role mount claims nothing); the owner seed
  stays `sandbox_lifecycle_all()` (maximal on both axes; single-seat inert);
  the destroy/signal transient (`sandbox_lifecycle_any()`) is bottom on both.
  **Wire (encoding decision, recorded):** `optional bool allow_writable_binds
  = 2` on the tag-26 `SandboxLifecycleGrant`; the encoder ALWAYS emits it, and
  an ABSENT field decodes to `true` — a pre-9.11 blob was unrestricted on the
  axis, so absent-⇒-maximal keeps forensic decodes of historical
  `capability.issued` blobs (and version-skewed encodes) from under-reporting
  granted authority, mirrors the tag-6 legacy rule, and keeps explicit-`false`
  distinguishable from absent by PRESENCE (never by overloading the proto3
  default — the same delegation-safety property as the tier axis). Pinned by
  `tiered_blob_without_writable_field_decodes_to_allowed` +
  `roundtrip_sandbox_lifecycle_tiered`; the wire-level denial + both admission
  controls live in `sandbox_e2e.rs` (all-lane: the check precedes the backend
  guard).
- **A writable bind over an ssh hook path, or any bind over `~/.ssh`, the
  daemon's state directory or its runtime directory, WARNS, never refuses
  (threat-model N12, gortyn/2.2 P2-12; the third hook gortyn/3.2 S9; the
  fourth gortyn/4.4).** `proxenos-ssh enable` writes two executable hooks
  (`ProxyCommand`, `KnownHostsCommand`) under `~/.ssh`, invoked as the
  operator on every later `ssh`, in a product that ships writable host binds;
  a sandbox holding a writable `Bind` over that directory — or over the
  directory the client binary lives in — could rewrite them. That directory
  also holds the approval helpers (`proxenos-approval` on macOS,
  gortyn/phase-6; `proxenos-factor` on Linux, gortyn/phase-7): the host
  executables a sandbox can have proxd run on demand, as the operator and
  outside every sandbox, by one signing request on a human-in-loop key — so
  the warning names them beside the client binary (the phase-6 security
  review's S1; the gortyn/phase-7 code security review's S15). A read-only
  bind over `~/.ssh` rewrites no hook, but the sandbox can read the private
  keys that it covers, so it has a WARN of its own. The third hook
  is the daemon's state directory: it holds the audit database and the pin
  store and, on Linux, every micro-VM's sockets under `fc/<id>/`. A bind in
  EITHER mode lets a sandbox read the daemon's files, and a writable one lets
  it change them; for the sockets, what was measured is said with the fourth
  hook. The fourth hook is the daemon's RUNTIME directory — the
  directory its IPC socket is actually bound in — where its owner-authority
  listeners live: the IPC socket (which ADR 0007 D1 says a sandbox never
  gets) and, beside it, the HOST AGENT DOOR (`proxenos-<uid>-agent.sock`,
  the ONE derivation `proxenos_ipc::agent_door_socket_path`). The door's only
  gate is uid equality. On Firecracker and AVF a guest was measured (2026-12-26)
  not to reach a host's socket through a shared folder, so there such a bind
  gives a sandbox the folder's files, not the door's
  authority. Configuring the door still refuses a runtime directory lexically
  at or under the state dir, before the store opens (an
  owner-authority listener's reach is never wider than the IPC listener's —
  the operator's 2026-09-20 ruling; the admission was MEASURED through a
  read-only state-dir bind before the move, from a container): this one hook
  names every directory whose bind covers it. The
  hooks are named in the log as `ssh_config_dir`, `client_binary_dir`,
  `state_dir`, `runtime_dir`; the state dir and the runtime dir reach the
  kernel through `Kernel::state_dir` / `Kernel::runtime_dir` (the `ssh_pins`
  `OnceLock` idiom — unset in kernel tests, and the runtime dir on Windows,
  ⇒ that hook is not checked); the runtime dir is set from the listener's
  ACTUAL socket path, never re-derived from the environment, in BOTH
  spellings — as given and, when it differs, canonical — because the rule is
  lexical and the daemon's own string is an alias on a stock Mac
  (`/var/folders/…` is `/private/var/folders/…`). One `canonicalize` at
  startup, never a probe per create. A bind that reaches the directory through
  an alias of its own, `/var/run/user/<uid>` for `/run/user/<uid>`, is detected:
  each bind is tested as given and by its resolved path. An empty or relative
  `XDG_RUNTIME_DIR` sets no hook (the empty path lexically overlaps
  everything). What a runtime-dir bind hands over is more than the door: the
  directory typically also holds the operator's own `ssh-agent` socket and
  the session bus, so the WARN calls it a session-wide grant. A runtime dir
  that IS the state dir (the e2e rigs' shape, with the host door unset)
  names both hooks and still
  warns once — the count is per bind. The create core
  (`create_sandbox_in_process`, shared by the wire door and `recipe_launch`)
  emits ONE `WARN` per writable ssh-hook bind or state- or
  runtime-directory bind in either mode, and one more per read-only bind over
  `~/.ssh`, AFTER the capability gates (an unauthorized caller leaves no
  log line). Advisory by decision: the bind is an explicit operator grant;
  `allow_writable_binds` authorizes filesystem writes and remains unchanged.
  The PRD's mitigation is visibility. The overlap rule is
  LEXICAL and component-wise (`~/.sshx` is not `~/.ssh`). For the ssh-hook
  and state-dir hooks it is TWO-WAY (either path a prefix of the other): a
  bind below `~/.ssh` or below the state dir DOES reach what those hooks
  protect. **For the runtime-dir hook it is ONE-WAY** (the gortyn/4.6
  review's F-35; the operator approved this invariant change 2026-09-23). A
  bind warns iff its host path is the runtime directory itself, an ANCESTOR
  of it, or EXACTLY one of the runtime-dir LISTENER sockets: the IPC socket
  and the host agent door. The hook never refuses. Those are
  drawn from ONE shared list of
  runtime-dir listeners that the daemon's bind sites also use, and a guard
  fails if the daemon binds a runtime-dir socket missing from it, so a new
  listener cannot silently escape the hook. A bind BELOW the runtime
  directory does not warn: it cannot reach a sibling socket, and it is
  routine (`$TMPDIR/proj` on macOS), so warning on it trained operators past
  the real line. The kernel names the sockets from the IPC socket's file
  name (`Kernel::ipc_socket_name`, set by the daemon beside
  `Kernel::runtime_dir` from the same listener path; the door from it by
  `proxenos_ipc::agent_door_socket_path`). With the name unset, as in
  kernel-level rigs, only the directory and its ancestors match. Both directions share
  one normalization: `.` and `..` are collapsed before the component-prefix test. On a
  bind's path as given that can REPORT an overlap that does not exist: `/var/run/../x`
  collapses to `/var/x`, and is `/x` where `/var/run` leads to `/run`. The resolved
  path, in which no link is left, is tested as well, so a bind that reaches a hook
  through a link is not missed. Two cases are: a bind that names the place behind a hook
  whose own path holds a link (a home behind `/home` for `/var/home`, a `~/.ssh` that is
  a link; not the runtime directory, which is tested in both spellings), and an alias
  that is no link. Advisory-only is what makes that
  acceptable: the cost is a spurious or a missing log line, never an
  admission decision. "The client binary's directory" is APPROXIMATED
  as the daemon's own `current_exe()` parent (the bundle places
  `proxenos-ssh` beside `proxd`); a client installed elsewhere is not
  detected. Read-only binds that reach none of `~/.ssh`, the state directory and
  the runtime directory, tmpfs and platform
  socket directives are skipped by this warning; the separate brokered
  `.ssh` warning still applies. Pinned by `ssh_hook_overlaps_table`,
  `a_bind_warns_by_either_of_its_spellings_once`,
  `warn_on_ssh_hook_binds_counts_writable_hooks_and_all_state_binds` and
  `read_only_state_binds_emit_a_socket_warning_without_agent_brokering`.
- **A scalar whose ZERO is a meaningful value carries explicit presence.**
  proto3 cannot distinguish an unset scalar from its default, so any field
  where the default is itself a legal, distinct answer is declared `optional`
  (a synthetic oneof; `Option<T>` in prost) rather than overloading the
  default. The tier-axis bullet above is the delegation-safety instance; the
  general rule was extracted when `QueryAuditLogRequest.since_sequence` /
  `QueryPeerAuditLogRequest.since_sequence` were found overloading it — GENESIS
  IS sequence 0, so `since_sequence = 0` had to mean both "no lower bound" and
  "after genesis", and paging from the first page re-served genesis forever.
  Both are now `optional uint64` at the same tag: adding `optional` to an
  existing proto3 scalar is wire-compatible in both directions (the field
  number and varint encoding are unchanged), so no tag moved and no reserved
  slot was consumed. Recorded as errata on the phase-1 spec block, which is a
  closed-phase doc and is never edited in place; see `future/0081`.
- **`CapabilityGrant` proto encoding is stable from Phase 2.** Tag numbers in
  `oneof variant` (in `proto/capabilities.proto`) are append-only forever; later
  phases extend the enum and add variants but never renumber. Same rule for the
  wire-side `oneof body` slots in `proto/ipc.proto`: Phase 2 RPCs occupy tags
  20–24 permanently; Phase 3 credential RPCs occupy 30–36; **Phase 4.8
  sandbox-management RPCs occupy 40–45** (`SandboxCreate`=40, `Destroy`=41,
  `Signal`=42, `List`=43, `Get`=44, `Exec`=45); **tags 46–49 are RESERVED →
  `future/0017`** (the WASM component host; sketched RPC names
  `WasmModuleLoad`/`Unload`/`List`, `WasmInvoke` may evolve under the component
  model) and must not be reused for anything else; **`v1.0/phase-3` network-policy management RPCs occupy
  60–61** (`GetNetworkPolicyForRecipe`=60, `ListRecentNetworkEvents`=61);
  **`v1.0/phase-1` pool-registry RPCs occupy 70–79**; **`v1.0/phase-4` recipe RPCs
  occupy 80–84** (`RegisterRecipe`=80, `RemoveRecipe`=81, `ListRecipes`=82,
  `GetRecipe`=83, `LaunchRecipe`=84); **`v1.0/phase-6` routing RPCs occupy
  85–90** (`RouteDryRun`=85, `CalibratePool`=86, alias CRUD `SetRouteAlias`=87 /
  `RemoveRouteAlias`=88 / `ListRouteAliases`=89 / `GetRouteAlias`=90 — all
  `PoolManage`-gated, no new grant; see the routing section); **`v1.0/phase-8` PTY attach occupies 91**
  (`SandboxAttach`=91 — the one mode-switching RPC besides tag 50; see the
  sandboxing section); **`v1.0/phase-8` async jobs occupy 92–95**
  (`SubmitLaunchRecipe`=92, `SubmitCalibratePool`=93, `JobStatus`=94,
  `JobList`=95); **the `byzantion/3.2` mesh-ingress RPC occupies 96**
  (`QueryPeerAuditLog`=96 — the outbound cross-node audit read,
  `SystemMetadata`-gated like its local twin at tag 13; the envelope mint is
  daemon-internal, never a wire surface); **the `byzantion/4.2` fleet-view
  read occupies 97** (`QueryFleetView`=97 — the LOCAL read of the RAM-only
  fleet view, `PoolManage`-gated like the local pool read; a local read, not
  a peer dial — the peer pull is daemon-internal, never a wire surface); **the
  `byzantion/6.1` mesh-status read occupies 98** (`QueryMeshStatus`=98 — the
  tag-97 twin, `PoolManage`-gated; full text in the mesh section); **the
  `gortyn/1.1` installed-grants read occupies 99**
  (`QueryInstalledGrants`=99 — the seat's own factor-grant plane,
  `SystemMetadata`-gated like its nearest twin `QueryAudit` at tag 13; a
  LOCAL read, deliberately absent from the stoa vocabulary, and behind a
  single `require_grant_read` wrapper so the recorded `GrantObserve` split
  is a one-function edit; full text in the grant-plane section); **the
  `gortyn/2.2` fleet-SSH door occupies 102–103** (`SshDial`=102 — the SECOND
  mode-switching RPC, the tag-91 contract verbatim: every refusal answers in
  RPC mode before any switch; `SshKnownHosts`=103 — the `KnownHostsCommand`
  read of the pin store, `SystemMetadata`-gated like the local audit read, a
  LOCAL read absent from the stoa vocabulary; full text in the mesh section);
  **release-readiness T13's in-place recipe update occupies 104**
  (`UpdateRecipe`=104 — `RecipeManage`-gated like 80–84, a compare-and-swap on
  the content hash the caller loaded, appending `recipe.updated`; full text in
  the recipe section).
  The network-policy work also added the `NetworkPolicyGrant` `CapabilityGrant` variant at
  `network_policy = 22` in the `oneof variant` (append-only, per the rule above);
  `v1.0/phase-1` added the `pool_manage = 23` unit-grant variant, `v1.0/phase-4`
  the `recipe_manage = 24` unit-grant variant, and `byzantion/4.3` the
  `mesh_inference = 25` variant (`MeshInference { model_patterns }` — the fleet
  inference data plane's envelope wrap; `SandboxExec`-shaped pattern-subset
  attenuation; never template-seeded — the owner set stays 8), and
  `gortyn/2.2` the `ssh_dial = 27` variant (`SshDial { target_device_uuids }`
  — the fleet-SSH dial door's engine-plane grant; EXACT uuid-set subset
  attenuation, the `CredentialUse` shape — a device uuid is an identity,
  never a pattern, so `"*"` is a literal admitting nothing; the decoder
  canonicalizes every target to lowercase-hyphenated and refuses a non-uuid,
  so a client-minted grant compares equal to the door's canonical target;
  never template-seeded — minted two ways, each leaving a `capability.issued`
  row whose label names the door (the target set is the grant's): the host
  door (`proxenos-ssh` mints a single-target instance per dial through the
  session's `CapabilityIssue`, the app-attach pattern, label `proxenos-ssh
  dial`), or `recipe_launch` pre-issues ONE session-bound instance over
  exactly the recipe's declared `<uuid>.mesh` seats (gortyn/5.1 P5-1b, label
  `recipe_launch.<recipe>.ssh_dial`), re-checked per CONNECT by the egress
  `.mesh` branch with `calling_sandbox` set (gortyn/5.3 P5-2b) — and the
  owner set stays 8; pinned by `ssh_dial_encodes_at_oneof_tag_27` for the
  tag, `ssh_dial_subset_is_at_most` + `ssh_dial_narrows_on_target_set` for the
  lattice, `ssh_dial_is_never_template_seeded` for the seed,
  `a_seat_declaring_recipe_preissues_exactly_one_ssh_dial_for_its_seats` for
  the issuance), and
  `gortyn/3.2` the `agent_brokering = 28` variant — the sandbox SSH-agent
  door's PRESENCE grant (the signature scope belongs to the factor-signed
  `ssh-signing` grant, never to this variant): pre-issued by `recipe_launch`
  iff the recipe declares `agent_brokering` — with EXACTLY the recipe's
  approval rung (field 27; `deny` when it says nothing) since gortyn/phase-6,
  pinned by `a_launch_preissues_exactly_the_recipes_approval_rung` —
  re-checked at every REQUEST
  (inside the drain loop, before any upstream contact, independent of posture
  — a once-per-accept check is the regression the G1 rig's held-connection
  assertion and `revoked_presence_capability_refuses_existing_sockets_before_upstream`
  catch) — so a revocation reaches the sandbox's NEXT request, not an ask
  already past its check: that ask can still spend one use and raise one sheet
  within one approval timeout counted from ENQUEUE (at most 90 s). The awaits
  before enqueue (enrollment, classification) have no established bound, and
  the backoff delays later asks without bounding them to one; destroying the
  sandbox signals withdrawal, and an uncancellable spend still finishes and
  records its result (gortyn/phase-6's S7 as corrected by SC-Q03, a recorded
  residual; O2 forbids a second engine check) — never template-seeded (the
  owner set stays 8). Since gortyn/phase-6
  it is `AgentBrokering { approval }`, in ITS OWN wire message
  `AgentBrokeringGrant` (was the shared `UnitGrant`) at the SAME tag, carrying
  the approval axis `AgentApproval` (`deny | prompt`, `deny < prompt`, whether
  the sandbox may ask its seat's human for a signature only an allowance
  covers). In place, unlike tag 6's move to 26: the legacy unit meant the
  lattice BOTTOM, exactly `deny`, the new message's proto zero — so an old
  blob decodes to `deny`, a `deny` encodes byte-identical to the old blob,
  an old decoder reads `prompt` as presence-only, and a rung this build does
  not know fails decode closed. Every presence check (the door, raw create,
  the host door's arming) requires `agent_brokering_presence()`, the bottom,
  which either held rung satisfies; the one check's pass reports the HELD
  rung it judged (`CapabilityCheckPass::agent_approval`, O2), so no probe
  and no second read. `grant_kind_str` stays `agent_brokering`. Pinned by
  `agent_presence_uses_tag_28_and_cannot_replace_other_grants` for the tag,
  `the_tag_28_axis_is_in_place_and_every_old_reading_narrows` for the in-place
  decode, the twins `the_agent_approval_axis_orders_deny_below_prompt` +
  `agent_approval_axis_is_a_total_order_with_deny_at_the_bottom` for the order,
  `one_presence_check_reports_the_held_approval_rung_without_a_probe` and
  `a_deny_grant_neither_satisfies_nor_attenuates_to_prompt` at the engine,
  `opted_in_launch_preissues_the_presence_capability_and_records_recipe_provenance`
  for the issuance,
  `agent_create_requires_its_capability_and_cannot_assert_recipe_provenance`
  and `a_raw_create_preserves_the_supplied_approval_rung` for the raw create,
  and `revoked_presence_capability_refuses_existing_sockets_before_upstream`
  for the per-request check, and
  `gortyn/4.3` the `agent_forward = 29` variant (`AgentForward
  { target_device_uuids }` — the mesh agent-forwarding DIALING seat's
  engine-plane grant; `SshDial`'s EXACT uuid-set subset attenuation under its
  OWN discriminant, because dialing a seat and using that seat's agent are
  different operations an organization ceiling must be able to separate, and
  because narrowing tag 28's meaning after ship would break every recipe that
  forwarded under it; it scopes WHICH SEAT may be forwarded to and never which
  keys — every key the target seat covers for this seat is reachable under it,
  and the signature verdict stays the target seat's alone; the decoder
  canonicalizes each target and refuses a non-uuid under its OWN static reason,
  tag 27's string byte-unchanged; the empty set is the lattice bottom, which is
  why every check's REQUIRED value is exactly `{the one target}` — an empty
  requested set would pass against any held forward capability; never
  template-seeded — `recipe_launch` pre-issues a single-target instance from the
  recipe's declared target, a raw `SandboxCreate` names one its caller already
  holds (value-checked against the spec's own target, never an empty set), or
  an owner issues one User-bound to arm the config-declared host door, and the
  owner set stays 8; pinned by
  `agent_forward_encodes_at_oneof_tag_29` for the tag,
  `agent_forward_subset_is_at_most` + `agent_forward_narrows_on_target_set` for
  the lattice, `cross_variant_pairs_are_never_comparable` for incomparability
  with tag 27 on an IDENTICAL uuid set,
  `agent_forward_is_never_template_seeded` for the seed,
  `a_forwarding_recipe_preissues_exactly_the_presence_and_one_target_forward_capability`
  for the issuance, and
  `agent_forward_create_checks_the_tag_29_capability_against_its_own_target`
  for the raw create, where a capability minted for K1 behind a spec naming K2
  refuses), and `future/0102` the `keryx = 30` unit variant (`Keryx`: it opens
  `proxenos/keryx/1`, the protocol over which seats hand each other the member
  list and the grant set, and nothing else; a kind of its own because the
  envelope that carries it is valid from 24 hours before to 24 hours after the
  clock of the seat that made it, so it must be worth nothing at every other door
  that takes an envelope; proxd mints it for itself, and no local door asks for
  it; never template-seeded, so the owner set stays 8; pinned by
  `keryx_encodes_at_oneof_tag_30` for the tag,
  `keryx_covers_only_itself_and_only_itself_covers_it` for the lattice,
  `clause_5_keryx_opens_no_stoa_op` for the stoa door and
  `keryx_is_never_template_seeded` for the seed). The `ExecCommandProto` /
  `ExecutionReportProto` tags in `proto/sandbox.proto` are likewise append-only.
  Message-field tags are append-only as well (e.g.
  `SandboxCreateRequest.network_policy_capability_id = 4`,
  v1.0/3.7; gortyn/3.2's `MountProto.agent_socket = 5` — the
  `AgentSocketMountProto { capability_id }` directive, mount tags 1–4 frozen —
  release-readiness harness image's `MountProto.harness_image = 6`
  (`HarnessImageMountProto { image, guest }`: persisted spec only; the raw create
  door refuses it, so only `recipe_launch` produces one) —
  `SandboxSpecProto.recipe_content_hash = 11`, `SandboxSpecProto.recipe_id = 12`
  (release-readiness T13) — launch-established provenance like field 11: only
  `recipe_launch` sets it, and the raw create door clears both before the shared core;
  the approval sheet looks a sandbox's recipe up by it — `RecipeProto.agent_brokering = 25`
  after `reserved 15 to 24`, `SandboxCreatedPayload.recipe_content_hash = 9`,
  `RecipeLaunchedPayload.recipe_content_hash = 8`, release-readiness T13's
  `RecipeRegisteredPayload.recipe_content_hash = 4` / `kind_requested = 5`,
  `RecipeLaunchedPayload.kind_requested = 9` and `RecipeRemovedPayload.recipe_content_hash = 3`,
  and the metadata READ
  `SandboxSummary.recipe_content_hash = 13` — a read-time projection of the
  spec BLOB's field 11 on List and Get, never a column, empty for raw
  creates; pinned by `sandbox_summary_carries_the_recipe_hash_on_get_and_list`
  at the wire and `recipe_hash_is_projected_from_the_spec_payload` at the
  store; gortyn/4.3's `RecipeProto.agent_forward_target = 26` — requires
  `agent_brokering`, a CANONICAL device uuid the recipe layer REFUSES rather
  than rewrites, because `content_hash` is taken over the encoded descriptor
  and a rewrite would move the hash of a recipe nobody edited; `""` = absent,
  so every pre-4.3 descriptor BLOB decodes to the local upstream with its hash
  byte-equal, pinned by
  `a_descriptor_without_field_26_decodes_absent_and_hashes_unchanged` —
  gortyn/phase-6's `RecipeProto.agent_approval = 27` (the capability wire
  enum `AgentApprovalProto`, reused so the declared rung is the issued one;
  `deny` the zero, encoded ABSENT, so every pre-phase-6 descriptor decodes to
  `deny` with its hash byte-equal, pinned by
  `a_descriptor_without_field_27_decodes_deny_and_hashes_unchanged`; `prompt`
  requires `agent_brokering` and is refused beside `agent_forward_target`; an
  unknown rung is refused on decode) — and
  `AgentSocketMountProto.forward_target_device_uuid = 2` /
  `forward_capability_id = 3`, present together or the create refuses
  (`bad_request` at the kernel door, `unavailable` at the backend floor),
  pinned by `agent_socket_mount_round_trips_its_forwarding_fields` and
  `the_forward_pair_is_together_or_unresolved_in_both_orders`).
- **Async jobs add no authority and no audit kinds (v1.0/8.2).** The submit
  forms (tags 92–93) wrap the sync request messages verbatim and run the
  IDENTICAL connection-free internals — `launch_recipe_operation` /
  `calibrate_pool_operation`, capability gates included, executed in the
  spawned task — so authority and the audit trail cannot differ between the
  two doors; a refused capability surfaces as a `failed` job carrying the
  same wire pair the sync door answers (the pure `*_wire_code` mapping tables
  are shared by construction — extend those, never a door-local mapping). Job
  failures use ONLY the eight append-only wire codes. The `JobProto.kind`
  (`recipe_launch` | `pool_calibrate`) and `.state`
  (`running` | `completed` | `failed`) discriminant sets are append-only; a
  completed job's `result_payload` is the kind's SYNC response message,
  prost-encoded (one codec, both doors). Jobs are in-memory and
  session-scoped: another session's job id reads `not_found` (opacity), the
  per-session ring caps at 256 (finished evicted oldest-first; running never
  evicted — a full-of-running ring refuses the submit), entries drop at
  session close (a running launch is signalled like the sync door's exec stop
  and runs its create to its end; the engine seals the session before its
  revoke, so no grant is minted for, or by, a closed session after the
  cascade's snapshot), and nothing survives daemon restart — recorded
  limitations (design-notes decision 4 / `future/0018`).
- **A closed session mints no capability** (`owed/release-readiness/t13/11`):
  `revoke_session_capabilities` seals the session before its snapshot, and
  every capability mint path refuses a sealed session under the same lock (a
  credential handle minted from an earlier pass stays unusable;
  owed/release-readiness/t13/19).
- **`grant_kind_str` and `binding_kind_str` discriminants are append-only** — they
  appear in row data (`capabilities.grant_kind`,
  `capability_templates.binding_kind`) and in audit payload BLOBs that consumers
  may pattern-match.
- **`path_kind_str` and `backend_kind_str` are append-only, and each is the ONE
  mapping for its enum** — `path_kind_str` spells the `path_report` vocabulary
  carried by the `ssh.stream_closed` payload and the mesh path-report line;
  `backend_kind_str` spells `PoolBackendProto.backend_kind` and the inference
  endpoint's `provider` field. Neither enum may be rendered into a log line,
  a wire field or a document by `Debug` (`{:?}`) — a second spelling of the
  same value is the drift these functions exist to prevent, and both were
  `pub`-ified for exactly that reason. The log-line half is enforced by
  `discriminant_enums_never_reach_a_log_line_through_debug`, which scans every
  crate's `src/`; the wire and document halves rest on review.
- **Capability templates are append-only across daemon versions.** The seeder
  (`CapabilityEngineImpl::seed_default_templates`) inserts only when no row matches
  `(role_id, grant_kind, binding_kind, encoded grant_payload)`; it never updates or
  deletes. A future daemon writing into the same database leaves older rows alone,
  and an older daemon leaves newer rows alone. The owner-role set grew to **8**
  templates by v1.0/phase-4 (`SandboxLifecycle`, session-bound, at 4.8 /
  `introduced_in_version` 0.0.3; then `PoolManage`, session-bound, seeded at v1.0/1.4 /
  `introduced_in_version` 0.1.0 — v1.0/phase-1's close version per CLAUDE.md; then
  `RecipeManage`, session-bound, seeded at v1.0/4.1 / `introduced_in_version` 0.4.0 —
  v1.0/phase-4's close version, same convention); 7 are
  session-bound, so a fresh owner session's
  `capabilities_issued` is **7**. `SandboxExec` is deliberately NOT seeded — like
  `CredentialUse`, it is
  minted per-resource via `IssueCapability`.
- **`CapabilityIssue` issuance is intentionally UNBOUNDED in v1 (ADR 0007 D2); it
  is an owner-admin primitive.** The IPC `IssueCapability` RPC (and
  `CapabilityEngineImpl::issue`) mints a fresh ROOT capability carrying any grant,
  with NO check that the issuer holds subsuming authority — by design, because that
  is how *scoped, per-resource* capabilities the issuer does not hold are created
  (the credential broker mints a `CredentialUse` per handle; 4.8 mints a
  `SandboxExec` per sandbox). Do NOT add a delegation bound to the wire RPC in v1:
  it breaks those flows (a strict "issue only ⊑ what you hold" check was implemented
  and reverted — the owner holds `CredentialManage`/`SandboxLifecycle`, not
  `CredentialUse`/`SandboxExec`). v1 safety rests on `CapabilityIssue` being seeded
  owner-only and on the per-sandbox control-channel-only listener (D1) preventing
  sandboxes from opening a session, so the only holder is the host owner = trust
  root. Bounding issue-authority for v2/v3 non-root principals (fleet peers,
  sub-agents) is deferred to `docs/future/0006-issuance-authority-bounding.md`.
- **The `capability.*` audit kinds and their reason strings are append-only.**
  Phase 2 added five kinds (`capability.issued`, `capability.attenuated`,
  `capability.revoked`, `capability.checked`, `capability.denied`) bringing the
  registered total to nine; the `reason` strings used in `capability.denied`
  payloads (`not_found`, `revoked`, `expired`, `binding_mismatch`,
  `grant_exceeded`, `not_held`) are also append-only.
- **No daemon code path assumes a specific harness is the caller.** Per
  `docs/architecture/amendments/04-platform-for-harnesses.md` (Principle 17,
  extended by Amendment 06), the daemon serves any caller that speaks the
  OpenAI-compatible protocol correctly. Harness-specific behavior — if any is ever
  needed — lives in optional adapter shims, not in the request-handling path. The
  recipe data model (v1.0/phase-4) captures per-harness configuration
  declaratively; runtime dispatch stays harness-neutral. `match recipe_id { ... }`
  in the routing engine, the credential broker, or the audit attribution code is a
  structural violation, not a special case. The Tier-3 dispatch-module split
  (`docs/future/0023` Part B, v1.0/8r — done) preserved this: the per-subsystem
  extraction (`crates/proxenos-kernel/src/dispatch/`) introduced no caller-type or
  recipe-id branching into the attribution path — it is pure code motion behind the
  `run_dispatch` registry.
- **The seat boundary is the mesh ingress, not the host listener** (v1.0/8r,
  Finding A). Per-principal authentication for shared / multi-seat deployments
  lives at the (v2) mesh ingress — a verified `Requestor::FleetPeer` carried by
  the signed envelope of `docs/future/0022` — NEVER at the host inference
  listener. The host listener's one key (`future/0179`) names no caller,
  *because no listener-local primitive can*: a token/secret on a loopback socket
  proves only "a process that could read it" = the local operator, never a
  specific seat, so per-seat attribution is structurally impossible at that
  layer. The host listener must therefore never gain a second key, a key that
  names a caller, or seat / RBAC logic; multi-seat infrastructure disables it in
  favour of mesh / UDS channels. This forecloses
  the IMDSv1 trap (a single-tenant-adequate local endpoint inherited into a
  seat-serving role it cannot attribute) and the recurring "just give each
  caller its own token" suggestion. See the host-listener invariant (Inference
  endpoint) and `docs/future/0021`.

---

## Credentials

See also `docs/architecture/credentials.md`,
`docs/foundation/phase-3-summary.md`.

- **`Secret` has no `Display`, `Serialize`, `PartialEq`, or public field access.**
  Four independent `compile_fail` doctests in `proxenos-credentials/src/secret.rs`
  enforce this at compile time. The inner `Zeroizing<Vec<u8>>` is private; `Debug`
  redacts as `Secret(<redacted, N bytes>)`. Reviewers must reject any PR that adds
  a leaking trait impl or makes the field public.
- **Inbound IPC `bytes` fields carrying secret material are zeroized at the
  dispatch boundary.** The prost-generated `Vec<u8>` type has no allocator hook;
  `EnrollCredentialRequest.secret` and `RotateCredentialRequest.new_secret` are
  *moved* via `std::mem::take` into `Zeroizing<Vec<u8>>` immediately after decode in
  `proxenos-kernel/src/dispatch.rs`. Reversing this discipline silently leaves
  secret bytes in process memory for as long as the prost buffer survives.
- **Backend-first ordering for `enroll`/`rotate`.** The backend write happens
  before the metadata insert/update. If metadata fails after a successful backend
  write, the broker attempts a compensating backend delete; if that also fails,
  startup reconciliation cleans up the orphan. Reversing this order creates a
  window where metadata says a credential exists but the backend has no entry —
  exactly the orphan that reconciliation has to clean up.
- **`IssueHandleRequest.ttl_seconds` is range-checked at the dispatch door, and
  the broker's expiry arithmetic is CHECKED** (repo-correctness hardening, R9).
  The wire field is a `uint64` with no bound of its own, while every sibling
  field on that request has a `bad_request` arm. Unbounded it reached
  `OffsetDateTime + Duration`, which is `checked_add(..).expect(..)` — a panic in
  the dispatch connection task, which also skips the session cleanup — and
  `ttl.as_secs() as i64` wraps negative at 2^63, minting a handle that is
  already expired rather than refusing it. The door refuses past
  `MAX_HANDLE_TTL_SECONDS` (ten years); the broker independently refuses an
  out-of-range or past `expires_at` as `InvalidInput`, so it is total for any
  caller. Not reachable unprivileged — the `check_supplied_capability` gate runs
  first — but a panicking dispatch handler is never an acceptable answer to
  wire input.
- **`use_handle` re-validates `authorizing_capability` on every call.** Catches
  post-issuance revocation/expiry/attenuation of the underlying `CredentialUse`
  capability. The validation order (load handle → binding check → operation check →
  engine.check on the cap → atomic increment → backend get) is load-bearing.
- **The backend reference is OPAQUE to the broker, so the account derivation is
  the backend's and is IDEMPOTENT** (repo-correctness hardening, M2b).
  `Broker::enroll` persists `put`'s RETURN value as `backend_ref.reference`, so
  every later call — `rotate`, `get`, `delete`, the reconcile probe — hands the
  backend a string it already formatted. `KeyringBackend::account_for` therefore
  returns its input unchanged when it already carries the `cred-` prefix, and
  ALL FOUR call sites go through it. Applying the prefix a second time makes
  `rotate` write to `cred-cred-<uuid>` — a fresh keychain item — while `get` and
  `delete` keep resolving the original account with the OLD bytes, and `rotate`
  still returns `Ok` and audits `credential.rotated`. The orphan is invisible to
  reconciliation, which probes `get(&backend_ref.reference)` and never
  enumerates accounts. The rule must NOT be re-implemented broker-side: the
  broker knowing the prefix is what makes the reference non-opaque.
  `MemoryBackend::put` is identity, which is why the whole default suite is
  green either way — the pure guard is
  `keyring.rs::account_for_is_idempotent_so_a_rotate_reuses_the_enrolled_account`,
  deliberately NOT keyring-gated.
- **Service-name segregation.** Production code uses keyring service name
  `"proxenos"`. The `#[ignore]`-gated test suite uses `"proxenos-test"`.
  `proxenos-doctor clean-test` operates only on `"proxenos-test"`. Both constants
  live in `proxenos-credentials/src/backend/keyring.rs` as `PRODUCTION_SERVICE` and
  `TEST_SERVICE`.
- **The `credential.*` / `handle.*` audit kinds and their reason strings are
  append-only.** Phase 3 added seven kinds (`credential.{enrolled,rotated,revoked}`
  and `handle.{issued,revoked,used,use_denied}`) bringing the registered total to
  sixteen; the `reason` strings used in `handle.use_denied` payloads (`not_found`,
  `expired`, `revoked`, `binding_mismatch`, `operation_not_permitted`,
  `use_limit_exceeded`, `authorizing_capability_invalid`, `credential_revoked`,
  `credential_not_found`, `internal`) are also append-only. v1.0/5.2 added
  `credential.resolved` (the daemon-internal `Broker::resolve_for_daemon` egress
  record); its `consumer` discriminant set
  (`proxenos_audit::CREDENTIAL_RESOLVE_CONSUMERS`, starts `backend_probe`; v1.0/6.4
  appended `pool_calibrate` for the operator-triggered bench) is
  append-only on the same terms, tripwired by
  `credential_resolve_consumer_strings_round_trip`. `credential.resolved` is
  emitted **per store egress** (a resolver cache miss), deliberately not per
  probe pass or per cache hit — the chain records plaintext leaving the store
  without a probe-interval drumbeat; the resolver re-validates metadata on every
  call (hits included) so a cached secret never outlives revocation.
- **`Broker::resolve_for_daemon` is daemon-internal only** (v1.0/5.2). It is the
  one secret-read path with no session, handle, or capability pass: the
  capability check happens at *bind* time (attaching a credential to its
  consumer is itself capability-gated and audited — `BackendConfig.credential`
  rides the `PoolManage`-gated register RPC), and every plaintext egress is
  audited as `credential.resolved`. The method must never be reachable from IPC
  dispatch **as a caller-chosen-credential oracle** — exposing *that* over the
  wire would turn the bind-time authority model into an unauthenticated secret
  oracle. The one permitted dispatch-reachable resolution is **`calibrate_pool`**
  (v1.0/6.4, the bench trigger): it is `PoolManage`-gated, the caller names a
  `pool_id` (never a credential id), so the only resolvable secret is the one an
  operator already bound to that backend at register time, and the plaintext
  flows only into the adapter's `trigger_bench` call and is never returned to the
  caller. The bind-time authority model therefore holds and no oracle arises —
  the carve-out is a narrowing of *where* the method may be reached, not of *what
  authority* gates it. (A keyed local oMLX is a real configuration; a hardwired
  no-credential calibrate would 401 against its admin bench surface, with nothing
  pointing at why.) v1 is single-owner; multi-user ownership semantics are a
  recorded v2 design question (phase-5 design-notes decision 2).
- **The broker never stores a subscription OAuth token** (v1.0/5.2, phase-5
  design-notes decision 2). `enroll` AND `rotate` hard-refuse secrets whose
  bytes (after leading-ASCII-whitespace trim) start with `sk-ant-oat`, with an
  error naming the mount-based `claude-code-subscription` runbook pattern —
  rotate is included because an enroll-only check would let a rotate smuggle a
  token in under an existing id. Real Anthropic API keys (`sk-ant-api*`) share
  the `sk-ant-` prefix and MUST pass (`enroll_accepts_anthropic_api_keys` pins
  it). The check is a narrow, documented prefix refusal; the policy basis
  (Anthropic consumer-terms clarification 2026-02-19, enforcement 2026-01-09 /
  2026-04-04) is recorded in the design notes — remove or extend only with that
  basis re-verified. **Subscription auth is interactive-recipe-only — NEVER
  strategos/automation-driven** (v1.0/5.5, normative): the compliant pattern is
  the `claude-code-subscription` config-dir MOUNT (the harness manages its own
  OAuth state; Proxenos never reads the token, and CONNECT passthrough means
  the egress proxy never sees it either — no `credential_handles`); a flat-rate
  subscription token driving automated agent loops is precisely the arbitrage
  pattern the upstream enforcement targets, so automation uses brokered API
  keys (`claude-code-api`) or local inference. Runbook:
  `docs/architecture/harness-recipes.md`.
- **Credential bytes do not flow through the guest's kernel cmdline.**
  v1-prelim-housekeeping H.3 closed the previously documented `oci_spec` env
  zeroization gap by deferring credential resolution out of `create()` and onto a
  post-handshake `CredentialEnv` control-channel frame (see
  `docs/future/0001-oci-spec-env-zeroization.md` for the option trade-off). The
  create-time discipline: backends iterate `spec.env` once, dispatch each entry by
  variant — `Literal` entries flow into the guest's kernel
  cmdline as namespaced `proxenos.env.<i>=NAME=value` tokens that the entrypoint's
  `apply_env_from_cmdline` applies at boot (raw `NAME=value` cmdline
  entries are consumed by the initramfs and never reach PID 1's environment —
  found at v1.0/4.7), `Credential` entries are stashed in a per-sandbox
  `pending_credentials` map keyed by `SandboxId`. The broker is NOT called from
  `create()`. After the entrypoint completes its handshake, the backend pops the
  pending entry, resolves each via `Broker::use_handle_from_sandbox`, packs the
  resolved bytes into a `CredentialEnv` frame, and ships it through the
  LiveControlChannel. The control-channel owner task
  (`backend/control_channel.rs::owner_task`, its writer's `send_then_scrub`) calls
  `String::zeroize()` on each entry's `value` field IMMEDIATELY after the
  connection's send returns successfully, overwriting the heap-resident bytes via
  volatile writes the optimizer cannot elide. After a successful send, the only
  remaining non-Zeroizing window on the daemon side is the short-lived `BytesMut` ->
  `Bytes` chain inside tokio's `Framed::send`; it is documented in
  `docs/future/0001-oci-spec-env-zeroization.md` and is fundamentally narrower than
  the previous OCI / config.json window (microseconds inside a write buffer vs.
  seconds on tmpfs + libcontainer-internal `Vec<String>` copies). A frame dropped
  unsent (a failed send, the writer dropped mid-send when its reader ends first,
  or a frame still queued when the owner ends) is not zeroized (owed
  release-readiness/t13/154). The create-time
  invariant — that an `EnvValue::Credential` never reaches the kernel cmdline — is
  pinned for every VM shape by
  `a_credential_waits_for_the_handshake_and_is_on_no_command_line`, and at the
  Firecracker create by `create_neither_resolves_a_credential_nor_shows_it_to_the_vmm`.
- **The `CredentialEnv` frame is enqueued before the control channel is exposed to
  `exec_in` — every backend.** `accept_control_handshake` resolves the pending
  credentials and pushes the `CredentialEnv` frame onto the control channel's
  outgoing queue BEFORE inserting the channel into `live_control_channels` (the map
  `exec_in` reads), so an `ExecRequest` can never be dispatched ahead of the
  credential frame and an exec never runs with an injected env var unset.
  Deliver-then-expose is one shared function (`control_host.rs`,
  `accept_control_handshake`); runtime-proven by the live daemon-tier e2e on macOS
  (`sandbox_live_e2e_macos.rs`) and Firecracker (`sandbox_live_e2e_firecracker.rs`) via
  an exact-value (sha256) credential check.
- **The keyring OS store is per-user custody on all three platforms; the backend
  doctor is real everywhere; `PROXENOS_SKIP_BACKEND_DOCTOR` is a test/dev hatch,
  never a shipped posture** (byzantion/7.2, `future/0036` half a). On Windows the
  store is the user's **Credential Manager vault** (`keyring`'s `windows-native`
  feature — DPAPI-backed, `CRED_TYPE_GENERIC` / `CRED_PERSIST_ENTERPRISE`,
  per-user by construction), the macOS Keychain and Linux Secret Service twins.
  The feature flip is load-bearing, not cosmetic: keyring on Windows *without*
  `windows-native` silently selects an in-process MOCK store, so the doctor would
  false-pass against a fake — the anti-mock proof is the same real code path
  passing in a DPAPI-capable session and failing outside one. **Session-type
  constraint** (Windows dev-loop fact, recorded 2026-07-13 on Mjolnir): a
  key-based SSH logon cannot unlock the user's DPAPI master key, so vault ops (and
  the doctor, and any brokered enroll/rotate) fail with `NoStorageAccess`
  (`ERROR_NO_SUCH_LOGON_SESSION`) over SSH and succeed in an interactive/console
  session — the daemon's refuse-to-start doctor contract is therefore live on
  Windows, and dev-loop runs use an interactive-token scheduled task, not the SSH
  session. **Per-user boundary proven** (`future/0036` item 3): a credential
  enrolled by the per-user daemon reads back for its owner but returns
  `ERROR_NOT_FOUND` (1168) for both a second local user and SYSTEM — the vault is
  the per-user DPAPI store, the strongest claim a file-less backend makes; SYSTEM
  custody or a machine-scope store would re-open the IMDSv1 trap the M12.5b
  privilege split exists to close. No `proxenos-credentials` code change was
  needed (keyring's error enum maps through the existing `map_keyring_err` arms);
  the recorded `wincred`-StorageBackend fallback did not fire. The cross-platform
  hermetic test spawn helpers keep the skip (they run `--backend memory`, store-
  independent by design). Full text: the byzantion/phase-7 PRD 7.2 close.

---

## Sandboxing

See also `docs/architecture/sandboxing.md`,
`docs/architecture/amendments/06-platform-with-sandboxed-harnesses.md`,
`docs/decisions/0007-sandbox-session-authority-hardening.md`,
`docs/foundation/phase-4-summary.md`.

- **v1.0 ships harnesses in sandboxes by default.** Per Amendment 06 (extends
  Principle 17), agentic harnesses (Claude Code, OpenCode, Open WebUI) run inside
  Firecracker micro-VMs (native Linux, ADR 0023), Apple Virtualization
  Framework VMs (macOS), or HCS Linux UVMs (Windows, ADR 0013),
  and reach proxd only through channels of their own (the next bullet). The
  harness-neutral platform commitment from Amendment 04 (Principle 17) stays
  intact: recipes describe what a specific harness needs, but no daemon code path
  assumes a specific harness is the caller.
- **A sandbox's only daemon byte-path is a control-channel-only listener; the
  shared host socket is NEVER bind-mounted into a sandbox (ADR 0007 D1).**
  Each VM has a listener of its own (Firecracker: the per-VM mux; AVF: vsock 52000; HCS:
  HvSocket). It hands a first-frame `SandboxControlHello` to `accept_control_handshake`
  and rejects every other first frame (notably `OpenSession`), so in-sandbox code can
  never reach an `OpenSession`-speaking listener and thus cannot obtain a daemon
  session. The kernel no longer holds a `sandbox_supervisor`: each backend calls its own
  `accept_control_handshake` from its own listener, and the shared `handle_connection`
  rejects a `SandboxControlHello` with `unauthenticated`. No listener survives a daemon
  restart.
  On the VM tiers a control listener serves one connection at a time, and once the
  nonce is spent it drops every later one unread; on every tier the first frame is
  at most 4 KiB (`CONTROL_HELLO_MAX_BYTES`).
- **Tag 50 is reserved permanently for the sandbox control handshake.** Tag 50 in
  `proto/ipc.proto::ClientFrame.body` is `SandboxControlHello`; tag 50 in
  `ServerFrame.body` is `SandboxControlReady`. Both reservations survive
  deprecation: any deployed sandbox's entrypoint binary sends/expects tag 50 to
  handshake. Future variants extend additively elsewhere in the oneofs.
- **`proto/sandbox_control.proto::SandboxControlFrame.body` oneof tags are
  append-only forever.** Phase 4.4c-1 set: `entrypoint_hello = 1`,
  `entrypoint_ready = 2`, `exec_request = 3`, `exec_output = 4`, `exit_frame = 5`,
  `signal_request = 6`, `shutdown_request = 7`. Tags 8–11 are reserved for the
  Phase 5 syscall dispatcher (`syscall_request`, `syscall_response`,
  `syscall_cancel`, `syscall_progress`). v1-prelim-housekeeping H.3 added
  `credential_env = 12` (daemon → entrypoint; carries post-handshake
  credential-derived env vars; see the credential-bytes invariant above).
  v1.0/8.1 added the PTY attach frames: `pty_output = 13` (entrypoint → daemon),
  `pty_input = 14`, `pty_resize = 15`, `pty_close = 16` (daemon → entrypoint) —
  the control-frame extension path the vsock-port invariant prescribes for new
  control-plane operations (no new port; PTY I/O is the same interactive-scale
  traffic class as `exec_output`). gortyn/3.3 added `ssh_client_files = 17`
  (daemon → entrypoint; the rendered `ssh_config` stanza + the derived
  `known_hosts` for a VM guest's `/run/proxenos` tmpfs, sent ONCE at handshake
  step 5b — after `credential_env`, before the channel is exposed to `exec_in`
  — and bounded by the 16 MiB frame cap: an over-cap derivation refuses at
  create, typed, never chunked; the guest writes `known_hosts` FIRST, each file
  temp+rename at 0644, and STOPS at the first failure, so the initial install
  cannot publish a stanza without its trust store; empty bytes are still a
  delivery. The two renames are not a transaction across repeated frames;
  the daemon sends this frame only once. Pinned on the wire by
  `ssh_client_files_frame_round_trips_and_pins_tag_17`,
  the order by `ssh_client_files_known_hosts_lands_before_the_stanza_and_a_failure_stops_there`,
  the handshake position by `ready_frame_precedes_client_files_and_client_files_precede_exec`).
  gortyn/6.2 added `agent_refusal_notice = 18` (daemon → entrypoint; the VM
  tiers' refusal notice, the next bullet; pinned by
  `agent_refusal_notice_frame_round_trips_and_pins_tag_18`). The
  release-readiness harness image added `flush_request = 19` (daemon →
  entrypoint: `syncfs` every harness-image mount; carries a `flush_id`) and
  `flush_reply = 20` (entrypoint → daemon: the same `flush_id` and the outcome;
  a reply whose id is not the pending one is ignored), sent only when the spec
  carries a harness image, before a stop's kill. The guest's error text is
  length-bounded and logged escaped, never parsed. Release-readiness refusal
  legibility (`future/0214`) added `egress_refusal_notice = 21` (daemon →
  entrypoint; the egress refusal notice's whole content for the AVF and
  Firecracker tiers, the egress-notice bullet below; HCS is sent none,
  `owed/release-readiness/t13/52`; tag 18 stays the SSH notice alone — one file
  per plane; pinned by `egress_refusal_notice_frame_round_trips_and_pins_tag_21`).
  New variants extend the oneof with new tag numbers from 22+; never renumber.
- **The refusal notice says why, and nothing else (gortyn/6.2).** The ssh-agent
  protocol's FAILURE carries no text, so a sandbox learns why the local agent
  door refused it from ONE file per plane. This plane's is
  `/run/proxenos/agent-refusal`, on every tier
  (`the_refusal_notice_has_one_file_name_on_every_tier`); the egress plane's is
  its own (the egress-notice bullet below), and neither ever replaces the other
  (`the_egress_notice_never_replaces_the_ssh_notice_in_either_order`). It holds the door's
  refusals of ANY reason, per sandbox: one line per (key, reason), each with its
  latest time, the NEWEST FIRST, so a reader of the first line gets the latest
  refusal, and for a key with lines of its own a later refusal of another key, or
  for another reason, never hides that the operator declined. A second decline of
  the same key does replace the first, and no line names its destination (`future/0214`;
  `a_decline_stays_readable_after_later_refusals`; the egress
  file keeps a fixed order because no line there matters more for being new).
  Only a key that a grant COVERS for the sandbox, standing or allowance (none at
  `off`, where no coverage is read), gets lines of its own, and at most 16 such
  keys (`AGENT_NOTICE_KEYS`); every other refusal goes to one shared line per
  reason, which names the latest key. So no key the sandbox chooses grows the
  file, and none pushes out a line of a key that has lines of its own. Covered
  keys past the sixteenth share one line per reason, so their declines replace
  each other (`a_key_past_the_limit_uses_the_shared_line_and_removes_nothing`,
  `a_decline_stays_in_the_notice_through_a_flood_and_a_served_request`). A line
  stays for the sandbox's life: a served request changes none, so a decline can
  still stand there after a later approval. Each line is
  `proxenos-agent-refusal/1 at=<RFC 3339 Z> reason=<registered> key=<SHA256
  fingerprint or -> timeout_secs=<n or -> meaning="<fixed gloss>"`. Every field
  is a registered string or a fixed per-reason gloss
  (`agent_refusal_glosses_cover_every_registered_reason`); no guest byte but
  the fingerprint of the key the request named, no free text, no secret; the
  file is absent until the first refusal. Delivery: the
  VM tiers send tag 18 from a per-sandbox LATEST-VALUE slot, never the
  exec/PTY queue, so the newest notice wins and repeats collapse — a notice may
  be skipped, never delivered out of order
  (`refusal_notices_take_no_fifo_slot_and_collapse_to_the_newest`); the
  entrypoint writes a sibling temp name opened `O_CREAT | O_EXCL | O_NOFOLLOW`
  at 0644 and renames it into place, and logs and skips an empty line
  (`refusal_notice_frames_install_the_latest_line_and_ignore_an_empty_one`).
  The guest `/run/proxenos` tmpfs (AVF and Firecracker; HCS has none) is
  `GUEST_RUN_DIR_TMPFS_BYTES` (`MAX_FRAME_BYTES + 2 * 4096 + 2 *
  AGENT_NOTICE_PAGE_BYTES + 2 * EGRESS_NOTICE_PAGE_BYTES`, the last two each
  notice's largest file, `AGENT_NOTICE_MAX_BYTES` and `EGRESS_NOTICE_MAX_BYTES`,
  rounded up to 4 KiB pages; both bounds are derived from the line grammar, the
  registries, the key limit and the gloss bound, never a literal), so tag 17's
  largest files AND a rewrite of EACH notice fit and the frame cap stays the ONE limit an operator meets (P6-10 as amended, S8,
  `future/0214`;
  `the_guest_run_dir_holds_the_largest_client_files_and_a_notice_rewrite`).
  A key a human-in-loop record covers names the file in its comment at `on`
  (the §Factor-signed grant plane tenant bullet). The file is
  unforgeable only from outside the guest; the processes of one VM share one
  trust domain, every one of them root, so a package the agent installed can
  forge a line the agent reads (`owed/release-readiness/t13/49`).
- **The egress refusal notice says why, and nothing else (`future/0214`).** A
  refused CONNECT names its reason in its status line (the CONNECT-passthrough
  bullet below), which curl, git over HTTPS and cargo do not print, so a
  refusal that writes a `network.connection_denied` row also publishes the
  sandbox's egress notice, `/run/proxenos/egress-refusal`, before the refusal
  is answered (`a_refusal_is_answered_only_after_its_notice_is_published`). It
  holds one line per (host group, reason) the sandbox has been refused under,
  in a fixed key order, each with that key's latest `at`:
  `proxenos-egress-refusal/1 at=<RFC 3339 Z, whole seconds> group=<group id or
  unlisted> reason=<registered> meaning="<fixed gloss>"`. The group is
  `EgressGroup::for_target(host, port)` (a group host on port 443) or the
  literal `unlisted`. Proxenos writes no host, port or guest byte;
  the file is unforgeable only from outside the guest; the processes of one VM
  share one trust domain (`owed/release-readiness/t13/49`). Delivery:
  AVF and Firecracker get tag 21 from a per-sandbox latest-value slot
  (`the_slot_reaches_the_guest_as_tag_21_until_unregistered`; on Firecracker,
  `a_refused_connect_on_firecracker_points_at_the_notice_and_fills_its_slot`,
  hermetic, its live leg owed, `owed/release-readiness/t13/56`), installed as tag
  18's file is (`egress_notice_frames_install_their_own_file_and_never_the_ssh_notice`);
  HCS gets no file, and its status line names its reason with no `why:` pointer
  (`owed/release-readiness/t13/52`). A refusal decided after `allowed` (a
  `.mesh` dial failure, a revocation during the connect) writes no line and
  points at no file. `NETWORK_DENIAL_GLOSSES` is a compile-time bijection with
  `NETWORK_DENIAL_REASONS`, each gloss at most `NETWORK_DENIAL_GLOSS_MAX_BYTES`
  bytes of printable ASCII with no `"` or `\`
  (`network_denial_glosses_cover_every_registered_reason`); the words are UI
  copy, versioned by the line's first token. `EgressGroup::as_str` ids are
  append-only: the file exposes them
  (`ids_are_distinct_lowercase_snake_case_and_all_is_complete`).
- **PTY attach adds no new authority (v1.0/8.1).** `SandboxAttach` (tag 91) is
  gated exactly like `SandboxExec` (tag 45): a `SandboxExec` capability whose
  name patterns cover the target, plus owner opacity, checked BEFORE the
  response — every refusal answers an `Error` frame and leaves the connection
  in RPC mode (enforced by the `sandbox_e2e` mode-switch assertion). One end has no
  frame: a revoke, an expiry or a shutdown while the OK still waits for a client that
  does not read closes the connection, because a part of the OK may be out. After the
  OK the connection becomes a duplex relay of `AttachClientFrame` /
  `AttachServerFrame` until close (the tag-50 in-place protocol-switch
  precedent; one connection per attach, never returning to RPC mode, with the
  normal session teardown running when the relay ends). The post-switch frames
  are deliberately minimal — terminal bytes and resizes only; the client can
  never express an exec_id, a control-protocol frame, or a credential, so the
  no-new-authority property is structural, not a runtime check. The attach env
  is literal-only (credentials never ride this surface); `0x03` is just a byte
  (the guest line discipline raises SIGINT — no signal plumbing); client
  disconnect hangs the terminal up (guest master close → SIGHUP) — there is NO
  reattach in v1.0 (`docs/future/0019`). Attach audits through the existing
  `sandbox.exec_*` kinds with the append-only `tty` payload field (the phase-7
  structural-attribution precedent); kinds stay at their registered total.
  A live attach holds its `SandboxExec` for its whole life: proxd checks it again
  after every revocation and at the capability's own expiry. On a refusal it takes
  no more input from the client and sends it no more output, closes the connection
  and sends the hang-up. This stops the terminal, not the program: the hang-up
  waits behind input already taken that the program has not read, a program that
  ignores it runs on, and so does a command that `SandboxExec` has started, until
  it ends or the sandbox is destroyed.
- **What an exec captures is limited, and a cut is never silent.** `exec_in` keeps
  at most `MAX_FRAME_BYTES` less 64 KiB of stdout and stderr together, so the
  answer always fits its frame. Over the limit, the longer stream loses its oldest
  bytes: the end of each stream stays, and one of up to half the limit is always
  whole. proxd goes on reading, so the command never blocks on it. A setup
  command's finished report is cut in the same way to 48 KiB, before it is answered
  or kept, because `job_list` sends every job a session keeps (256 at most) with
  its result in one frame. `stdout_left_out_bytes` and `stderr_left_out_bytes` in
  the report say how much is missing; absent means not captured, or a proxd that is
  too old to say.
- **The guest's seccomp filter is allow-list, not deny-list.** It is armed in the
  Firecracker guest. The default is `EPERM`; only the syscalls in
  `crates/proxenos-agent-entrypoint/src/seccomp_filter.rs` are
  permitted, plus `clone` under one argument rule. Adding a syscall to the
  allow-list is a security-sensitive change;
  reviewers must verify the addition does not enable any of the documented denied
  categories (kernel keyring, eBPF, namespace manipulation, debugger attachment,
  kernel-module loading, swap/reboot/kexec, mount-namespace manipulation,
  io_uring). Removing a syscall is always safe. One syscall carries a non-default
  errno: **`clone3` returns `ENOSYS`, not the default `EPERM`** (a filter of its own,
  `build_clone3_enosys_program`). `clone3` is NOT allow-listed and never succeeds, but glibc's
  `pthread_create` (≥ 2.34) tries `clone3` first and falls back to `clone` (allowed
  without a `CLONE_NEW*` flag) ONLY on `ENOSYS`; without this exception a
  multithreaded glibc tool (e.g. `git`'s sideband demultiplexer) dies with `EPERM`.
  This mirrors the Docker/containerd/podman default profiles; do not "simplify" it
  back to the default `EPERM` (CI guard: `clone3_returns_enosys_after_arming`). **`clone` is
  allowed only without a `CLONE_NEW*` flag** (`CLONE_NAMESPACE_FLAGS`, a masked compare
  of argument 0), so a fork or thread passes and a namespace request falls to the
  `EPERM` default, as `unshare` does; future/0159. Do not move `clone` back to the flat
  list (CI guards: `clone_with_a_namespace_flag_returns_eperm_after_arming`,
  `the_allow_list_is_exactly_this_one`).
- **proxd runs as the logged-in user; root mode is unsupported** (ADR 0008; operator,
  2026-10-15), and a root daemon WARNs at every start. As root proxd places no VMM in a
  cgroup, so its micro-VMs have no memory limit on the host.
- **On Linux every sandbox is a Firecracker micro-VM (ADR 0039).** A request that names no
  kind decodes to `NativeVm`. A kind that does not exist is refused `bad_request` on every
  platform and is never made a VM: at the shared registry door after the capability
  checks, at a recipe's register and update, and at a launch before it mints anything. A
  stored recipe with such a kind still decodes and keeps its number, so it is listed, can
  be removed and hides no other recipe. A host without the tier (no `/dev/kvm`, not
  x86-64, no pinned binary, an empty guest) refuses `unavailable` with the finding and,
  where there is one, the fix, before the backend allocates anything: never a silent change of
  kind, never an unconfined run. The start WARNs when the tier is absent, naming each missing
  prerequisite, and WARNs when proxd runs as root, which is unsupported (ADR 0008). Pinned
  by `a_container_create_is_refused_before_the_backend_runs`,
  `a_recipe_whose_kind_does_not_exist_refuses_before_any_mint` and
  `a_stored_recipe_whose_kind_does_not_exist_hides_no_other`.
- **The guest's root disk is read-only, with Landlock beneath it in the Firecracker
  guest.** The drive is attached read-only and shared by every sandbox, so data and
  metadata writes fail whatever the guest does
  (`live_fc_a_sandbox_cannot_change_the_root_disk_that_others_share`). The entrypoint's
  Landlock ruleset (`apply_landlock_from_env`, applied before any exec) holds the
  writable mounts that it does not grant (`/dev`). It is fail-closed on error, and on
  `NotEnforced` with a writable root; with the read-only root a kernel without Landlock
  is accepted. The build of the shipped Firecracker kernel stops if the option for
  Landlock is off (`assets/firecracker-guest/build-kernel.sh`). The AVF and HCS guests
  get no ruleset.
  The entrypoint additionally grants landlock **file-RW (+ truncate + device-ioctl)**
  on the standard device nodes plus the devpts instance (`/dev/null`,
  `/dev/zero`, `/dev/full`, `/dev/random`, `/dev/urandom`, `/dev/tty`, and the
  `/dev/pts` directory — `DEFAULT_WRITABLE_DEVICES` in `linux.rs`): they sit under
  the RO `/` rule so reads pass but writes would `EACCES`, yet opening `/dev/null`
  `O_RDWR` (git at startup) or `O_TRUNC` (`cmd > /dev/null`) is routine, PTY
  attach (v1.0/8.1) opens `/dev/ptmx` (→ `pts/ptmx`) + the slaves `/dev/pts/<n>`
  `O_RDWR` and drives them with `TIOCSPTLCK`/`TIOCGPTN`/`TIOCSWINSZ`/`TIOCSCTTY`,
  and ssh, git and less open `/dev/tty` `O_RDWR` to prompt in an attach — device
  ioctls landlock ABI 5 (kernel ≥ 6.10) newly gates behind `AccessFs::IoctlDev`.
  Each rule's descriptor is an `O_PATH` open (`landlock_path_fd`), never an open
  of the device: PID 1 has no controlling terminal, so a real open of `/dev/tty`
  fails `ENXIO`. (Until #459's review the musl build's `landlock::PathFd` opened
  `O_RDONLY` — std's `O_ACCMODE` mask strips `O_PATH` on musl — and the `/dev/tty`
  grant was silently skipped; covered by
  `landlock_path_fd_is_o_path` and
  `live_fc_pty_tty_hardening`.) An absent node is skipped; any other failure is
  skipped with a `WARN:` line on the entrypoint's stderr. The set is a fixed
  runtime constant, not spec-derived; the `/dev/pts` rule cascades over the
  subtree (covering slaves the kernel creates after `restrict_self`), and every
  other `/dev/*` path stays write-denied by the RO `/` rule. Without it a
  sandbox cannot run `git` (or most ordinary tools), and PTY attach fails
  `EACCES`/`EPERM`. The `/dev/pts` **devpts mount** and this grant are the two
  halves of the PTY substrate (found absent at the first Firecracker attach, #459).
  The devpts mount is the work of the `/sbin/proxenos-init` trampoline
  (`assets/firecracker-guest/Containerfile`): it makes `/dev/pts`, mounts a
  `nosuid,noexec,newinstance` devpts there and points `/dev/ptmx` at
  `pts/ptmx`; each step's failure goes to the guest console and fails closed at
  `openpty`. That `/dev` is the guest kernel's FULL devtmpfs, every node the
  kernel registers (`/dev/vda`, `/dev/mem` and `/dev/kmsg` among them), all
  readable under the RO `/` rule. The Firecracker guest
  kernel (6.18.70) has landlock ABI 7, so `IoctlDev` is enforced there: on a
  device node outside the list above, landlock refuses every ioctl but the few
  generic ones it never gates. It cannot tell one ioctl from another on a node it
  grants, so the in-guest seccomp filter still refuses `TIOCSTI`, `TIOCCONS` and
  `TIOCLINUX` with `EPERM` (`DENIED_TTY_IOCTLS`); a Firecracker exec holds no
  capability either (`docs/future/0182`). The AVF guest has devpts from its VM boot
  and applies no landlock.
- **Every guest mount path is validated at create: absolute, in normal form, not
  `/`, not at or under `/dev`, `/proc` or `/sys`, at most 4,095 bytes, and
  printable ASCII without `:`, `"` or whitespace.** `check_guest_mount_path`
  (`backend/mod.rs`) is the ONE rule set, over every `Bind` and `Tmpfs`
  destination. It runs at:
  - the registry's create door, before dispatch and before any tier lookup;
  - each backend's own door, before its sandbox id exists: Firecracker `create_with_placement`, AVF `create` (`plan_create`
    keeps its own check for direct planning callers) and HCS `create`;
  - `guest_kernel_cmdline`, so the measured line refuses as create would.
  The refusal is `bad_request`, through `InvalidSpec` ("invalid sandbox spec"). It
  names the `{:?}`-escaped path and the rule, and an offending character by code
  point. A path over the byte bound is named by its first 64 characters and its
  length, so untrusted input is never echoed unbounded. It writes no audit row, because no sandbox exists yet (the run-dir guard
  precedent). The path reaches two separator-delimited strings verbatim, and
  neither has an escape:
  - The Firecracker guest's `:`-joined Landlock lists. A tmpfs at `/x:/` granted
    Landlock RW on `/`, and a holder with `allow_writable_binds: false` could reach it.
  - The VM tiers' kernel command line. The entrypoint splits it on Unicode
    whitespace, and the guest KERNEL splits it byte by byte, where its ctype
    counts 0xA0 (inside many characters' UTF-8) as a space and `"` as a quote. A
    space or a `à` forged tokens (`proxenos.seccomp=off`, `lsm=…`).
  Paths are refused, never rewritten: the spec's spelling is the path every
  later lexical check sees, so a `/tmp` comparison needs no `..` folding. The
  lexical fold is shared with the run-dir guard (`fold_guest_components`).
  `/dev`, `/proc` and `/sys` (`RESERVED_GUEST_MOUNT_DIRS`) are reserved at and
  under, compared by component (`/devices` is not `/dev`). The guest
  prelude mounts the kernel's own filesystems there, and the
  sandbox's plumbing reads them (the entrypoint reads `/proc/cmdline`; PTY
  attach opens `/dev/ptmx`), so a spec mount would silently swap a kernel
  interface for recipe storage. This is the `/run/proxenos` reservation's
  reasoning, on every tier, with the same refusal: "overlaps the reserved guest
  directory …; choose a non-overlapping destination".
  The comparison is lexical: a symlink inside the guest image is not resolved,
  so an admitted path can still reach a reserved directory through the image
  (Debian's `/etc/mtab` → `/proc/mounts`; `future/0186`).
  Recipes apply the same function through `HarnessRecipe::check_guest_mount_paths`
  at the writer doors (`insert_recipe` and the in-place update) and at
  `resolve_launch`. They do NOT apply it in `validate()`, because decode runs
  `validate()` and a pre-rule row must still list (the P5-1a pattern); the
  refusal there is `RecipeError::InvalidGuestPath`, mapped to `bad_request`.
  `MAX_GUEST_MOUNT_PATH_BYTES = 4095` is Linux PATH_MAX less its NUL. Pinned by
  `guest_mount_path_table`, `guest_mount_path_proptest`,
  `a_colon_guest_path_is_refused_before_it_splits_the_landlock_rw_list`,
  `a_whitespace_guest_path_is_refused_before_it_forges_a_cmdline_token`,
  `a_non_ascii_guest_path_is_refused_before_the_kernel_splits_it`,
  `create_refuses_a_guest_path_that_would_inject_before_any_backend_runs`,
  `create_refuses_a_guest_path_that_would_inject`,
  `avf_plan_refuses_a_guest_path_that_would_inject`,
  `register_refuses_a_guest_path_that_would_inject` and
  `a_stored_pre_rule_guest_path_still_lists_and_is_refused_at_launch`. The guest
  half still trusts the separator (`future/0180`).
- `NetworkingMode::Host` is refused at the registry's create door on every platform
  (`bad_request`), before a backend is chosen; pinned by
  `host_networking_is_refused_at_the_door`.
- **A host path that a sandbox is given holds no link.** The create core resolves every
  `Bind`'s host path (`proxenos_ipc::resolve_shared_path`), for a raw create and a recipe
  launch, read-only included; a raw create whose lifecycle capability does not allow it is
  refused before the look; a plain read, with no audit row, lets any other caller on to
  it. The look is over before the capability checks begin, whose answer is the one that
  counts, and its refusal is told only to a caller that has passed them. A recipe launch
  also looks before it mints anything. A link is followed only when root owns it, the
  folder that holds it and every folder above, and nobody else may write in any of these
  folders (`/tmp` and `/var` on macOS, `/home` on some Linux systems). Any other link is
  refused `bad_request`, the message naming the link and its target. A part that proxd
  cannot look at is refused too, with the reason; an end that does not exist is left to
  the backend. On Windows every symbolic link, junction and mounted volume is refused; the
  placeholder of a cloud folder is none. Where proxd runs as root, every link is refused.
  The backend and the audit record get the resolved path; N12 tests both. The managed
  harness folder, and on Linux the harness image, are looked at before anything is made or
  minted: a link of the operator's above the collection is followed as long as it leads
  where it led at startup; one that came later, leads elsewhere now, or stands in the
  collection's own place or below it, is refused. Who holds the folder or the image goes
  by its configured path, so moving it frees nothing. Nothing looks again after the
  create. One path is waited for at most 30 seconds, 64 looks at once. Pinned in
  `proxenos-ipc` by `shared_path_table.rs` (`a_users_link_is_refused_wherever_it_stands`,
  `a_link_of_the_system_is_followed`, on Windows
  `a_junction_is_refused_and_a_cloud_placeholder_is_not`), its property twin
  `shared_path_proptest.rs` and the walk's table in `src/shared_path_tests.rs`; in
  `proxenos-kernel` by `a_raw_create_shares_nothing_through_a_link`,
  `a_workspace_that_became_a_link_is_not_launched_into`,
  `a_launch_warns_by_the_path_as_given_and_records_the_resolved_one`,
  `a_collection_that_is_a_link_is_not_adopted`,
  `a_link_above_the_collection_is_followed_only_where_it_led_at_the_start`,
  `a_create_without_its_capability_is_refused_before_the_look`,
  `a_capability_revoked_during_the_look_creates_nothing`,
  `a_caller_gone_during_the_look_gets_no_sandbox` and
  `a_look_without_an_answer_keeps_its_place`.
- **A recipe launch refuses a host path inside or containing the managed harness
  collection, except the HARNESS role's own folder.** `recipe_launch` tests every supplied
  `(role, path)`, read-only included, before any capability is minted. A path inside
  `<collection>/` (`~/.proxenos/recipes`; `%LOCALAPPDATA%\proxenos-recipes` on Windows) or
  an ancestor of it (`~`, `~/.proxenos`, `/`, `/Users` (macOS), `/home` (Linux);
  `C:\Users\<you>`, `%LOCALAPPDATA%`) is refused `bad_request`, the message naming the
  fix ("choose a folder that does not contain <collection>"), unless it is the HARNESS
  role's path to this recipe's own folder `<collection>/<recipe id>/harness` (mutual
  `inside`, one spelling only: the configured one, which the launch reserves, for the
  path as given; for the resolved path the place where the folder lies at this launch).
  Any other
  role naming that folder is refused, which keeps the one-sandbox-per-folder reservation
  whole.
  The comparison folds as `harness_folder::inside` does and runs against the
  collection's configured, bound (what stands above it resolved at startup, its own name
  kept) and canonical spellings (the runtime-dir precedent), so a collection-side alias
  is caught; a caller-side link is caught too, since the check runs again on the
  resolved path; a Windows short name or another alias without a link is not, and an
  identity test is owed for when a launch-only principal is built
  (`owed/release-readiness/t13/07`). It is deliberately stricter than N12, which only WARNS
  on a bind containing the state directory: here the paths are the daemon's own and the
  operator's, and a spurious refusal names its way out. The collection follows proxd's own
  `HOME`/`LOCALAPPDATA`, so a relocated collection widens what is refused; with no location
  the check is skipped. Raw create (`CreateSandbox`) is not checked: the lifecycle
  capability already admits any host path and the owner session holds both, so this is a
  safety rail against a mistaken launch path (a home-directory workspace above all) and a
  future launch-only principal, not a boundary against the session holder. Pinned by
  `check_supplied_paths`' unit table in `proxenos-kernel/src/harness_folder.rs`
  (`any_role_inside_the_collection_is_refused_but_the_own_harness`,
  `a_path_containing_the_collection_is_refused_for_every_role`,
  `the_canonical_spelling_is_tested_and_never_exempts`, `the_refusal_is_lexical`) and at
  the launch by `a_launch_refuses_any_role_inside_or_containing_the_collection` and
  `the_canonical_collection_spelling_is_tested_too`.
- **A literal env entry rides a VM guest's kernel command line only as ONE token to
  both of its readers (R24).** The Firecracker, AVF and HCS backends carry each
  `EnvValue::Literal` as a `proxenos.env.<i>=NAME=value` token on the guest kernel
  command line, which two tokenizers read: the entrypoint's `split_whitespace`
  (Unicode) and the guest kernel's own `next_arg` (byte-wise Latin-1 `isspace` —
  0x09–0x0D, 0x20 and 0xA0 — with `"` as a quote). `validate_cmdline_env_literal`,
  run by `guest_env_literals` for every VM shape before the VM exists, refuses as
  `bad_request` (`InvalidSpec`, naming the entry, never echoing the value): a
  `NAME` outside `[A-Za-z_][A-Za-z0-9_]*`; a value holding whitespace
  (`char::is_whitespace`) or a control character; a `"`, which joins every token
  after it so the VM does not boot; or a character whose UTF-8 holds a byte the
  kernel's `isspace` accepts — 0xA0 inside `à` (C3 A0) made `X=aàlsm=capability`
  a clean `lsm=capability` to the kernel. The byte rule, not ASCII-only: a literal
  is user text, and other non-ASCII (`José`) reads whole to both readers, on
  every VM tier: the shipped Firecracker VMM (v1.19.0) carries it whole too
  (measured 2026-12-23; `future/0187`). Pinned by
  `a_value_that_could_forge_a_cmdline_token_is_refused`,
  `a_literal_the_guest_kernel_would_split_or_quote_is_refused`,
  `every_vm_shape_carries_a_non_ascii_literal`,
  `an_admitted_literal_is_one_token_to_both_readers` and the Firecracker live
  arm `live_fc_carries_a_non_ascii_env_literal`.
- **A VMM that has ended and is not reaped yet counts as ended.** Its `/proc/<pid>`
  entry persists, so `FcHandle::still_runs` reads the state in `/proc/<pid>/stat`; a
  zombie counts as running only while another of its threads is left. In the guest the
  entrypoint is PID 1, for which the kernel drops every signal without a handler: it
  handles SIGTERM and SIGINT, writes out the harness images and exits
  (`install_termination_handlers`).
- **`TerminationReason` inference is observation-based.** The supervisor decides the
  reason from {a wall-clock attempt signalled, gate.destroy_owns_cleanup,
  gate.destroy_signalled} and, on Firecracker, the VMM's own exit status and its
  cgroup's oom_kill counter (`classify_exit`); on AVF the order of the reasons stands
  below (`vm_supervisor_task::exit_reason`). The `Killed { signal: <n> }` branch is
  reachable ONLY as an observation: the supervisor after a kill that `destroy()` issued
  but could not confirm (the `destroy_signalled` hint, OOM still first), or `destroy()`
  itself having observed the stop. `SandboxUnexpectedTerminationPayload.exit_code` is
  the VMM's exit code on Firecracker and the documented sentinel `-1` wherever there is
  none. **A `destroy()` records a terminal row only on an observation; an unconfirmed
  teardown never becomes a completed one** (`future/0088`, ruled 2026-09-16). One known
  exception, a defect: a Windows VM that outlived the last proxd and whose row names no
  VM is closed as `Killed { 9 }` with nothing stopped (`future/0249`). An unconfirmed
  stop records NOTHING: no ownership stored, no host teardown; the row stays ACTIVE with
  its active entry, so a retry is the ordinary call ⇒
  `Err(SandboxError::Backend("destroy unconfirmed …"))` (IPC `internal`). A terminal-row
  write that fails AFTER the close claimed the row (an observed stop of the VM) is not
  unconfirmed: the host-side state is released, so the error says "stopped" "but its
  terminal row could not be written" (one ERROR), the row stays ACTIVE until the next
  start's reconcile orphans it, and a retry cannot close it (`future/0238`; all three
  backends, except a Windows VM that outlived the last proxd: it stays known, and the
  next destroy closes its row; pinned by
  `a_failed_row_write_after_an_observed_vmm_death_says_so`,
  `a_failed_row_write_after_an_observed_vm_stop_says_so`,
  `a_failed_row_write_after_a_confirmed_shutdown_says_so` and
  `a_survivors_failed_row_write_is_closed_by_the_next_destroy`).
  A supervisor whose terminal row write fails tries again five times over about
  five minutes. A new try writes the row only once the terminal event is in the
  audit log. If all fail, the row stays ACTIVE until the next daemon start.
  The backends consult their stop the same way (Windows `shutdown_uvm`,
  macOS `stop_vm_async`, Firecracker `pidfd_send_signal` + the pidfd's
  readability): an error from the stop observation claims nothing and leaves
  the entry, the supervisor and the row intact. For Firecracker, a failed
  signal other than `ESRCH` (the already-reaped loser shape, which returns
  without claiming) still proceeds to the death observation; only a successful
  signal sets the reason hint. Linux `/proc`
  observations parse process names as bytes: non-UTF-8 `comm` is valid. Only
  ENOENT establishes absence; other read or parse failures are unavailable
  evidence, never death or a reaped VMM identity. The `Killed`-means-executed
  reading (`future/0088` Q3) was rejected: an unconditional record is precisely
  what let a failed kill leave a confined
  payload untracked. Pinned by
  `destroy_keeps_the_uvm_active_when_shutdown_fails_and_a_retry_succeeds` (T17,
  Windows), the `classify_exit_matrix` rows (Firecracker) and the live round-trips
  asserting `Killed { 9 }`. Unavailable evidence is pinned by
  `proc_stat_accepts_non_utf8_process_names_and_rejects_malformed_fields`,
  `unavailable_vmm_identity_is_not_a_reaped_process` and
  `destroy_unwatchable_pidfd_keeps_the_entry_and_observer`. Firecracker's real-child
  tests `a_refused_signal_does_not_label_a_later_exit_as_destroyed` and
  `a_delivered_signal_sets_the_hint_and_records_one_destroy` distinguish failed from
  successful signalling.
  **The macOS (AVF) and Windows (HCS) wall-clock arms follow the same rule**
  (`future/0118`, ruled 2026-10-21). Each attempt takes the gate and rechecks the
  claim. Only an observed stop closes the row: on AVF, `stop()` returning `Ok` (it
  polled `Stopped`); on HCS, the helper's `shutdown_uvm` `Ok`, the reply
  `destroy()` already treats as the observation. An unconfirmed attempt records
  and releases NOTHING (the entry, the attribution, the pending maps, the egress
  policy, and on HCS the harness image's lock and ACE). It logs one WARN, releases
  the gate and retries on the shared `wall_clock_retry_backoff` (10 s, doubling to
  a 300 s cap, without limit) until a stop is observed or `destroy()` claims. HCS
  flushes the harness image before every attempt, outside the gate, and its
  confirmed stop aborts the UVM's accept loops. On AVF a VM that entered `Paused`
  is stopped the same way; while a stop is being enforced, `Paused` is not
  terminal to the state poll. A close the AVF supervisor records follows one
  precedence, decided by one pure function (`vm_supervisor_task::exit_reason`;
  the arms that close keep no precedence of their own; `exit_reason_table` pins
  every combination): the `Error` state (`BackendError("avf error state")`), then
  the Paused reason if any read of the supervisor's loop saw `Paused` (the poll's,
  the enforcing poll's or the re-read under the gate's; once seen, always seen),
  then `WallClockExceeded` if a supervisor attempt SENT the stop (a dispatched stop
  not seen `Stopped` in time; once sent, always sent) or its handler answered, then
  `Killed { signal: 9 }` if `destroy()`'s stop was sent
  (`ExitGate.destroy_signalled`), else `Graceful`.
  Accepted residuals:
  - HCS: the observation is only as truthful as the helper. It replies `Ok` only
    when a stop call succeeded, when a terminate reports the VM already stopped
    (`0x80370110`), or when it has no handle on the VM that works and Windows lists
    no VM of that id (for a VM it still holds, in two lists 3 s apart); any other
    failure is an `Err`, and it keeps the VM's handle for the retry. When it holds
    no handle (it restarted), or when shutdown and terminate on the held one both
    fail, whatever the codes (Windows' VM service restarted, for one), it stops the
    VM by its id, and only one that is ours: Windows lists it with the owner
    `proxenos`, or without an owner, as after a restart of its VM service, while
    this helper process made the VM and still holds it. Any other VM is left alone
    with an `Err`; so is every VM when the list cannot be read, and one whose entry
    another stop has removed or replaced meanwhile. A VM that cannot be ended by its
    id either may run until the helper restarts, and after a restart of Windows' VM
    service until it ends or an administrator ends it. One without an owner that the
    helper does not hold, because both restarted, runs until it ends or an
    administrator ends it. Its sandbox stays ACTIVE and its harness image locked,
    but that lock is proxd's own: a proxd restart drops it. A VM left by a create
    that failed before its row was written has no sandbox to stay ACTIVE: its stop
    is asked three times before the create's error returns, and after that on the
    wall clock's schedule (10 s, doubling to 300 s) until the helper confirms it or
    proxd ends.
  - HCS: a crashed helper's handle close only starts the teardown. A retry that
    finds the VM still listed with our owner ends it by its id; one that finds it no
    longer listed answers `Ok`, which may release the image while the teardown still
    runs.
    The window is about the retry delay plus the helper's restart; it is
    unmeasured.
  - HCS: a helper that accepts and never answers holds the supervisor, and any
    `destroy()` behind it, under the gate until the stop request's 120 s deadline
    (`HelperClient::shutdown_uvm`, the connect included). That is an unconfirmed
    stop: the sandbox stays ACTIVE and the stop can be asked again. A create or
    a start request has no deadline (`future/0090`).
  - AVF: `stop` from `Paused` is assumed allowed (Apple's documentation; no pin
    reaches it). An attempt's gate hold is ≤ 12 s only once the VM's dispatch
    queue answers.
    On all three VM tiers a close then waits for its accept loops to end, at most
    5 s more (`LOOPS_END_BOUND`), before it clears the sandbox's control channel.
  Pinned by `an_unconfirmed_hcs_wall_clock_stop_keeps_the_sandbox_active`
  (refused, closed without a response, nothing listening),
  `a_stop_that_gets_no_answer_ends_and_keeps_the_sandbox_active`,
  `repeated_hcs_wall_clock_attempts_close_the_row_once`,
  `destroy_after_an_unconfirmed_hcs_wall_clock_stop_owns_the_row`,
  `an_hcs_wall_clock_stop_after_an_unconfirmed_destroy_owns_the_row` (an ordering
  pin), `an_unconfirmed_avf_wall_clock_stop_keeps_the_sandbox_active`,
  `repeated_avf_wall_clock_attempts_close_the_row_once`,
  `a_polled_stop_after_an_unconfirmed_attempt_records_the_attempts_reason`,
  `a_destroy_claim_between_avf_attempts_owns_the_row` (the destroy side pinned at
  the gate: an unsigned test builds no AVF VM),
  `a_paused_vm_retries_without_a_tight_loop_and_keeps_its_reason`,
  `a_vm_paused_at_the_wall_clock_records_the_paused_reason`,
  `wall_clock_retry_backoff_table` (now on every lane), and the live
  `vm_wall_clock_exit_cancels_agent_listener`.
  The oom counter is sampled BEFORE the `ExitGate` mutex is awaited
  (`future/0085`): a `destroy()` holding the gate parks the supervisor for as long
  as its teardown takes, and the emptied cgroup
  does not wait. The sample is typed (`OomEvidence`: no cgroup / unavailable /
  observed count) — an unreadable file is NOT a count of zero (the order pinned by
  `the_oom_count_is_read_before_the_exit_gate`, the kinds by `exit_evidence_table`).
- **Supervisor/destroy cleanup ownership is claimed under one per-sandbox
  `ExitGate` mutex.** The active-map entry remains present until either path
  holds `cleanup_in_progress`; under it, `destroy()` rechecks the gate, stops and
  OBSERVES the sandbox with the entry still present, and only on that observation
  (the VM stopped) sets `destroy_owns_cleanup` and removes the
  entry. An unconfirmed stop claims no cleanup ownership and removes nothing;
  it may set the reason hint after a successful signal. Every supervisor
  outcome takes the same mutex before testing the flag, removing the active
  entry, or writing the terminal row/audit event.
  Only the new tries for a row that this first write could not close, and for its
  event, run after the mutex is given back: the entry is gone by then, so no other
  path can claim the row.
  No pre-lock "kill started"
  flag decides terminal ownership: removing the entry or publishing a flag before
  taking the mutex opens a window where both paths can write terminal state, or
  where `destroy()` returns while the supervisor has not actually claimed it.
  `ExitGate.destroy_signalled` is not such a flag: stored under the mutex only
  after a kill call returned Ok, read under the mutex, (on AVF, the stop
  dispatched — `AvfError::sent` — whether or not its handler answered; a
  late-returning dispatch stores from its own task, under the same mutex) and it
  changes only WHAT the supervisor records, never who records it: the reason
  and, when that reason is the `Killed { signal: 9 }` the hint decides, the
  terminal event. That event is then `sandbox.destroyed`, with the capability id
  and reason string of the destroy whose kill was delivered first, stored beside
  the hint (`ExitGate::mark_destroy_signalled`). Three kinds of exit stay
  `sandbox.unexpected_termination`: one whose first delivered kill was a create
  rollback's, which has no record and keeps a later destroy's from being stored;
  one where proxd's wait for every stop known to have been sent ended in AVF's own
  error, which leaves only the hint (a stop whose answer was lost, or whose wait
  ran out of time, counts as delivered); and one whose reason is not the hint's:
  something outranked it (OOM evidence, the wall clock, AVF's `Error` and
  `Paused`), the Firecracker VMM's status was not signal 9 or could not be read,
  or no hint was there when the supervisor closed the row. The loser rechecks and
  becomes an idempotent no-op. **What the winner owns is the ROW, not uniformly the stop or all
  host-state teardown.** One documented divergence:
  - Firecracker, the reap split: `destroy()` owns the kill when it claims first
    and the row, while the supervisor retains `Child` and therefore still
    performs `wait()`. `destroy()` signals and observes the VMM only through a
    pidfd opened at spawn while proxd still owned the un-`wait()`ed child
    (`owed/release-readiness/t11/01`), never by the bare PID: the supervisor
    reaps ungated, and a pidfd keeps naming that one process after its PID is
    reused. It signals the process, not its group — the group is the VMM alone
    (no jailer; the live `live_boot_handshake_exec_and_mac_stack` asserts one
    member), and a jailer is the trigger to revisit. If the wall-clock arm
    signals first, it releases the gate before that wait; a concurrent
    `destroy()` signals the VMM again only if its peek finds it still running;
    one that already exited is the supervisor's, recorded `WallClockExceeded`;
    the gate does not promise exactly one signal. The `wait()` is
    deliberately OUTSIDE the gate — it is unbounded (a
    VMM in uninterruptible sleep, most plausibly behind a hung in-daemon 9p
    backend, never returns) and the gate is what every concurrent `destroy()`
    blocks on. Cgroup removal is supervisor-owned and also outside the gate.
    A pidfd that refuses the signal with `ESRCH` means the VMM is already
    reaped and the supervisor is heading for the gate with the real
    `ExitStatus`, so destroy returns `Ok` WITHOUT claiming (the `future/0087`
    loser shape — the supervisor writes the row from `classify_exit` and emits
    `sandbox.unexpected_termination`, or an earlier destroy's
    `sandbox.destroyed` where the `ExitGate` rule above names that destroy).
    Before signalling, a non-reaping
    `waitid(P_PIDFD)` peek hands a VMM that already exited on its own (reaped
    or still a zombie) to the supervisor the same way, so its real status and
    OOM evidence classify it; an exit between the peek and the signal is still
    recorded as the kill. A retry that comes after an unconfirmed destroy's
    SIGKILL has killed the VMM finds it exited (or reaped) and returns without
    claiming. Unless the `ExitGate` rule above says otherwise, the supervisor
    records `Killed { 9 }` from the hint and audits `sandbox.destroyed` with the
    record stored beside it, so the destroy that killed the VMM keeps its
    capability and reason
    (`owed/release-readiness/t11/06`). A retry that still finds the VMM running
    and then sees it die claims the row and audits its own record. Death is the
    pidfd turning readable within
    `DESTROY_KILL_BOUND`; a timeout or a watch error is unconfirmed (`Err`, the
    row ACTIVE, the entry and its pidfd kept for the retry). On either loser
    shape (`ESRCH` or the peek), destroy may return while the supervisor is
    still in its ungated reap, so a `get_sandbox` can read an
    ACTIVE row for a sub-100 ms window, or up to 5 s longer when an accept loop
    does not end; the row converges without operator action. The tier probes for pidfd
    support at startup (`probe_pidfd`: `pidfd_open` with `PIDFD_NONBLOCK`,
    Linux 5.10, a non-reaping `waitid(P_PIDFD)` and a harmless signal through
    the pidfd); a host without it has no micro-VM tier, named in the posture
    line.
  The `Arc::ptr_eq` "same gate" recheck under the mutex is belt-and-braces,
  not the guard against a replaced sandbox: a `SandboxId` is a fresh v4 UUID
  and every supervisor removes by id, so the entry cannot have been replaced
  by a DIFFERENT sandbox under the same key. It stays because the cost is one
  pointer compare and the alternative is a comment asserting an absence.
- **`SandboxControlHello.nonce` is never persisted to disk.** The daemon's
  `pending_nonces` table is in-memory only; a daemon restart forfeits any pending
  sandbox's nonce, and `reconcile_at_startup` cleans up the orphan on the next
  boot.
- **At startup every Firecracker and AVF row that an earlier proxd left is orphaned
  (`reconcile_at_startup`)**, since v1 has no control-channel re-attach and a survivor
  could not be managed; Firecracker's kill is identity-checked, never a raw `kill(pid)`.
  HCS orphans its rows only once every survivor's stop is confirmed; else all of them
  stay ACTIVE. The next two bullets say more. A row whose kind has
  no backend in this build still decodes and is listed; nothing is stopped for it at startup
  and it is not closed, since nobody saw it end. Exec, attach, signal and destroy on an
  active one answer that the operation does not apply to its kind (`bad_request`);
  destroying a closed one keeps the idempotent success.
- **The Firecracker backend's reconcile is identity-checked scoped kill, then
  orphan (byzantion/8.1, ADR 0023).** An in-process AVF VM dies with the daemon;
  a `firecracker` child need not. proxd ends no VMM when it stops: the VM of an
  idle guest ends itself about a second later, and one whose guest is stuck runs
  on until the next start of proxd ends it (measured 2026-12-24,
  `owed/release-readiness/t11/16`). So
  `reconcile_at_startup` cannot be pure metadata orphaning: the backend spawns the
  VMM into its **own process group** and records `backend_handle =
  fc_<pid>_<starttime>` (start-time from `/proc/<pid>/stat` field 22 — the
  PID-reuse guard); reconcile parses the handle and, per surviving
  `kind = 'native_linux_vm'` row, identity-checks (PID alive AND start-time
  matches) ⇒ `killpg(SIGKILL)` (S5-validated to reap), then marks the row
  `Orphaned` / `daemon_restart` via the shared `orphan_active_rows` body;
  identity-mismatch, dead PID, or an unparseable handle ⇒ straight to orphan,
  never a kill at a recycled PID.
  Reconcile's kill is group-scoped (`killpg`), never a raw `kill(pid)`; its
  identity check and its signal are two steps, so a PID reused between them is
  still signalled — a narrow window, `owed/release-readiness/t11/02` (the
  follow-on is the per-VM scope's identity-checked `cgroup.kill`). The start
  time counts from the machine's boot, so after a restart of the machine a row or
  a record from before it could match an unrelated process with the same PID and
  start time (the same item). `destroy`
  signals through the pidfd it took at spawn instead (the reap split) and
  leaves the reap to the supervisor's `wait()`. The pass runs at every start on
  Linux, also when the micro-VM tier is not offered. A VMM whose create never
  reached its row is found by the record `fc/<sandbox id>/vmm` in the state
  directory, under the same identity check. Only a proxd that dies before that
  record is written, or that cannot write it, can leave a VMM that no start
  finds.
- **Windows reconcile shuts helper-owned UVMs down before orphaning any row.**
  The AutoStart `proxenos-hcs-helper`, not proxd, owns the HCS handles, so a UVM
  can survive a daemon restart. For every parseable `uvm_<guid>` handle,
  reconcile asks the helper to shut the UVM down; an id that Windows does not
  know either is an idempotent success. If ANY request fails, the complete row set stays active
  for a later retry — reconcile never writes `Orphaned` metadata while a known
  UVM may still be running. Only after the whole shutdown pass succeeds does
  the shared orphan body mark rows. Missing or malformed handles name no
  addressable UVM and receive no guessed shutdown target; they are orphaned
  only when the addressable pass succeeds, and stay active with the complete
  row set on a degraded start.
  **A failed pass is a DEGRADED START, not a refusal to start.** The helper is
  an AutoStart service and proxd starts at login, so "the helper is not
  reachable yet" is an ordinary startup race; `HelperClient::call` also
  connects per call with no retry, and a stop request's own 120 s deadline is
  longer than this pass may take. The pass therefore
  retries (`RECONCILE_SHUTDOWN_ATTEMPTS` attempts over the still-failing
  targets, `RECONCILE_SHUTDOWN_BACKOFF` doubling between them, the whole pass
  bounded by `RECONCILE_SHUTDOWN_DEADLINE` so an accepted-but-unanswered call
  cannot hang startup), then returns Ok with a WARN naming the affected sandbox
  ids. `ReconcileReport.probed` still counts every database row examined even
  if the deadline cancels a helper call before later targets are attempted.
  Before returning, reconcile registers every retained row in a process-local
  degraded-survivor map (parseable rows retain their GUID); a later operator
  `destroy()` serializes by row, retries the helper for an addressable survivor,
  and leaves the row active if that retry fails. Refusing to start would strand
  the operator with no control plane; the degraded registry makes that running
  control plane a real cleanup path.
- **The 9 `sandbox.*` audit kinds and their reason strings are append-only.** New
  kinds extend the registry; new reason strings extend the documented sets.
  `sandbox.create_failed` reasons that a backend writes: `fc_listener_bind`, `fc_spawn`,
  `fc_api`; `avf_config_invalid`, `avf_start`, `avf_listener_install`,
  `avf_egress_listener_install`, `avf_inference_listener_install`,
  `avf_agent_listener_install`; `hcs_create`, `hvsocket_bind`, `hvsocket_egress_bind`,
  `hvsocket_inference_bind`, `hcs_start`. Registered, written by no code and never
  reused: `oci_spec_invalid`, `libcontainer_create`, `libcontainer_start`,
  `credential_injection`, `mount_setup`, `nonce_collision`, `nonce_mismatch`.
  `sandbox.exec_failed` reasons: `wall_clock`,
  `entrypoint_disconnected`, `child_spawn`, `internal`, and the three causes
  of a stopped sync exec (`ExecStopCause::reason_str`, 2026-10-20,
  `owed/release-readiness/t13/03`): `client_disconnected`,
  `request_during_exec`, `daemon_shutdown`. `sandbox.signal_sent`
  discriminants: `term`, `kill`, `int`, `hup`, `usr1`, `usr2`.
  `sandbox.unexpected_termination` reason strings come from
  `codec::termination_reason_str`: `graceful`, `killed:<signal>`,
  `memory_limit_exceeded`, `cpu_limit_exceeded`, `wall_clock_exceeded`,
  `fuel_exhausted`, `epoch`, `backend_error:<msg>`, `daemon_shutdown`, `orphaned`.
  `sandbox.orphan_reconciled` reasons: `daemon_restart`; written by no code since
  ADR 0039 and never reused: `pid_dead`, `backend_unreachable`. `metadata_inconsistent` remains RESERVED
  (the keep-healthy classifier that would emit it was not adopted under the 4.7
  orphan-all policy). `audit.exit_code = -1` is the documented sentinel (see the
  `TerminationReason` rule above).
- **macOS daemon↔sandbox vsock ports split control-plane from data-plane: 52000
  control, 52001 egress, 52002 inference, 52007 SSH agent.** The control channel (52000, one per-VM
  `VZVirtioSocketListener`, 4.5c) carries typed control-plane frames; **new
  control-plane operations extend `proto/sandbox_control.proto::SandboxControlFrame.body`
  with new oneof tags, never a new port** — the single control connection already
  multiplexes typed frames cheaply, and a control port would complicate attribution,
  supervision, and teardown without buying isolation (the listener is already per-VM).
  A genuine **data-plane** channel — high-throughput, concurrent, opaque bytes — MAY
  warrant its own per-VM listener: egress (52001, `DnsAllowList` sandboxes only,
  v1.0/3.5) is the first; the **inference channel (52002, broker-targeted recipes
  only, v1.0/7.4)** is the second, on the same justification (concurrent
  HTTP/SSE byte streams that would head-of-line-block control I/O) and the same
  no-handshake attribution model as egress (the per-VM listener is the identity —
  the nonce-handshake bullet below applies to it verbatim). The **SSH-agent channel
  (52007, brokered recipes only, gortyn/3.3)** is the third data-plane listener, on
  a justification of its own — throughput is NOT the argument. Three facts are:
  OpenSSH opens the agent socket once per process and holds it for the session
  with per-CONNECTION state (the verified session-bind destination, the forwarding
  taint), so multiplexing it over the control channel would mean a stream mux
  inside the frame protocol — the framing the pure broker crate refuses; the
  sandbox's `ssh` is the adversary, so its raw bytes must not share the connection
  that carries credential delivery and exec framing (the egress argument below);
  and the guest must expose a filesystem unix socket, which no `oneof` can be.
  The number is UNIFORM across the VM tiers: the Firecracker mux binds the same
  `v.sock_52007` (AVF leaves 52003–52006, the Firecracker 9p share plane's numbers,
  unallocated), so the guest ABI stays constants-only — the entrypoint's
  `AGENT_VSOCK_PORT` mirrors `proxenos_sandbox::agent::AGENT_PORT`, no port crosses
  the wire, no token grammar grew. No nonce, verbatim: the listener is the
  attribution, the guest asserts nothing (a request names a KEY, never a sandbox),
  no secret crosses, the presence capability is re-checked per request by the
  door. The listener set is one authority — the create plan's
  `{52000} ∪ {52001 iff egress wired AND DnsAllowList} ∪ {52002 iff inference wired
  AND the directive} ∪ {52007 iff the agent sink available AND a resolved
  directive}`, `create()` installing the data-plane listeners in a single loop over
  it — pinned by `avf_listener_set_table`.
  Multiplexing egress over the control channel was rejected
  (`phase-3-design-notes.md` §4) because it would both **starve control I/O**
  (head-of-line-blocking exec behind a bulk download, after reinventing a stream mux
  inside the frame protocol) **and expose control-frame integrity to the tunnelled
  byte stream** (credential delivery + exec framing would share a connection with
  attacker-influenced raw bytes); a separate listener keeps the most sensitive channel
  clear of the most exposed one. **Opening any further port requires the same
  data-plane justification** — a documented design decision, never casual; the default
  for new operations remains "extend control frames." Phase-4 PRD line 432's "syscall
  dispatcher" forward declaration is load-bearing for the control-channel half.
- **The egress channel has no nonce handshake — by design.** On the control channel
  the guest *asserts* its identity (`SandboxControlHello{sandbox_id, nonce}`) and the
  nonce binds that claim against impersonation. The egress guest never names itself: it
  opens the per-VM listener and sends a raw `CONNECT host:port`, and the daemon
  attributes it from the listener's own captured `sandbox_id`. There is **no claim to
  forge, so no nonce to verify.** Every backend's egress is **per-sandbox by
  construction** (a per-VM listener), and egress
  carries no secrets (CONNECT-passthrough) and no
  authority (it cannot issue control ops) — its security is the per-connection policy +
  capability re-check at the proxy, not channel authentication. **Add a handshake only
  if** egress lets the guest assert an identity/selector, OR egress becomes
  secret-carrying (e.g. MITM, v1.x), OR CIDs ever become reusable within a daemon
  lifetime (today they are monotonic per process and the listener is aborted on
  teardown). **The inference channel (v1.0/7.4) inherits this verbatim** — it is
  per-sandbox by construction on every backend (the per-VM 52002 listener), the guest asserts nothing on it, and the daemon binds
  `Attribution::Sandbox(id)` structurally at the listener. Client-supplied auth on the
  channel is ceremony that dies at ingress, never an identity claim.
- **Network egress is the sole BYTE-STREAM off-box path; DNS is closed by construction,
  not by a resolver (v1.0).** A `DnsAllowList` sandbox has **no ambient network**: Linux
  and macOS run it in a guest without a network card (only `lo`). The
  **sole** off-box path for a byte stream is the in-guest `HTTPS_PROXY` relay
  (`127.0.0.2:3128`, brought up by the entrypoint) → the per-sandbox daemon egress proxy
  (port 52001 of the VM's own channel).
  **The ONE exception, and it carries no byte stream (gortyn/4.3).** A sandbox whose
  SPEC carries a forwarding agent mount (a recipe's `agent_forward_target`, or a raw
  create's `forward_target_device_uuid` + `forward_capability_id`) reaches a SECOND
  off-box path: the forwarding agent door, whose requests cross `proxenos/ssh-agent/1` to
  another seat. It is not a hole in
  the rule above and does not widen it, for four structural reasons, each pinned. It is
  MESSAGE-TYPED, never a tunnel: only whole ssh-agent protocol messages cross — an
  identities request, a sign request, a served session-bind — and the key-holding seat is
  the sole authority parser; a forbidden type, a malformed to-be-signed blob or a tainted
  connection is refused locally with ZERO frames on the wire (P4-38). It is
  SPEC-DECLARED and capability-gated twice: the mount exists only because the sandbox's
  spec names a target — a recipe's, for which `recipe_launch` pre-issues exactly
  `AgentBrokering` + `AgentForward{[that target]}`, or a raw create's, whose supplied
  tag-29 capability is value-checked at create against `AgentForward{[that spec's
  target]}` (P4-34b) — and BOTH are re-checked per request at the door's one capability
  site, with the required value always the exact one-element set (an empty requested set is the
  lattice bottom and would pass against any held forward capability). Its DESTINATION is
  not chooseable by the sandbox: the target is a device uuid fixed in the spec at create
  and checked against the capability, never a host the guest names — unlike egress, where the
  guest picks the host within the allow-list. And it grants the sandbox NO authority it
  did not already have locally: the same door with no target reaches this seat's own
  agent, and the signature verdict stays the TARGET seat's alone, enforced at every
  posture. The daemon, not the guest, holds the mesh identity throughout; the sandbox's
  only byte-path to the daemon remains its per-sandbox listener (ADR 0007 D1).
  **Fleet seats ride the one path (gortyn/phase-5).** A CONNECT to `<uuid>.mesh` is
  egress, not a second path: the guest's door is unchanged (in-guest relay → its
  per-sandbox egress listener), the guest asserts nothing, the proxy terminates nothing,
  and the daemon holds the mesh identity. What differs is resolution. The proxy claims
  the WHOLE `.mesh` suffix, normalized exactly as the policy matcher normalizes a
  target, whatever the port or the admitting label, and a claimed host resolves by
  MEMBERSHIP through the dialer the host's tag-102 door uses — NEVER the system
  resolver, with no fallback (gortyn/phase-2 decision 8's "mesh or nothing"). It does
  not widen the rule, for five reasons, each pinned. It is SPEC-DECLARED and gated
  twice per CONNECT: row 6 re-checks the `NetworkPolicy`, then row 6a the registry-held
  `SshDial` for EXACTLY the one seat row 5 admitted (`recipe_launch` pre-issues it over
  exactly the recipe's declared seats; a raw create cannot declare a seat at all,
  gortyn/5.1 P5-12). The destination is one exact uuid checked as an identity, never a
  glob: row 5 admits a `.mesh` request only if the host is a canonical `<uuid>.mesh`,
  the port 22, the admitting protocol `Ssh`, and EVERY `.mesh` row of the registered
  policy passes the shape rule — meeting a malformed row means a bypass, so every
  `.mesh` CONNECT of that policy fails closed (P5-1a, P5-2a). It is passthrough: the
  splice carries the guest's own ssh transport. It exists only at posture `on` — a
  recipe declaring a seat launches only on a seat armed `on` (P5-13), where the
  per-destination `ssh-signing` record binds every sign the brokered agent serves. And
  it confers no authority beyond the launcher's session-bound pre-issue: the target
  admits the stream under its existing `ssh-admission` record for this seat, which
  attributes by device only (`future/0166`). The branch's LOCAL rungs, each a `403`
  before `allowed` with no mesh contact, run in order: 6b the seam unset
  (`mesh_unavailable`), 6c this seat's own device (`mesh_self_target`), 6d no pin
  (`mesh_seat_unpinned`) or a pin-store read fault (`internal`, never an absent pin),
  6e the per-sandbox cap, then the per-target cap (`mesh_stream_limit`,
  `mesh_target_stream_limit`, below). Step 8 dials and then verifies
  the served host keys with `SshPinStore::verify_only`, which never writes a pin. Every
  step-8 failure answers after `allowed` with an unclean zero-byte close, the admitted
  stream dropped pre-splice, and a status line built from the failure's CLASS alone,
  never its message (`future/0214`): the target seat's refusal is `403 Forbidden
  (proxenos: mesh_target_refused)`; a mismatch or a pin removed after the pre-check is
  `403 Forbidden (proxenos: mesh_host_key_unverified)`; a dial failure or a verification
  fault is `502 Bad Gateway (proxenos: mesh_dial_failed)`. None points at the egress
  notice: no denied row is written. `MESH_DIAL_PHRASE_TOKENS` is append-only
  (`every_mesh_dial_class_names_one_closed_token`,
  `a_mesh_dial_failures_message_never_reaches_the_status_line`).
  Pinned by `row_five_never_reaches_the_dialer`,
  `row_6a_requires_exactly_the_requested_seat`,
  `the_local_rungs_refuse_before_allowed_and_never_dial`,
  `step_8_refuses_after_the_dial_and_never_writes_a_pin` and the nine `two_door_*`
  tests (gortyn/5.3); evaluated live on AVF and on the Linux container tier of that time
  (`results/M5.4-real-fleet.md`).
  **Allow-listing is enforced at the proxy, by hostname** — it parses `CONNECT host:port`,
  matches `host` via `NetworkPolicy::permits` (`proxenos-capabilities/src/policy.rs`; the
  host grammar of `DnsHostPattern::parse` applies to the matched name: a name with an empty
  label or a character outside `[a-z0-9.-]` matches nothing), then — after the capability
  rows and before `allowed` — resolves it ONCE daemon-side, judges every address (any
  always-deny address ⇒ `destination_address_forbidden`; any private address with no
  admitting destination's `allow_private_addresses` ⇒ `destination_address_private`; no
  answer (or none within `RESOLVE_DEADLINE`) ⇒ `dns_resolution_failed`), and dials only the judged addresses. `.mesh` names
  never resolve. **The resolved-address floor (future/0158, 2026-10-29).** The
  always-deny set has no override: loopback, all of `0/8`, link-local, multicast,
  broadcast, their IPv6 counterparts, and the IPv4-mapped, IPv4-compatible and NAT64
  well-known forms of any of them (`proxenos-capabilities/src/address.rs`, the ONE set,
  read at dial and at the write doors). One forbidden address anywhere in an answer
  refuses the whole name. `allow_private_addresses` is the wider value: a child
  destination may carry it only when its subsuming parent does. A destination naming
  `localhost` (label-anchored) or a literal always-deny address is refused at the write
  doors, never at decode; an update judges the destinations it adds or changes; an
  attenuation judges the destinations its child adds or changes beside its parent; a stored
  row it leaves unchanged is kept, still lists, and is refused at dial. A revocation or expiry that
  lands during resolution is judged before `allowed`; the pre-`200` re-judge still
  covers the connect. Pinned by
  `a_name_resolving_to_the_metadata_address_is_refused_before_allowed`,
  `a_mixed_answer_is_refused_whole_in_either_order`,
  `a_revocation_during_resolution_is_refused_before_allowed`,
  `an_admitted_seat_never_reaches_the_resolver`, and `address_floor_table`,
  `write_address_table` and `host_grammar_table` with their property twins. Full treatment:
  `network-policy.md` §"The resolved-address floor". **No daemon-side or in-guest DNS resolver, and no nftables, ship in
  v1.0.** DNS is closed by the no-route posture: a proxy-aware client never resolves
  in-guest (it sends `CONNECT host` and the daemon resolves); a non-proxy-aware client's
  resolution attempts fail immediately (ENETUNREACH/ECONNREFUSED — no route off-box), so
  the DNS-exfiltration channel the original design's NXDOMAIN resolver guarded is already
  closed. This supersedes the veth + nftables + daemon-side-UDP-resolver design sketched in
  `phase-3-network-policy.md` / `phase-3-design-notes.md` §2–§3 (the as-built 3.4/3.5 egress
  diverged; 3.6 reconciled the docs). **Reserved for v1.x** (each a documented add-on, not a
  casual change): (a) a DNS-based **transparent proxy** — synthetic-loopback answers + an
  in-guest interceptor — to let *non-proxy-aware* clients (e.g. Node `fetch`/undici, which
  ignore `HTTPS_PROXY`) egress; and (b) a `network.dns_query` audit kind. **Revisit
  trigger (restated by ADR 0037):** a first-class harness whose transport ignores the
  proxy env AND has no proxy affordance of its own (an embedded libgit2/libssh2 git
  transport would meet it; OpenSSH does not — `ProxyCommand`) — until then proxy-env
  coverage plus the injected client plumbing is sufficient and intentionally minimal.
  **The one path carries EVERY declared protocol (ADR 0037, gortyn/3.2).** The proxy
  admits `CONNECT host:port` under the first declared protocol that admits `(host,
  port)` in port-affine order (the protocol whose scheme default equals the port, then
  `Https`, `Ssh`, `Http`, `Tcp`) and records that protocol in the `protocol` field of the
  `network.*` rows and the `network_connections` mirror; it never classifies the stream.
  The label is the recipe author's DECLARATION and the scheme-default-port macro; host
  and port are what is enforced — a bare `Https` admits nothing on 22, `Https` with
  explicit `ports: [22]` is admitted and audited as `https`/22, never relabeled; a
  nonstandard SSH port is declared as `Ssh` with explicit ports. `allow_http` still
  gates `Http`; `Tcp` still needs explicit ports. These examples are for ordinary
  destinations. A `<uuid>.mesh` destination satisfies the shape rule instead (gortyn/5.1
  P5-1a): one canonical uuid, `Ssh` only, port 22, never a glob. A legacy row that breaks
  it stays readable in listings but is refused at use — row 5 fails every `.mesh` CONNECT
  of that policy closed — and none of the general examples above admits it. The in-sandbox client is captured by
  PLATFORM PLUMBING, never recipe content: the image's `/etc/ssh/ssh_config.d/` drop-in
  `Include`s a per-sandbox `/run/proxenos/ssh_config` (`ProxyCommand` → the in-guest
  relay through `proxenos-agent-entrypoint --egress-connect`, `StrictHostKeyChecking
  yes`, `IdentityAgent` = the brokered socket iff present) and a per-sandbox
  `known_hosts` DERIVED from the operator's own trust store filtered to the declared
  `(host, port)`s — written for every `DnsAllowList` sandbox. For a declared
  `<uuid>.mesh` seat the daemon's pin store is the ONLY positive source (gortyn/5.2
  P5-3b): the seat's line is its pin line as written, the operator's store contributes
  only its `@revoked` lines, and no wildcard or `@cert-authority` line vouches for a
  seat. The rule holds over the WHOLE emitted file: in a policy declaring a seat, an
  operator positive kept for another destination that would match `<uuid>.mesh` or
  `<uuid>.mesh.` crosses with `!<uuid>.mesh,!<uuid>.mesh.` appended for EVERY declared
  seat — a guard, never a removal, so its ordinary trust and blocking are unchanged —
  and a seat-matching hashed positive is withheld. For an ordinary destination a
  verdict the source refuses stays refused; for a seat the pin store governs, and an
  operator line can refuse a seat's key but never vouch for it. An unpinned seat gets no
  line and WARNs its remedy (dial it once from the host, `ssh <uuid>.mesh`, then
  relaunch). Pinned by `a_declared_seat_is_trusted_by_its_pins_alone`,
  `a_guarded_line_keeps_blocking_the_bare_fallback` and
  `mixed_destinations_keep_every_ordinary_lookup_and_trust_seats_only_by_pins`. The
  files are 0644 on the guest's own tmpfs
  and guest root can replace them. These client defaults bound no authority: the proxy
  and the signing broker's destination check are the controls; never
  `StrictHostKeyChecking no`, never a sandbox-side TOFU. A refused target has no
  admitting protocol: its rows carry the scheme-default macro's label (`:22` →
  `ssh`, `:443` → `https`, else `tcp`). The
  admission rule is pinned by `admitting_protocol_table` and, at the proxy, by
  `ssh_destination_is_admitted_and_audited_as_ssh`.
- **Every egress connection is bounded in time before its decision and in count for
  its whole life.** The `CONNECT` head read carries ONE wall-clock budget
  (`HEAD_READ_DEADLINE = 30s`, `egress/mod.rs`) rather than a per-read timer, because
  `MAX_HEAD_BYTES` is a SIZE bound that a client sending nothing (or one byte an hour)
  never reaches — pre-hardening such a client pinned a descriptor and a task for the
  daemon's lifetime, leaving no audit or `network_connections` trace because both are
  written after the parse. Elapsing is a plain drop: the connection never reached a
  decision, so no audit kind is minted and none is needed. The resolution a non-`.mesh`
  request makes before `allowed` (row 6f) carries its own wall-clock budget
  (`RESOLVE_DEADLINE = 30s`, `egress/mod.rs`), the same value as the head's: the system
  resolver's budget is the OS's (glibc measured 10 s per query name × the search list on
  odin, 2026-11-03) and the proxy does not rely on it. Elapsing is
  `dns_resolution_failed`, answered `502` like any resolution failure. The lookup is not
  cancelled: it keeps the connection's `MAX_INFLIGHT_EGRESS` permit until the OS resolver
  gives up, so concurrent lookups never exceed the cap. Separately the proxy serves at
  most `MAX_INFLIGHT_EGRESS = 256` connections concurrently, on ONE daemon-wide semaphore
  acquired synchronously by every transport's accept loop BEFORE attribution, stream
  wrapping, or task spawn (macOS vsock 52001, Firecracker
  `v.sock_52001`, Windows HvSocket). All call the same `try_acquire_connection`
  primitive, so the bound cannot drift per backend. The permit is held for the connection's WHOLE life,
  tunnel included, because `copy_bidirectional` is unbounded in time too; a connection
  past the cap is dropped without a status line rather than queued, since queueing would
  leave the queued connections holding the descriptors the cap exists to bound. A tunnel
  ends with its sandbox: every backend takes the sandbox's policy out once it has seen the
  sandbox end, or when its create fails, and a tunnel that is still open 5 s later
  (`SANDBOX_END_GRACE = 5s`, `egress/mod.rs`) is cut, one to a silent server too. A
  Windows VM that stops by itself is seen only at its wall clock or a destroy
  (`owed/release-readiness/t7/16`). Pinned by
  `a_tunnel_may_outlive_its_sandbox_by_five_seconds`,
  `a_tunnel_to_a_silent_server_ends_with_its_sandbox`,
  `a_tunnel_whose_client_is_gone_ends_with_its_sandbox`,
  `a_tunnel_whose_server_closes_after_the_sandbox_ends_clean`,
  `a_mesh_tunnel_ends_with_its_sandbox`,
  `a_replaced_policy_ends_the_tunnels_of_the_old_one` and
  `another_sandboxs_tunnel_goes_on`. The semaphore is shared by every sandbox, so this is
  a cross-sandbox bound.
  A `.mesh` CONNECT is bounded a third time, per SANDBOX (gortyn/5.3 P5-7): at most
  `MESH_STREAM_LIMIT = 4` concurrent `.mesh` streams, one `Arc<Semaphore>` on the
  sandbox's `RegisteredPolicy` shared by every clone. The slot is taken LAST of the
  local rungs (6e), so a refused request never holds one, and never queued — over the
  cap is a `403 mesh_stream_limit` before `allowed`. It is an OWNED permit that moves
  into the dial's detached work and then the stream guard, so it is held until the
  stream drops, released at once for a caller cancelled before the dial is enqueued,
  and released on any step-8 refusal. The number is 4× `remote-gate`'s peak, which
  gortyn/5.4 MEASURED live at 1 (`results/M5.4.jsonl`), and at most 40% of a target
  sshd's stock `MaxStartups` of 10. It bounds a sandbox, not a seat, so a
  fourth bound is per TARGET: all sandboxes of a seat together, whichever proxy serves
  them, hold at most `MESH_TARGET_STREAM_LIMIT = 16` `.mesh` streams to one target seat,
  a slot taken right after the sandbox's own and held as long, and over it the CONNECT is
  a `403 mesh_target_stream_limit`. The host's own SSH to that target shares one
  connection with them, and 24 full streams that nobody reads hold up all the others on
  it, a new `ssh` included (`MESH_CONNECTION_WINDOW`): 16 leave the host 7. A sandbox's
  tunnel that ends other than by the end of both directions resets its stream, and a
  target lets go of a stream whose dialer is gone, even while its `sshd` reads nothing:
  so what the target has not read does not stay in that connection's window. A stream that
  is cut goes at once; after an ordinary end the target's `sshd` has 5 s to read the last
  bytes. The host's own streams have no such bound: suspended `ssh` clients count towards
  the 24. A seat that does not answer holds a slot for up to about 40 s, one that stalls
  after its handshake usually for up to about 100 s (`future/0165`). Pinned by
  `the_fifth_concurrent_mesh_stream_is_refused_and_a_close_frees_a_slot`,
  `a_second_sandbox_is_unaffected_by_the_firsts_cap`,
  `a_slot_cancelled_before_enqueue_frees_at_once`,
  `sandboxes_together_hold_at_most_sixteen_streams_to_one_target`,
  `a_tunnel_cut_short_resets_its_mesh_stream`,
  `a_target_lets_go_of_a_stream_whose_dialer_is_gone`,
  `a_dialer_that_ends_and_leaves_loses_no_byte_and_closes_clean`,
  `a_destination_that_never_reads_is_let_go_after_the_dialer_has_left`,
  `a_destination_that_writes_after_the_dialer_has_left_still_gets_every_byte`,
  `only_a_refused_relay_drops_its_stream_without_an_end` and
  `a_stream_that_is_cut_asks_for_a_reset`.
  Independently, each Unix IPC listener reserves one emergency descriptor and drops it
  immediately around UDS/vsock accept, giving the already-queued peer a best-effort
  opportunity to be adopted instead of losing the readiness edge (and on macOS the peer
  itself). It is not a guarantee: the freed slot is
  unprotected between the drop and the syscall, and the reserve is per-listener while
  the descriptor table is per-process. The next accept backs off until the reserve can
  be reopened; a reopen that fails for a reason capacity cannot fix (`ENOENT`/`EACCES`
  on `/dev/null`) degrades to accepting UNRESERVED — the reserve is defence in depth,
  and every reserve-management error substituted for the accept result is an exhaustion
  errno, so that error cannot classify `Fatal` and take the listener down. An error from
  the actual accept operation is preserved and may intentionally classify `Fatal`. The
  raw per-VM listeners share the same reserve,
  classification and backoff through `proxenos_ipc::UnixAcceptSupport` (gortyn/3.2
  re-review — before it an `EMFILE` ended the loop and, for control, the sandbox's only
  door); pinned by `control_mux_recovers_descriptor_exhaustion_before_the_entrypoint_hello`
  and `agent_listener_recovers_descriptor_exhaustion_without_cancelling_held_clients`. The
  HOST agent door's loop (gortyn/4.4, `host_door::run_door_accept_loop`) adopts the
  same support and the same rule — a transient fault or exhaustion never ends it, a
  fatal one ends it at WARN (`a_fatal_accept_fault_ends_the_loop`) — and lives in the
  daemon's `tasks` set, so the shutdown drain covers it and its identity-checked
  unlink runs before the store closes (`shutdown_ends_the_loop_and_unlinks_the_socket`,
  `the_local_seat_check_precedes_the_bind_in_main`). Its uid gate is NOT an accept
  fault: every refused peer is WARNed with its uid and counted separately
  (`every_refused_peer_is_counted`). The
  Firecracker per-VM mux loops (control, egress, inference, drop, 9p share)
  adopt the same support (`future/0089` — before it they
  ENDED on any accept error at `debug!`, below the daemon's `info` default):
  a transient fault or exhaustion never ends a loop, and a fatal fault
  ends it at WARN —
  never below the daemon's default level. The 9p share's loop also ends, by
  design, with its share's one connection. The macOS per-VM loops accept on
  AVF's own listener, whose only error
  is "listener closed" (the VM's delegate channel is gone), so they end on it — at WARN,
  nothing to classify; the Windows per-UVM loops classify `WSAGetLastError` through
  `proxenos_hcs::classify_accept_error` (`WSAEMFILE`/`WSAENOBUFS` back off,
  `WSAECONNRESET`/`WSAECONNABORTED`/`WSAEINTR` retry, else fatal). Pinned by
  `inference_mux_recovers_descriptor_exhaustion_without_losing_queued_peers`,
  `drop_loop_survives_descriptor_exhaustion`,
  `p9_share_accept_loop_survives_descriptor_exhaustion`,
  `p9_share_takes_one_connection_for_the_life_of_a_vm` (the share's loop ends
  with its one connection),
  `inference_mux_ends_on_a_fatal_accept_fault_with_a_warn` (the level itself),
  `egress_mux_recovers_descriptor_exhaustion_and_serves_the_queued_peer`,
  `egress_mux_ends_on_a_fatal_accept_fault_with_a_warn` and
  `hvsocket_accept_fault_table`; the hermetic fatal injection is a connected socket
  pair posing as the listener (`accept(2)` ⇒ `EINVAL`), because `shutdown(2)` on a
  real listener leaves tokio's non-blocking accept parked on `EAGAIN` forever. The
  sibling per-sandbox inference plane was already bounded (`mpsc::channel(16)` +
  `try_send`); egress was the asymmetric omission. **Revisit trigger:** a legitimate
  workload refused at the cap means the number is wrong, not the rule — raise
  `MAX_INFLIGHT_EGRESS` against the daemon's descriptor budget, never remove the
  semaphore.
- **v1.0 egress is CONNECT-passthrough only; MITM deep-audit is deferred to v1.x and
  refused at sandbox-create.** The proxy reads the `CONNECT host:port` line, enforces
  policy by hostname, then splices bytes (`copy_bidirectional`) — it **never terminates
  TLS**, so it never sees Authorization headers or request/response bodies. A refusal
  is the proxy's own reply before any splice (`future/0214`): `403 Forbidden` (`502 Bad
  Gateway` where a later attempt may pass) whose reason phrase is `(proxenos: <reason>)`,
  plus `; why: /run/proxenos/egress-refusal` where the notice is written and the guest
  can hold it (never on HCS), and no body, where `<reason>` is a registered network
  denial reason or a `MESH_DIAL_PHRASE_TOKENS` token and never a host or any byte the
  sandbox or a peer chose. It reads and writes no tunnelled byte, so it is not MITM
  (`no_refusal_site_answers_with_a_bare_status_literal`). This is the
  credential-safety posture: brokered credentials and the egress path coexist precisely
  because the proxy cannot read the encrypted stream. `NetworkPolicy.mitm_enabled` (the
  reserved TLS-terminating mode, `NetworkPolicyProto.mitm_enabled = 3`) is **not
  implemented in v1.0** — leaving the flag unhandled would silently downgrade a deep-audit
  request to plaintext passthrough, so `create_sandbox_in_process` (reached from the wire
  create and from `recipe_launch`) **refuses** any
  `DnsAllowList` create whose policy sets `mitm_enabled = true` with `bad_request`
  ("mitm_enabled is reserved for a future release …"), *before* the backend-availability
  guard (host-independent; hermetically tested by `sandbox_e2e.rs::sandbox_management_through_ipc`
  case (d)). The wire field + the `mitm_with_brokered_credentials` denial reason stay
  reserved (append-only), so the engine is a **non-breaking** v1.x addition. The deferred
  design — CA generation + on-disk key, per-host cert minting, TLS termination at the
  splice point, CA injection + guest trust-store wiring on both backends, the
  brokered-credentials conflict check, and the body-recording flag — and its rationale (a
  daemon-held CA private key is a categorically new at-rest asset that can forge trust for
  *any* host; the outbound leg MUST verify upstream certs or it becomes a downgrade vector;
  the macOS half fights the read-only-rootfs posture this file otherwise preserves; it
  deliberately erodes the credential-safety differentiator) live in
  [`docs/future/0013-mitm-deep-audit-mode.md`](../future/0013-mitm-deep-audit-mode.md).
  **Revisit trigger:** a concrete deep-audit requirement whose owner accepts the
  no-brokered-credentials tradeoff. Capability issuance/attenuation is unaffected — a grant
  carrying `mitm_enabled = true` is valid but inert (any create under it is refused by the
  guardrail), and the lattice direction (a non-mitm child ≤ a mitm parent) already holds.
- **The four `network.*` audit kinds and their denial-reason strings are append-only.** The
  kinds are `network.connection_{attempted,allowed,denied,closed}`
  (`proxenos-audit/src/lib.rs`), emitted across one connection's life sharing a single
  `event_id`; the denial reasons are the canonical `NETWORK_DENIAL_REASONS` set
  (`destination_not_in_policy`, `protocol_not_allowed`, `capability_revoked`,
  `capability_expired`, `policy_disagrees_with_capability`, `mitm_with_brokered_credentials`,
  `bandwidth_exceeded` (reserved — v1.0 doesn't enforce it), `dns_resolution_failed`,
  `destination_unreachable`, `internal`, the `.mesh` branch's five: `mesh_unavailable`
  (gortyn/5.1), `mesh_self_target`, `mesh_seat_unpinned`, `mesh_stream_limit`
  (gortyn/5.3), `mesh_target_stream_limit` (`future/0165`, appended 2026-12-24), and
  the resolved-address floor's two: `destination_address_forbidden`,
  `destination_address_private` (future/0158, appended 2026-10-29; the same change first
  emits `dns_resolution_failed`). Renaming or removing either a kind or a reason is
  forbidden; new ones may be appended. `network_denial_reason_strings_round_trip` is the
  tripwire, and these four kinds are the network-policy slice of the audit-kind total counted
  above. The full subsystem treatment is `docs/architecture/network-policy.md`.
- **The two `agent.*` audit kinds and the `agent.connection_closed` reason set are
  append-only, and the door's refusal is single-sited (gortyn/3.2).** The kinds are
  `agent.request` (every judged request — served, refused, denied — with the parsed
  context, the grant reference, `posture`, timing; never protocol bodies) and
  `agent.connection_closed` (`reason` ∈ `eof | framing | io | sandbox_closed |
  capability_denied | mesh_closed | door_closed` — `mesh_closed` appended at
  gortyn/4.2 for the carrying stream or connection ending, `door_closed` at
  gortyn/4.4 for the HOST door's shutdown, which has no sandbox to have
  closed — the request count, the duration). The code-side list
  (`AGENT_CLOSED_REASONS`) is held in lockstep with the proto's own reason
  comment by `the_closed_reason_vocabulary_is_declared_in_lockstep_with_the_proto`,
  and every declared reason has a counted writer
  (`every_declared_close_reason_is_reachable_and_the_writers_are_counted`);
  THIS sentence and the key-holding seat's test-local list are bound by
  neither (`docs/future/0126`);
  renaming or removing either a kind or a reason is forbidden, new reasons may
  be appended. **gortyn/4.2 appended FIELDS to both payloads and reasons to
  `agent.request`, and no KIND: the total stays 60.** The request row gained
  `peer_device_uuid` 27, `direction` 28 (`served | dialed | empty`, the
  `ssh.stream_closed` vocabulary), `correlation_id` 29 (recorded only when
  CANONICAL — it is a dialer assertion, not required unique even across
  simultaneous streams), `peer_attested_sandbox_id` 30 and
  `peer_attested_recipe_content_hash` 31 (recorded, never an authorization
  input), `forward_capability` 32 (gortyn/4.3's), `optional uint64
  request_index` 33 (per STREAM, from zero), `optional uint32 suppressed`
  34 and `presenting_endpoint_id` 35 (the TLS-verified connection peer, hex;
  empty off the mesh); the closed payload gained 6–8 (the same
  peer/direction/correlation three) and `presenting_endpoint_id` 9, which is
  the close row's ONLY authenticated attribution, since its `connection_id`
  join fails exactly when cancellation or the refusal budget removed the
  request rows; `GrantDeniedPayload` gained `suppressed` 7. **The stored
  endpoint decides nothing.** The session keeps the endpoint for the close
  row, and that is a TRANSPORT fact rather than an authorization one:
  decision 3 forbids caching a resolved requester because a newer set may
  re-bind an endpoint to another device, while the endpoint itself is what
  TLS authenticated and cannot be re-bound. That holds only while nothing
  reads it to decide, which is pinned by
  `a_close_row_names_its_peer_by_endpoint_and_that_endpoint_decides_nothing`
  (it re-binds the endpoint to a device no record names and requires the
  very next request to be refused). A close row's `peer_device_uuid` stays
  empty: guessing one is the cached-requester bug. Both `suppressed`
  scalars carry EXPLICIT presence, because zero is meaningful — `Some(0)`
  means a budget ran and withheld nothing, `None` means none ran, and a served
  row must say `None`. The mesh tenant's rows carry ALL-`None` actors with
  attribution in-payload (the `ssh.stream_closed` served-row precedent): a
  local session in the actor columns would be a lie, since no session on this
  seat drove the request. **One registered reason array** lives in
  `proxenos-audit` and is held in lockstep with the broker crate by a
  source-SCRAPE test rather than a shared const, because P4-31 forbids
  touching the protocol-core crate; the seven strings that are NOT the
  broker's are listed at the array. `capability_denied` has
  exactly ONE producer per payload (`proxenos-daemon/src/agent.rs`) — a second producer
  collapses the G1 rig's discrimination: the presence capability (`agent_brokering =
  28`) is re-checked at EVERY request inside the drain loop, after the pure driver has
  classified the frame and before any upstream contact or grant verdict, independent
  of posture; a hoist to once-per-accept, a cache, or a posture guard is the regression
  pinned by `revoked_presence_capability_refuses_existing_sockets_before_upstream` and
  the G1 rig's held-connection assertion, and the refused row's `message_type` is
  reconstructed from the driver's step by an exhaustive match (a new `Step` variant
  fails the build, never defaults). Attribution is the listener's `AgentScope`, fixed
  at create — no protocol byte and no peer credential names a sandbox (the
  attribution-by-listener posture in `sandboxing.md`). **The HOST agent door
  (gortyn/4.4) is the one door with no sandbox attribution**: its rows name
  the seat's OWNER user with no session, no task and an EMPTY `sandbox_id`
  (never a nil uuid), and its open frame carries no attestation slot — which
  lets the key-holding seat read an absent slot as "host-side or unattributed".
  Here "host-side" names the dialing daemon's runtime-directory reach, not proof
  of an unsandboxed caller: an operator can expose that directory through a
  bind, including read-only, and N12 WARNS at create without refusing it. A
  guest on Firecracker or AVF does not reach the door that way (measured
  2026-12-26). Its only gate is uid equality, and so the door
  lives beside the IPC socket in the runtime directory. Configuring the door refuses startup
  when that directory is lexically at or under state, removing the routinely
  shared state directory from the exposure (the comparison is lexical, so an
  alias of either directory is not seen;
  admission was MEASURED through a read-only state-dir bind before the move,
  `docs/prds/gortyn/results/M4.4-door-location.md`). The owner is read at the
  connection's entry, so even a connect-and-close with no request names it on
  the close row (`a_host_connection_that_asks_nothing_still_names_the_owner_on_its_close_row`). A refused ACCEPT (the sandbox's
  own queue full, or the door closed) drops the stream and logs — WARN once per
  listener, then debug — with no audit row (no connection id exists yet) and no idle
  read deadline by decision (gortyn/3.2 S9: OpenSSH's agent has none, and a client that
  opens early and signs late would break). **The VM tiers (gortyn/3.3) add no
  authority and no kind.** The agent channel is the fourth per-sandbox channel on
  EVERY tier — AVF the per-VM vsock 52007
  listener, Firecracker the `v.sock_52007` mux (bound BEFORE `InstanceStart` iff the
  directive; an unrequested channel has NO listener) — and on every tier the
  listener is the ONE production `AgentScope` constructor
  (`native_macos_vm.rs`, `firecracker.rs`), fixed at create after the `sandboxes`
  row exists, never reachable from a guest byte or a peer credential;
  Firecracker runs `run_uds_agent_listener_loop` on the mux `UnixListener`, AVF runs the inference loop's vsock shape with the same
  WARN-once-then-debug refusal. In a VM guest the socket is the entrypoint's relay
  arm, not a binary and not a CLI mode: `PROXENOS_AGENT_LISTEN=/run/proxenos/agent.sock`
  (honoured on the VM transports ONLY; `agent_listen_path_is_honoured_on_vm_transports_only`) binds a 0600 unix
  socket at the canonical path (bind under a sibling temp name, chmod, rename;
  the temporary name can be visible with a wider umask-derived mode before chmod,
  within the guest's one root trust domain). It splices each client to vsock/mux
  52007 with no agent-protocol parsing. The daemon broker drives at most 32
  connections and queues 32 more per sandbox; a refused push drops the stream.
  This bounds broker admission; the AVF transport's accept callback is bounded
  in front of it at the SAME depth (`AGENT_QUEUE_DEPTH` — each AVF port's
  backlog is its consumer's own admission depth; the `objc2-virtualization`
  bullet below) and
  the Firecracker mux is an ordinary `UnixListener` with the IPC descriptor
  reserve; neither bounds the guest threads and dials created before admission —
  the guest has no connection cap, in its one root trust domain.
  When the daemon-to-client copy ends at EOF or an I/O error, the agent relay
  closes BOTH directions of the guest socket, so an idle client cannot retain
  a worker waiting for client input. Egress and inference retain their
  TCP write-side half-close. The agent relay's ABSENCE fails closed — no socket
  ⇒ no `IdentityAgent` target ⇒ no key. Both env vars (`PROXENOS_AGENT_LISTEN`,
  `SSH_AUTH_SOCK`) are injected iff the spec carries a RESOLVED `AgentSocket`
  directive, retain-then-push
  so each appears exactly once (`avf_agent_env_table`, `create_binds_the_agent_mux_iff_the_directive`);
  the create-time gate: a sink without an
  upstream (`ssh_agent_socket` unset) or an unresolved presence capability refuses
  `unavailable`, typed, before any VMM or hypervisor call, on every tier
  (`avf_agent_gate_table`, `create_refuses_the_agent_directive_without_an_upstream_or_a_resolved_capability`);
  no `DaemonSocket` precondition (the socket lives on the backend's
  own tmpfs). Every AVF or Firecracker sandbox,
  brokered or not, gets `/run/proxenos` as a backend-synthesized tmpfs token (`proxenos.tmpfs.<i>=/run/proxenos:<bytes>`,
  platform plumbing, never recipe content, never in `mount_records`; the size on
  `GUEST_RUN_DIR_TMPFS_BYTES` is decided so the control channel's frame cap is the
  ONE limit an operator meets — the measured table is on the const); the mountpoint
  is the image's: on AVF the `/sbin/proxenos-init` trampoline's `mkdir` (Debian's
  initramfs moves its own tmpfs onto `/run`, so a baked directory is shadowed), on
  Firecracker the rootdisk's baked directory, in the guest's landlock RW set
  UNCONDITIONALLY (`landlock_env_tokens_table`). Every Firecracker sandbox also
  gets `/tmp` as a backend tmpfs (half the guest's RAM) unless a spec mount is at
  or under `/tmp`, in the guest's landlock RW set (`firecracker_tmp_tmpfs_table`).
  With a spec mount at or under `/tmp`, `/tmp` stays out of the RW set, so no `/tmp` rule covers a mount beneath it (the check is lexical, by
  component, and relies on the create doors refusing guest paths not in normal
  form). The VM prelude mounts every tmpfs token `nosuid,nodev`. AVF and Firecracker refuse
  `Bind` (read-only or writable) and `Tmpfs` destinations that equal, contain,
  or lie below `/run/proxenos`, before starting the VM, as `bad_request` through
  `InvalidSpec`. The check compares POSIX path
  components after folding `.`/`..` and the shipped `/var/run` → `/run` alias
  as each component is visited, so `/var/run/..` denotes `/`. `/run/proxenos-data`
  is outside this reservation. This is a declared-path policy; it does not
  resolve arbitrary guest symlinks or consult the host filesystem. The SSH client
  files reach a VM guest by the `SshClientFiles` frame (tag 17, the oneof-tag
  bullet above), from ONE `plan_plumbing` derivation, never
  forked (`avf_run_dir_and_client_files_table`, `create_delivers_the_client_files_after_ready_iff_dns_allow_list`).
  HCS refuses the directive typed at two doors with one text
  (`WINDOWS_AGENT_SOCKET_REFUSAL`: the registry's Windows-only platform door,
  `agent_socket_platform_door_refuses_on_windows_only`, and the codec translator,
  `translate_windows_mounts_refuses_the_agent_socket_directive_verbatim`) — the guest
  half would be free, the host half needs an HvSocket service GUID + SDDL in the
  helper's creation document and the daemon's upstream client on a named pipe (PRD
  decision 8). G1 holds inside a booted VM on both tiers — the per-request
  revocation on a connection HELD from inside the guest included — as
  `results/M3.3.jsonl`. These two kinds are the ssh-agent slice of
  the audit-kind total counted above; the subsystem treatment is
  `docs/architecture/sandboxing.md` §"The sandbox SSH-agent socket".
- **The seven `backend.*` / `pool.*` audit kinds and their discriminant strings are
  append-only.** The kinds are `backend.{registered,removed,reachability_changed}` and
  `pool.{discovered,removed,override_set,enablement_changed}` (`proxenos-audit/src/lib.rs`,
  v1.0/phase-1 pool registry). Operator-driven kinds carry the acting session; probe-driven
  kinds (`pool.discovered`, `backend.reachability_changed`, probe-initiated `pool.removed`)
  are system-attributed — no session, since pools are ownerless infrastructure.
  `backend.reachability_changed` is emitted only on an actual transition; advisory
  residency / throughput updates are deliberately NOT audited. The discriminant strings
  (`backend_kind_str`, `paging_policy_str`, `reachability_str`, `residency_str`,
  `capability_class_str` in `proxenos-pools`, plus the `POOL_REMOVAL_REASONS` set
  `backend_removed` / `probe_unserved` in `proxenos-audit`) are append-only;
  `pool_removal_reason_strings_round_trip` is the tripwire. These seven are the
  pool-registry slice of the audit-kind total counted above.
- **Pool-registry liveness is advisory, never ground truth.** `residency`,
  `reachability`, `effective_throughput`, and `last_probed_at` are point-in-time hints
  written by the phase-2 probe (Amendment 07 §3; `proxenos-pools`). Routing must treat an
  expected-resident-but-cold pool as a latency miss, never an error — authoritative
  readiness is known only at dispatch. A future metrics-fed source
  ([`future/0014`](../future/0014-pool-observability-and-orchestrated-multiplexing.md) §1)
  satisfies the same contract with fresher data, so it is additive. Full subsystem
  treatment: `docs/architecture/pool-registry.md`.
- **`reachability`, `residency`, and `enabled` are three orthogonal axes — never collapsed
  into one health enum.** `reachability` (backend: process up/answering), `residency` (pool:
  the model's serving state), and `enabled` (the operator toggle) are independent. A pool is
  **routable** iff it is `enabled` AND on a `Reachable` backend (`list_routable_pools` is that
  JOIN); residency is returned for the router to *weight*, never to filter (a `PagedOut` pool
  is routable at a cold-load cost). Collapsing the axes re-introduces the mis-routing
  Amendment 07 §3 calls out.
- **Pools are created only by the probe write surface.** `upsert_pool_from_probe` is the sole
  pool-creation path; `PoolManage` and the management RPCs never create a pool. An
  operator-created pool would be permanently cold (`backend_management: external` means the
  daemon cannot load models), so operators register *backends* and set *overrides* while the
  probe discovers *pools*.
- **`endpoint_url` is node-local and never crosses a node boundary.** It is a loopback address
  (`http://127.0.0.1:<port>/v1`) meaningful only on the owning node. The only cross-node
  projection is `CrossNodeBackendView`, which **structurally omits** `endpoint_url` (and
  `memory_ceiling`) — the compiler enforces the omission, there is no URL field to leak.
  Remote inference, when mesh lands, routes through the owning daemon, never a leaked URL.
- **Unclassified models route conservatively.** Absence from `model_class_overrides`, combined
  with phase-6's facts→class default, must never claim high capability from missing
  information — an unclassified model gets the conservative class, never `Frontier` by
  default. The override table never rewrites pool rows; reclassification edits only the table.
  **The override is read for REMOTE models too** (repo-correctness hardening,
  R12): both snapshot builders look `class_overrides` up AFTER `merge_fleet`,
  over the merged pool set, because the override follows the MODEL and a
  peer-only model would otherwise have no entry — which, with `total_params`
  `None` on every current adapter, left every remote model unclassified and
  made the four seeded class aliases structurally unable to select a fleet pool.
- **A fleet-merge refusal is FIRST-WRITER-WINS and must be VISIBLE.** In
  `merge_fleet`, a peer's backend view whose id is already claimed — by a local
  backend or by an earlier slice — is skipped along with that slice's pools
  referencing it, and a pool whose id is already claimed is skipped; slices are
  ordered by `device_uuid`, and a `device_uuid` is phone-allocated, so a
  hijacker can never choose an identity that sorts first. Every one of those
  refusals makes a peer's models un-routable for that decision, and the
  realistic cause — a cloned `state.db`, since backend and pool ids are freshly
  minted v4 UUIDs — presents to the operator as "that machine's models
  disappeared". The refusals are therefore RETURNED
  (`proxenos_pools::FleetMergeRefusals`, `#[must_use]`), not merely logged:
  `merge_fleet` runs once per routing decision over a snapshot rebuilt per
  request, so the same persistent conflict contributes another occurrence on
  later decisions, a `warn!` at the refusal site is per-event noise, and nothing
  in the snapshot outlives the decision. Callers fold the occurrences into the
  persistent `FleetView`, which logs the FIRST of each kind at WARN and answers
  the tag-97 fleet-view read with historical totals since daemon start — not
  a gauge of distinct current objects. The app's Fleet pane labels them as such,
  clears them when its daemon session changes, and renders them in a permanently
  reserved line (no-CLS). Adding a new refusal reason means adding a counter —
  never a silent `continue`. Neither the WARN nor the wire names the offending
  peer or id — that detail is `merge_fleet`'s `debug!`, one log level down;
  `future/0092` records the identity-keyed shape that would answer both that
  and the unbounded per-decision growth, and the four surfaces it would move.
- **A probe never faults a model into memory to measure it.** oMLX is demand-paged: loading
  a model to benchmark it evicts whatever is resident — the exact cold-load churn the
  liveness-advisory contract exists to avoid. So `MlxAdapter::probe` (`proxenos-backends`)
  reads metadata only; `effective_throughput` is populated **solely** from a *prior*,
  operator-triggered benchmark a backend already exposes, and is otherwise `None` (its first
  consumer is phase-6 routing). The probe MUST NOT trigger a load or a bench. This is the
  load-bearing behavioral commitment of the adapter (`phase-2-omlx-adapter.md`); a future
  adapter that measured by faulting a model in would break the operator's working set.
  Subsystem treatment: `docs/architecture/backends.md`.
- **A `BackendAdapter` is the only component that talks to a backend's endpoint.** The
  registry and the daemon make no network calls; all backend I/O is a `BackendAdapter::probe`
  (`proxenos-backends`), which returns a registry-unaware `ProbeResult` that `reconcile_pools`
  applies through the phase-1 write surface. This keeps the registry a pure store, confines
  the outbound HTTP surface to one auditable crate, and is what makes the whole pipeline
  testable against recorded fixtures (the adapter is the only component that needs a live
  backend). Adding a network call elsewhere — a registry that phones a backend, a router that
  probes — is a structural violation.
- **A pool is created only for a generative model, by an allow-list `{llm, vlm}`.** `map_model`
  (`proxenos-backends/src/mlx.rs`) yields a pool only for `model_type ∈ {llm, vlm}`; every
  other oMLX `model_type` — `embedding`, `audio_tts`, `reranker`, the 0.4.2 `markitdown`
  builtin, and any future type — is skipped. It is an **allow-list, not a deny-list**: a new
  non-generative type is filtered for free, where a deny-list would wrongly admit it (validated
  against the real 0.4.2 `markitdown` type). Embedding/rerank/TTS routing needs a `pool_kind`
  discriminant deferred until it is a committed item; until then they get no pool. The modality
  mapping (`llm → [Text]`, `vlm → [Text, Vision]`) keys on the same field.
- **A clean down-probe never churns a backend's pools (down-backend no-churn).** A
  `reachable: false` probe records the Unreachable transition via `record_backend_probe` and
  leaves the backend's pools exactly as they were (`reconcile.rs`) — a transient outage MUST
  NOT wipe pools. Routability (reachable AND enabled) already stops a down backend's pools
  being served, so removal on a down probe would only force a needless rediscover on recovery.
  Pool *removal* happens only on a **reachable** probe, for a model that has vanished from the
  backend's live set (reason `probe_unserved`). An adapter parse-`Err` is treated like a down
  probe for churn purposes (Unreachable, pools preserved) — see the stamp invariant below.
- **`last_probed_at` is stamped by the registry, never threaded from the adapter.** Every
  probe-driven write stamps `last_probed_at = now()` in `proxenos-pools` (the
  `record_backend_probe` path and `upsert_pool_from_probe`), **including the failure path**:
  `reconcile_pools` routes both a clean down and an adapter `Err` through
  `record_backend_probe(id, false, None, None)`, so a down or erroring backend always shows a
  *fresh* probe time, while the `None` version/ceiling arguments leave the last-known
  descriptive facts intact. oMLX exposes no probe timestamp of its own (`last_access` is
  per-model LRU usage), and registry-stamping is forgetting-proof for every future adapter
  (locked decision 3, `phase-2-design-notes.md`). A known boundary of the `None`-leaves-intact
  rule (it doubles as "couldn't read" and "read, genuinely absent") is recorded as a phase-5
  watch-item in `phase-2-design-notes.md`; it is safe in phase-2 because a reachable oMLX
  always yields `Some(version)` + `Some(ceiling)` — and the hosted shape (a reachable
  backend legitimately reporting `None` version/ceiling) is verified to preserve `None` =
  `None` by `reachable_probe_with_none_facts_preserves_hosted_nones` (v1.0/phase-5).
- **Hosted pools are always `Resident` under `PagingPolicy::Hosted`** (v1.0/phase-5,
  Amendment 07): the provider keeps everything resident; nothing in this system faults a
  hosted model in or evicts it. Hosted backends emit NO residency churn, and the probe
  never measures hosted throughput (the phase-2 never-fault-in commitment extends —
  `effective_throughput` stays `None` for hosted pools). The `"hosted"` paging-policy
  discriminant (proto tag 4) is append-only like its peers. Hosted cost vectors are
  probe-derived where the API offers them (OpenRouter pricing strings × 1e6) and zeros
  where it doesn't (Anthropic) — NO static price tables (they rot); an operator price
  surface is phase-6's decision.
- **`model_filter` is reconcile-applied; filtered-out ⇒ unserved** (v1.0/phase-5).
  `BackendConfig.model_filter` (case-sensitive prefix match on `model_variant_id`; empty =
  no filter) is applied by `reconcile_pools` BEFORE upsert — adapters stay filter-unaware.
  A filtered-out model is indistinguishable from an unserved one, so narrowing the filter
  removes existing pools on the next pass (`pool.removed`, `probe_unserved`) — correct and
  documented, pinned by the narrowing wiremock test.
- **Credential failure is probe failure** (v1.0/phase-5). A hosted backend whose credential
  cannot be resolved (missing / revoked / store fault), or that still returns 401 after the
  one re-resolution retry, records `Unreachable` via the SAME `record_backend_probe(_,
  false, None, None)` path (fresh `last_probed_at`, pools intact, a distinguishing log) —
  never a reconcile abort, never a new reachability state. The 401 orchestration is
  invalidate-cache → re-resolve → retry ONCE per backend per pass (a rotated key self-heals
  within one pass; a bad key cannot retry-storm). The resolved secret reaches the adapter
  as a short `Option<&Secret>` borrow and lives otherwise only in the resolver's
  `Zeroizing` cache — never in a log, error, audit payload, or panic message (the
  credentials-section plaintext rules apply end-to-end).
- **The destructive-empty rule binds the HOSTED adapters too, and a PARTIAL
  catalog is the same fault as an empty one** (repo-correctness hardening,
  R30/N2). `reconcile_one_backend` has exactly one no-churn branch — the
  `!result.reachable` one; its reachable path removes every pool the probe did
  not name, unconditionally. So the guard has to live in the adapter. Both
  hosted adapters now `Err` on an empty model list, exactly as `vllm.rs` and
  `llamacpp.rs` already did: their response structs are allow-unknown with
  `#[serde(default)]` fields, so ANY 200 JSON body — an error envelope, `{}`,
  another host's page after a redirect — otherwise parses to a zero-model
  catalog and deletes the operator's pools. On Anthropic's cursor pagination
  the same reasoning makes every non-terminal exit an `Err`: `has_more: true`
  with an absent/empty `last_id` is an INCOMPLETE read (never a last page), a
  cursor that does not advance is refused rather than followed (the 10 s
  `PROBE_TIMEOUT` is per-request, not per-loop, so nothing else would stop the
  spin inside the daemon's single reconcile task), and the follow is capped at
  `MAX_PAGES = 32`. Pools preserved via `record_backend_probe(false)` in every
  one of those cases. `lmstudio.rs` and `mlx.rs` `Err` on an empty list too, read
  before the generative filter: a list that names only non-generative models is a
  complete answer, and pools it no longer names are removed.
- **LM Studio is a `Local`, dual-flavor backend** (v1.0/phase-9). `BackendKind::
  LmStudio` is `SovereigntyClass::Local` and `flavor_admits_kind` admits it on
  **both** `ApiFlavor` arms — because LM Studio serves a native Anthropic
  `/v1/messages` *and* the OpenAI `/v1/chat/completions`, so Claude Code reaches it
  with no translation and it routes WITHOUT `allow_hosted`. `flavor_admits_kind`'s
  kind membership is a `matches!` allow-list (NOT a compile-checked exhaustive
  match), so a direct test (`flavor_admits_lm_studio_on_both_flavors`) pins
  both-flavor admission — forgetting an arm would *silently* sever Claude Code from
  every LM Studio backend. Mis-classifying it `Hosted` (the fail-closed gate) is a
  regression that severs local Linux inference. `LmStudio` is its OWN kind, not a
  reuse of `OpenAiCompatible` (Hosted, OpenAI-only, different probe). The proto tag
  (`BACKEND_KIND_LM_STUDIO = 4`, node-local band 1–99) and the `"lm_studio"`
  discriminant string are append-only like their peers.
- **`LmStudioAdapter` probes the native `/api/v1/models` via `origin()`, with one
  call as liveness AND discovery** (v1.0/phase-9). LM Studio has no `/health`, so
  the single `GET {origin}/api/v1/models` (origin derived by the shared
  `crate::origin` helper from the stored `/v1` base — the second user that
  justified hoisting it out of `mlx.rs`; inference still rides `/v1/...` unchanged)
  serves both: a connection failure → clean `reachable:false` (no-churn); a backend
  that *answered* with a non-success status, an unparseable body or an empty
  model list → `Err` (the destructive-empty rule: such an answer never removes
  pools). Residency derives from
  the **`loaded_instances`** array (non-empty → `Evictable`, empty → `PagedOut`);
  **`Resident` is reserved** — LM Studio exposes no pin/lock guarantee, and
  Amendment 07 forbids claiming a stronger fact than the source supports (so a
  loaded LM Studio model is honestly `Evictable`, below a pinned oMLX `Resident`).
  The generative allow-list is `type ∈ {llm, vlm}` (live `/api/v1` emits `llm` +
  `embedding`; `embedding` and any future type are skipped); Vision comes from
  `capabilities.vision`, NOT the type. `quantization` is the native object's
  `.name` (not id-parsed); the bare `key` is the `model_variant_id`. The probe
  NEVER benchmarks and `trigger_bench` stays `Unsupported` (no LM Studio bench
  surface; a portable calibrator is `docs/future/0027`). Credentials are optional
  (keyless default; the backend's own key flows through the phase-7 bind-time
  resolver when set — no new credential code). Inference dispatch, the sandbox
  transport, routing, and audit are reused unchanged (audit kinds stay 43). The
  live field shapes were re-grounded against a live instance (the design-notes
  decisions 2 & 3 described the older `/api/v0` form — see the dated amendment).
  The `ensure_loaded` load slot + memo is keyed by **`(origin, model)`**, never
  model alone (repo-correctness hardening, R32): ONE `LmStudioAdapter` is built
  at startup and shared by the reconcile task, `calibrate_pool` and the
  endpoint, so a model-only key let a confirmed load on one LM Studio server
  suppress both the live re-check and the load POST for the same model key on a
  second one — and made the per-model mutex cross-server, so a cold load on the
  first blocked the second for up to `LOAD_TIMEOUT`.
  Subsystem treatment: `docs/architecture/backends.md`.
- **vLLM is a `Local`, dual-flavor backend** (the byzantion-arc `0.19.1` patch
  item; the kind reserved since v1.0/phase-1, activated here with ZERO wire
  change). `BackendKind::Vllm` is `SovereigntyClass::Local` and
  `flavor_admits_kind` admits it on **both** `ApiFlavor` arms — vLLM core ships
  a native Anthropic `/v1/messages` beside the OpenAI surface on the default
  server since v0.11.1, so Claude Code reaches the CUDA GPU class with no
  translation and it routes WITHOUT `allow_hosted`. The direct guard
  (`flavor_admits_vllm_on_both_flavors`) pins both arms of the
  non-compile-checked `matches!` allow-list — the kind was wired everywhere
  *except* this filter for six phases, i.e. silently unroutable (the exact
  phase-9 trap). The proto tag (`BACKEND_KIND_VLLM = 3`) and the `"vllm"`
  discriminant are append-only like their peers.
- **`VllmAdapter` probes the oMLX three-call shape with the `Pinned` degenerate
  residency** (the `0.19.1` patch item). `GET {origin}/health` is liveness (2xx;
  a connection failure OR an answered non-2xx — a dead engine answers 503 — is a
  clean `reachable:false`); `/version` is best-effort; `/v1/models` is mandatory
  once live, and its bad result is destructive — non-2xx/unparseable → `Err`,
  **and a parseable-but-EMPTY list → `Err` too** (structurally impossible under
  one-model-per-process `Pinned`; pools preserved via the down-no-churn rule).
  Residency is the degenerate honest case: **every listed model → `Resident`,
  never `Evictable`/`PagedOut`** (claiming dynamics the engine doesn't have —
  Amendment 07 cutting the opposite way from LM Studio); `ensure_loaded` keeps
  the default no-op. `--served-model-name` aliases dedupe by `root` keeping the
  FIRST (vLLM's own echo convention); **`root` is never stored** — it can leak
  the serving host's filesystem paths (a LoRA entry's `root` IS the adapter
  path, live-verified 2026-07-16). LoRA entries (`parent != null`) are their own
  dispatchable pools with an honest `None` context. **The generative assertion
  is registration-scoped for vLLM** (recorded, deliberate): the listing carries
  no type/task field, so the `{llm,vlm}` allow-list cannot apply at probe level;
  the operator's registration of a generation-serving instance is the generative
  claim, a mis-registered embedding server fails dispatch cleanly → failover —
  a narrowing of the rule's *mechanism*, never its intent; do not silently
  generalize it to other backends. Quantization comes from the shared HF-style
  id-token parse (hoisted from `mlx.rs` at its second user). **The probe itself
  attaches `Authorization: Bearer`** when a credential is configured (vLLM's
  `--api-key` guards `/v1/models` while `/health`/`/version` stay open); a 401
  maps to `AdapterError::Unauthorized` — the first LOCAL adapter on the
  reconcile's invalidate → re-resolve → retry-once path. `trigger_bench` stays
  `Unsupported` (`future/0027`). Inference dispatch, transport, credentials,
  routing, and audit are reused unchanged (kinds stay 51; no IPC tag, proto,
  migration, or dep). Subsystem treatment: `docs/architecture/backends.md`.
- **llama.cpp is a `Local`, dual-flavor backend** — the fourth local engine,
  earning its place on acceleration breadth (the Vulkan build reaches Intel
  Arc / Battlemage, which none of the other three do; rootless, needs only
  `/dev/dri/renderD128`, ships its own userspace driver stack).
  `BackendKind::LlamaCpp` is `SovereigntyClass::Local` and `flavor_admits_kind`
  admits it on **both** `ApiFlavor` arms, so it routes WITHOUT `allow_hosted`
  and Claude Code reaches it with no translation. The dual-flavor claim is
  grounded in live probes of `/v1/messages`, not upstream docs: the genuine
  Anthropic shape non-streaming, the COMPLETE streaming SSE event set
  (`message_start` / `content_block_start` / `content_block_delta` /
  `content_block_stop` / `message_delta` / `message_stop`), and `tool_use`
  blocks with `stop_reason: "tool_use"`. The direct guard
  (`flavor_admits_llama_cpp_on_both_flavors`) pins both arms of the
  non-compile-checked `matches!` allow-list — the same trap that left vLLM
  silently unroutable for six phases. The ONE wire addition is the append-only
  `BACKEND_KIND_LLAMA_CPP = 5`, inside the proto's documented local-engine
  range (1–99); the `"llama_cpp"` discriminant is append-only like its peers.
- **`LlamaCppAdapter` probes `GET /v1/models`, whose body carries TWO views of
  the same models** — an Ollama-style `models[]` (carrying `capabilities`) and
  an OpenAI-style `data[]` whose `meta` block carries the facts. It is neither
  the plain OpenAI nor the plain Ollama shape, which is why `VllmAdapter`
  (expecting `data[].root`/`parent`) cannot serve it. `data[]` supplies facts,
  `models[]` supplies the generative allow-list, correlated by id.
  **`model_variant_id` is the BASENAME minus `.gguf`, never the server path** —
  `id` is a filesystem path and storing it repeats exactly the leak vLLM's
  never-store-`root` rule prevents; safe because the server ignores the
  request's `model` field for a single-model deployment, the only one v1
  claims (a multi-model router deployment is out of scope — the revisit
  trigger is someone running one). **Context is the SERVED `n_ctx`, never
  `n_ctx_train`** (reporting the trained window would promise capacity the
  running server rejects — Amendment 07 again). Residency is the degenerate
  honest case: **every listed model → `Resident`** (one process, one model,
  held for its lifetime — the vLLM `Pinned` precedent), so `ensure_loaded`
  keeps the default no-op and `trigger_bench` stays `Unsupported`. The
  generative filter is **capability-based** (`capabilities` must contain
  `completion`) — deliberately STRONGER than vLLM's registration-scoped
  narrowing, because llama.cpp actually publishes capabilities; an entry with
  no correlating `models[]` row is still admitted, since `data[]` is
  authoritative and treating a shape change as non-generative would blank every
  pool. The probe attaches `Bearer` when a credential is configured (the
  optional `--api-key`); 401 → `Unauthorized` → the reconcile retry-once;
  keyless is the default loopback posture. Destructive-empty holds: a reachable
  server listing nothing is an `Err`, never zero pools. `derive_variant_id`
  splits on **both** separators (`rsplit(['/', '\\'])`; repo-correctness
  hardening R31) — a Windows-seat server reports `C:\Users\<name>\models\M.gguf`,
  and a `/`-only split stored the whole path (operator username included) as the
  `model_variant_id`, which `pool_cross_node_proto` copies verbatim into the
  projection served to every mesh peer. Kinds stay 51; no IPC
  tag, migration, or dep. Subsystem treatment: `docs/architecture/backends.md`.
- **`recipe_launch` pre-issues exactly the recipe's declared grants, gated by
  `RecipeManage`.** It issues `SandboxLifecycle` (direct scoped `issue`, grant attenuated
  to EXACTLY the recipe's declared isolation tier — byzantion/8.3; formerly
  `issue_from_template` from the maximal owner template, recast so a VM-floor recipe's
  holder is BOUND to the virtualized tier) and `NetworkPolicy` (direct scoped `issue`,
  grant = EXACTLY the recipe's
  declared policy) *before* calling the shared create core, which validates them — the
  `requested ⊆ grant` lattice check holds by construction and the caller cannot widen the
  policy (or the tier) beyond the recipe. A recipe declaring `<uuid>.mesh` fleet seats
  also gets ONE session-bound `SshDial` over exactly those seats, canonical and
  deduplicated (gortyn/5.1 P5-1b; the tag-27 clause in §Capabilities); its id reaches the
  sandbox's egress registration in-process, never through a spec or wire field. Since v1.0/5.4 it also issues one session-bound credential
  HANDLE per declared `CredentialHandleRef`, on the same model: a minimal `CredentialUse`
  capability (that credential + operation, no wider) is minted, checked, and spent on
  `issue_handle` (`handle.issued` audits; 1h TTL — the supervisor resolves once
  post-handshake and zeroizes, foundation 4.9), and the `EnvValue::Credential` spec entry
  rides the existing `guest_env_literals` → `CredentialEnv` path — ZERO new injection code.
  Handle-issuance failures (credential missing / revoked / not owned) abort BEFORE create
  (`RecipeLaunchError::Credential` names the enroll step) — no orphan sandbox. After create
  it mints `SandboxExec` scoped to the created
  sandbox's name (the ADR-0007 scoped-minting pattern: a surface gate authorizing issuance
  of declared grants, never an unbounded capability factory). The v2 refinement for
  non-owner launchers (`attenuate`-from-held-parent) is recorded in the phase-4 PRD, not
  built. `recipe.launched` is emitted ONLY on a fully-provisioned launch. A launch that
  returns an error before it holds a sandbox (a pre-issue that fails, a caller gone before
  the create, or a failed create) first REVOKES every pre-issue it had made — best effort: a
  revocation that fails is logged and the rest still run, a mint whose own `capability.issued`
  append failed gives the launch no id to revoke, and session close is the backstop for both (the
  gortyn/5.3 security review's U2 for a failed create, `rr-core-plan-2` for the exits
  before it, both the operator's rulings; each row names the
  capability's owner and the launching session; a revocation is unrecorded only
  under an audit-store fault, which the ERROR log names, `future/0156`). A failed setup
  leaves the created sandbox + an error carrying its id —
  evidence over tidiness. A failed install command for the agent instructions
  (`agent_instructions`, `future/0214`) does not fail a launch: the launch goes on, and
  `recipe.launched` says how that command ended, with an append-only word and the exit code,
  never with its output. The launch still ends
  if the sandbox has ended, its control channel is lost, the exec capability no longer holds,
  the caller is gone or proxd stops. The text reaches the command as a variable of that one
  exec and is in no sandbox's spec or row. (Pinned by
  `an_install_command_that_fails_never_fails_the_launch` and
  `the_install_command_runs_after_the_setup_with_its_text_in_that_execs_env`.)
  (`proxenos-kernel/src/recipe_launch.rs`; pinned by the `recipe_launch` kernel tests,
  `a_failed_create_revokes_the_launchs_pre_issues`,
  `a_failed_create_revokes_every_kind_of_pre_issue`,
  `a_refused_credential_handle_revokes_the_launchs_pre_issues` and
  `a_mint_that_fails_revokes_the_pre_issues_before_it` among them, + the
  `recipes_live_e2e{,_macos}` daemon suites.)
- **Role-mount realization is decided PER ROLE; on the read-only-root VM tiers the harness role is
  the recipe's harness image (release-readiness harness image, 2026-10-20; ADR 0026 D6 as amended;
  recasting byzantion/9.5's scratch-only rule as-built).** `resolve_launch` takes a
  caller-supplied `impl Fn(MountRole) -> MountRealization`, consulted once per declared
  role, and `proxenos-recipes`' `launch_realization(linux, windows, kind, role,
  path_supplied, writable_axis)` is that function, called by both the kernel and the app core. It takes
  the platform as ARGUMENTS rather than reading `cfg!` inline, so every platform arm
  unit-tests on every CI lane and `proxenos-recipes` stays cfg-free. The matrix:
  - **Linux × `NativeVm` × Workspace** ⇒ `HostBind` when a path is supplied (a 9p share,
    byzantion/9.3), `GuestTmpfs` when not — the byzantion/8.3 zero-config launch preserved.
  - **Linux and Windows × `NativeVm` × Harness** ⇒
    `GuestImage` when the launch's lifecycle admits `allow_writable_binds`, `GuestTmpfs` when it
    does not; a supplied harness path is refused (`bad_request`) on both arms. The image is keyed
    per recipe, not per session or seat, so a launch without the axis never mounts it: it could
    read a sign-in another session left there and plant what a fully trusted session runs next.
    `recipe_launch` mints its own lifecycle and feeds the axis `true`; the `false` rows are pinned
    by the table and go live when a non-owner launcher arrives. The image does NOT claim
    `allow_writable_binds` (it opens no host path the host reads), so the seeded pre-issue is
    unchanged. Revisit this when a non-owner launcher is designed: then a launch without the axis
    silently gets scratch instead of a refusal, and one with it gets the shared image without having
    claimed a host-write right (the named trigger for re-opening Q6, operator 2026-10-20). The
    byzantion/9.5 scratch-only rule and its ADR-0027 "policy, not necessity" note are
    RETIRED (`live_fc_share_link_semantics_and_installers` still pins the link matrix and the
    shared-workspace install).
  - **Every other platform × tier** ⇒ `HostBind` throughout: macOS AVF as virtio-fs (ledger
    12's "semantic no-op" holds). A launch whose kind does not exist is refused before this.

  Under `GuestTmpfs` a role becomes `Mount::Tmpfs` at its declared guest path (1 GiB cap,
  riding the existing `proxenos.tmpfs.<i>` tokens and the FC landlock RW set), and BOTH a
  host path supplied FOR THAT ROLE and a read-only role mount (tmpfs has no ro arm;
  realizing one would silently widen it writable) are `InvalidLaunchParams` →
  `bad_request`. The first of those is how a `--harness <dir>` is turned away on the FC
  tier — refused, never silently dropped, because a dropped path means the operator's
  directory just fails to appear. Under `GuestImage` the role becomes `Mount::HarnessImage { image,
  guest }` at its declared guest path (the image path from the recipe id, never the caller), and a
  read-only harness role mount is `bad_request` as under `GuestTmpfs`. Under `HostBind` a role's path is REQUIRED (a missing one
  refuses), so off-tier the supply stays all-or-nothing. The tier's own rules then apply at
  create — Firecracker serves Binds of either mode over 9p, a read-only one with every change
  refused on proxd's side (ADR 0026 D5), and refuses them on a host without a working Landlock.
  The two enforcement points are therefore the pure layer's guards and the backend's own; the
  pre-9.3 formulation ("the recipe path can never present a Bind to the FC backend", whose
  companion was a blanket raw-Bind refusal) is RETIRED.
- **A harness image is proxd's alone (release-readiness harness image, 2026-10-20).** On the VM
  tiers that realize the harness role as `GuestImage`, the role is ONE file per recipe,
  `<collection>/<recipe id>/harness_image` (Firecracker; macOS AVF with its own build) or
  `harness_image.vhdx` (HCS: the Hyper-V worker takes the format from the extension), attached
  as the guest's second writable block device and mounted ext4 by the guest entrypoint.

  **Who touches it.**
  - proxd creates, locks, attaches and deletes it, and nothing else does: no host component
    mounts, parses, fscks or format-probes its FILESYSTEM (on HCS the host's VHDX driver parses
    the container by necessity; on AVF the framework picks a container format from the image's
    bytes (owed t4/15); antivirus scanners still read the bytes).
  - The raw create door refuses `Mount::HarnessImage` (`bad_request`), so only `recipe_launch`,
    from the recipe id, can name one.
  - It does not claim `allow_writable_binds`.

  **Open and create (every tier).** Open no-follow, create exclusive and no-follow at mode 0600;
  the open file must be regular, owned by the user, `nlink == 1` and 0600. The attach goes
  through the locked descriptor where the backend allows it.

  **Format.** The guest formats only on the host's `new` (a file created this launch, or on
  Firecracker/AVF one with no allocated blocks). `new` names the filesystem UUID and hash seed the
  host chose for this image. A device that already carries an ext4 superblock with that UUID —
  this launch's own format, met again after a guest reset rebooted the VM in place — is not
  reformatted. The guest runs `e2fsck -p` before every mount, and never formats a device for
  lacking an ext4 magic. A failed fsck or mount fails the launch, naming the
  image path and "delete it to reset". The image is 8 GiB sparse, with no growth. On HCS, a
  file this launch created whose UVM never started is deleted at release once the stop is
  observed, best-effort (a file another handle still holds stays, with a WARN); Firecracker and
  AVF keep such a file, and the next launch formats it as `new`, since it has no allocated blocks.

  **The mount token.** `proxenos.disk.<i>=<dev>:<guest>:old` or
  `proxenos.disk.<i>=<dev>:<guest>:new:<fs-uuid>:<hash-seed>`, with a host-written device
  node (`/dev/vdb` Firecracker/AVF, `/dev/sdb` HCS); the entrypoint refuses a missing or
  read-only node and mounts `nosuid,nodev,errors=remount-ro`.

  **One VM writes it at a time.** The OS lock lives as long as the writer:
  - **Firecracker:** proxd takes `flock(LOCK_EX|LOCK_NB)` and hands the descriptor to the VMM,
    which is then the ONLY holder (release = the VMM's death, so an unconfirmed destroy keeps it
    held).
  - **AVF:** a `try_lock` pre-check, then the framework's own exclusive lock for the VM's life.
    On macOS AVF the pre-check's lock is released before the attach (the framework takes its own
    for the VM's life; proxd confirms after the start that the judged file is held (by the
    framework, barring a same-uid holder of its descriptor: #804's recorded residual);
    owed t4/16).
  - **HCS:** proxd holds a read-access handle (sharing read and write, not delete) plus an
    exclusive one-byte `LockFileEx` at `0x7FFFFFFF_FFFFFFFE` from before the attach until the
    observed UVM stop. proxd itself grants the VM's write ACE (`S-1-5-83-1-<GUID>`, never the
    helper) on a protected DACL; it revokes the ACE on every exit path, and reconcile sweeps
    ACEs of non-running VMs.
  - A held lock refuses the launch `unavailable`.

  **Every stop flushes first.**
  - **proxd-initiated stops:** destroy and wall-clock expiry ask the guest to `syncfs` the image
    (control frames 19/20, correlated by `flush_id`), bounded by 2 s. The
    bound covers the enqueue too. On timeout the backend kills anyway and WARNs.
  - **Guest exits:** the guest entrypoint `syncfs`es every image mount on every exit of its
    init: a termination signal, a closed control channel (a proxd crash or stop), a shutdown
    request, a normal return.
  - **A host never releases the image's lock or the VM's ACE before an observed VM stop.** (on AVF,
    proxd's pre-check lock is released before the attach and the framework's own lock covers the
    run: the carve-out above; owed t4/16)
  - **The window no sync covers** — a VMM or UVM killed with no flush acknowledged, reconcile of
    an orphan that never saw EOF, a host power loss, and a first-launch format interrupted before
    the handshake — can lose recent writes; the next mount's `e2fsck -p` repairs, and a torn
    first format is "delete it to reset".
  - **The format decision:** a guest cannot widen the host's `new` on Firecracker or HCS. On AVF
    a full-device discard can return the file to zero allocated blocks, which reformats only that
    recipe's own image.
- **Every builder requests the VM (byzantion/8.3 ledger 12; ADR 0039); a builder change
  never reaches a stored row.** The `claude-code`/`pi`/`opencode` seeds, the
  interactive-broker variant and the `recipe register` shape all set
  `kind_requested: NativeVm` (`every_builder_requests_the_vm_floor`), and the CLI offers no
  other tier. Seeding is
  insert-only and sentinel-gated (`seed_recipes`, by the seeds' stable UUIDs): a changed
  builder reaches fresh installs and new registrations only. The three reseed generations
  that flipped stock rows to the current builder (`default-recipes-vm-floor`,
  `-pi-enumerate`, `-exact-github`) and their reseed primitive were REMOVED by operator ruling
  (2026-10-12, release-readiness F3): a reseed targets today's builder, so any later
  widening of the default would reach upgrading installs silently. An install that
  ran any build from 0.27.1 through 0.29.x already holds the rows as 0.29.x seeded them. One that
  never did keeps its older rows: from before 0.20.0 the seeds stay at the container
  tier (such a row names a kind that does not exist and does not launch, ADR 0039), from before 0.23.0 Pi keeps its one pinned model, from before 0.27.1 the rows
  keep `*.github.com`; only the glob is named at startup (proxd's wildcard WARN). For
  any of them, upgrade through 0.29.x first, or remove and re-register the seeds.
- **A recipe's `NetworkPolicy` is the single source for both its launches and tag-60.**
  `recipe_launch` issues the `NetworkPolicy` capability from the stored descriptor field and
  `get_network_policy_for_recipe` (tag 60) returns the same field — they can never diverge.
  Both are `RecipeManage`-gated (tag-60 returns a strict subset of what `GetRecipe` returns
  behind the same gate).
- **Phase-4 maps onto the foundation sandbox lifecycle; it never re-implements execution.**
  `recipe_launch` resolves into the existing `SandboxSpec` and calls the SAME create core as
  `handle_sandbox_create` (`create_sandbox_in_process`, the 4.3 extraction) and the SAME
  `exec_in` path for the setup command; create/exec/destroy stay the foundation RPCs. The
  setup exec absorbs `exec_in`'s `NotFound` with a bounded ready-wait (the control handshake
  lands ~5-7s after an AVF create; found by the live e2e) — right after a successful create,
  `NotFound` means "not ready yet", never "gone".
- **The recipe endpoint target is operator-set and forward-compatible.** v1 recipes point
  `endpoint_config` at the backend directly (policy-bounded, not brokered); v1.0/phase-7
  flips the target to the daemon's inference endpoint with no recipe-schema change. The
  injected env var set per `api_flavor` (the design-notes table) is the stable contract; a
  keyless Anthropic-flavor launch through `proxenos://broker` also gets
  `ANTHROPIC_AUTH_TOKEN` with the keyless placeholder, unless `extra_env` or a credential
  sets it.
- **The flavor's API-key env var is the credential slot; env precedence per name is fixed**
  (v1.0/5.4). A `credential_handles` entry REPLACES the keyless placeholder (and any
  colliding `extra_env` literal) as the key var's sole source — after resolution the
  placeholder string is absent from the spec and the var appears exactly once, as the
  credential entry. The `*_BASE_URL` / `*_MODEL` vars stay endpoint-controlled: a
  credential entry targeting them, or a duplicate `env_name` within `credential_handles`,
  is a validation error. An `extra_env` literal can never carry a key past the placeholder
  — real keys go through the broker, and of those a recipe row (and a `recipe get` dump)
  holds only the credential's id. Text that the owner types into `extra_env`,
  `setup_command`, `agent_instructions`, `entrypoint` or the endpoint address is stored and shown as
  typed.
  proxd writes no literal environment variable into a sandbox's row, neither its name nor
  its value.
  (Pinned by the `launch.rs` four-corner precedence tests + the kernel
  `launch_with_credential_handle_issues_and_injects` test; the in-guest exact-value
  assertion rides the 5.5 flagship live run. The sentence on a sandbox's row is pinned by
  `sandbox_round_trip` in the sandbox crate's `store.rs` tests.)
- **The interactive-broker variant is the ONE scoped exception to "a brokered recipe takes
  no credential"** (v1.0/0.10.5, `claude_code_interactive_broker_variant` /
  `recipe register --interactive`, `docs/future/0030`). `claude_code_variant` still refuses a
  credential on any `proxenos://broker` recipe; the interactive builder is a *separate*
  builder that attaches an `sk-ant-api` key (`EnvInject ANTHROPIC_API_KEY`) plus
  `api.anthropic.com` + `platform.claude.com` egress to a brokered base. This does NOT weaken
  the endpoint's "strips client auth at ingress" rule: the key authenticates *interactive*
  `claude`'s OWN hardcoded startup preflight + auth gate (both ignore `ANTHROPIC_BASE_URL`),
  not the inference hop — which is still keyless at ingress and still routes to a local pool
  via `proxenos/default`. `HarnessRecipe::validate()` already permits a credential on a
  brokered base (it only protects `*_BASE_URL`/`*_MODEL`), so no validate change was needed;
  the broker-no-credential policy lives only in `claude_code_variant`, deliberately bypassed
  here. (Pinned by the `defaults.rs` builder unit test +
  `live_recipe_launch_claude_code_interactive_broker`, the env-gated PTY live drive.)
- **`RecipeManage` has an explicit reflexive `Attenuable` arm** (the `_ => false` trap;
  unit-tested in `proxenos-capabilities`), and `map_recipe_error_to_wire` /
  `map_recipe_launch_error_to_wire` are explicit matches whose catch-alls warn and map to
  `internal` (the `map_pool_error_to_wire` precedent).
- **The four `recipe.*` audit kinds and their semantics are append-only.**
  `recipe.registered` / `recipe.updated` / `recipe.removed` (operator-driven,
  session-attributed) and `recipe.launched` (links recipe id → name → sandbox id → the three
  issued capability ids). `recipe.updated` is the DIFF of one in-place update (`UpdateRecipe`,
  tag 104; the id never changes): the prior and new content hash, every changed descriptor
  field named from an append-only vocabulary, and old → new values for the fields classified
  value-recorded — set fields as added/removed member texts, one-to-one; `extra_env` by
  NAME only, the endpoint address without its query, fragment, user name and password.
  It carries no verdict on whether the edit widened anything; one may be added later as
  append-only fields. Every descriptor field is classified value-recorded or changed-only,
  and a field without a classification fails the build. Parity with the `sandbox.*` /
  `network.*` / `backend.*` / `pool.*` kind rules; these four are the recipe slice of the
  audit-kind total. The daemon's default-recipe seed is deliberately SILENT (no audit — a
  startup system action, the capability-template-seed precedent) and gated per seed
  generation on its own `<state_dir>/default-recipes*.seeded` sentinel, so an
  operator-deleted default never returns on restart (a NEW generation in a later build seeds
  its defaults once more).
- **`vm_<cid>` is the canonical `backend_handle` format for macOS AVF sandboxes.**
  Set in `NativeMacOsVmBackend::create` per 4.5c (e.g. `vm_3`, `vm_4`, …). The
  `reconcile_at_startup` path parses this format to walk the sandboxes table.
  Distinct from the Linux backend's `backend_handle = "<pid>"` shape. Reason: macOS
  sandboxes are identified by allocated guest CID, not by a host PID — the AVF VM is
  detached and the host has no useful pid for it.
- **`proxenos.transport=vsock` is the canonical macOS-path cmdline token.** The
  daemon's `NativeMacOsVmBackend::create` bakes this into the kernel command line
  for every AVF VM it spawns (4.5d), alongside `proxenos.sandbox_id=` and
  `proxenos.nonce=`. The entrypoint dispatches on it: token present → AF_VSOCK
  connect to (CID=2, port=52000) with identity from cmdline; token absent →
  no identity, and the entrypoint exits with an error. Any
  value but `vsock` and `hvsock` (HCS) is reserved for future use and causes the entrypoint to
  error at startup. New transports extend the token's enum domain rather than
  introducing implicit-fallback inference.
- **On macOS AVF, spec mounts become virtio-fs shares + a guest tmpfs;
  `DaemonSocket` is skipped.** `NativeMacOsVmBackend::create` translates each
  `Mount::Bind` into a per-share `VirtioFileSystemDeviceConfiguration` (tag
  `proxenos_mount_<i>`, the `SharedDirectory` created `read_only` for RO binds,
  added in `build_vm_config`) and emits the mount plan on the kernel cmdline
  (`proxenos.mount.<i>=<tag>:<guest>:<ro|rw>`,
  `proxenos.tmpfs.<i>=<guest>:<size_bytes>`); the guest entrypoint's
  `mount_shares_from_cmdline` mounts each at boot as PID 1, before any exec.
  `Mount::DaemonSocket` is intentionally NOT honored on AVF — the guest reaches
  the daemon over vsock and the shared host socket is never bind-mounted into a
  sandbox (ADR 0007 D1). AVF mount destinations must be pre-provisioned guest
  mount points (`/workspace`, `/scratch`, and — for the seeded Claude Code
  recipes' Work mount, the harness's own home — `/harness` baked into the image;
  renamed from phase-4's `/work` at v1.0/8.6, pre-1.0 with no installs to
  migrate): the rootdisk is
  read-only, so the entrypoint cannot mkdir mount points at boot, but `mount`
  overlays an existing empty dir on a RO rootfs (arbitrary guest paths would need
  a writable-root overlay — deferred). RO enforcement on AVF is `EROFS` at the
  mount/device layer (RO rootdisk + RO virtio-fs share), NOT in-guest landlock or
  seccomp: landlock is redundant behind the RO mounts, so the AVF command line
  carries no Landlock paths and the entrypoint sets up no ruleset, and nothing
  applies a seccomp filter in the AVF path — the VM boundary is the isolation. In-guest
  seccomp/landlock as defense-in-depth on AVF is a separate, deferred decision
  (`docs/future/0011`). The same `proxenos-agent-entrypoint` runs on every
  backend; `mount_shares_from_cmdline` is gated on a VM transport (`vsock` or `hvsock`).
  Each share is handed to the framework by the folder's number
  (`/.vol/<device>/<number>`), read at create without following a link; a link that
  stands on the path then, or a folder that cannot be looked at or changes during the
  look, is refused in the words of the look. Only where the volume answers that its
  numbers may be used again (no `VOL_CAP_FMT_PATH_FROM_ID`) the path is handed over,
  with a log line. Records and messages keep the path. Pinned by
  `a_folder_is_given_by_its_number_and_a_link_is_refused`,
  `the_number_leads_to_the_folder_whatever_takes_its_name`,
  `each_bind_gets_its_own_folder_by_its_number`,
  `a_folder_without_a_lasting_number_is_given_by_its_path`,
  `a_folder_that_changes_during_the_look_is_refused`,
  `a_volume_has_to_say_that_a_number_is_not_used_again` and
  `avf_create_refuses_a_link_that_took_a_shared_folders_place`.
- **macOS AVF backend requires Apple Silicon (`aarch64-apple-darwin`).**
  the AVF binding + its Linux boot-loader path are practical only on arm64 macOS; the
  `linux-image-cloud-arm64` Debian kernel embedded in the guest image (4.5e) only
  boots on arm64 hosts. Intel macs running the daemon emit the W2-stub warning and
  operate with the macOS AVF backend disabled. No code yet enforces a `target_arch
  = "aarch64"` gate at construction; the disable path is image-driven, not
  architecture-driven.
- **`objc2-virtualization` is pinned to exactly `=0.3.2` (crates.io, generated from
  Apple's SDK headers), and proxd reaches Virtualization.framework through ONE
  crate, `proxenos-avf` — the daemon's only FFI edge to the framework.** The crate
  carries the discipline the framework documents and the daemon relies on: every
  framework call on the VM's serial dispatch queue, `state()` and `canStop` included
  (`VZVirtualMachine.h`: "Every operation on the virtual machine must be done on
  that queue"); per-VM completion handling, nothing process-global, so starts and
  stops of different VMs never share a slot; a `VZVirtioSocketListenerDelegate` that
  `dup()`s each guest connection into an `OwnedFd` and admits it on a bounded
  channel at the port's consumer depth (`NativeMacOsVmBackend::listener_backlog`; a
  full channel answers NO and the guest sees `ECONNRESET`; a dropped listener closes
  what it queued); the console pipe's guest-facing ends owned by the crate and
  closed with the VM, so the host drainer sees EOF and no descriptor or thread of
  proxd's outlives a sandbox (`future/0323`) — with one stated limit: macOS has no
  `pipe2`, so a child proxd spawns in the two-syscall gap between `pipe()` and
  `FD_CLOEXEC` may inherit a console end and hold the drainer short of EOF until
  that child exits (the vendor set no `FD_CLOEXEC` at all; the listener's `dup` is
  atomic); and the stop classification the supervisor reads (`sent` only for a stop
  that was dispatched). It replaced the vendored `arcbox-vz` 0.1.6 + patch
  (`future/0324`, the measured decision: upstream dropped the host-side listener and
  its ObjC layer, so no upstream release can carry the vendor's fixes; the three
  local fixes — queue affinity, the bounded owned backlog, the console ownership —
  are the crate's by construction), which ends `future/0172`'s manual advisory check
  for this crate: `cargo deny` sees the registry dependency. Treat each bump as a
  security-sensitive review: re-read every generated method
  the crate calls against the SDK header (selector, argument types, ownership),
  re-run the live AVF suite and the leak pin; the `objc2` `frameworks v0.4.0`
  milestone carries a breaking `define_class!` ivars change (one site). Pinned by
  `admit_table` (and its property twin `admit_matches_a_bounded_queue`),
  `stop_classification_table`, `console_ends_close_with_the_configuration` (with
  `a_failed_build_leaves_no_console_descriptor` and
  `the_unused_console_input_writer_closes_at_once`),
  `twenty_cycles_leave_no_descriptor_thread_or_crash_report` (live: the leak pin,
  its twenty cycles destroying off the VM's queue with crash reports counted),
  `a_stop_whose_handle_is_dropped_unsettled_is_observed_and_released` (live: a stop
  dropped unsettled keeps the row active until the poll observes it) and
  `two_concurrent_creates_both_handshake_and_release` (live).
- **The AVF listener backlog is bounded per port.** The reason (gortyn/3.3, the
  independent review's High): upstream's per-port accept callback queued every guest
  connection on an UNBOUNDED channel as a bare `i32` duplicated descriptor — a guest
  bursting connects to any per-VM port (52000/52001/52002/52007) could consume host
  descriptors ahead of the daemon's own admission, and a listener dropped with
  entries queued leaked them. `proxenos-avf` bounds the backlog PER PORT at the
  depth the consumer passes to `listen` (`NativeMacOsVmBackend::listener_backlog`:
  each port's backlog is a finite pending-callback backlog chosen from the
  downstream constant; the queues admit independently — these limits neither
  guarantee equal admission (33 pending agent callbacks refuse the 33rd while the
  broker's 32 + 32 slots may all be free) nor a daemon-wide descriptor budget (a
  fully wired VM can hold 305 pending duplicates, N VMs 256·N on egress before their
  loops run; the egress semaphore is taken only after dequeue) — control
  `CONTROL_LISTENER_BACKLOG = 1` (one pending; the guest dials once per boot), egress
  `MAX_INFLIGHT_EGRESS = 256`, inference `INFERENCE_QUEUE_DEPTH = 16`, agent
  `AGENT_QUEUE_DEPTH = 32`; the Unix tiers keep the kernel's `SOMAXCONN`, where a
  pending connection costs no host descriptor; the callback answers NO beyond the
  depth, so the guest's connect fails) and owns each queued descriptor (`OwnedFd`: a
  refused entry and every entry still queued when the listener drops are closed). A
  refusal is diagnosed under no lock — the delegate decides per listener on a
  lock-free `Sink` — WARN once per listener for each reason then debug, except a
  failed `dup`, ERROR every time (the host's own fault, which no budget may quiet),
  and a receiver already dropped at teardown, always debug (a stalled log sink under
  a shared lock would stall every VM's callbacks; a flooding guest must not flood
  the log, short of that ERROR). Pinned by `admit_table` and
  `admit_matches_a_bounded_queue` (`crates/proxenos-avf/src/pins.rs`, hermetic;
  `admit` — the delegate's whole decision once it owns the dup()'d descriptor — is
  the production path minus the ObjC glue), red under an unbounded depth, a leaked
  refusal and a never-closing queue;
  `avf_listener_backlog_per_port_is_the_consumers_admission_depth` (the table and
  the reviewed numbers); and the per-reason budget by
  `a_refusal_warns_once_per_listener` and `a_descriptor_failure_is_error_every_time`
  with `refusal_level_table` (the pure decision over `Sink::warned_before`; the emit
  itself is unobserved, rule (A) of rr-process-4). The registry lock the vendor's
  delegate held is gone by construction: `proxenos-avf`'s delegate decides per
  listener on a lock-free `Sink` (two atomics and the bounded channel; no
  process-wide registry), so no refusal can be diagnosed under a lock and no pin
  probes one. The daemon's per-sandbox budget (32 driven + 32 queued) bounds broker
  admission; this bounds the transport queue in front of it; the guest's own relay
  threads and dials remain the guest's (one root trust domain).
- **The embedded macOS guest image is unpacked again when its hash changes.**
  `proxenos-macos-guest.tar.zst` (Debian-trixie arm64 rootfs + vmlinuz +
  initrd.img, ~64MB compressed) embeds via `include_bytes!`.
  `${state_dir}/macos-guest/.hash` holds the SHA-256 of the embedded archive bytes;
  mismatch → wipe + re-unpack. Empty archive (reachable only when
  `PROXENOS_PREBUILT_MACOS_GUEST_IMAGE` points at an empty file, or on a non-macOS
  daemon binary where the const is `&[]`) → daemon starts with the macOS AVF backend
  disabled and a clear warn. A configured macOS build always produces a non-empty
  archive: `build.rs` invokes `assets/macos-guest/build.sh` and panics if no
  container engine is reachable. Future hash-mismatch-after-reunpack failures will
  surface as a new `sandbox.create_failed` reason `avf_guest_image_corrupted` —
  append-only, added when the code that emits it lands.

---

## Routing (v1.0/phase-6)

- **The hosted gate is fail-closed.** Absent the explicit `allow_hosted` flag
  (request-level OR alias-level), pools on `HostedTrusted` / `HostedAggregator`
  backends are excluded at the *hard-filter* stage — **including when nothing
  local matches**, where the result is `NoEligiblePool` naming the flag (the
  near-miss report shows the hosted pools that would have matched), never a
  silent widening. No prompt egresses to a hosted provider by fallback surprise.
  The gate is structural, not a policy choice — which is why
  `HostedOnlyWhenFlagged` was retired as a preset (decision 1). Pinned by the 6.2
  scenario table.
- **Unclassified pools never match a class floor, and the facts→class default
  never upgrades on absent information** (Amendment 07, now enforced in code). A
  model with neither an override nor a `total_params` fact is *unclassified* and
  excluded from class-floored selection. The sixth `capability` *scoring* factor
  (added 6.2 to give `PreferLargestModel` a dimension) is distinct from this
  *filtering* contract: it ranks eligible candidates and scores an unclassified
  pool at a floor, but never lets one *match* a class floor it was filtered out
  of. Exact-model / `Model(..)`-alias requests bypass class entirely.
  **`AliasTarget::Any` (v1.0/7.4) does not relax this rule — it declares no
  floor at all**: a *policy* target ("my best available") under which every
  routable pool is target-eligible, unclassified included, because admitting
  unknown-capability pools under no floor claims no capability from absent
  information. Flavor/context/modality, the fail-closed hosted gate, and the
  scorer (unclassified at the capability floor) apply to `Any` unchanged —
  `Any` widens the *target match*, never the gate or the floors. The
  `target_kind` discriminant set (`"class"`, `"model"`, `"any"`) is
  append-only (row data + `route.alias_set` payloads). Pinned by the 7.4
  scenario rows (fresh-install-routes; gate-still-closed-under-Any;
  unclassified-ranks-at-the-floor — each beside the floor still excluding on
  the same registry). The seeded `proxenos/default` is the one `Any` seed;
  classifying pools via the override table remains the *graduation* path to
  the `proxenos/<class>` floors.
- **Stale residency is a latency miss, never a routing error.** A `paged_out`
  candidate is routable at a weighted load-cost (the `residency` factor), not
  filtered out; authoritative readiness is known only at dispatch (phase-7).
- **Alias resolution is deterministic and total-ordered** — registered alias name
  ▸ exact `model_variant_id` ▸ `NotFound`. An alias may shadow a real model id;
  that is documented operator choice (the seeded `proxenos/` prefix makes
  accidents unlikely). `route.alias_set` / `route.alias_removed` audit the
  mutations (the `pool.override_set` precedent). Pinned by the 6.1 resolution-order
  tests incl. shadowing.
- **The probe still never benchmarks; `trigger_bench` is operator-explicit,
  manage-gated, and the only writer of `effective_throughput`** (v1.0/6.4). The
  periodic reconcile never calls it (the phase-2 never-fault-in-to-measure rule
  holds unchanged); the only path to throughput data is `calibrate_pool` (tag 86,
  `gate_pool_manage` — it perturbs the backend, faulting a model in and possibly
  evicting resident ones) → `BackendAdapter::trigger_bench` →
  `record_pool_throughput` (which stamps `last_probed_at`). Hosted adapters return
  `AdapterError::Unsupported` from the default trait impl — hosted throughput is
  never measured. `trigger_bench` maps oMLX's single-request `gen_tps` (decode TG)
  to `ThroughputSample` at `measured_at_concurrency = 1`. No new audit kind: the
  throughput write is advisory and deliberately unaudited (the pool-registry
  rule); an operator-perturbation `pool.calibrated` kind is a recorded append-only
  deferral (`docs/architecture/routing.md`). Pinned by the
  `proxenos-backends` bench wiremock test + the `#[ignore]`d live bench.
- **Every `decide()` emits `route.decided`** — dry-run included (an operator
  probing routes is operator action) — with requestor attribution (Principle 14):
  requestor session, target string, resolution discriminant, selected `pool_id`
  (or none + the no-eligible reason), preset, candidate count, and the **`scorer`
  discriminant**. The scorer set (`proxenos_routing::ROUTE_SCORER_IDS`, starts
  `"default_v1"`) is append-only — strategos replaces *who scores*, never
  *whether the chain records it*; tripwired by `scorer_set_is_append_only`. The
  emitter is warn-and-continue on an audit-append failure (a read-only what-if
  must still answer; the fail-closed-on-audit posture is for credential plaintext,
  not decisions).
- **Routing performs no memory admission** (decision 4). `Pool` carries no
  footprint field; the backend's own prefill admission control is authoritative,
  and daemon-side double bookkeeping would diverge from it. Concurrency is the one
  live interface — `RouterState`'s per-backend in-flight counters, which the
  scorer weighs as headroom (fed by the endpoint's live dispatch since
  v1.0/7.2; the balance rule lives in the endpoint section below). Real memory
  admission, if ever wanted, belongs to `future/0014`.
- **`calibrate_pool` is the one dispatch-reachable `resolve_for_daemon` caller**
  (the credentials-section narrowing): it resolves only the pool's backend's
  bind-time credential, `PoolManage`-gated, plaintext never returned — see the
  `Broker::resolve_for_daemon` invariant above. Its `credential.resolved` egress
  is attributed to the distinct `pool_calibrate` consumer.
- **The scorer factor set grew `network_distance` at byzantion/4.1**
  (append-only growth: `locality` keeps its name as the SOVEREIGNTY
  contribution with its original values; `RouteExplanation` and the
  `route.decided` payload append fields, never rename). The **neutrality
  property is normative**: any candidate set containing no mesh peer —
  hosted included — ranks byte-identically to the pre-fleet engine
  (table-pinned; the regression suite is the standing bar). Remote
  candidates enter `decide()` only through the snapshot's remote-view side
  (`CrossNodeBackendView`-typed — `endpoint_url` structurally absent; a
  view is never widened into a `BackendInstance`). `FilterStage` gained
  `PeerUnreachable` + `CapabilityGate` (append-only): presence gates
  CANDIDACY with a named near-miss, never authorization.

---

## Inference endpoint (v1.0/phase-7)

Subsystem deep-dive: [`endpoint.md`](endpoint.md). The phase's locked decision
record is `prds/v1.0/phase-7-design-notes.md` (decision 7 amended as-built).

- **The egress proxy is not on the inference path and is not modified.**
  *Scoped (gortyn/phase-5, 2026-09-28):* "not modified" binds INFERENCE work —
  no inference feature or fix reaches into `egress/`, and the inference path
  never crosses the proxy. The proxy's own egress features do change it:
  gortyn/3.2's port-affine admission (`48004a35`, ADR 0037) and gortyn/phase-5's
  `.mesh` branch. The
  per-sandbox inference channel is dedicated plumbing (a per-VM listener on port
  52002; in-guest: the
  agent's loopback pump at `127.0.0.1:52002`); CONNECT-only stands. The
  phase-7 branch carries an **empty diff** under `crates/proxenos-sandbox/src/egress/`
  — keep it that way: a bug that points at the proxy gets fixed elsewhere
  (the NO_PROXY bullet below is the worked example).
- **Client-supplied credentials die at ingress** — `authorization` /
  `x-api-key` are stripped from the header map *before dispatch can observe
  it*: never logged, never forwarded. Nothing compares them but the host
  listener's key check (`future/0179`), which runs before the strip.
  Attribution is structural: it comes from the channel or the listener, never
  from a header. On a sandbox's channel the key header is
  client-must-have-a-value ceremony (usually the recipe-injected
  `proxenos-keyless-local` placeholder). Backend credentials attach only via
  the resolver's bind-time narrowing — never caller-chosen — under the
  consumer discriminant **`"endpoint_dispatch"`**; the `credential.resolved`
  consumer set is now `["backend_probe", "pool_calibrate",
  "endpoint_dispatch", "mesh_dispatch"]`, append-only (tripwired) — the
  fourth member is the mesh serving path's bind-time attach
  (byzantion/4.3).
- **The model rewrite is the only BODY mutation, both directions. Headers are
  not verbatim in either direction** — the request side strips the ingress
  auth plus hop-by-hop/entity headers, and the response side exposes only
  `Content-Type` (detail below; the two clauses of this bullet used to
  contradict each other). This governs FORWARDED upstream responses; the
  endpoint's own refusals (`EndpointError`) set their own headers, today only
  `Retry-After` on the backend-down 503. Exactly `{model, stream}`
  is read (lenient parse); `model` is rewritten to the selected pool's
  `model_variant_id`; unknown body fields pass through untouched (the backend
  owns its own validation), with one exception: a body with the key
  `$serde_json::private::RawValue`, at any depth, is refused as if it were no
  valid JSON, because serde_json keeps that key for itself (RUSTSEC-2026-0650).
  Pinned by `serde_json_s_own_key_is_refused`. **The body must be a JSON
  OBJECT, and that gate is semantic rather than syntactic** (repo-correctness
  hardening, R6): `[]`, `1`, `"x"`, `true` and `null` all parse, and
  `serve_target` refuses each as `malformed`. The rewrite itself is TOTAL: it
  reads the body as an object and answers anything else with an error, never a
  panic, so the property does not rest on a caller-side gate. A body is never
  parsed into a tree. It is checked as JSON whole, by serde_json's own parser,
  and only its top level is kept; below that every byte goes out as it came. Each
  sandbox, the host listener and each mesh member has one body read at a time.
  Pinned by
  `a_body_that_only_a_full_read_refuses_is_refused_on_both_paths`,
  `nested_values_reach_the_backend_as_they_were_sent`,
  `one_source_reads_one_body_at_a_time` and
  `a_member_has_one_gate_and_not_another_members`. The mesh serving plane hands
  the core a peer's collected body verbatim, so a caller-side gate is exactly
  what cannot be relied on; the local path refuses these bodies earlier, because
  they have no `model`. Client request headers forward verbatim minus the
  ingress strip and hop-by-hop/entity headers (live-found at 7.4: dropping
  `anthropic-beta` 400s a body the client validly beta-gated);
  `anthropic-version` defaults only when the client sent none. The upstream
  response body/SSE bytes and status pass through byte-for-byte, but the axum
  edge deliberately exposes only `Content-Type` from the upstream header map;
  every other response header, including `Location`, is stripped. No
  cross-flavor translation in v1 (the flavor hard-filter
  with `FilterStage::Flavor` near-miss attribution is the honest answer).
- **ONE inference body-size cap, shared by all three planes**
  (`proxenos_types::MAX_REQUEST_BODY_BYTES = 64 * 1024 * 1024`;
  repo-correctness hardening, R7/R8). It lives in `proxenos-types` because the
  planes that must agree cannot see each other: `proxenos-endpoint` is
  CI-forbidden from depending on `proxenos-mesh`, and `proxenos-mesh` is
  feature-gated off in the default build. Enforced at three points — the mesh
  serving plane's `InfChunk` accumulator (request direction), the endpoint
  router's `DefaultBodyLimit` (BOTH ingresses: the loopback host listener AND
  every per-sandbox `ChannelListener`, which had axum's 2 MiB default and so
  refused ~32× smaller than the plane beside them), and the requester-side
  buffer for a mesh peer's non-streamed RESPONSE (which had no cumulative bound
  at all — only the 4 MiB per-frame `MAX_FRAME_LEN`, on peer-controlled bytes).
  The endpoint's over-cap refusal carries the FLAVOR-shaped JSON error, not
  axum's plain-text 413: the handlers take the extractor rejection by value,
  because the extractor runs before any handler body and is the last place the
  route's flavor is known. The local buffered arm carries the same cap.
- **No mid-stream failover, ever.** Failover walks the ranked chain on
  connection failure **before the first response byte** only; once a response
  has begun — any status, mid-stream death included — it returns verbatim (a
  retry would duplicate tokens or splice streams).
- **Attribution is structural; `route.decided` fires per request that reaches
  routing.** Requests on sandbox S's channel are `sandbox:<S>`; host-listener
  requests are `host-loopback`. The identity is the per-sandbox listener, never request
  contents; `requestor_context` is an append-only field on the existing
  `route.decided` payload (kinds stay at the registered count — a field, not
  a kind), and channel requests set the envelope's `actor_sandbox`.
- **`RouterState` counters balance on every exit path** — completion, client
  cancel, error, and each failover hop (RAII guard moved into the response
  pass-through). Pinned by the wiremock exit-path suite.
- **The channel exists iff the recipe targets the broker** (`endpoint_config
  .base_url == "proxenos://broker"`, exact match at validation): the
  `Mount::InferenceSocket` directive is injected by `resolve_launch` as
  platform plumbing, never recipe content (fix-#6 extended), and every
  backend serves the channel and sets the in-guest pump env on it alone
  (fail-closed: no directive or no wired sink ⇒ no channel, no pump). Possession of the
  channel IS the inference grant in v1 (no `LlmInference` capability; a
  first-class one is a recorded v2 multi-principal question).
- **One sandbox's inference channel is bounded** (`admission.rs`): at most 256
  open requests, each until proxd has handed the last of its answer to the
  connection, or the request is given up; at most 256 MiB of request bodies; and
  at most 288 connections. A body counts once, by its length, until its last copy
  is out of memory; proxd may hold two copies of it. One that declares no length
  counts as 4 MiB, then as the whole
  64 MiB of the cap until it has arrived. The channel speaks HTTP/1 only, so one
  connection carries one request at a time. A request over a limit waits, and
  proxd takes no more of its body than the connection's buffer holds. After 30 s
  it is refused with a 429; a body without a declared length may wait once more,
  for the rest. What is left of a refused request's body is read first and dropped,
  for at most 64 MiB and 5 s, so that a client that is still sending sees the
  answer; one that sent `Expect` is refused at once. A connection over the limit is
  closed without an answer, and so is one that sends no whole request head for
  120 s, from its start or its last answer. A request that has begun has no such limit: it keeps its place until
  it is answered or its client hangs up. Answers are not counted: one that is
  not streamed is held whole, up to the cap. Each sandbox counts for itself:
  there is no limit for all of them together. The host listener has none of
  these limits. What is free of the 256 MiB goes to whoever fits, so smaller
  requests pass a larger one that waits. Enough bodies without a declared length
  can block each other until their wait ends. A refused request never reaches routing, so it has
  no `route.decided` row, only its count in the log. Pinned by
  `the_257th_request_waits_30_s_and_is_refused`,
  `bodies_that_do_not_fit_together_wait`,
  `small_bodies_pass_a_large_one_that_waits`,
  `a_body_without_a_length_holds_what_it_may_become`,
  `a_body_that_outgrows_the_room_is_refused_after_30_s`,
  `what_a_body_did_not_need_lets_the_next_one_in`,
  `a_body_reaches_the_handler_in_large_pieces`,
  `an_outgoing_text_holds_the_bytes_until_the_answer_begins`,
  `each_way_out_gives_back_what_the_request_held`,
  `the_289th_connection_is_closed`,
  `a_connection_without_a_next_request_is_closed_after_two_minutes`,
  `a_client_that_hangs_up_on_a_silent_backend_gives_its_place_back`,
  `only_the_sandbox_that_is_full_waits` and
  `a_sandbox_channel_speaks_http_1_only`.
- **The host listener is loopback-only and asks for one key, on by default**
  (`PROXENOS_HTTP_LISTEN`; non-loopback refused at startup AND at bind, with an
  accept-time loopback filter as a third barrier). No TLS, no off-box exposure in v1. It is **enabled-and-visible by default**
  for packaged installs (the launchd flow writes `http_listen`; the Settings
  pane discloses it with an OFF switch — v1.0/8r, Finding A), *safe by default*
  because two checks run **before dispatch** on the `HostLoopback` path, in this
  order. First an **Origin/Host allow-list** (`host_loopback_guard`): a request
  carrying a browser `Origin`, or a non-loopback `Host`, is `403`'d, closing the
  DNS-rebinding-via-browser vector. Then the **key** (`host_key.rs`,
  `future/0179`): every route but `/healthz`, an unknown path and any later
  route included, answers `401` unless `Authorization: Bearer <key>` or
  `x-api-key: <key>` matches; one match is enough. The body of a refused request
  is read and dropped before the `401`, for at most 64 MiB and 5 s in all: an
  answer to a client that is still sending can reset the connection, and the
  client then never sees the answer. A request that carries `Expect` is refused
  at once. proxd makes the key at the
  first start with the listener and the check on, in
  `<state_dir>/http-listen.key`, owner-only from creation. With the check on, a
  key file that is loose, unreadable or malformed keeps the listener shut with a
  WARN; no start replaces it, only a person does (`proxd http-key renew`, or the
  app). A listener that was not told who may use it refuses every request but
  `/healthz`. The key is never logged and never forwarded.
  `http_listen_require_key = false` turns off the key check only. The key keeps
  other OS accounts out, administrators aside; it proves "a process that could
  read the operator's file", never a seat (see the seat-boundary invariant under
  Capabilities, and `docs/future/0021`). Pinned by
  `every_route_but_the_health_check_asks_for_the_key`,
  `the_browser_guard_comes_before_the_key`,
  `a_refused_body_is_read_within_two_limits`,
  `without_a_word_on_the_key_the_port_serves_nobody`,
  `a_sandbox_channel_does_not_ask_for_the_key`,
  `a_key_file_that_cannot_be_used_keeps_the_port_shut` and
  `the_port_asks_for_the_key_that_the_command_shows`. Both checks are scoped to
  `HostLoopback`; the per-sandbox channel (`Attribution::Sandbox`) is never
  browser-reachable and is untouched.
- **NO_PROXY is injected, not assumed** (live-found at the 7.4 flagship —
  the corrected decision-1 assumption): whenever a backend injects the egress
  proxy vars it also injects `NO_PROXY`/`no_proxy=localhost,127.0.0.1,::1`,
  because proxy-aware clients (Claude Code included) otherwise route
  guest-loopback targets through the relay as absolute-form plain HTTP into
  the CONNECT-only 400. Load-bearing for the brokered pump; pinned by
  `create_injects_data_plane_env_iff_wired_and_gated` (live fixtures that *deliberately* proxy a host-side loopback
  echo use curl `--noproxy ""` — a thing production guests never do). Beside
  them ride `NODE_USE_ENV_PROXY=1` (Node's built-in `fetch` — corepack —
  honours the proxy vars, `NO_PROXY` included, only under it) and
  `YARN_HTTPS_PROXY` (Yarn 4 reads only its own), both measured
  (release-readiness F3): without them those clients dial directly and fail
  as a DNS error. The loopback bypass under `NODE_USE_ENV_PROXY=1` is pinned
  live by `live_macos_egress_group_smoke`'s node case.
- **(Reaffirmed) the `/v1`-suffix convention: translate, never concatenate —
  now four sites** (the Anthropic + OpenAI-compatible adapter probes, the
  dispatch `inference_url`, and the launch-time `proxenos://broker`
  translation: anthropic → host root, openai → `/v1` base). The sentinel
  string never reaches the guest.
- **Seed generations are sentinel-gated per generation** (v1.0/7.4,
  generalizing the phase-4 rule): each seed generation (recipes:
  `default-recipes.seeded`, `default-recipes-v2.seeded`; aliases:
  `default-route-aliases.seeded`, `default-route-aliases-v2.seeded`) gets its
  own state-dir sentinel, so an operator-removed default from one generation
  stays removed while a later generation's seed still lands exactly once on
  existing state dirs. Seeding stays silent (no audit) and never overwrites
  an existing name.
- **A known-but-down backend answers 503, never 404** (release-readiness
  T13f, `future/0194`). A model whose servable pool is on a known-but-down
  backend answers 503 + `Retry-After` (60 s), never 404, for as long as that
  backend stays known-down. Known-but-down means an enabled local pool on an
  `Unreachable` backend, or a pool a peer last advertised whose backend view
  now reads `Unreachable`. Servable means it is on a `Local` backend and
  passes the flavor gate and the fleet-use scope it would face when up. This
  covers an exact model, an alias to one, and an `Any` alias (the seeded
  `proxenos/default`); a class alias (`proxenos/small|mid|large|frontier`)
  still answers 404 while its pools are down
  (owed/release-readiness/t13/33). A
  removed backend, a locally disabled pool, or a model a reachable backend no
  longer serves stays 404; a peer pool disabled during the outage answers 503
  until the backend returns. A down backend on an unreachable peer keeps the
  PeerUnreachable 503 for an exact model or an alias to one; an `Any` alias
  ignores it (nothing clears an absent peer's down set until this seat
  restarts, and under `Any` it would answer every request nothing else can
  serve). When the engine already answers that 503, only a local down backend
  replaces it. The peer half is RAM-only requester memory
  outside the routable view, never a routing candidate. `route.decided` is
  unchanged (`unresolved` / `no_eligible`).

---

## Control-plane app + distribution (v1.0/phase-8)

See also `docs/architecture/app.md`, `app/README.md`, `docs/build/updater.md`,
`docs/build/clean-machine-acceptance.md`, and `docs/prds/v1.0/phase-8-*.md`.
(The 8.1 PTY-attach and 8.2 async-job invariants are under Sandboxing /
Capabilities above; this section covers the app + the distribution build.)

- **The control-plane app is an ordinary IPC client (Principle 17).**
  `proxenos-app` (the macOS-gated Tauri core under `app/src-tauri/`) reuses the
  existing Rust client crates wholesale; it carries no authority of its own and
  no daemon code path assumes the app is the caller. The UI shell is replaceable
  by construction — everything rides the daemon IPC boundary.
- **The wire protocol has exactly ONE client implementation — the Rust crates;
  Rust↔TS drift is a build error.** Command DTOs live in
  `app/src-tauri/src/types.rs` with `#[derive(TS)]`; `cargo test -p proxenos-app
  --lib` regenerates `app/src/lib/bindings/` and CI fails on a dirty diff.
  `app/src/lib/ipc.ts` is the only file that names invoke-command strings; the
  frontend never speaks frames. Svelte 5 runes only; Bun is
  package-manager/script-runner only (Vite bundles; nothing ships under Bun);
  `svelte-check` is in the gate; `bun audit` runs in the scheduled
  non-blocking advisories lane (`docs/release-engineering-followups.md`) and,
  at a tag, in the release workflow, where a finding stops the release.
  Bun is pinned: `.bun-version` is the one version CI installs, and the guest
  images' Bun donor is digest-pinned to the same release, in lockstep.
- **No layout-shifting UI — reserve space, don't reflow.** A UI element that
  appears, disappears, or resizes MUST NOT move already-placed elements. Give
  transient/conditional content a *reserved* slot that fills in place — an
  error / hint / validation line, a `loading…` / `Queued ✓` state, a badge, a
  streaming row — so its neighbours stay put; or take it out of flow
  (absolute/overlay). Carving out and filling a fixed region is fine; *moving*
  an element that's already on screen is not. The check: trigger any state
  change and every other element is exactly where it was. The narrow exception
  is genuinely additive growth the user is watching (appending rows to a
  streaming list); spontaneous appear/disappear jolts are not.
- **The daemon's launch defaults come from two files and no third: the config
  file, which is the ONE sanctioned daemon-behaviour addition outside 8.1/8.2
  (v1.0/8.6), and, under it, the join's own settings file (join-ceremony).**
  `<state_dir>/config.toml`
  (beside `node-name`/`socket-path`/`state.db` — NOT a home dotfile, so it honours
  `--state-dir`). Precedence is **flag ▸ env ▸ file ▸ join file ▸ default**
  (clap
  `ArgMatches::value_source`: a `CommandLine`/`EnvVariable` source wins; a
  `DefaultValue` or unset `Option` lets the file supply it) — so the dev loop
  (flags + `PROXENOS_*` env) is byte-for-byte unchanged. Contents = launch
  defaults ONLY. Top level: `http_listen`, `http_listen_require_key`
  (`future/0179`: a bool, absent ⇒ `true`; anything else refuses startup without
  repeating the value; an older proxd refuses a file that contains it, so a
  rollback removes it first), `ssh_agent_socket` (gortyn/3.4),
  `ssh_agent_forward_seat` (gortyn/4.4), `pool_probe_interval_secs`,
  `route_policy`, `log_level`, `backend`, `firecracker_binary` (byzantion/8.1,
  file ▸ env, no flag); and three file-only tables, `[mesh]` (presence IS
  enablement, as the join file's is, below), `[grants]` (presence is not) and
  `[approval]` (gortyn/phase-6:
  `timeout_secs`, one of {15, 30, 60, 90}, default 30, any other value
  refusing with the set named; parsed on every platform; O7 dropped
  `steal_focus`; gortyn/phase-7: `prefer_factor`, one kind name, file-only,
  unknown refuses startup, absent = native-first). (This list read `http_listen …
  backend` until gortyn/4.4 and had been stale since byzantion/8.1; it is
  the as-built `FileConfig`.) An absent file is ordinary, a malformed /
  unknown-key file fails startup — so a top-level key written AFTER a table
  header lands inside that table and refuses.
  `ssh_agent_forward_seat` names the key-holding seat the HOST agent door
  forwards to and GRANTS NOTHING: unset ⇒ no door exists (on Unix a leftover
  socket is unlinked); set ⇒ startup refuses on a non-canonical uuid, with the
  mesh off, when it names THIS seat, and, on Unix, when the daemon's runtime
  directory is not a private real directory of its uid (the door binds beside
  the IPC socket), or when that runtime directory is lexically at or under
  `--state-dir`. Both directory refusals precede the store opening and sandbox
  reconciliation; relative paths and dot components are normalized without
  resolving symlinks, so an alias of either directory is not seen.
  `a_configured_door_refuses_runtime_at_or_under_state_table` pins the one-way
  containment check, including the `/state2` versus `/state` boundary.
  The directory check verifies the runtime directory itself,
  not its ancestor chain: the contract assumes ancestors remain protected
  against replacement by other users, with sticky-bit protection where an
  ancestor permits group/other writes (`docs/future/0127`).
  On Windows (gortyn/8.3) the door is the daemon pipe's `-agent` twin
  (`proxenos_ipc::agent_door_pipe_name`, the ONE derivation), bound through
  `Listener::bind_pipe` as the pipe's first instance, so its DACL is the host
  pipe's (owner + `LocalSystem`). The derivation refuses a name Win32's open
  would rewrite (a `/`, or a trailing dot or space), so startup, the bind and
  `enable` name the same pipe. Startup refuses early, before the store opens,
  when the twin's name is already listed, and the bind refuses a name still
  held. Each accepted client meets `pipe_client_refusal` in order: proxd's own
  process is refused whatever its identity (its anonymous upstream dial is the
  configuration error the refusal names), then a client with no readable SID or
  of another account — strict SID equality, `LocalSystem` refused, the Unix uid
  rule. Session is not a boundary: pipe names are machine-global. An upstream
  that names the door pipe, compared as `CreateFileW` opens it (through Win32's
  path rewrite, ignoring case), refuses startup.
  While the listener lives, no account outside the pipe's access list can
  take the name (§ "Every Windows host IPC pipe is scoped at construction").
  On Unix, `proxenos-ssh enable --identity-agent` holds the door to the same
  standard
  before it points ssh at it, judged from outside by `lstat` and never by a
  connect: the socket must exist and be a socket (a dangling `IdentityAgent`
  would hide the operator's own agent keys from every `.mesh` host), owned by
  this uid at exactly mode 0600, inside a real, non-symlink directory owned by
  this uid with no group or other bits. The DIRECTORY check, judged first, is
  what stops another uid's socket planted in a shared fallback directory from
  receiving this user's `.mesh` signs: no other uid can place anything in a
  private directory of this user's. The socket's own owner-and-mode check is
  belt-and-braces behind it, and its mode half is what refuses a socket the
  daemon has bound but not yet chmodded. Both halves are pure predicates
  (`is_private_dir_of`, `is_door_socket_of`), tabled arm by arm in
  `door_standard_predicates_table` (gortyn/4.6 review, F-73). A socket file a
  crashed daemon left behind passes,
  since detecting it would mean connecting. On Windows the flag checks the twin
  by listing the pipe namespace, never by an open, and so establishes only that
  a pipe of that name exists (PRD Q-2): the daemon's first-instance bind and
  early refusal are the compensators. It takes the twin from the same
  derivation, which refuses a name Win32's open would rewrite, and writes
  `IdentityAgent "//./pipe/<name>"`, the one spelling OpenSSH for Windows 9.5p2
  reads verbatim (measured, gortyn/8.3 M0). The
  config file is NOT on the app's write surface, and any same-uid
  process that can edit this file is inside the door's trust domain by
  construction. App UI preferences stay
  client-side in the app's localStorage (the state-dir override can't live in a
  state-dir file — chicken-and-egg). The app's config-file write surface is
  KEY-SCOPED and enumerated: `http_listen` (v1.0/8.6), `http_listen_require_key`
  (`future/0179`) and `[mesh].relay_selection` (byzantion/6.3, ADR 0021 —
  format-preserving via `toml_edit`, app core only; refuses a malformed file;
  never touches another key). All are launch-defaults semantics — "applies at daemon restart" is
  stated in the UI, and the daemon gains no write RPC and no config re-read
  (`future/0045` records the live-reload upgrade + its triggers). No new
  authority, no audit kind. **The join's own settings file**
  (`<state_dir>/join.toml`, a fixed path beside the config file) is the ONE
  other source of launch defaults, and it sits UNDER the config file: flag ▸ env
  ▸ `config.toml` ▸ the join file ▸ default. Only the join step writes it,
  replacing it whole, and only the leave step deletes it; both are subcommands
  of `proxd` that a person runs on the machine as the daemon's account, never
  the running daemon and never the app. It holds at most ONE `[coordinator]`
  (`endpoint_id`, `relay_url`) and at most ONE `[entitlement]` pair (`url` with
  `managed_suffixes`, always both), and `root_sha256`, the SHA-256 of the root
  key it was written for, and nothing else; an unknown key refuses startup. Its
  presence IS enablement, as the `[mesh]` table's is: the mesh is on when either
  exists, and the pinned root is then required as before. What a person typed
  wins. A `[mesh.entitlement]` table that sets `url` or `managed_suffixes`
  supplies the whole pair; the pair is never split across the two files. A
  `[[mesh.coordinators]]` entry wins over the join's for the same `endpoint_id`,
  and other typed entries are used beside it. The join step writes the file
  LAST, after the root-key confirmation, the selected snapshot's verification
  and the permitted trust files' install, and only values it has checked against
  the snapshot that will remain installed: the coordinator's id is a member of
  it and not this machine; its relay address is in that snapshot's signed relay
  set; the entitlement pair is a built-in ring's, picked by that signed relay
  address, or one the person typed to confirm. Mixed built-in rings in the
  effective relay set, missing coordinates when effective relays exist, or
  incomplete coordinates, a coordinator relay excluded by `relay_selection`, an
  unlisted coordinator with a built-in ring elsewhere in the effective set, and
  an argument pair that disagrees with the selected built-in ring refuse the
  settings whole: no file is written. With no effective relays, no coordinates
  and no entitlement arguments, an otherwise empty file is written, naming its
  root, and enables the mesh. An absent file is ordinary. A file that is
  unreadable, malformed, written for another root or (Windows) out of custody
  refuses startup; it is never dropped. The daemon reads it once, at start, and
  gains no write and no re-read. No new authority, no audit kind. Join, leave
  and daemon startup share exclusion
  over the same state directory. Startup takes it before the first settings or
  trust read and any mutable state preparation, and holds it for the daemon's
  lifetime without a gap at store open. Join and leave hold it from their
  checks through their mutations. A busy refusal precedes every mutation; the
  person stops the daemon before either command. A first join refuses ANY
  installed root, a kept member list and a kept grant set; a join on the root
  that this machine's own finished join installed is a re-join. Neither writes
  config keys. A same-root re-join verifies the installed and candidate
  snapshots under one policy and refuses an older candidate before mutation. The
  installed snapshot is the list that a daemon start would use: the newer of
  `snapshot.bin` and the kept member list. At equal epoch it retains identical
  signed bytes and permits settings repair; different bytes refuse. An
  unreadable or unverifiable installed snapshot refuses; only NotFound is
  absent. Every settings check uses the selected snapshot that will remain
  installed, including its binding of this machine's own keys. A different root
  still refuses. The final settings rename commits initial enablement only when
  no typed mesh table or prior join file exists; it is not a transaction over
  trust and settings together. If a join file exists and the selected snapshot
  would change the installed bytes, the whole command refuses before mutation
  and requires leave followed by a fresh join. An absent installed snapshot also
  counts as a change while a join file exists; leave tolerates a proven-owned
  snapshot already absent, subject to its other checks. An identical-snapshot
  settings repair remains allowed. This refusal installs nothing. The commands
  refuse relative or non-default
  root or snapshot paths, and the grant set's when the join places one. Leave
  removes only files proven installed by the join, config keys the join wrote,
  and the kept member list and the kept grant set, whose names are proxd's own
  (regular files only; a link or folder at either refuses the whole leave);
  absent or ambiguous ownership evidence refuses before deletion. The join's
  record names the settings file before the join writes it, and that mark alone
  is its evidence: leave removes the file also when it no longer reads, and
  first of all. A settings file that no record names is never adopted, replaced
  or deleted, and refuses the whole join or leave. A snapshot or grant set
  replaced at its recorded destination
  stays the join's while it verifies under the recorded root; the root stays
  the join's only while its bytes are the recorded root's. A pre-existing
  operator-managed file is never adopted or deleted. The builder's ownership
  evidence must survive interruption and later commands; its format and custody
  require their own explicit design before deletion ships. With no such
  evidence, the fallback is refusal and printed by-hand handling. Impl:
  `proxenos-daemon/src/config.rs`.
- **A starting daemon never takes a Unix socket that answers** (`future/0020`).
  Two daemons of one user with different state directories share the socket's
  path and no lock. So the start looks before it binds: once under the early
  lock, before its log is up and its store opens, and again at the bind, which
  decides. Something that accepts, whose queue is full or that does not answer
  in 2 s refuses the start. A socket that refuses five times within half a
  second, the same file each time, is left over and is replaced; one refusal
  proves nothing, because macOS refuses for a live listener with a full queue
  too. If the file becomes another one meanwhile, or somebody takes the path
  before the bind, the start refuses; if it only goes away, the path is free. A
  file, a folder or a link at the path refuses and is never deleted. At its end a
  daemon deletes only the socket that it made. Not covered: two daemons that
  start in the same instant over a leftover, a listener on macOS whose queue
  stays full for the whole look, and a proxd older than this rule, which still
  takes the socket. The host agent door beside the socket keeps its own rule. On
  Windows a pipe name that is held refuses the start. Pinned by
  `a_live_listener_keeps_its_socket`,
  `a_live_listener_with_a_full_queue_keeps_its_socket`,
  `a_socket_that_changes_during_the_look_is_left_alone`,
  `a_socket_that_goes_away_during_the_look_leaves_the_path_free`,
  `what_is_not_a_socket_is_left_alone`,
  `a_listener_leaves_its_successors_socket` and
  `a_second_daemon_leaves_the_first_ones_socket`.
- **Updater trust model: pinned pubkey, signed update files, unsigned static
  manifest, downloads in the Rust core (v1.0/8.6).** `tauri-plugin-updater`
  verifies each update against the public key pinned in `tauri.conf.json`
  (`plugins.updater`); the endpoint is
  **https-only** — release builds hard-error on a non-https endpoint, and
  `dangerousInsecureTransportProtocol` is a TEST-only build override (set by the
  build script's `UPDATER_ENDPOINT` path), NEVER the committed config. Download +
  verification happen in the Rust core, so the WebView CSP stays
  no-remote-content. Production endpoint = GitHub Releases `latest.json` (zero-infra,
  404-soft until public). The **private updater key NEVER lands in the repo**; the
  update artifact is a gzip TAR (`tar -czf`, not a zip) of the signed+notarized
  `.app`, signed with the updater key (`docs/build/updater.md`). The manifest itself is
  unsigned and has no expiry, so whoever serves it can withhold an update, but cannot
  make the app install one that the key did not sign. A release build therefore carries
  the commit date of its tag, and when that date is more than 90 days old by the
  computer's clock, the app says so; it never blocks.
- **The daemon helper ships with the app — one bundle, one version.** An update
  replaces its file; the running daemon stays the old one, and the app offers to
  refresh it (§"Linux packaging", both platforms). `proxd`
  ships inside the `.app` as a Tauri `externalBin` sidecar (→ `Contents/MacOS/proxd`)
  and runs as a per-user LaunchAgent registered via `launchctl` from the Settings
  toggle (the SMAppService migration is a pre-release revisit —
  `docs/release-engineering-followups.md`). The plist runs a BARE `proxd` that
  reads its `config.toml`, and sets one variable, `PROXENOS_LOG_FILE`, because proxd
  must know where its log goes before it reads `config.toml`. No Mac App Store (the
  launchd helper rules it out).
- **macOS signing is inside-out; the release embeds the REAL guest image.**
  `codesign --deep` does NOT propagate a nested binary's entitlements, so `proxd`
  (which needs `com.apple.security.virtualization`) is signed FIRST with
  `proxd.entitlements`, then the app wrapper re-sealed over it
  (`scripts/sign-app-dmg-macos.sh`; `NOTARIZE=1` notarizes+staples the app and
  the DMG). `externalBin` is injected at BUNDLE time (`--config`), NEVER the
  committed `tauri.conf.json` — `tauri-build` validates the sidecar path at
  COMPILE time, which would break `cargo build`/CI. `release.yml` builds the AVF
  guest image on Linux and hands it to the macOS job via
  `PROXENOS_PREBUILT_MACOS_GUEST_IMAGE`, so the released `proxd` embeds the real
  image — the empty-file hatch in `ci.yml` is CI-test-only, NEVER release.
- **The codesign self-probe is startup-logging only (v1.0/8.6).** The daemon's
  macOS keychain advisory is gated on a real `codesign --verify -R="anchor apple
  generic"` self-check (`is_release_signed`) — Apple-anchored ⇒ quiet,
  ad-hoc/unsigned ⇒ advisory. No RPC, no audit kind; resolves the Phase-3.8
  unconditional-advisory follow-up.
- **The Fleet pane (byzantion/6.2) is an ordinary read surface.** It rides the
  owner session's existing `pool_manage` over the mesh-status read — tag 98,
  the pane's ONLY wire read as-built (the staged annotation's "tags 97/98"
  named the surface's shared gate; tag 98 is the tag-97 twin and the pane never
  consumes the tag-97 inventory) — with no new authority (Principle 17
  verbatim), polls on a fast fixed cadence (2.5 s, client-side; no daemon push
  channel exists), and is ALWAYS in the nav — a daemon with the mesh off renders
  the friendly empty state (runtime nav insertion is rejected under no-CLS).
  Its DTOs are codegen'd like every other command's.
- **The Grants pane (gortyn/1.1) is an ordinary read surface, and it DECODES.**
  It rides the connected session's existing `system_metadata` — the gate is
  any session HOLDING that grant, not the owner specifically (v1 is
  single-operator, so today they coincide) — over the installed-grants read,
  tag 99, the pane's only wire read, with no new
  authority (Principle 17 verbatim), and is ALWAYS in the nav: a seat with
  nothing installed renders the friendly empty state, which is the answer an
  operator needs before delivering a set. Four rules are load-bearing, each
  because a plausible alternative is wrong:
  **(1)** Binding bytes are decoded with the SAME codecs the enforcement path
  uses (`decode_binding` behind `resolve_grant_profile`, selecting on the
  authoritative `(class_discriminant, record_format_version)` pair and never on
  the display string). A display-side decoder would be a policy fork wearing a
  diagnostic's clothes — the `set_freshness` defect class — and rendering the
  bytes opaquely instead would review everything about a grant EXCEPT the field
  naming what it authorizes.
  **(2)** The inventory is rendered whole: signed order, never sorted, never
  filtered in the projection. Any view filter is a visible control that states
  what it hides, because a silent one would hide exactly the mis-scoped or
  mis-subjected record the pane exists to find.
  **(3)** Contradictions are REPRESENTED, not resolved. A flag disagreeing with
  its own signed timestamps (either direction), or bytes carried on a record the
  response says it withheld, renders as an explicit inconsistency — never as a
  legitimate withholding or a decode. The byte rule is one-directional and must
  stay so: bytes ride only when `within_validity_window`, but the converse does
  NOT hold, because an in-window record with empty bytes is a signed-empty
  binding that renders MALFORMED. `within_validity_window`, not emptiness, is
  the discriminator; adding the reverse clause would silently reclassify every
  signed-empty binding as a protocol fault.
  **(4)** ONE clock per frame: every per-record time renders against the
  response's own `evaluated_at_unix`, and only a single "read N ago" line
  tracks the live clock. There is deliberately NO automatic poll (unlike
  Fleet's fixed 2.5 s) — every read appends a `capability.checked` row to the
  append-only chain, and the installed set changes rarely (an operator's
  delivery, or a parked artifact installing once a snapshot arrives), so
  polling would buy staleness insurance with indefinite audit growth. The
  load effect is keyed on the session ID's VALUE, never on `daemon.status`
  identity: a failed read truth-checks the session via `refresh()`, which
  reassigns that object, so an identity-keyed effect would spin — re-reading
  and appending a `capability.denied` row on every turn.
  Its DTOs are codegen'd like every other command's, and carry unbounded `u64`s
  as decimal strings (`seq` excepted, capped at `GRANT_SET_MAX_SEQ` = 2^53 - 1)
  so a JSON number cannot round two distinct records into one.

---

## Linux packaging — AppImage + systemd user service (v1.0/phase-10)

See also the deep-dive `docs/architecture/linux-packaging.md` and the locked
decisions in `docs/prds/v1.0/phase-10-design-notes.md`.

- **`proxd` never runs inside a sandbox-packaged app.** AppImage is unsandboxed
  by design (it bundles `proxd` + the webkit2gtk-4.1 runtime and runs on the
  host). **Flatpak is a recorded non-goal**: proxd would need the host's folders,
  `/dev/kvm` and the session bus, so little of Flatpak's sandbox would be left, and
  proxd runs on without the app. Not tried since the container tier went. Snap/AUR/`deb`-as-distribution
  /Windows are out of scope; `deb` is a build convenience only.
- **The cfg-flip adds no authority and does not regress macOS.** The Tauri half
  moved from a `cfg(target_os = "macos")` gate onto an OFF-by-default `desktop`
  cargo feature (so the webkit2gtk-less `linux` `--workspace` gate stays
  types-only). The app remains a pure IPC client (Principle 17); the move is
  `macos` → add Linux, NEVER off macOS — macOS still compiles + ships the half
  (via `--features desktop` in the DMG build + the `macos` CI guard steps). No
  new commands change daemon behaviour; **audit kinds stay 43**.
- **`proxd` resolution is installed-then-bundled.** `resolve_proxd()` resolves
  `PROXENOS_PROXD` → `PATH` → a known location → the bundled copy; an external
  `proxd` wins, is marked non-bundled, and works identically — bundling is a
  convenience, not a dependency. This is the standalone-`proxd` split-out seam
  (`docs/future/0028`); an externally-managed `proxd` is never force-refreshed.
  A `proxd` in the temporary folder of an AppImage's run is never an external
  one, whichever variable leads to it: this app's own is the bundled one, and an
  earlier version's, whose folder can outlive an update, is passed over. One in a
  folder that a person unpacked is external, unless this app itself runs from it
  (tests `the_appimages_own_proxd_on_the_path_is_not_an_installed_one`,
  `a_newer_bundle_is_offered_where_the_unit_is_the_connected_daemon`).
- **A bundled `proxd` is copied to a stable path; the unit never `ExecStart`s the
  `$APPDIR` FUSE mount.** That mount exists only while the GUI runs, so
  `deploy_unit` copies a *bundled* `proxd` to `<state_dir>/bin/proxd`
  (`<XDG_DATA_HOME>/proxenos/bin/proxd`) via temp-file + atomic `rename` (refresh
  can replace a running binary — old inode stays live; a direct overwrite would
  `ETXTBSY`) + `0o755`, and `ExecStart`s the copy (so the service survives the app
  exiting and an AppImage manager moving/replacing the `.AppImage` — Gear Lever).
  `proxd_refresh` re-copies before restart. An **external** `proxd` is run in
  place and never copied/overwritten (`future/0028` defer-to-external). macOS
  needs no copy (`Contents/MacOS/proxd` is already stable).
- **Linux distribution artifacts carry the REAL Firecracker guest and the pinned
  VMM (2026-10-01).** Every Linux `proxd` bundle (`proxd-artifact-linux` in
  `ci.yml` and `branch-bundles.yml`) and the release AppImage (`appimage-linux`)
  embed the guest that `guest-image-firecracker` built from the SAME commit,
  through `PROXENOS_PREBUILT_FIRECRACKER_GUEST_IMAGE`. Each producer refuses a
  missing or empty guest artifact (`-s`) rather than embed the placeholder, and
  only the self-hosted `linux` lane's tests set that hatch, sharing one unpack
  per guest hash (the byzantion/8.5 ENOSPC). The same artifacts
  carry the pinned upstream `firecracker` beside `proxd`
  (`assets/firecracker-vmm/fetch.sh`: the tarball AND the binary sha256-pinned,
  the jailer never extracted) with its upstream LICENSE / NOTICE / THIRD-PARTY,
  and the bundle manifest + `sbom.third-party.spdx.json` record it. The
  AppImage's VMM rides `deploy_unit`'s stable copy as `<state_dir>/bin/firecracker`
  (a bundle without one removes a stale copy); selfhost stages it as
  `bin/builds/<sha>/firecracker`, beside that build's `proxd` — where the
  daemon's beside-the-resolved-executable lookup lands since gortyn/6.1's build
  directories (a flat older install keeps `bin/firecracker-<sha>` behind an
  alias that moves with `current`). The pin
  stays inside `FIRECRACKER_PINNED_VERSION_LINE` (checked by tests in the
  daemon and the doctor). `/dev/kvm` stays the seat's.
- **The shipped AppImage excludes host-coupled GL/Wayland libs (the EGL repack).**
  tauri/linuxdeploy bundle the build host's `libwayland-*`/`libepoxy` as transitive
  GTK/WebKit deps; against a newer host Mesa the webkit web process aborts with
  `EGL_BAD_PARAMETER` and the webview never paints (backend-independent — X11 and
  Wayland — and unaffected by `WEBKIT_DISABLE_DMABUF_RENDERER`/compositing/sw-GL).
  `build-app-appimage-linux.sh` repacks the AppImage as a **HARD, non-optional**
  post-build step — extract → delete `usr/lib/libwayland-*.so*` + `libepoxy.so*` →
  repack with the sha256-checked `appimagetool` and type-2 runtime the build
  fetches — so the host's modern copies
  load (the standard AppImage posture for driver/display-server libs; the
  libEGL/libGL/libgbm/libdrm *vendor* libs are already excluded, only the glue is
  the problem). The repack also **asserts the type-2 runtime** (`--appimage-version`
  reports a `type2-runtime` commit → no `libfuse2` dependency → runs on the
  FUSE2-less Atomic hosts that are the target audience). Updater artifacts are
  tarred + minisign-signed **after** the repack, so the signature matches the
  shipped bytes. Full narrative: `docs/architecture/linux-packaging.md`.
- **The updater path stays signed and single.** The AppImage self-updates via
  the same minisign-verified GitHub-releases endpoint + pinned pubkey as macOS,
  with Linux (`linux-x86_64`) artifacts added; no unsigned path is introduced,
  no Flatpak fork.
- **An app update never restarts the running daemon; the app offers to.** The
  update replaces `proxd`'s file (inside the bundle on
  macOS, in the AppImage on Linux), not the daemon that runs. Both platforms
  answer with a version-check-and-**refresh** on connect
  (`proxd_refresh_status` / `proxd_refresh`): an OFFER (a restart drops live
  sessions, so never automatic) that rewrites the login service's file +
  restarts, for a strictly newer bundle only, and **no-ops for a daemon that is
  not the app's to refresh**: an externally-managed `proxd` on Linux; on both
  platforms one that the login service does not run, or a login service that
  starts another program. Tests:
  `a_newer_bundle_is_offered_where_the_refresh_reaches_the_daemon` (the offer on
  macOS), `a_newer_bundle_is_offered_where_the_unit_is_the_connected_daemon`
  (on Linux), `refresh_deploys_only_a_bundle_newer_than_the_connected_daemon`
  (the command, both platforms).
- **The lifecycle is a systemd *user* service.** `~/.config/systemd/user/
  proxd.service` via `systemctl --user` — no root, no system service, no
  immutable-base change (the AppImage + user-service shape is the immutable-distro
  fit). It mirrors `launchd.rs` and reuses `LaunchAgentStatus` (no binding churn).
- **The inherited brokered flagship is real, recorded, and on the devbox.** The
  Linux youki→LM Studio brokered flagship (phase-9's deferred hard gate) is an
  env-gated live test that self-skips in CI; the acceptance evidence is a
  recorded devbox run (the phase-9 lesson — not authored-and-gated-but-unrun).
- **The terminal pane's PTY path is devbox-proven, not hosted-CI** (the phase-8
  devpts+landlock substrate works on the devbox kernel but not hosted rootless
  runners — `docs/future/0052`); the capstone's terminal-pane proof is
  devbox-gated, with no claim that hosted-CI PTY works.

---

## Windows native sandbox — HCS Linux-UVM backend (v1.0/phase-12)

The native-Windows sandbox tier: `proxd` drives one Hyper-V Linux micro-VM per
sandbox through the Host Compute Service (HCS), reusing the Debian-trixie guest +
in-guest seccomp/Landlock/cgroups unchanged, behind the frozen `SandboxRegistry` —
the structural twin of the macOS AVF backend (ADR 0013, Accepted). All of the
following are normative. *Amended 2026-09-28 (gortyn/phase-5, by the operator's ruling of 2026-09-26):*
`SandboxRegistry::create` gained the `SshDial` id — the v1.0/3.7 network-policy
parameter became `EgressCapabilities { network_policy, ssh_dial }` on the trait
and all four backends; frozen means changed only by a recorded ruling, as here.
(2026-10-20: gained the sibling `exec_in_until`,
`owed/release-readiness/t13/03` — by recorded ruling; `exec_in` unchanged.)
(2026-12-27: lost `attribute_connection`, the container tier's lookup by process id, by
recorded ruling `rr-container-tier-removed-3`.)

- **One UVM per sandbox, behind the frozen registry.** `NativeWindowsVmBackend`
  composes behind `SandboxRegistry` exactly like AVF; `backend_handle =
  uvm_<guid>`. The VM boundary is the isolation; the guest's in-guest
  seccomp/Landlock/cgroups are defense-in-depth, and (as on AVF) in-guest hardening
  beyond the VM boundary is a deferred decision. The tier adds **NO audit kind**
  (stays 43), **NO new/reserved IPC `oneof` tag**, no proto/migration; `proxenos-hcs`
  is the **tier's sole new allowed-`unsafe` crate** (the `proxenos-hcs-helper` SCM/pipe-ACL
  `unsafe` is encapsulated by `windows-service` / lives in `proxenos-ipc`).

- **Three per-UVM HvSocket service ports mirror the AVF vsock split: 52000 control,
  52001 egress, 52002 inference.** Each is per-sandbox by construction (the listener
  carries the identity); egress + inference have **no nonce handshake** (the daemon
  attributes by the per-sandbox listener), parity with AVF. New control ops extend
  the `SandboxControlFrame` body, never a port. cmdline divergence from AVF:
  `console=ttyS0` (the COM0 pipe — also the `proxenos::guest_console` boot-console
  reader), the VHDX rootdisk boot `root=/dev/sda ro rootwait
  init=/sbin/proxenos-init` (byzantion/9.9–9.10 — SCSI/storvsc attachment, no
  initrd; the pre-9.9 fat-initramfs `rdinit=` arm is REMOVED),
  `proxenos.transport=hvsock` (the
  guest's `hv_sock` still presents `AF_VSOCK` dialing host CID 2:52000), and,
  for a sandbox with host folders, `proxenos.mounts=after-ready` (the guest
  mounts only after proxd's answer to its hello). (The 564
  Plan9 share plane below is the tier's one justified data-plane addition.)

- **Host `Bind`s ride vp9fs Plan9 shares on HvSocket port 564 (byzantion/9.7–9.8).**
  The PLATFORM serves, not the daemon — the AVF-twin shape: each `Bind` becomes
  a `Plan9Share { Name, AccessName, Path, Port: 564, Flags }` that the helper
  adds to the started VM by `HcsModifyComputeSystem`. The creation document
  holds an empty `Devices.Plan9` (none without a `Bind`), and the helper refuses
  one that lists a share. Windows' vp9fs serves 9P2000.L over HvSocket (it binds
  the port as the vmwp virtual account) with the rights of the user who runs
  proxd: every share, a read-only one too, carries `UseShareRootIdentity` (0x10)
  and that user's token, without admin rights and at medium level at most.
  Both are needed (measured): with the token alone the guest gets past the
  access lists inside the folder, and Windows does not add a share that has the
  flag and no token.
  Before the start the helper opens each folder with that token, to list and
  read; one that the user may not open fails the create, and so does a share
  that cannot be added. A client that is `LocalSystem` gets no share; the daemon
  runs no file server
  and binds no 564 listener. All of a UVM's shares MUX on the ONE port,
  distinguished by the per-share `AccessName` (the guest's 9p `aname`,
  `proxenos_mount_<i>`) — unlike the Firecracker tier's port-per-share 52003–52006.
  The no-nonce attribution is structural: the 564 service entry is per-UVM by
  construction (the 52001/52002 model) and the share set is fixed by the request
  that starts the VM: the guest mounts only after proxd has confirmed every
  share, and proxd adds none later. The entry is added IFF the sandbox has
  shares, scoped `D:P(A;;FA;;;SY)(A;;FA;;;S-1-5-83-0)` — never World, and NO daemon SID
  (unlike control/egress/inference: the daemon is not a party on this plane — the
  recorded S2 set, probed on Mjolnir 2026-07-21). `Flags = LinuxMetadata (0x4) |
  CaseSensitive (0x8) | UseShareRootIdentity (0x10) | ReadOnly (0x1 iff ro)` —
  rw→28, ro→29; CaseSensitive is
  ALWAYS set (the S3 ladder's rung 1: under LinuxMetadata alone NTFS
  case-insensitivity shows through — `touch a A` yields ONE file — silently
  corrupting Linux workloads; the flag alone flips it, live-proven, no NTFS
  per-dir fsutil attribute needed). A read-only `Bind` is ADMITTED here, enforced
  HOST-side by vp9fs (A2: root in the guest can remount the share read-write —
  the tier arms no in-guest seccomp — and the post-remount write still refuses,
  `layer=host-vp9fs`), as proxd's own server does on Firecracker. More than
  `MAX_PLAN9_SHARES = 4` Binds is a typed refusal before any HCS call. Guest
  realization is the SAME `proxenos.mount9p.<i>` entrypoint branch as FC (dial CID
  2:564 over hv_sock, `trans=fd`, `version=9p2000.L`, msize 1 MiB, `cache=mmap`;
  the `aname` selects the share; guest dests must be pre-baked mountpoints — the
  entrypoint never mkdirs), with `CONFIG_NET_9P`/`NET_9P_FD`/`9P_FS` held by
  build-kernel.sh's mandatory-config assertion loop (byzantion/9.8 — the ONE
  rebuild that also carries the 9.9 VHDX storage set). Audit coverage is the
  create-time mount record (`realization = "9p"`), never per-IO. **The S3
  semantics verdict (Mjolnir 2026-07-22, `results/M9.8.jsonl` PASS on all
  seven):** exec bits round-trip (via a second attach of the same host dir),
  symlinks create/readlink/resolve and materialize as REAL NTFS symlinks
  host-side (vp9fs admits absolute + root-escaping targets — its policy, not
  ours; recorded, unlike the FC p9 server's ADR-0027 containment) (as measured
  then; since shares carry the user's token, a link is one of WSL's kind, which
  Windows programs cannot read through: measured with Developer Mode off),
  `git clone` + clean status, npm `.bin` symlinks execute, and the case probe reads
  case-sensitive under the rung-1 flag. The user's rights are pinned by
  `a_share_is_added_with_the_flag_for_the_users_rights`,
  `the_cut_token_is_the_users_without_admin_rights`,
  `local_system_gives_no_share_its_rights` and, live,
  `live_hcs_a_share_has_only_the_users_rights`; the refusals by
  `a_create_that_lists_a_share_is_refused_before_hcs`,
  `a_start_with_a_folder_closed_to_the_user_is_refused`,
  `a_start_fails_unless_every_folder_was_added`,
  `a_boot_file_closed_to_the_user_is_refused`,
  `a_boot_file_by_another_path_than_its_own_is_refused` and, live,
  `live_hcs_a_folder_closed_to_the_user_fails_the_create`; the order by
  `a_guest_waits_for_its_shares_and_is_let_go_without_them`,
  `nothing_is_mounted_before_the_host_says_ready` and, for the guest's command
  line, `translate_windows_mounts_emits_tokens_and_share_plans`.

- **HCS lifecycle ordering is create → bind → start (load-bearing).** The host
  HvSocket bind addresses the compute-system `VmId`, which must EXIST first (binding
  before create → `WSAEADDRNOTAVAIL`); the bind still precedes `start`, strictly
  closing the AVF post-start accept race. Shares come after the start, because
  Windows takes one with a token only then (measured). So a guest with shares
  says hello before it mounts, and proxd answers only when the helper has
  reported every share. HCS create/start/shutdown are
  synchronous-blocking → each runs under `spawn_blocking`. The hypervisor-stamped
  `VmId` (from `getpeername` on the control channel) is the `SandboxId` attribution;
  the retained `SandboxControlHello` nonce is verified and a mismatch is rejected.
  `HcsShutDownComputeSystem` returns `hr=0x80070032` (`ERROR_NOT_SUPPORTED`) for a
  running guest; the helper then calls `HcsTerminateComputeSystem`.

- **Privilege split: the per-user daemon never runs as SYSTEM/elevated for HCS.**
  The elevated HCS lifecycle is confined to a narrow privileged helper
  (`proxenos-hcs-helper`) that does ONLY VM-lifecycle
  (`CreateUvm`/`StartUvm`/`ShutdownUvm`) and adds that VM's shares with the
  connecting user's own token, without admin rights (it refuses a VM document
  that lists a share or names a RAM disk, and a kernel or boot disk file that
  this user may not read or whose path leads elsewhere), driven by the
  authenticated per-user broker over a SCOPED named
  pipe (`Listener::bind_pipe_scoped`; CONNECT restricted to the daemon SID +
  `LocalSystem`; the pipe is OWNED by the helper's own token user (`LocalSystem`
  for the service), so the daemon's `connect_pipe` owner check (W1) admits it; a
  helper service under any account other than `LocalSystem` or the daemon's
  own is refused; the project's first named-pipe trust boundary). The helper
  protocol is a SEPARATE prost family (`proxenos.hcs_helper.v1`) over a raw `Connection` — it
  adds no `proxenos.ipc.v1` oneof tag.

- **Every Windows host IPC pipe is scoped at construction; no production
  caller can request the OS default DACL.** `Listener::bind_pipe` resolves the
  daemon process's user SID and applies owner + `LocalSystem` SDDL to the first
  `\\.\pipe\proxenos` instance and every successor; failure to resolve or
  apply that SID fails the bind.
  A living listener never closes its last instance: the one in hand, its
  client connected or its connect failed, stays open until the next one
  stands, across a create that keeps failing and across a cancelled accept.
  An instance that has had a client, or whose connect failed, never takes
  another one, since its read buffer could carry one client's bytes to the
  next. An empty slot claims the name as a first
  instance and never joins a pipe that is already there.
  The helper uses `bind_pipe_scoped` for its
  distinct daemon-SID + `LocalSystem` principal set. Accepted host clients are
  attributed by both `GetNamedPipeClientProcessId` and an impersonation-derived
  SID; the frozen `PeerInfo.uid` remains the Unix numeric carrier and its
  optional `sid` is preferred for Windows `OsUserInfo.uid_or_sid`. No Windows
  peer is collapsed onto the old placeholder identity `"0"`.

- **HvSocket bind is gated by the per-service SDDL principal, not process
  elevation** (the M12.5b E1 spike: an elevated admin is DENIED the bind when its SID
  is absent from the DACL). The per-user daemon binds the control/egress/inference
  listeners itself; `control_service_principals` (+ the per-service egress/inference
  entries) are SCOPED never World and include the daemon's own runtime user SID
  (`proxenos_hcs::current_user_sid()`), retiring the
  `PROXENOS_WINDOWS_ALLOW_ADMIN_BIND`/`BA` seam. The helper's SCM floor is
  **LocalSystem** (the proven, shipped default; Hyper-V-Administrators
  `S-1-5-32-578` is a future `--account` narrowing). The nonce + per-VM `Guid`
  attribution remain the inner authenticators behind the scoped descriptors.

- **`vmcompute` (the Host Compute Service) is set to auto-start at install.** It
  ships `StartType=Manual`, so after a reboot it is stopped until something
  demand-starts it — and proxd's guest-image unpack grants the `S-1-5-83-0`
  (`NT VIRTUAL MACHINE\Virtual Machines`) SID read access on the kernel/initrd, a SID
  that only RESOLVES while vmcompute runs; a stopped HCS aborts proxd boot (the
  `icacls` grant fails `ERROR_NONE_MAPPED`) before any helper call.
  `install_service` therefore best-effort runs
  `sc.exe config vmcompute start= auto`, with `sc.exe` by its full path in the
  Windows system folder; `proxenos-doctor virtualization` gates the tier on
  capability (vmcompute running + the HCS components present; the firmware
  signal is advisory) not edition.

- **The Windows programs take Windows' own programs and DLLs from the Windows
  system folder only** (owed release-readiness/t9/156 and t9/168): the helper,
  `proxd`, `proxenos-ssh`, `proxenos-test-client` and `proxenos-doctor`. Each may
  be run from wherever it was downloaded, the helper by an administrator, and a
  file that lies beside it must not run with that person's rights. They start a
  program of Windows by its full path, from `proxenos_ipc::system_dir`, never by
  its bare name. For DLLs, each `build.rs` sets the linker flag and embeds the
  manifest, from one shared file, and the first call in `main` is
  `load_dlls_from_system_dir_only`; if Windows refuses that call, the program
  stops. `proxd` is also linked to `advapi32.dll`, which hands a function on to
  `cryptbase.dll`: it loads the first at its first use and the second by name
  right after that call.
  Two things are outside this: a DLL that is loaded by its full path or
  with search flags of its own, and a machine on which an administrator has
  turned `<exe>.local` or `<exe>.manifest` redirection back on. The flag and the
  manifest come only with Microsoft's linker: a program built for a `windows-gnu`
  target has neither and is not one to install. This does not protect the helper
  exe itself: one that was swapped before it starts is another program, and cannot
  check itself. `install-service` opens the helper at its resolved path, sharing
  reads only, and refuses it when an account other than the caller's, SYSTEM,
  Administrators and TrustedInstaller can change it, its folder or a folder above
  it; what it then copies is that open file. The folder that it makes for the copy
  may be changed by SYSTEM, Administrators and TrustedInstaller alone, not by the
  caller's own account; if anybody else can, or that cannot be read, it deletes that
  folder again while it is empty and installs nothing. `install-daemon-task` registers a
  `proxd.exe` by its resolved path, and only when no account but the caller's,
  SYSTEM, Administrators and TrustedInstaller can change it, its folder or a folder
  above it. Both refuse a program whose path as given holds a symbolic link, a
  junction or a mounted volume. On the program itself, the right to write its
  attributes counts as a right to change it. Pinned by
  `each_right_counts_at_the_steps_where_it_changes_what_runs_table`.

- **The flagship guest boots a read-only VHDX rootdisk (byzantion/9.9–9.10;
  `future/0037` discharged in full).** The pinned from-source kernel
  (`linux-6.18.70` + the `hv_sock` delta, built-in) + a read-only ext4-in-VHDX
  rootdisk are embedded together and unpacked again when the archive's SHA-256
  changes (with the
  `S-1-5-83-0:(RX)` icacls grant); HCS attaches the VHDX over SCSI
  (`.scsi_rootdisk()`, ALWAYS read-only) → `/dev/sda`, booted initrd-less with
  `root=/dev/sda ro`. The rootdisk is demand-paged — no RAM-resident initramfs
  unpack — so the tier's memory floor is **1 GiB** (the 9.9 dividend over the
  fat initramfs's 2 GiB). On the RO root the role mounts split per
  `launch_realization` (byzantion/9.10 — Windows HCS joins Firecracker's
  per-role arm): the HARNESS role is the recipe's harness image,
  `harness_image.vhdx`, attached on SCSI controller 0 LUN 1 read-write (guest
  tmpfs when the lifecycle lacks `allow_writable_binds`), and the WORKSPACE role
  is a vp9fs share when a path is supplied (the Plan9 bullet above) and guest
  tmpfs when not; macOS AVF stays HostBind
  throughout until its own harness-image build. The pre-9.9 fat-initramfs boot
  arm is REMOVED (9.10 — VHDX-only; `.initrd()` survives in `proxenos-hcs` as
  a general chainable builder for the control-only M12.2 smoke test, and the
  sandbox backend never calls it). The `.vhdx` artifact is per-capture
  (`qemu-img -O vhdx` stamps random header GUIDs); the raw ext4 image is the
  byte-stable reproducibility anchor (`docs/build/base-image.md`).

- **The merge-gate flagship is recorded (M12.6b).** Claude Code in an HCS UVM brokers
  a real `claude -p` through the per-UVM inference data-plane (HvSocket 52002) → the
  daemon endpoint → a host **LM Studio** backend (the existing `LmStudioAdapter`,
  keyless local), and the daemon records `route.decided` attributed to the sandbox
  (`requestor_context = sandbox:<id>`, `outcome = decided`, `target = proxenos/default`
  via the seeded `Any` alias, `selected_pool_id =` the LM Studio pool). The egress
  proxy is NOT on the inference path (CONNECT-only stands); the broker rewrite of
  `proxenos://broker` to the in-guest pump (`http://127.0.0.1:52002`) is
  transport-agnostic. Recorded on Mjolnir 2026-06-30 (`claude -p` replied `proxenos`).
  The LM Studio model must be loaded with enough context for Claude Code's ~20k-token
  system prompt — LM Studio's default 8k context 500s every request
  (`n_keep >= n_ctx`). The credential half (user-scoped DPAPI custody) that this
  phase-12 flagship deferred **landed at byzantion/7.2** — the Windows daemon now
  boots doctor-enabled against the real Credential Manager (`keyring` `windows-native`,
  `future/0036` half a; see the "Credentials" section) and no longer runs on
  `PROXENOS_SKIP_BACKEND_DOCTOR`; the mesh-keyfile custody half (`future/0036` half b)
  landed at byzantion/7.3 (owner-scoped DACL enforcement — see "Mesh coordinator &
  device identity"), closing `future/0036` IN FULL. Lemonade + LM Studio Windows
  hardening is M12.7 (criterion 8, separable).

- **The control-channel host is single-sourced across the three backends
  (byzantion/7.1).** The transport-agnostic control-channel logic — the handshake
  accept, the deliver-then-expose credential-env ordering, exec/attach/signal, the
  hello parse, `orphan_active_rows` — lives ONCE in an always-compiled
  `backend/control_host.rs`; `native_{linux,macos_vm,windows_vm}.rs` keep only their
  genuinely-different transport (listener bind + accept, `Connection` adoption),
  lifecycle (`create`/`destroy`, supervisor tasks), and one-line delegates. The seam
  is exactly ONE hook — `PeerAttribution` (PID / CID / VmId GUID) — implemented by the
  three backends themselves; the VM-lifecycle axis never enters it. Behavior-preserving
  and WIRE-INVISIBLE: the shared refusal strings are single-sourced and the per-backend
  peer-kind word + listener label are parameterized to stay byte-identical on the wire.
  This is the parity discipline made STRUCTURAL — a Windows-only control-path
  divergence now requires diverging shared code, which the hosted `windows` CI lane
  dead-code-lints per-OS.

- **Mjolnir is a permanent fleet seat (byzantion/7.4), and the Windows daemon runs
  doctor-enabled.** The native-Windows box joined the real fleet by a phone-signed
  member-add ceremony (epoch 14, `Production` + the durable M1.5 SE root) and served +
  consumed mesh inference BOTH directions over `proxenos/inference/1` — the seat
  boundary is the mesh ingress (`Requestor::FleetPeer`, the five-clause serving gate),
  identical to the unix seats, gaining NO Windows-specific authority. The seat runs
  proxd `--features mesh`, UNELEVATED, in a DPAPI-capable interactive-token session,
  with the narrow HCS helper in its own LocalSystem context — the M12.5b split is
  load-bearing at RUNTIME, not just install: a helper riding the interactive-token
  LIMITED token fails `HcsCreateComputeSystem` (`hr=0x8037011b`); the privilege must
  sit on the helper alone (`results/M7.4.jsonl`, recorded on Mjolnir 2026-07-16).

---

## Linux micro-VM sandbox — Firecracker backend (byzantion/phase-8)

The Linux virtualized sandbox tier (the spec's separate-kernel tier,
`IsolationTier::SeparateKernel`; renamed for users in 2026-09, identifiers
unchanged): `proxd` drives one external
`firecracker` micro-VM per sandbox over the five-PUT API UDS, behind the frozen
`SandboxRegistry` — the third VM twin (AVF · HCS · Firecracker; ADR 0023,
Accepted), and since ADR 0039 Linux's only backend. All of the following are normative.
*Amended 2026-09-28 (gortyn/phase-5, by the operator's ruling of 2026-09-26):*
`SandboxRegistry::create` gained the `SshDial` id — the v1.0/3.7 network-policy
parameter became `EgressCapabilities { network_policy, ssh_dial }` on the trait
and all four backends; frozen means changed only by a recorded ruling, as here.
(2026-10-20: gained the sibling `exec_in_until`,
`owed/release-readiness/t13/03` — by recorded ruling; `exec_in` unchanged.)
(2026-12-27: lost `attribute_connection`, the container tier's lookup by process id, by
recorded ruling `rr-container-tier-removed-3`.)

- **One micro-VM per sandbox, behind the frozen registry.**
  `FirecrackerBackend` composes behind `SandboxRegistry` exactly like
  AVF/HCS; `SandboxKind::NativeLinuxVm` (`'native_linux_vm'` store TEXT,
  zero migration); the phase's wire footprint is exactly two append-only
  proto additions — the enum value `SANDBOX_KIND_REQUEST_NATIVE_VM = 3`
  (sandbox.proto) and the tag-26 `sandbox_lifecycle_tiered` grant +
  `IsolationTierProto` (capabilities.proto — the 8.3 as-built; the
  kickoff's "one wire change" phrasing predated it). The tier adds NO audit
  kind (stays 51), no new IPC RPC tag, no migration, and NO new `unsafe`
  (the allowed set is unchanged); the two flagged deps are `seccompiler`
  (guest-entrypoint-only, x86_64) and `dbus` (default-features off — the
  requests to the user's systemd that place the VMM; it links the system libdbus,
  as `keyring` already does on Linux).
  The VMM binary is an external process and version-pinned (`v1.19.x`, floor
  `v1.19.0`);
  since 2026-10-01 Linux bundles and the release AppImage carry the pinned
  upstream release beside `proxd` (ADR 0023 decision 7, as built;
  sha256-pinned by the fetch script in `assets/firecracker-vmm/`). Resolution is
  `PROXENOS_FIRECRACKER_BINARY` ▸ config `firecracker_binary` ▸ the
  `firecracker` beside the running executable ▸ PATH, identically in the
  daemon and `proxenos-doctor` (lockstep copies, one precedence table each),
  and the version-line probe applies to every arm. No jailer in v1 (it cannot
  run unprivileged — spike S6) and none shipped; `/dev/kvm` access rides the
  host's own posture.

- **Floor semantics; no silent tier movement, either direction.**
  `SandboxKindRequest::NativeVm` names a *minimum isolation strength*
  (separate kernel), not a VMM: each platform maps it to its cheapest
  primitive meeting the floor (Linux: Firecracker; macOS: AVF; Windows: HCS);
  a `NativeVm` request on a
  host without the tier (no KVM / no pinned binary / empty embedded guest) is
  the typed `unavailable` refusal naming the probe finding and the remedy, and
  a kind that does not exist is never silently turned into a VM. The tier's absence is a first-class
  tested state, not a skip.

- **The tier is capability-gated.** The `SandboxLifecycle` allowed-tier bound
  (grant tag 26, set-subset attenuation; tag 6 retained decode-only → the
  maximal set) decides who may request which tier; `recipe_launch` pre-issues
  at the recipe's declared tier; under-floor requests die at the capability
  check with the standing denial idiom (`grant_exceeded` →
  `permission_denied`). The same grant's `allow_writable_binds` axis
  (byzantion/9.11) gates writable host binds with the same idiom — full text
  in the capability section above.

- **Linux has one tier (ADR 0039).** Every sandbox is a virtual machine on every
  platform. The container tier was removed before the first release; a second tier on
  the host's kernel needs an ADR of its own.

- **Per-sandbox by construction, three ports, no more.** One hybrid-vsock mux
  UDS trio per sandbox (`<uds>_52000` control · `_52001` egress · `_52002`
  inference), all three bound BEFORE `InstanceStart`; egress + inference
  carry no nonce (the daemon attributes by the per-sandbox listener — AVF
  parity); the control protocol RETAINS the `SandboxControlHello` nonce (on
  this transport the CID is implied by the accepting socket, not
  hypervisor-stamped — the nonce does real work). New control ops extend
  `SandboxControlFrame.body`, never a port; a fourth port needs the standing
  data-plane justification (the 9p share plane below is the first such
  addition; the SSH-agent mux `v.sock_52007` — gortyn/3.3 — the second, on the
  agent channel's own justification in the macOS vsock bullet: ONE uniform
  number on both VM tiers, bound BEFORE `InstanceStart` iff the spec carries a
  resolved `AgentSocket` directive — an unrequested channel has NO listener —
  and served by `run_uds_agent_listener_loop`; `MAX_MUX_PORT` is
  computed from the agent port and the 9p ceiling so the per-sandbox `sun_path`
  check bounds on the true maximum, `max_mux_port_is_the_true_maximum`). Control rides the shared `control_host.rs`
  (`PeerAttribution` "cid"; `lookup_vsock` `Some` on Linux for the first
  time).

- **A Firecracker guest sends a client's end as data.** Firecracker passes a
  one-sided vsock shutdown on to nobody, so on the data ports (52001, 52002,
  52007) the guest's relays send their bytes to proxd in pieces: a 2-byte
  big-endian length, at most 16384, and that many bytes. The first piece is the
  greeting `proxenos-pieces/1`; an empty piece is the end. Bytes to the guest are
  plain. The guest does this only when its kernel command line carries
  `proxenos.data_pieces=1`, which the Firecracker shape alone emits. proxd passes
  nothing on from a connection that does not open with the greeting. A connection
  that closes between two pieces has ended, as on the other tiers; one that closes
  inside a piece has failed, unless proxd ended its own direction first, since
  Firecracker then closes both. Guest image and proxd ship together, so the format
  is not a cross-release promise: a change changes both sides and raises the
  number in the token and the greeting. (`crates/proxenos-sandbox/src/pieces.rs`,
  its tests; live `a_firecracker_clients_end_reaches_its_destination`;
  `owed/release-readiness/t13/218`.)

- **Host `Bind`s ride a 9p share plane (52003–52006; byzantion/9.3,
  ADR 0026).** Firecracker has no virtio-fs, so each `Bind` is served
  in-daemon as a 9P2000.L share (the `p9` crate — google/rust-p9, crosvm's
  server) over one more per-VM mux listener: `P9_SHARE_PORT_BASE = 52003`,
  `MAX_P9_SHARES = 4`, so `_52003`.._52006`, one per share, bound BEFORE
  `InstanceStart` like the trio. This IS the standing data-plane justification
  the three-port bullet reserves — bulk file I/O would head-of-line-block
  control frames (the egress/inference reasoning) — and the no-nonce
  attribution is *stronger* than egress: the per-(VM, share) listener is not
  merely sandbox-scoped, it IS the share binding — one listener, one
  `(sandbox_id, host_root)` pair fixed at create. Create opens the shared folder
  once and refuses one that is missing, is no folder or is a link (a link's
  refusal names its target), or that does not open within 30 seconds; the
  landlock rule and the server are built from that handle, and the path is not
  resolved again. Audit coverage is the
  create-time mount record (`realization = "9p"`, byzantion/9.1), never
  per-IO. More than `MAX_P9_SHARES` is a typed create-time error.
  **A read-only `Bind` is refused every change on proxd's side**, in two layers
  that do not rest on each other. The server answers `EROFS` to a request that
  would change something, before it acts on it (`Config.read_only`; every kind
  of request is judged by name, so a new one does not compile until it is). And
  the serving thread's landlock rule grants reading files and folders alone.
  Landlock has no right for a change of mode, owner or times, nor, before its
  ABI 3, for an open that empties the file: there the server's check stands by
  itself. How the guest mounts the share is no part of the protection. Read-only
  holds for the share, not for the folder: another writable share that reaches
  the same files still changes them. Pinned by
  `p9_read_only_share_refuses_every_change`,
  `landlock_alone_refuses_a_change_in_a_read_only_share`,
  `a_share_is_served_with_the_landlock_rights_of_its_mode`,
  `create_serves_a_bind_in_either_mode` and live
  `live_fc_read_only_bind_is_refused_by_proxd`.
  **Confinement is the daemon's, not the crate's.** The `p9` server is
  written to run inside a minijail and follows in-share symlinks out through
  `/proc/self/fd` on open; so each accepted connection runs on a dedicated
  `std::thread` that **landlock-self-restricts to its share root before reading
  the first frame**. That confines every open, create, remove, rename and link
  the server makes. Landlock has no right for a change of mode, owner or times,
  nor for reading attributes; there the vendored server's own checks hold: a
  name in a request is one component, never `..`, so a handle comes from beneath
  the share root, and an attribute change checks that its file is still there.
  Both are asserted by
  our own symlink/`..` escape tests against the REAL server on every Linux
  lane (verified, never trusted from the dep). **Symlink CREATION** is admitted
  (ADR 0027) under a vendored `p9` containment policy — the default-off
  `Config.allow_symlinks` knob is on for this call site — that refuses absolute
  targets, targets with more `..` than folders between the link and the root, and
  a `..` after a name (and out-of-root parent fids) before the `symlinkat`;
  upstream's unconditional `TSYMLINK` refusal broke `npm`/`bun` installs in a
  shared workspace (`node_modules/.bin` links). **A link stays at the depth where
  its target was judged, or deeper:** a move or a second name refuses `EXDEV` when
  it would bring a link, or a folder, since it may hold one, nearer to the root; a
  plain file goes anywhere. Creating a link, moving, and a link's second name look
  and act under one lock for each file system, and a move between two device
  numbers refuses `EXDEV`. So no link that a guest makes or moves leads out of the
  share when a program on the host follows it; what this does not cover is listed
  in ADR 0027's note of 2026-12-26. The server itself opens nothing out of root
  through any link: landlock refuses it; `mknod` stays refused.
  Pinned by `a_link_through_another_link_does_not_lead_out`,
  `a_link_that_moves_nearer_to_the_root_does_not_lead_out`,
  `a_second_name_of_a_link_does_not_lead_out`,
  `a_share_puts_links_and_moves_names_one_at_a_time`,
  `a_waiting_request_is_judged_when_its_turn_comes` and
  `the_lock_of_names_is_one_for_each_file_system`. `spawn_blocking` is forbidden for serving (a
  self-restricted pooled thread poisons the pool); a share takes ONE connection
  for the life of its VM (therefore ≤ `MAX_P9_SHARES` serving threads per
  sandbox): its listener closes once that connection has sent its first byte,
  and a share whose connection has ended stays gone for as long as the sandbox
  lives. A connection that ends before its first byte does not count, since the
  guest retries a connect that timed out. **The fid table is bounded too**
  (`P9_MAX_FIDS_PER_CONNECTION = 4096`, the vendored crate's default-off
  `Config.max_fids`), on BOTH insert paths — `walk` AND `attach`. Each fid owns
  a rooted host `O_PATH` descriptor, and an opened fid can own a second
  descriptor in `Fid.file`; the only removers are `Tclunk` and `Tversion`'s
  clear, so an unbounded table is a 17-byte request inlet to descriptor
  exhaustion. Upstream leaves it unbounded because crosvm's server is
  a separate minijailed process, whereas ours is IN the daemon and takes
  SQLite, the IPC `accept`, and every other sandbox's control channel down
  with it. A same-fid walk replaces in place and is never refused (the
  kernel v9fs client re-uses fids that way); `attach` checks before it makes its
  descriptor, so a refused attach costs none. **The ceiling and the
  descriptor budget are ONE change.** Admission reserves 8196 descriptors per
  share (two per fid plus fixed listener/server overhead), up to 16 shares
  daemon-wide, only after preserving 65536 descriptors of non-share headroom.
  The daemon asks for soft `RLIMIT_NOFILE = 262144` (bounded by the hard limit)
  and the shipped units set `LimitNOFILE=262144`; the actual post-raise soft
  limit determines the semaphore capacity. A create atomically reserves all
  requested shares or returns the existing wire `unavailable` code — a ceiling
  above the process's fd limit bounds nothing. **Fail-closed, on the LSM's own
  answer.** A `Bind` is refused at create on a host where Landlock
  cannot be armed, rather than served unconfined. The gate is `probe_landlock_support`
  (`backend/kernel_features.rs`) — a `CompatLevel::HardRequirement` ruleset
  build stopping at `create()`, i.e. the two real `landlock_create_ruleset(2)`
  calls, through the same crate wrapper that does the enforcing. It is
  DELIBERATELY not a kernel-version reading: the predicate was
  `kernel_at_least(5, 19)` until the M1 correction, so a ≥ 5.19 kernel with
  the LSM compiled out, absent from the boot `lsm=` list, or blocked by an
  outer seccomp filter passed the gate and was then served unconfined — while
  every confinement test self-skipped on exactly those hosts. **ABI v1 (5.13) is
  the floor, not v2:** for what landlock confines here, the v1 access bits are
  enough (`Refer`'s absence denies ALL cross-directory rename/link — more
  restrictive, not less; `Truncate` is reachable only through an open the v1
  bits already gate, since the server refuses the access mode that asks for
  neither read nor write, and on a read-only share the server itself refuses an
  open that empties the file; the server issues no `ioctl`). The probe is taken ONCE
  at `FirecrackerBackend::new` and held on the backend; `new_with_landlock` is
  the `#[doc(hidden)]` injection seam that makes the refusal testable, and it
  is a constructor rather than an env var ON PURPOSE — an env override on this
  gate would be a production-reachable bypass of the boundary it holds. The
  uid/gid map is `{daemon-euid/egid → 0}` (the root-running guest sees the
  operator's files as root-owned — git's dubious-ownership; `getattr` display
  only, no `chown` authority). The recorded hardening revisit (ADR 0026) is an
  out-of-process landlocked sidecar per share root; the shipped serving half
  is a function of `(stream, share_root, readonly)` and of one thing that all shares of the
  process have in common, the lock of names (two shares may serve one folder), so
  a future flip moves *who* calls it and puts something in that lock's place. Guest realization: the `proxenos.mount9p.<i>` entrypoint
  branch (byzantion/9.4). Pinned by
  `p9_share_takes_one_connection_for_the_life_of_a_vm` (one connection),
  `create_refuses_a_writable_bind_that_is_no_folder` and
  `p9_share_serves_the_directory_that_create_opened` (the folder that create
  opened), `p9_share_names_are_single_components`,
  `p9_share_attributes_outside_the_share_are_out_of_reach` and
  `p9_share_attribute_change_is_refused_once_the_host_moved_the_file_out` (names
  and attribute changes), and `p9_share_open_and_create_ask_for_read_or_write`
  (the access mode).

- **CID hygiene.** The guest-facing CID allocator is monotonic per daemon
  lifetime; listener teardown precedes any possible reuse. If CIDs ever
  become reusable, the recorded egress/inference handshake trigger fires
  (the no-nonce data planes assume non-reusable attribution).

- **The VMM is reaped, never leaked.** Destroy, wall-clock and OOM end with the
  VMM dead, and after a daemon stop or crash the next start of proxd ends one
  that still runs — never a raw `kill(pid)`
  at a possibly-recycled PID: the wall-clock arm, the create rollbacks before
  the sandbox is registered, and reconcile kill the process GROUP (`killpg`);
  `destroy`, and the `future/0155` rollback that runs its close, SIGKILL the
  VMM through the pidfd taken at spawn (the group is the VMM alone,
  live-guarded; a jailer re-opens it, `owed/release-readiness/t11/01`). The
  tier's reconcile DIVERGES from the VM-twins' pure orphaning because a
  firecracker child can outlive the daemon: `reconcile_at_startup`
  identity-checks the persisted `backend_handle` (`fc_<pid>_<starttime>`,
  starttime = `/proc/<pid>/stat` field 22 — the PID-reuse guard) and `killpg`s
  a live survivor before orphaning the row (reason `daemon_restart`).

- **Guest MAC + mounts.** The guest applies the in-guest MAC stack at the
  entrypoint (the seccomp allow-list via three stacked seccompiler filters —
  `clone3`→`ENOSYS`, install order load-bearing, Filter A allowing `clone` only
  without a `CLONE_NEW*` flag (a 32-bit `MaskedEq(CLONE_NAMESPACE_FLAGS) == 0`
  rule; anything else `EPERM`), pinned by
  `clone_with_a_namespace_flag_returns_eperm_after_arming`, and an `ioctl` override that
  refuses `DENIED_TTY_IOCTLS` (`TIOCSTI`, `TIOCCONS`, `TIOCLINUX`) with `EPERM`,
  the request compared as a 32-bit word; a Firecracker exec holds no
  capability either (`docs/future/0182`); the override narrows `ioctl` and adds no
  syscall, pinned by `denied_tty_ioctls_return_eperm_and_other_ioctls_pass`;
  landlock with tier-local RW paths = the tmpfs mounts plus (byzantion/9.3) the
  writable-`Bind` 9p-share mountpoints, each granted every right but
  `MakeChar`/`MakeBlock`; NNP); the applier is `all(linux, x86_64)`.
  RO is enforced by the RO ext4 rootdisk (`EROFS`). Linux × `NativeVm` role
  mounts realize PER ROLE (byzantion/9.5): the workspace role is a 9p share
  when a host path is supplied and guest tmpfs when not, while the harness
  role is the recipe's harness image: a second drive `harness` (rw, never root,
  `cache_type` `Writeback`), attached through the locked descriptor
  (`path_on_host = /proc/self/fd/<n>`), its mountpoint in the landlock RW set;
  guest tmpfs when the lifecycle lacks `allow_writable_binds`. A supplied
  harness path and an ro role mount are both
  `bad_request`, checked BEFORE tier availability; under the share arm an ro
  `Bind` is served, and proxd refuses every change to it (full text in the
  sandboxing section above).

- **VM-OOM is classified; host kills are engineered away.** The VMM runs in
  a per-VM cgroup scope (the systemd user transient
  `proxenos-vm-<hex>.scope` INSIDE its own per-VM slice
  `proxenos-vm-<hex>.slice` — `<hex>` the UUID's 32-hex simple form, since
  systemd nests slices on hyphens; as root, which is unsupported, no VMM is
  placed, and each create WARNs) whose ceiling is `memory_bytes` + the fixed
  VMM overhead headroom — no
  in-guest workload can trip the host kill by design; the supervisor
  classifies the guest kernel's own ceiling kill as `memory_limit_exceeded`
  from `memory.events`. Failures BEFORE systemd is asked for the scope DEGRADE
  (WARN): proxd is root, systemd not booted, no unified cgroup v2, no session
  bus that answers or no systemd on it, or placement-lock acquisition. Lock
  failure returns without attempting placement; it never proceeds unlocked.
  proxd opens its connection to the session bus BEFORE it takes the lock, so an
  opening that gets no answer holds up its own create only. The opening has 10 s
  in all, and so has each request to systemd. The request that starts the scope
  is made under the lock: one that gets no answer also holds up this user's
  other micro-VM creates for that time. A thread does the opening, since the
  kernel's `connect` to a bus with a full queue has no limit; there are never
  more than 32 of these threads, and while all 32 wait, a create waits for a place
  within its own 10 s. At startup, also when the micro-VM tier is not offered,
  proxd first kills every surviving VMM that it can still identify. Then it
  stops the slices left behind over ONE connection; without a connection, or at
  the first stop that systemd does not answer, it asks no further, WARNs, and
  leaves the rest. The next start stops those that are empty by then. The rows
  are closed whatever systemd answers. Once systemd is asked, every failure is
  fatal, a timeout included, and so is a scope
  that is not there with its limits within 5 s: the VMM in it, `memory.max` set,
  and `memory.swap.max` 0 where the host accounts swap per cgroup. For the VMM
  proxd only reads these files and writes none. Create kills/reaps the VMM, stops
  the scope and the slice, clears pre-start registrations, and emits
  `sandbox.create_failed`
  with the existing `fc_spawn` reason. No sandbox row is inserted. Removal is
  best-effort; a failed slice stop WARNs and the next startup sweep can reclaim
  it. **The evidence is the SLICE, not the scope**
  (`future/0085`): systemd garbage-collects the emptied scope ~10 ms after
  the VMM exits and the kernel's per-file notify throttle
  (`cgroup_file_notify`, one wake per 10 ms, the deferred one cancelled on
  rmdir) drops the `oom_kill` wake behind the `max` event, so neither a
  sample on the scope nor a poll/inotify watcher on it can see the kill —
  measured on odin, kernel 7.1.12; do not re-walk the watcher. The slice's
  hierarchical `memory.events` outlives the scope's GC; the supervisor samples
  the SLICE at exit (`VmmCgroup::evidence_path`). On an unsuccessful exit,
  unreadable evidence adds the `BackendError` suffix
  `; oom evidence unavailable (cgroup scope already reaped)` — never as a bare
  signal-9 exit (no suffix when no cgroup was placed: create already WARNed).
  A SIGKILL with a successful destroy hint retains `Killed { signal: 9 }`
  when evidence is unavailable, with a WARN naming the sandbox; positive
  observed OOM still wins. A failed spontaneous child wait is a distinct
  private outcome, recorded as `BackendError("firecracker wait failed: …")`
  with exit code -1, never a manufactured successful status — and it is the
  ONE documented exception to OOM precedence, outranking even a positive
  sample: `wait()` returning an error yields no observed exit status for
  `classify_exit` to weigh, and a daemon that cannot reap its own child has a
  fault the row must surface rather than a memory verdict it can still read
  from the slice. (`ECHILD` needs a competing reaper, which the daemon does
  not install; `failed_child_wait_is_backend_error` pins every
  evidence/hint combination and its observed-status control.) The daemon stops
  the slice on every exit path (the supervisor task, after the sample, by
  `StopUnit`); at startup reconcile stops, for as long as systemd answers (above),
  the slice of every surviving sandbox AND every EMPTY per-VM slice of the uid —
  the slices whose supervisor never reached its stop (a shutdown or crash between
  the VMM's exit and the stop; a test runtime dropped under a live supervisor).
  Never a non-empty one:
  every rootless daemon of one uid shares `proxenos-vm.slice`, and a
  non-empty slice may be another daemon's live VM. Cooperating daemons hold
  one per-uid flock in `$XDG_RUNTIME_DIR` (fallback `/run/user/<uid>`), across
  the placement and across the sweep's scan plus stops. The slice-before-scope
  placement interval therefore cannot be mistaken for a leftover empty slice.
  The lock file is retained, never unlinked. A later placement uses a fresh
  sandbox UUID, so it cannot reuse a slice with a queued stop; no stop-job wait
  is required. Sweep lock failure skips the sweep with a WARN. The remaining
  cross-daemon effect is a daemon whose VMM exited in the instant before the
  sweep reading `Unavailable`. Pinned by
  `vmm_cgroup_spec_places_rootless_vmm_in_a_per_vm_slice`,
  `rootless_slice_keeps_oom_evidence_after_scope_gc_and_stops_on_remove` and
  `startup_sweep_stops_only_empty_per_vm_slices` (the real user manager, no
  KVM; self-skip without a session bus; serialized with the live tier —
  the slice tree is shared state),
  `slice_lifecycle_lock_serializes_placement_and_sweep`,
  `a_silent_bus_costs_its_own_caller_only_the_time_we_set`,
  `the_bus_is_opened_before_the_placement_lock_is_taken`,
  `a_bus_with_a_full_queue_costs_its_caller_only_the_time_we_set`,
  `openings_that_do_not_return_are_bounded_in_number`,
  `a_systemd_that_does_not_answer_ends_the_stops_at_startup`,
  `reconcile_ends_every_surviving_vm_whatever_systemd_answers`,
  `placement_error_after_add_task_rolls_back_the_created_unit`,
  `placement_unavailable_still_reaches_vm_configuration`,
  `a_placed_vmm_is_bounded_at_once_and_leaves_no_socket_open`,
  `a_vmm_is_placed_only_once_its_limits_hold`, `a_vmm_that_died_ends_the_wait`,
  `destroy_hint_with_unavailable_oom_evidence_warns_and_stays_killed`,
  `failed_child_wait_is_backend_error`, `classify_exit_matrix`,
  `memory_events_parser_is_defensive`, and the live tier's
  `live_vm_oom_classified_memory_limit_exceeded`.

- **The merge-gate flagship is recorded (m85, Odin 2026-07-17).** Claude Code
  (2.1.214) in a Firecracker sandbox — the seeded VM-floor `claude-code`
  recipe launched UNEDITED with no host paths — installs itself through the
  CONNECT egress and brokers a real `claude -p` through the per-sandbox
  inference mux (`_52002`) → the daemon endpoint → the local vLLM
  (`gpt-oss-120b-vllm`, keyless, via the ONE model rewrite), replying
  `proxenos`; the daemon records `route.decided` attributed to the sandbox
  (`requestor_context = sandbox:<id>`, `target = proxenos/default` via the
  seeded `Any` alias, `resolution = alias`, `selected_pool_id =` the vLLM
  pool). Evidence: `docs/prds/byzantion/results/M8.5.jsonl` + the transcript
  block in the PRD §8.5 close text; coexistence (a youki sandbox concurrent,
  execs served in both tiers), both typed refusals, and a real daemon
  SIGKILL (the VMM gone after the restart, its row orphaned with
  `daemon_restart`) are recorded in the same run.

---

## Build, image & versioning

See also `docs/build/base-image.md`, `README.md` (Building from source),
and `docs/versioning.md` (the full SemVer convention + the phase↔version table;
CLAUDE.md "Versioning conventions" carries the short rule).

- **`unsafe` is confined to a fixed, enumerated set of crates.** `unsafe` is
  disallowed except in **four** crates that genuinely need it —
  `proxenos-ipc` (peer-credential FFI, vsock/named-pipe/HvSocket adoption),
  `proxenos-sandbox` (vsock, handed-over descriptors, AVF bindings),
  `proxenos-agent-entrypoint` (the guest PID-1's raw libc syscalls), and
  `proxenos-hcs` (the `cfg(target_os="windows")` HCS / WinSock `AF_HYPERV` FFI
  binding, the macOS-VMM vendoring pattern's Windows twin; ratified in ADR 0013,
  recorded at v1.0/phase-12 M0). Every `unsafe` block in these crates carries a
  `// SAFETY:` comment naming the invariant it upholds; no other crate may
  introduce `unsafe`. A SECOND enumerated list names the C-interface shims
  OUTSIDE the main workspace that link into a signed app — `ios/mesh-cert-ffi`
  (already shipping: the pre-existing, previously unlisted exception this
  amendment regularizes) and `macos/proxenos-factor-ffi` (gortyn/phase-7) —
  under the same per-block `// SAFETY:` rule; a further shim is an amendment,
  never a quiet addition. `proxenos-factor` and `proxenos-piv-attestation`
  have no `unsafe` (amended at gortyn/7.4, ahead of the gortyn/phase-7
  close; operator ruling 2026-10-13). Both lists are enumerated identically in `README.md`
  ("How it's built") and the `CLAUDE.md` "Code conventions" checklist —
  changing either is an invariants amendment, never a quiet edit. The
  `proxenos-hcs-helper` crate (v1.0/phase-12 M12.5b) deliberately stays OUT of the
  four: its only `unsafe`-shaped need (the SCM `ServiceMain`/control-handler) is
  encapsulated by the `windows-service` crate, and its pipe-ACL `unsafe` lives in
  `proxenos-ipc` — so the helper itself contains no `unsafe`.

- **macOS AVF guest image is a multi-stage Debian-trixie Containerfile.**
  `assets/macos-guest/{Containerfile,build.sh}` pins `debian:trixie-slim` by index
  digest, the same digest as the Firecracker and Windows guests, so that every guest
  has the same base userland. The two
  stages: `rootfs` (production — trixie-slim + `linux-image-cloud-arm64` + the
  static-pie aarch64-musl `proxenos-agent-entrypoint` + e2fsprogs (the guest
  entrypoint formats and fscks the recipe's harness image; the Firecracker and Windows
  guests carry it the same way)) and `builder` (rootfs as the build-time tool image for
  `mkfs.ext4 -d`). Pinning by index digest is load-bearing for reproducibility — bumps to a
  newer trixie-slim should bump the macOS, Firecracker and Windows guests' Containerfiles in
  lockstep. A release build of a guest image (`PROXENOS_GUEST_RELEASE=1`; macOS,
  Firecracker, Windows) takes every Debian package it installs from the one date in
  `assets/guest-snapshot` and compiles the guest agent in `assets/guest-tools`; it
  stops rather than fall back to the live mirror or the host's compiler. `release.yml`
  makes no draft unless jobs on fresh machines have rebuilt the macOS and the
  Firecracker guest with the same hashes, and, in a release with Windows files,
  the Windows guest with the same disk that goes into its image file.

- **Every checked-in `Cargo.lock` is already what cargo would write.**
  Enforced by `scripts/check-lockfiles.sh` (`gate.sh` fast and full, and CI's
  `license` job): each tracked lock must sit at its manifest's workspace root
  and resolve under `cargo metadata --locked`. It runs FIRST in both, before
  any cargo step that resolves without `--locked` (clippy, check, tree), since
  those rewrite a stale lock before it could be read. Locks are discovered
  (`git ls-files`, or `find` in a tree with no `.git`, `remote-gate`'s copy),
  so a new one is covered by construction; the only skips are named in the
  script with their reason (the vendored `third_party/` trees, whose locks are
  upstream's). Why: a build without `--locked` rewrites a stale lock and
  passes, and the out-of-workspace locks (the fuzz package, the iOS FFI shim,
  `ee/`, the spikes) are built rarely or only in CI. Added at the 0.29.0 bump,
  which found two of them missing gortyn/6.1's `proxenos-grants` edges and
  `spikes/context-delta` unresolvable since the 0.27.2 iroh pin.

- **Every lock that builds `proxenos-grants` resolves `Cargo.lock`'s url/IDNA
  stack, crate for crate and version for version.** `canonical_endpoint_host`
  runs in the seat (the workspace lock) and in the composer
  (`spikes/iroh-mesh`'s mesh-root, its own lock), and an IDNA backend or
  Unicode data version that differs between the two derives a host on one side
  that the other refuses. Two halves: the `idna_adapter` manifest edge lives
  in `proxenos-grants` itself, so workspace inheritance carries the
  workspace's `=1.1.0` pin into every graph that builds it; and
  `scripts/check-lockfiles.sh` compares the closed `IDNA_STACK` list (plus any
  `icu_*` crate), by name, version and source, within the graph cargo
  resolves for `proxenos-grants` (`cargo tree --locked`, normal and build
  edges only), between `Cargo.lock` and every other non-skipped lock that
  names `proxenos-grants`, and FAILs a dependency of a stack crate that
  neither `IDNA_STACK` nor `IDNA_INERT` classifies. Why: until this rule the edge lived
  in `proxenos-pools`, which only the workspace graph contains, so mesh-root
  and the iOS FFI shim resolved the ICU4X backend (Unicode 17 data) while the
  seat ran the unicode-rs one (a UTS 46 16.0 table) — mesh-root accepted
  `xn--031o.example` (U+323B0, new in Unicode 17) as canonical, a host the
  seat can neither derive nor register. Pinned behaviourally by that host's
  rows in `endpoint_host_table.rs` and the composer's lint test
  (`endpoint_host_lint_refuses_with_the_canonical_suggestion`).

- **Docs don't drift from code (the "docs currency" rule).**
  - The hard, code-derived numbers cited in the docs are CI-checked: the
    registered-audit-kind count (`REGISTERED_AUDIT_KINDS.len()`, cited in CLAUDE.md and
    this file) and the workspace version (`CARGO_PKG_VERSION`, in CLAUDE.md's status
    snapshot) are asserted by `docs_cite_current_audit_kind_count` /
    `docs_cite_current_workspace_version` in `proxenos-audit`. Changing a count or version
    without updating its doc citation fails `cargo test`. The tests match a stable phrase
    (`kinds total **N**`, `→ **N**`, `workspace version **X**`) — keep the phrasing or
    update the test in lockstep.
  - Milestone/phase status lives in exactly two authoritative places: the per-phase
    summary (`docs/foundation/phase-N-summary.md`) / PRD status header
    (`docs/prds/<gen>/phase-N-*.md`), and `git log`. CLAUDE.md's status snapshot stays
    high-level and points to them; it does not enumerate per-milestone status that drifts.
  - A milestone/phase-advancing commit updates its phase's status header in the same
    commit (or the closing doc commit). The drift this fixes: the egress milestones shipped
    in code while the PRD header still read "M.2 is next" for four milestones.
  - Drift-prone metrics are snapshots, not live numbers. LOC / source-file / test-suite
    counts in the phase summaries are a snapshot at the close commit; later cross-cutting
    work (e.g. `v1.0/phase-3` adding `policy.rs` to `proxenos-capabilities` and `egress/`
    to `proxenos-sandbox`) grows those crates. `tokei` + `git log` are authoritative; each
    summary carries a "metrics note" saying so.

- **A doc citation is a claim about the tree, and the tree is checked (the
  "citations resolve" rule).** When a normative doc says a property is *pinned
  by* / *tripwired by* / *asserted by* / *guarded by* / *enforced by* / *proven
  by* / *covered by* a backticked name, that name is load-bearing: the reader
  stops looking because the sentence told them where the enforcement lives. A
  renamed or deleted test turns the sentence into unpinned prose with no diff
  anywhere and no red anywhere — the same end state as an invariant that was
  never enforced, reached more quietly. Three mechanical checks therefore run
  over the normative corpus (`CLAUDE.md`, `.claude/rules/**.md`,
  `docs/architecture/**.md` including this file, `docs/decisions/**.md` except
  the rulings ledger and its `pending/` fragments, whose entries are immutable;
  fenced code blocks stripped first).
  **(1)** Every backticked `lower_snake` identifier inside a citation clause
  must resolve — first against the `#[test]`/`#[tokio::test]` index, else
  against a whole-word token scan of the tree. **(2)** Where a bullet cites an
  in-repo `.sh` script as its enforcer, every backticked `CamelCase` /
  underscore-joined / `*.swift` / `*.rs` token in that bullet must appear
  literally in that script — a grep-based assertion that never greps for the
  token the rule is about prints PASS forever (byzantion/10 audit, P23: the
  bounded-egress script's pattern omitted the very
  `INFOPLIST_KEY_NSAppTransportSecurity*` token this file names as the vehicle).
  The arm is restricted to shell scripts on purpose; a program with structured
  logic is not checkable by substring. **(3)** A doc-cited `` `CONST = N` ``
  must equal the Rust `const`/`static` or proto enum member of that name;
  non-literal initializers (`24 * 3600`) never enter the index and are skipped,
  never evaluated — a lint that evaluates Rust is a Rust evaluator. The code
  index is DERIVED from `git ls-files`, not curated: it inherits `.gitignore`,
  needs no root or extension list, picks up a new crate the day it lands, and —
  because untracked files are invisible to it — a citation can never be
  satisfied by a scratch file in the working tree. The one curated list is a
  two-entry deny-list (`spikes/`, `third_party/`) excluded from the *test* index
  only: an invariant pinned to a throwaway or a vendored upstream test silently
  unpins on a spike cleanup or a vendor bump, so citing one must fail.
  **What this rule is not:** it never requires an invariant to cite anything —
  the citation verb is what makes a name a claim rather than a mention, and
  dropping it would put 1283 backticked identifiers in scope instead of 21 —
  and it cannot tell a real pin from a test that pins the wrong shape. The
  byzantion/10 audit found three tests whose names and citations were flawless
  and whose assertions could not reach the property they were named for
  (`2d7365f` wrote all four H1–H4 tests and their citations in one commit).
  Naming the test at a milestone close is a checklist discipline; this rule only
  keeps the names that exist honest, and the cheapest way to silence it —
  deleting the citation — is caught by review, not by code. `docs/prds/**`,
  `docs/foundation/**` and `docs/future/**` are out of scope: a PRD is a dated
  record of what was planned and built, not a contract re-read before a change,
  and `docs/future/` is forward-looking by construction. That exclusion is
  legitimate **only while a phase close recasts its normative content into this
  file** (the AS-BUILT rule) — if that stops, the scope widens. Enforced by
  `node tools/tracker/tracker.mjs cite`, run from `tracker.mjs lint` in the
  `docs-tracker` CI job; grammar and scope list in `tools/tracker/README.md`.

- **Tracked-doc headers are machine-read; GitHub issues are a generated mirror
  (the docs tracker, ADR 0025).** The `docs/decisions/` header grammar — H1
  `# ADR NNNN — Title` with the number matching the filename; first blockquote
  line `> **Status:** <Draft|Proposed|Accepted|Superseded|Deprecated>` as a bare
  single token; `> **Date:** YYYY-MM-DD` bare; `> **Superseded-by:** ADR NNNN`
  required iff Superseded — is enforced by `node tools/tracker/tracker.mjs lint`
  (the `docs-tracker` CI job). The corpus README indexes are **generated
  regions** (`tracker:index:begin/end` markers, written by `tracker.mjs index`)
  — edit the docs and regenerate, never hand-edit the index; the per-file header
  is authoritative and the index can no longer drift. The docs are the source of
  truth: the GitHub-issue mirror is one-way (manual issue edits are reverted by
  the sync). `docs/future/` is in scope since its normalization (`# future/NNNN
  — Title`; `Status: Open|Resolved|Declined`; `Kind:` + optional `Severity:`;
  `Blocking:` hoisted into the generated index; `Resolved:` required once
  resolved; IDs unique — the duplicate 0021 became 0052, 2026-07-19). Exact
  grammar + sync semantics: `tools/tracker/README.md`.

---

## Licensing & contribution

See also `LICENSE`, `NOTICE`, `CONTRIBUTING.md`, `CLA-individual.md` /
`CLA-entity.md`, `COMMERCIAL-LICENSE.md`, `deny.toml`,
`docs/architecture/licensing-and-contribution.md`, and
`docs/decisions/0009-agpl-open-core-and-cla.md`.

- **The public core is AGPL-3.0-only.** `[workspace.package].license =
  "AGPL-3.0-only"` (the SPDX `license` field, NOT `license-file` — Cargo errors if
  both are set); every crate inherits via `license.workspace = true`. Relicensing
  the core is an ADR-level decision (ADR 0009), never a quiet edit. The full AGPL
  text lives in `LICENSE`.

- **Every authored `.rs` under `crates/` and `app/src-tauri/` carries an SPDX
  header.** Each file begins with `// SPDX-License-Identifier: AGPL-3.0-only` and a
  `// Copyright <year> <holder>` line (incl. `build.rs`, crate roots, and test
  fixtures). `app/src-tauri` is the control-plane app's workspace member
  (v1.0/8.3) — same rules as any `crates/*` member; authored frontend sources
  (`app/src/**/*.{ts,svelte,css}`) carry the same header in their comment flavor.
  `third_party/` and generated/`target/` files are EXCLUDED — vendored code keeps
  its upstream license (`NOTICE`); the ts-rs-generated `app/src/lib/bindings/` is
  generated, not authored. The holder line is `Copyright <year> Proxenos Systems
  PBC` as of `0.16.1` (the founder→PBC assignment: RSPA §2, executed 2026-06-22).
  Rationale: a file copied out of the repo carries its
  license with it, so cross-contamination is visible. Enforcement: the CI `license`
  job greps the SPDX token AND the PBC holder line in every in-scope `.rs` file.

- **All contributions are CLA-covered — coverage is the invariant, not the
  flavor.** Every contribution is signed under whatever CLA is current (currently
  Harmony **HA-CAA** assignment; may relax to HA-CLA later on evidence), recorded
  and gated per-contributor by the CLA bot. A DCO sign-off alone is NOT sufficient —
  the commercial dual-license requires the project to own/control all copyright.
  Reviewers must not merge an uncovered contribution.

- **The CLA's outbound-license option is "any terms" (Harmony §2.3), never the
  OSI/FSF-approved-only variant.** The load-bearing selection: assignment (§2.1/2.2,
  *who owns* the contribution) does NOT by itself permit proprietary relicensing;
  §2.3 is the project's promise to contributors about *outbound* licensing of the
  aggregate, and the OSI-only variant would bar the commercial dual-license and any
  proprietary-service use despite full ownership. The "any terms" selection MUST
  persist across any CLA flavor change (HA-CAA → HA-CLA).

- **The mesh/RoT coordinator is IN-REPO, split at the zero-knowledge boundary
  (ADR 0010).** The base coordinator (cert distribution, discovery/signaling,
  relay) is `AGPL-3.0-only` in the main workspace; the multi-user/enterprise layer
  is the commercial tier, source-available under an **`ee/` directory** that carries
  a commercial `LicenseRef` SPDX header (not AGPL), is **excluded from the default
  workspace build**, and activates only against a valid entitlement JWT. The
  separate-repository + mere-aggregation structure of ADR 0009 decision point 2 is
  RETIRED; the surviving shield is the project's copyright ownership (the HA-CAA),
  which is what makes the in-repo dual-license sound. (`ee/` is LIVE as of
  byzantion/10.3: the first crate is `ee/crates/proxenos-entitlementd` — the
  entitlement service core — under the tier's OWN workspace manifest +
  committed lock (`ee/Cargo.toml`, the quarantine idiom) and its own
  `ee/deny.toml`; the root `deny.toml` carries the mirroring `LicenseRef`
  allow entry. The activation clause above is the tier POSTURE, not yet
  machinery: gating entitlementd on itself is circular, so the
  activation-gate half of `future/0039` stays Open until the second `ee/`
  crate — the first customer-deployed feature.)

- **The license boundary is a one-way dependency edge.** `ee/` MAY depend on AGPL
  crates; **no AGPL crate (no `crates/*`, no app member) may depend on `ee/`**. The
  open core must build, test, and run with `ee/` entirely absent.

- **The zero-knowledge boundary is a hard floor on what stays open.** Cert
  distribution, discovery/signaling, and relay are AGPL in the main workspace and
  NEVER move into `ee/`, regardless of how sellable a feature is — no code whose
  openness the zero-knowledge claim depends on may be placed in the commercial tier
  (ADR 0010, decision point 3). Product-tiering happens only ABOVE that floor.

- **The gates extend to the boundary (LIVE as of byzantion/10.3).** Both
  `deny.toml`s accept the commercial `LicenseRef` — `ee/deny.toml` is the gate
  that evaluates the tier's graph (the `LicenseRef` crates over the AGPL
  path-dep subtree, both sides allowed), the root file carries the mirroring
  entry (unmatched there by construction, warn-level) — while the AGPL tree
  keeps requiring the `AGPL-3.0-only` SPDX header. The CI `license` job
  enforces the header boundary BOTH directions plus the POSITIVE half (every
  `ee/**.rs` carries the commercial SPDX header AND the PBC holder line); the
  hosted `ee` job runs the tier's own gate (fmt / clippy `-D warnings` / test
  / `cargo deny`, ubuntu-only, via `--manifest-path ee/Cargo.toml`). The
  one-way edge is a BUILD fact, not a review rule: the root workspace never
  enumerates `ee/` (not a member), and the root gate is green with `ee/`
  deleted (proven at 10.3; re-proven at the 10.6 capstone —
  `ee_absent_builds_green`, `results/M10.6.jsonl`).

- **Dependencies must be AGPL-outbound-compatible.** Every dependency must be
  redistributable under an AGPL-3.0-only outbound (permissive, or GPL/AGPL-
  compatible copyleft). The `deny.toml` license allow-list is the enforcement; a
  dependency with an incompatible or unknown license fails the gate. `GPL-2.0-only`
  is incompatible with the v3 family and is deliberately absent from the allow-list.

- **Every release ships the licence texts and the source of its guest images and
  bundled libraries (2026-12-22, rr-source-archives-gate-1).** The macOS app, the
  `proxd` bundles and the AppImage carry guest images, and the AppImage carries libraries
  of its build host too. Each ships `GUEST-LICENSES.txt` beside
  `THIRD-PARTY-LICENSES.txt`; the AppImage adds `APPIMAGE-LICENSES.txt` and its packages'
  copyright files. The source is in four archives on the same release
  (`source-linux-guests`, `source-macos-guest`, `source-runtimes`, `source-appimage`),
  and in a fifth, `source-windows-guest`, when the release has Windows files; the release
  page names them, and none is a link to an earlier release's. A public
  repository's run is public, so `release.yml` uploads each archive before anything built
  from it, and its last job makes no draft when one of them is missing or empty. A
  Debian source package counts only when its uploader's signature or Debian's signed
  source index proves it, an Ubuntu one only when each of its files has the sum Launchpad
  gives; otherwise the release stops (`tools/licences/README.md`, "The sources").

- **Mobile apps ship AGPL-3.0-only; for app repos the HA-CAA is a DISTRIBUTION
  prerequisite, not relicense optionality** (decided 2026-07-03; full statement in
  `licensing-and-contribution.md` "Mobile app licensing", mirrored in
  `CONTRIBUTING.md`). Enforcement: no outside contribution merges into an app repo
  without an executed HA-CAA, gated by the CLA check on each pull request,
  armed when the repository goes public. Scope line (deliberate, one-way):
  attested-build gating (App Attest / Play Integrity, key attestation) may be
  required for the **managed mesh tier only**; the sovereign tier pairs any client
  by design. Auditability is delivered by engineering (reproducible builds +
  published build attestation), not license text.

---

## Mesh coordinator & device identity (ADRs 0010, 0011, 0012, 0014, 0015, 0016, 0030 proposed, forthcoming v2)

See also `docs/decisions/0011-device-cert-format-and-trust-chain.md`,
`docs/decisions/0012-zero-knowledge-boundary.md`,
`docs/decisions/0014-trust-posture-and-recovery-reservation.md`,
`docs/decisions/0015-mesh-transport-iroh.md`,
`docs/decisions/0016-cert-format-multi-authority-reservations.md`,
`docs/decisions/0010-coordinator-open-closed.md`, and
`docs/architecture/licensing-and-contribution.md`. These are the **by-construction**
rules the v2 mesh coordinator and device-cert code must satisfy *before any of it is
written* — no mesh/cert code or `ee/` exists yet, and **v1.0.0 ships no device
certificate** (the v1 trust artifact is the local capability lattice). They draw the
zero-knowledge boundary the Licensing & contribution open/closed line above falls on.

- **Addressing — the binding is authoritative only via a phone-rooted-chain
  signature (ADRs 0012, 0015).** The mesh address IS the Ed25519 iroh `EndpointId` —
  there is no overlay IP (`mesh_ip` removed): an identity↔`EndpointId` binding is real
  ONLY when signed by the phone-rooted certificate chain (`DeviceCert-signs-EndpointId`);
  the coordinator MAY *publish* a `name→EndpointId` map (the naming authority) but NEVER
  *signs, holds, or alters* the binding.
- **The allocator rule is dissolved (ADR 0015).** With `mesh_ip` removed there is no
  address allocation to make pluggable — a device generates its own transport keypair
  and the chain signs it. The rule's purpose (never hard-code a phone-only path that
  traps out the org tier) survives in 0011's chain-depth ≥ 2 issuance structure.
- **Authorization vs policy — the cert binds authorization, the layer holds policy
  (ADR 0012).** The signed cert binds *authorization* (`role`, `allowed_routes`, chain
  position) — rare and re-issue-gated — while mutable operational *policy*
  (enable/disable, scoping, limits) lives in the coordinator / `ee/` layer and changes
  WITHOUT re-issue, so business reconfiguration never generates cert churn.
- **Self-host has no plaintext mode (ADR 0012).** The coordinator control channel is
  authenticated by the mesh trust root with NO plaintext fallback; backends stay
  localhost-only and are reached *through* the encrypted mesh (cross-host access is
  daemon-to-daemon over the iroh mesh transport — QUIC/TLS 1.3, ADR 0015 — to a
  localhost backend — never a direct cross-host backend connection or an exposed
  plain-HTTP port), so no supported configuration exposes a plaintext port and the
  secure configuration is the path of least resistance.
- **Local backends are loopback-only, ENFORCED at registration (ADR 0012 addendum
  2026-07-16).** `handle_register_backend` REFUSES (`bad_request`, via the existing
  `PoolError::InvalidDescriptor` mapping — no new wire code, IPC tag, or audit kind)
  any registration whose `endpoint_url` host is not loopback (`localhost`,
  127.0.0.0/8, `::1`) when the backend is local by EITHER signal: a local-engine
  `BackendKind` (the proto tag 1–99 convention; `BackendKind::is_local_engine` is an
  exhaustive within-crate match, so a new kind must be classified at compile time,
  and a codec test pins it to the tag convention) OR
  `sovereignty_default = SovereigntyClass::Local` — either signal alone is evadable
  by mis-declaring the other. Hosted providers are exempt: remote endpoints are
  their nature, and the hosted gate already keeps them off the mesh. Malformed or
  host-less URLs fall through to insert-time normalization (which refuses them with
  its own message). The dev escape hatch is `PROXENOS_ALLOW_NONLOCAL_BACKENDS` on
  the daemon process — read once per process, each admitted violation logged at
  `warn` — a test/dev bring-up hatch, never a shipped posture (the
  `PROXENOS_SKIP_BACKEND_DOCTOR` idiom). The check is REGISTRATION-TIME ONLY:
  reconcile/probe never re-validates locality, so rows registered before the guard
  (or through the hatch) keep probing — retiring them is an operator action, not a
  daemon sweep. Predicate: `BackendConfig::violates_loopback_rule`
  (`proxenos-pools/src/registry.rs`); guard site: `handle_register_backend`
  (`proxenos-kernel/src/dispatch/pools.rs`); e2e: `pools_e2e.rs` (refusal arm +
  the hatch-admits twin).
- **Cert/root signing is P-256/ECDSA, one algorithm per `format_version` (ADR 0011).**
  Device and root signing keys are P-256/ECDSA, hardware-resident in each platform's
  secure element (Secure Enclave / StrongBox / TPM), with EXACTLY one signature
  algorithm per cert `format_version` and NO runtime algorithm agility (software-only
  roots sign with RFC 6979 deterministic ECDSA); `format_version` is the sole
  algorithm-migration hook — post-quantum arrives as a future version (likely a
  P-256 + PQC hybrid), never two live algorithms in one version. The transport key is
  a separate, type-tagged Ed25519 iroh `EndpointId` (ADR 0015; `transport_key_kind` in
  the cert) — **three keys, kept distinct**: the P-256 enclave root, the Ed25519
  transport identity, and the `future/0022` capability-envelope Ed25519 (a distinct
  cert slot; unifying transport + capability keys would escalate the accepted phone
  software-key downgrade from "impersonate an endpoint" to "forge capability grants").
  Ed25519 was rejected as the cert/ROOT algorithm because no secure element reliably
  implements it — iroh's Ed25519 *transport* identity does not reopen that decision.
- **The cert format was FROZEN at byzantion/1.2 — all seven checklist items decided
  and enforced in `proxenos-mesh-cert` (ADR 0015 as amended by ADR 0016); succeeded
  by format v2 at byzantion/5.1 (the next bullet) with every ①–⑦ decision standing.**
  The resolved shapes: ① the type-tagged transport-key slot; ② **cert-hash revocation
  DECLINED** — device-scoped revocation stays the only revocation namespace;
  retiring a superseded cert is *omitting it from the next snapshot* (atomic with
  provisioning the replacement; resurrection-by-replay blocked by the epoch).
  Recorded revisit trigger: the first presentation-based verification flow (offline
  verification; `future/0038` depth-≥2 org flows) — re-openable as a snapshot
  `format_version` bump, old verifiers reject-unknown and fail CLOSED; ③
  `not_before` (both validity bounds enforced). `verify_cert` refuses a member
  cert whose `not_after` is more than 90 days plus a one-day clock-skew
  allowance past the verifier's clock (`MEMBER_CERT_MAX_REMAINING_LIFE_SECS` +
  `MEMBER_CERT_CLOCK_SKEW_SECS`; `RemainingLifeExceedsCeiling`, append-only). It
  is a remaining-life bound, never a window (`not_before = 0` on every
  Root-minted cert), its sum is checked (overflow passes), and it is the last
  check; ④ **symmetric admission is
  structural** — `IrohTransport::bind`/`bind_local` REQUIRE the `AdmissionHook`
  (a hookless mesh endpoint is unrepresentable through the seam; a `compile_fail`
  doctest + the CI mesh `--doc` step keep the guard executed; an empty
  `AuthorizedSet` is the legal deny-all boot state); ⑤ membership travels as the
  **authority-scoped `SignedSnapshot`** — `{format_version, epoch, authority claim,
  certs, revocation}` under ONE root signature (the signature IS the atomicity: an
  untrusted cache cannot mix new revocation with an old cert set; inner artifacts
  keep their individual signatures). `AuthorizedSet::from_snapshot` hard-errors on
  outer-signature / authority-mismatch / unknown-version / unverifiable-inner-
  revocation failure — the consumer keeps its installed set (installing empty on
  tamper would be a mesh-wide DoS lever) — while individually-invalid certs still
  drop (WARN-logged, never a snapshot refusal); rollback resistance is the CALLER's install-iff-greater check on
  `.epoch()` (authorities publish from 1; `RevocationPayload.seq` is doc-deprecated,
  stamped = epoch); ⑥ **key provenance** is a mint-stamped u32 **closed enum**
  describing the custody class of the ISSUING key, self-attested by the signer
  (`se`=1 / `strongbox`=2 / `dev_software`=3; consts append-only; unknown values
  rejected under every policy — fail closed; token growth is NOT a `format_version`
  bump — the door is the field + reject-unknown, not the token list; zero stays
  unassigned forever so legacy tag-12-less certs fail closed); ⑦ **every cert names
  its issuer and verification walks the chain** — mint stamps the root's own key
  (explicit self-rooting, never an empty sentinel); the walk resolves the claim
  against the pinned anchors and verifies with the resolved pinned key;
  `chain_depth` must be 1 (deeper chains fail closed until a future
  `format_version` defines intermediates; deliberately NO `AuthorityCert` type
  yet). Fielded certs may exist from the freeze (H6 discharged at
  byzantion/1.5 on the frozen bytes — fielded SE-rooted certs exist;
  byte-stability remains the standing contract); any further trust-affecting
  change is a new cert/snapshot `format_version`; pre-freeze artifacts
  re-mint, never convert.
- The cert/snapshot formats are **v2 as of byzantion/5.1 (ADR 0019)**:
  every root-signed type (cert, snapshot, revocation) signs
  `LABEL || payload` under a per-type, per-version, NUL-terminated
  domain label (`future/0042` discharged — separation by construction,
  not field-layout accident); the snapshot payload carries the
  **authorized-relay set** (`RelayEntry { name, url, roles, region }`,
  tag 6 — authorization + service metadata, NEVER mesh peers; roles are
  closed bitflags, per-bit ignore-unknown; the empty set is the
  LAN-only posture). The byzantion/1.2 freeze DISCIPLINE continued at v2
  verbatim: tags and label constants are append-only, verifiers reject
  unknown versions, and any further trust-affecting change is a new
  version + a new ADR (`0042`-class riders fold in). The capability
  envelope is untouched (`ENVELOPE_FORMAT_VERSION` 1 — already
  domain-separated).
- The cert/snapshot formats are **v3 as of gortyn/1.1 (ADR 0030)** —
  the verify-side grammar restriction that returns device identity to
  ADR 0011's phone-minted UUID. At v3: `CertPayload.device_uuid` and
  every `RevocationPayload.revoked_device_uuids` entry must satisfy
  `is_canonical_device_uuid` (36-byte lowercase-hyphenated, shape-only,
  version-nibble-agnostic) at BOTH mint sites (`MeshRoot::mint`,
  `external_cert_signing_bytes`) AND independently at verify
  (`verify_cert`, `verify_revocation`); one `EndpointId` or one
  non-empty capability key admitted under two distinct `device_uuid`s
  REFUSES the whole snapshot at `AuthorizedSet::from_snapshot`
  (`DuplicateEndpointBinding`/`DuplicateCapabilityBinding` — up from
  unchecked; empty capability slots never collide; duplicate
  `device_uuid` keeps keep-first-WARN); per-type v3 domain labels are
  appended beside the retained v2 constants (revocation has NO version
  field — it versions with its snapshot; its v3 is label + grammar
  only). Verifiers are STRICT v3-only (v1 AND v2 refused loudly by
  name — both retained vector families are executable refusal
  fixtures). The confirmation-words rendering (ADR 0030 d4 as amended)
  is presentation-only and domain-prefixed
  (`proxenos-confirmation-words-uuid-v1\0`; the humanhash 256-word list
  is the committed cross-language fixture) — never on the wire, never
  an identifier. The freeze discipline continues at v3 verbatim; any
  further trust-affecting change is a v4 + a new ADR.
- **The relay-entitlement voucher is the FOURTH `LABEL || payload`
  root-signed artifact (byzantion/10.1, ADR 0028 decision 3).**
  `proxenos-mesh-cert/voucher.rs` — P-256/RFC 6979 over
  `labeled(VOUCHER_DOMAIN_LABEL, payload)`, the same lib.rs root-artifact
  idiom (its own per-type, per-version, NUL-terminated label
  `proxenos-relay-voucher-v1\0`; a v2 is a NEW label constant, never an
  edit; the append-only freeze discipline above covers it), with the
  external-custody `voucher_signing_bytes`/`assemble_voucher` seam and
  `VerifiedVoucher`'s no-public-constructor from birth. The one novelty is
  the **inverted trust direction**: unlike cert/snapshot/revocation (signed
  by the authority they name), a voucher is signed by a **Proxenos issuer
  key** and the mesh root it entitles (`root_pub_sec1`, the FULL 65-byte
  SEC1 — never a hash, verified at exactly 65 bytes so the derived
  `root_pub_hash` = `SHA-256(SEC1)` slot key is unambiguous) is **payload
  data**. Verification is offline/stateless/fail-closed against a *plural*
  pinned issuer-key set (rotation = pin both, rotate mint, unpin old),
  selecting by the 8-byte `SHA-256`-prefix `issuer_key_id` (a
  non-authoritative hint — the full pinned SEC1 key does the verifying, so
  the JWT-`jwk`-header embedded-key failure class is structurally
  unreachable); max-validity + forward-skew guards enforced at mint AND
  verify; presented as a base64url-no-pad Bearer token. ADR 0019 decision 2
  is UPHELD — the voucher is a parallel artifact that never reads or rides
  the membership snapshot. The `sha2`/`base64` deps are graph-neutral
  (`sha2` already transitive via `p256`; `base64url` is a distinct engine of
  the workspace-registered `base64`); neither is on the signature-trust
  path (byte-exact P-256 over full SEC1 keys). Kinds stay 51; no IPC tag,
  grant, proto, or migration. Golden-vectored in the DEFAULT gate.
- **A FIRST bind confirms liveness with the rail, and fails CLOSED
  (post-byzantion/10, 2026-08-07).** `/v1/subscribe` creating a subscription
  — no row yet for that `originalTransactionId` — asks the App Store Server
  API whether the subscription is live, and refuses when it cannot get an
  answer. Every other arm has a row whose own event history is the guard (the
  byzantion/10 audit's P3 fix) and MUST NOT touch the network: that scope is
  what makes fail-closed defensible, since `/v1/voucher` — the daily hot path
  on every seat — is a pure store read, folds are push-driven, and relay
  admission never contacts the service at all. The rules:
  - **The guard lives in the store's create arm**, not the caller:
    `bind_app_store_transaction` refuses with
    `BindError::FirstBindNeedsRailConfirmation` unless handed
    `FirstBindLiveness::Confirmed`. The caller cannot know it is a create
    until the store's SELECT says so, and a second copy of that predicate in
    the handler is precisely the drift this placement prevents.
    The whole finding was a guard placed in the other arm.
  - **The rail call is OUTSIDE the store transaction.** The bind opens
    `BEGIN IMMEDIATE` (audit P29), so a lookup threaded into it would hold
    SQLite's write lock across a call to Apple and serialize every writer
    behind Apple's latency. Two short transactions, never one long one.
  - **Only signed fields decide.** `confirm_live` reads the transaction JWS
    Apple signed — `revocationDate` above all. The unsigned numeric `status`
    in the response envelope is the trust shortcut `appstore/client`'s module
    docs refuse, so it is never read; the consequence, recorded, is that
    Apple's billing GRACE period is not modeled and such a subscription binds
    only once a renewal advances its expiry. Apple's answer also re-clears
    `AppStorePolicy::admits` — a genuine reply about another app confirms
    nothing.
  - **Two refusals, both closed**: 403 `subscription_not_live` (the rail says
    refunded/expired/absent/not-ours; the log names which of the six) and 503
    + `Retry-After` `rail_unavailable`. Neither writes a row, so a retry needs
    only a fresh nonce, and Proxenos Root leaves the transaction unfinished so
    Apple re-delivers it.
  - **The environment cannot diverge by construction.** ONE `Environment`
    value builds both `AppStorePolicy` and the client, and `admits` has
    already enforced strict equality at gate 4 before the bind — so the host
    reached is always the environment enforced. Apple's sandbox and production
    are different HOSTS; a fixed one would make every sandbox rehearsal bind
    fail closed against production.
  - **The bypass is compile-gated, never runtime.** `LivenessCheck`'s
    `NoRailXcodeOnly` variant is `#[cfg(feature = "storekit-dev")]`, so a
    production binary cannot express it — the same mutual exclusion
    `appstore::anchors` uses for the trust chain. A storekit-dev build serves
    only `--app-store-environment xcode`, and a production-anchored build
    refuses that environment outright.
  - **Fail-closed makes the App Store Connect key an AVAILABILITY dependency
    for new subscriptions**, so it is asserted twice: custody-checked and
    parsed at startup (a refusal to START, not a refusal to every later
    customer), and a DETACHED background probe logging
    `event="asc_key_rejected"` at ERROR. The probe must never block startup —
    that would hand `/v1/voucher` the Apple dependency this whole scope
    exists to keep off it.
- **External-signer minting keeps the ⑥ stamping discipline
  (byzantion/1.5).** The `proxenos-mesh-cert` external-mint API
  force-stamps `format_version`/`transport_key_kind`/`key_provenance`/
  `issuer_key_sec1` itself; custody crosses ONLY as the closed enum
  (`se`/`strongbox` — `dev_software` is structurally unrepresentable in
  the external path; software roots use `MeshRoot`), never a raw u32.
  Platform enclave layers sign and self-attest custody (Swift/SE now;
  Android later — StrongBox is token 2; TEE-tier custody requires a NEW
  appended token, never aliased to `strongbox`, ADR 0016); the C-ABI shim
  (`ios/mesh-cert-ffi`, its own workspace) is marshaling only — no trust
  logic outside the gate-covered crate, and the workspace allowed-`unsafe`
  set is unchanged. Since byzantion/5.2 the surface is SIGNING-BYTES
  (mesh-cert v2, ADR 0019): the exact LABELED message crosses the FFI and
  the assemblers validate + strip the known label — a mismatched label is
  a typed refusal (marshaling validation, not trust; the consuming
  machine's verifier stays the one validator) — and the snapshot builder
  carries the authorized-relay set as three string columns, validated +
  role-stamped CRATE-side (the shim never stamps a role bit). The
  committed vectors under `crates/proxenos-mesh-cert/tests/vectors/` are
  the cross-language conformance contract; platform fixtures are verified
  in the DEFAULT gate.
- **Proxenos Root's egress is BOUNDED, and the subscription pane is the
  scoped exception (byzantion/10.4).** The phone app holds the mesh's root
  of trust; before 10.4 it opened no socket at all — ceremony requests
  arrive as files and signed artifacts leave as files, and that isolation
  is load-bearing, not incidental. The relay-subscription pane adds
  **exactly two origins**: the entitlement service (the app's own egress)
  and StoreKit (OS-mediated, no app-level socket); these are the app's own
  network origins. Since 2026-11-04 the pane also lets the user open a third
  host, `www.proxenos.systems`, in Safari: the two pinned policy URLs below.
  In a build without a sale it is "Relay options": those two links, and
  neither origin. The app opens no socket to it. The rules:
  - **ONE network-bearing source file** in the app target
    (`EntitlementClient.swift`), with the origin a build CONSTANT — never a
    field, a discovered value, or anything a ceremony request can
    influence. "One client" is the property; "a small number" is not.
  - **No App Transport Security exception**, so the one client cannot be
    pointed at a plaintext or otherwise-weakened origin. (Xcode generates the
    app's `Info.plist` from build settings and merges the committed
    `ios/ProxenosRoot/Info.plist` into it, so an exception would live as
    `INFOPLIST_KEY_NSAppTransportSecurity*` in the pbxproj or as
    `NSAppTransportSecurity` in that file: the check looks in both.)
  - **The ceremony and signing paths stay byte-unchanged**, proven from each
    path's entry (mode and blob) in the commit, the index and the work tree
    rather than asserted, apart from an exact, commit-cited transition listed
    in the script's `APPROVED_CHANGES`: `CeremonyEngine`, `CeremonyRequest`,
    `RootSigner`, `SecureEnclaveSigner`, `MeshCertFFI`, `RootQR`, `Baseline`,
    `MembershipDiff`, `GrantDiff` (the ninth, joined at gortyn/1.1 M7),
    `SignedFiles` (the tenth, joined 2026-12-26).
  - **System URL hand-offs are pinned (2026-11-04, the operator's ruling,
    #813).** The pane hands exactly two fixed URLs to the system browser:
    the Terms of Service (`https://www.proxenos.systems/terms/`) and the
    Privacy Policy (`https://www.proxenos.systems/privacy/`). App Review
    3.1.2 requires both in the purchase flow, and 5.1.1(i) a privacy link
    inside every app. They are handed off from
    `SubscriptionView.swift` alone. A hand-off opens no app-level socket and
    sends no app bytes; the system opens the page. No other file hands a URL
    to the system (`Link`, `openURL`, `UIApplication.shared.open`, an
    in-app browser).
  - **Nothing root-signed leaves except the subscribe-bind proof**, which is
    scoped to one server nonce and one Apple transaction and is worthless
    outside that pair.
  Enforced by `ios/tools/assert-bounded-egress.sh`, run on the real tree in
  CI's `agent-hooks` job against the change's own base (a pull request's base
  tip, a queue entry's base, a push's before-sha); a change to a signing path
  passes only as an exact, commit-cited transition listed in the script
  (`APPROVED_CHANGES`) (CI runs the PR's own copy of the script, so an edit to
  the script itself is guarded by review; a GitHub-side guard is
  owed/release-readiness/t9/24). The subscribe-bind message is assembled
  in native Swift rather than through `ios/mesh-cert-ffi`: a deliberate,
  bounded exception to the stamping discipline above, admissible because the
  artifact is a challenge-response — nothing stamped, nothing persisted, no
  validity window beyond the nonce's — and because routing it through the
  shim would require rebuilding the signing XCFramework, which is exactly
  the diff the third rule keeps empty unless an exact transition is
  approved. The committed
  `subscribe-bind-*` vectors are what keep the two implementations honest;
  ARTIFACT assembly (certs, snapshots) stays FFI-only, without exception.
  The entitlement service's `/v1/*` shapes are now a **cross-boundary
  contract** (an AGPL client implements an `ee/` service's wire — the license
  edge crossed by protocol, which is allowed, rather than by dependency, which
  is not): paths and field
  names are append-only and versioned BY PATH, since the two halves ship on
  independent cadences and a phone in the field cannot be updated in lockstep
  with a redeploy.
- **Authority/issuer identity is a claim, never a key source.** The
  `authority_key_sec1` (snapshot) and `issuer_key_sec1` (cert) fields say
  which pinned trust anchor to verify against: a verifier MUST resolve them
  by byte-equality against its out-of-band pinned anchors and verify with the
  RESOLVED PINNED key — key material embedded in a distributed artifact is
  never used as a verification key, and an unresolved claim is rejected (fail
  closed). Both fields live inside the signed payload (no cross-authority
  replay).
- **The verifier policy is strictness-only, chosen explicitly.** The
  `Production` | `AllowDevSoftware` policy enum has no `Default`; every
  verifier callsite states its posture; `Production` structurally rejects
  `dev_software`-provenance chains; the policy never selects cryptography
  (not algorithm agility — `format_version` remains the sole algorithm
  hook). proxd mesh code constructs `Production` unless an explicit dev
  config opt-in; recorded evidence names its policy (realized at
  byzantion/1.3: `[mesh] verifier_policy`, absent = `Production`; the opt-in
  is `"allow-dev-software"`, WARN-logged, and the mesh startup line names
  the resolved policy, and the first `Production` live evidence is
  byzantion/1.5 (`results/M1.5.jsonl`: SE-rooted admission + the
  dev_software refusal)).
- **Mesh transport is iroh behind the `MeshTransport` seam (ADR 0015).** QUIC/TLS 1.3,
  dial-by-`EndpointId`, hole-punch + relay fallback; the seam (`proxenos-ipc`'s
  `mesh` feature) keeps the choice reversible. The feature is ON by default since
  2026-08-07 (the ADR 0015 addendum: `default = ["mesh"]` on proxenos-daemon +
  proxenos-agora; workspace feature unification reaches the rest, so the default
  `--workspace` gate IS the mesh gate). The compile opt-out is
  `--no-default-features` — iroh-free by construction — kept building and its
  `[mesh]`-config refusal arm tested by the ci.yml no-mesh check; runtime
  enablement stays file-gated (the `[mesh]` table's presence, or the join
  file's, = mesh on). Admission is the H1
  one-way door — a peer absent from the validated, unrevoked `AuthorizedSet` is
  rejected at `after_handshake` before any application byte is read; a dial that a relay
  attributes to a non-member goes unanswered before the handshake: the relay's
  attribution can only turn a dial away, never admit one, and the hook stays the
  authority; the QUIC layer below it still answers a malformed or wrong-version
  packet statelessly, so this silence does not hide a seat from a prober on its
  relay — and enforcement is **symmetric** (every production endpoint installs the
  hook, dial-side included).
  Presence/keepalive is proxd's, never iroh's (H8: iroh does no liveness detection).
  Production relays are self-hosted `iroh-relay` with access control (never an open
  relay; n0's hosted relay is not a production path) — the un-exercised Custom-relay
  round-trip is a mesh-phase entry gate. That access control gates the relay
  protocol only (iroh-relay's `/relay` upgrade). Outside it, a relay's QUIC address
  discovery listener (UDP 7842, served whenever `[relay.tls]` is set) tells any
  prober the address the relay sees it at, and it relays nothing; and its HTTP(S)
  listener serves iroh-relay's fixed pages to anyone (at iroh-relay 1.7.0: `/`,
  `/index.html`, `/ping`, `/robots.txt`, `/healthz`, and `/generate_204` on the
  plain-HTTP port). With `[relay.tls]` set, those pages come after a TLS
  handshake any prober completes, and agora's Let's Encrypt setup also answers
  ACME's TLS-ALPN-01 challenge on that listener.
- **A seat bounds its inbound handshakes in flight by source.** Up to 32 of its 64
  slots go to direct dialers whose address is not proven. Past that, a direct
  dialer proves its address (QUIC Retry) before it takes a slot. One proven
  source, an IPv4 address or an IPv6 /48, holds at most 8; a machine with several
  sources holds more. Direct dials together hold at most 48, proven or not, so the
  other 16 are for dials by relay, which may use all 64. A direct dial past that is
  left unanswered, as when every slot is held. The count is of handshakes, not
  connections, and each is released when its slot comes back (below), or when the
  transport is dropped. A relayed dial has no address: it counts by the
  endpoint id that the relay names, and one id holds at most 32. Past that it is
  left unanswered: its dialer sends again after waits that grow from one second to
  seven, and gets in on the same dial if a slot frees in time, otherwise on its next
  one. The relay's word is not verified yet: a wrong id can cost the endpoint it
  names its share, and admits nobody. Not every
  dialer is asked for the proof: a member that dials by relay and directly at once
  would leave a handshake that only the handshake deadline ends each time (measured
  at iroh 1.7.0). A handshake that is not complete is given up after 10 seconds
  there if its first message came by relay, after 30 otherwise. The 30 is the
  longest that a dial of ours tries, the 10 is a choice. An honest dial by relay can
  take longer on a very slow or lossy way. It then fails: a machine's standing
  connection is dialed again by itself, a single call can return an error. Pinned by
  `direct_dials_hold_no_more_than_their_part_of_the_slots`,
  `a_direct_dial_past_the_direct_part_is_left_unanswered_and_the_log_says_so` and
  `a_seat_ends_a_relayed_handshake_sooner_than_a_direct_one`.
- **A relay's coordinator shares out its 64 handshake slots among relayed dials.**
  One endpoint id holds at most 4. On a hosted relay one mesh holds at most 16,
  whichever of its endpoints dial, and once 48 slots are held, direct dials counted
  too, a relayed dial gets one only if its mesh holds none. An endpoint that several
  meshes let in counts in the one that holds the fewest. A dial past a share is left
  unanswered, as on a seat. The numbers are choices, not measurements. Direct dials
  together hold at most 48 there too, and have no share by source: whoever runs the
  relay keeps the coordinator's port closed (`crates/proxenos-agora/README.md`). A
  handshake that is not complete there is given up after 30 seconds, by relay too.
  The snapshot door is on no relay and has no such part. Pinned by
  `one_endpoint_id_holds_no_more_relayed_handshakes_than_its_share`,
  `only_a_seats_endpoint_shares_out_its_handshake_slots`,
  `one_mesh_holds_no_more_relayed_handshakes_than_its_share`,
  `the_last_slots_go_to_meshes_that_hold_none`,
  `direct_dials_leave_slots_for_relayed_ones` and
  `a_coordinator_gives_a_relayed_handshake_its_full_time`; that together they leave
  room for another mesh over a real relay, by
  `one_endpoint_over_the_relay_cannot_hold_every_slot` and
  `one_mesh_over_the_relay_cannot_hold_every_slot`.
- **An ended handshake keeps its slot for 3 seconds**, unless it finished under a
  member's key or, by relay, under the very key that the relay named. This holds at
  every mesh endpoint: a seat, a relay's coordinator and the snapshot door, which
  knows no members, so there every handshake keeps its slot. On a hosted relay, an
  endpoint that a slot lets in while it warms is not a member. Until the slot comes
  back it counts in the shares above, and the connection cap of its address counts it
  too. While all 64 slots are held a new dial is left unanswered; its dialer sends
  again by itself until that dial ends. So the slots bound how many attempts that
  keep their slot an endpoint takes in a given time. An endpoint that is replaced
  does not wait for these slots. The 3 seconds are a choice. Pinned by
  `an_ended_handshake_keeps_its_slot_for_three_seconds`,
  `a_handshake_that_ends_late_keeps_its_slot_from_its_end`,
  `a_finished_handshake_keeps_its_slot_only_for_a_stranger`,
  `a_slot_comes_back_at_once_for_a_member_or_the_id_the_relay_named`,
  `a_finished_handshake_under_the_relays_key_gives_its_place_back_at_once`,
  `a_warming_slot_makes_nobody_a_member`,
  `a_dial_that_finds_every_slot_held_is_left_unanswered`,
  `failed_dials_of_one_source_use_up_its_share_and_no_others`,
  `a_rebind_does_not_wait_for_the_slots_that_ended_handshakes_keep`,
  `a_dropped_transport_keeps_no_ended_handshakes_slot`,
  `the_doors_view_admits_everybody_and_knows_no_member` and
  `a_finished_handshake_under_another_key_keeps_its_place_while_a_slot_warms`.
- **A hosted relay bounds its coordinator's sessions.** It serves at most 8 sessions of
  one machine in a mesh, 512 of a mesh and 2,048 on the box. Past a number the oldest
  one ends, of the same machine, of the machine with the most in its mesh, or of the
  mesh with the most on the box. Until a fetch has bound it to a mesh, a session counts
  in each mesh that its key belongs to; those whose key belongs to none count together
  as one mesh. A closed session counts on until the library has let its connection go:
  for the id that the relay named for its dial, in each mesh that let it in then, or,
  after a direct dial, for its own key, in each mesh that the key belonged to. A session
  whose handshake finished under another key than the relay named counts for the named id
  in this way from its start.
  While 8 of a machine in a mesh, 64 of a mesh or 256 on the box are left, a new dial by
  relay is left unanswered before its handshake. A dial that several meshes let in needs
  room in one of them. Past the box's number, a mesh that has none left still gets in. A
  direct dial names nobody before its handshake, so only the box's number holds for it.
  Otherwise a new session is always served. A machine may have 4 streams open on a
  connection, and at most 64 KiB wait on it in each direction: sent and not read, or
  sent and not confirmed. A request before that fetch, and the fetch
  itself, hold at most 2 KiB, a later one 1 MiB and 2 KiB. A larger one, up to the
  frame's 4 MiB, is read to its end and answered `too large`. A request over 2 KiB while
  it is read, and a directory answer while it is sent, take room of their size: one at a
  time for a machine, 4 MiB for a mesh, 32 MiB for the box. Whoever finds no room waits,
  inside the 30 s of its exchange, and a directory answer then goes only to a peer that
  is still let in. A directory answer larger than a frame asks for no room, and its
  session ends. All sessions send an installed list from one copy. The numbers are
  choices. Pinned by `the_decided_numbers` (agora's `sessions`),
  `a_machine_s_ninth_session_ends_its_oldest`,
  `a_full_mesh_makes_room_with_the_machine_that_holds_the_most`,
  `a_full_box_makes_room_with_the_mesh_that_holds_the_most`,
  `a_session_that_is_gone_gives_its_place_back`,
  `a_session_counts_in_each_of_its_meshes_until_it_is_bound`,
  `all_sessions_of_a_machine_share_its_one_place`,
  `a_machine_with_eight_closed_sessions_left_waits_for_one_to_go`,
  `a_mesh_that_closes_all_at_once_waits_and_another_does_not`,
  `the_box_holds_every_mesh_that_has_some_left_to_its_number`,
  `what_is_left_counts_in_each_mesh_that_let_it_in_also_when_bound_to_one`,
  `what_is_left_counts_for_the_machine_that_the_relay_named`,
  `a_session_under_another_key_counts_for_the_named_machine_from_its_start`,
  `a_mesh_s_dials_that_finish_in_two_meshes_fill_its_own_number`,
  `a_mesh_at_its_number_does_not_keep_another_s_machine_out`,
  `the_library_is_not_asked_for_each_dial`,
  `the_hosted_coordinator_s_config_differs_from_the_mesh_s_in_four_limits`,
  `an_unbound_session_ends_at_the_length_of_a_large_request`,
  `a_list_past_the_limit_is_answered_and_its_session_goes_on`,
  `a_large_request_waits_for_its_room`,
  `a_large_request_that_is_never_whole_gives_its_room_back`,
  `a_directory_answer_holds_its_room_until_it_is_sent`,
  `a_peer_removed_while_it_waits_for_room_is_sent_no_directory`,
  `a_directory_past_a_frame_waits_for_no_room` and
  `an_installed_list_s_answer_is_made_once`; with real endpoints, by
  `a_member_s_ninth_session_closes_its_oldest`,
  `a_dial_that_finds_no_room_gets_in_once_there_is_some`,
  `a_machine_with_many_closed_sessions_waits_for_them_to_go`,
  `what_other_keys_leave_counts_for_the_relays_own`,
  `data_that_no_session_reads_stops_at_the_window`,
  `one_session_makes_many_exchanges_of_every_kind` and
  `a_list_far_too_large_hears_why_from_a_real_relay`.
- **A hosted relay replaces its coordinator's endpoint** after 450,000 arrivals, at most
  once in 2 minutes. An arrival is a relay connection that the gate lets in, a direct dial
  to the coordinator whose handshake finishes, is refused or fails, or a dial by relay
  whose handshake is refused, fails or finishes under another key than its relay
  connection's; one that the handshake deadline cuts off does not count. Of the arrivals
  under a key that is proven, a machine's first since the last replacement counts one and
  each further one a 64th; so does each further dial of its by relay that finishes under
  its own key. One that is refused or fails counts one each time. The relay
  connections open at a replacement count again for the next one. The old endpoint leaves
  the box's relay before the new one
  binds; after two waits of 5 s the new one binds anyway, with a log line if the relay
  still holds the old one's connection. An endpoint that closes by itself is replaced the
  same way, at most once in 30 s, whatever the count and the 2 minutes say. Slots,
  revocations and the machines' relay connections stay; a machine's connection to the
  coordinator ends. If the coordinator's task ends while no stop was asked for, agora stops
  with an error; on a one-mesh relay the endpoint's own close does that too. The numbers are
  choices. Pinned by
  `a_hosted_relay_replaces_by_the_named_constants`,
  `a_replacement_is_due_at_the_count_once_the_gap_has_passed` and
  `the_coordinator_is_replaced_at_the_count_and_serves_its_member_again`; an endpoint that
  closes by itself, by
  `an_endpoint_that_closes_by_itself_is_replaced_and_the_relay_goes_on` and
  `endpoints_that_close_at_once_are_bound_again_at_most_once_in_the_gap`; what counts as
  an arrival, by `hosted_arrivals_count_every_admission_and_every_end`,
  `relay_arrivals_and_direct_handshakes_are_counted_together`,
  `a_member_that_dials_by_relay_is_one_arrival`,
  `handshakes_under_other_keys_over_one_relay_connection_are_counted`,
  `a_handshake_the_deadline_ends_is_not_counted_as_resolved` and
  `connections_open_at_a_replacement_count_for_the_next_one`; how much each counts, by
  `a_machines_first_arrival_counts_one_and_each_further_one_a_64th_table`,
  `a_new_endpoint_counts_the_open_relay_connections_and_all_others_anew_table`,
  `a_machine_that_comes_again_counts_a_64th_each_time` and
  `a_dial_over_anothers_relay_connection_counts_for_the_key_that_finished`; the order at the
  relay, by
  `a_replacement_takes_the_old_endpoint_out_of_the_relay_first`,
  `a_stale_connection_that_comes_back_is_not_taken_for_gone` and
  `a_connection_whose_end_never_comes_holds_the_bind_for_two_waits_only`; that the slots
  and the revocations stay, by `a_replacement_keeps_the_slots_and_the_revocations`.
- **A mesh endpoint limits each connection:** at most 32 MiB that the peer has sent and
  nobody has read yet, at most 100 streams both ways at once, no one-way stream and no
  datagram, at every bind and rebind. Until the admission hook has let the peer in, the
  limits are 64 KiB and one stream both ways. The relay's snapshot door and a hosted
  relay's coordinator have tighter limits of their own. Pinned by
  `unread_data_on_one_connection_stops_at_the_limit_also_after_a_rebind`,
  `a_peer_has_one_stream_and_64_kib_until_it_is_let_in`,
  `the_peer_that_a_seat_dialed_gets_the_whole_limits`,
  `a_mesh_endpoint_binds_with_one_stream_and_64_kib` and
  `the_mesh_config_sets_its_limits_and_keeps_iroh_s_other_values`.
- **A seat limits how many connections of one member it keeps at a time:** 16 for stoa,
  288 for inference (it serves 256 of them, the rest are only told `saturated`), and 4
  each for SSH, the SSH agent, presence, the seat's own coordinator and keryx. One more
  is closed before it is registered, with the reason `stoa-`, `inference-`, `ssh-`,
  `agent-`, `presence-`, `coord-` or `keryx-connection-limit`. The member's other connections
  stand, and those that this seat dialed itself are not counted. Pinned by
  `a_member_s_connections_are_counted_per_protocol`,
  `a_member_s_289th_connection_is_closed` and
  `register_routes_agent_fail_closed_inbound_and_registers_the_outbound_dial_leg`.
- **`iroh` resolves from crates.io at a floor of `1.7.0`.** 1.4.0 is the first
  release carrying the path-open fix (future/0121 part A); 1.4.1 adds the
  rustls-webpki update (#4624); 1.4.2 and 1.5.0 add relay-actor and relay-server
  fixes, among them 1.5.0's bound on the relay handshake (#4621); 1.5.0 moves
  noq to 1.5.0, whose noq-udp carries upstream's fix for a busy spin in the
  macOS receive path (read in its diff, not reproduced here); and 1.7.0's
  default `tls-ring-ml-kem` feature makes the mesh's QUIC and the relay's TLS
  offer the post-quantum hybrid X25519MLKEM768 first, keeping X25519 for an
  older peer (pinned by `mesh_handshake_negotiates_post_quantum_hybrid` and
  `the_relay_tls_agrees_on_the_post_quantum_hybrid`). Before 1.4.0,
  upstream's `RemoteStateActor` pushed a blocked path-open onto
  `pending_open_paths` with no dedup. The 333 ms retry drains the queue through
  every connection to that remote, and each still-blocked connection pushed the
  address again. So after a relay loss (an fsn1 outage, or the seat's own link
  dropping) the queue multiplied per tick: a multi-core spin in a drain that
  never awaits (every new dial to that remote timed out), a PATHS_BLOCKED
  datagram flood at a healthy peer, and tens of GB of queue (mac-dev: 135 GB on
  2026-09-18, 22 GB on 2026-09-28; upstream n0-computer/iroh #4390 / #4509).
  n0-computer/iroh #4551 (in 1.4.0 through 1.7.0, not 1.3.0) guards that
  single `push_back` with `if !pending_open_paths.contains(..)`, the dedup the
  workspace vendored under `third_party/iroh` from 0.27.2 until 2026-11-05. The
  requirement is a caret (`iroh = "1.7.0"`), not an exact pin. No patch has to
  stay in use, `Cargo.lock` holds the resolved version, and the floor keeps
  every resolution off a release without the fix. The discriminating test is
  `relay_outage_does_not_spin`
  (`crates/proxenos-agora/tests/coord/path_open_spin.rs`: raw iroh endpoints,
  three held connections, a short-lived dial every 0.5 s, the relay shut down).
  It FAILS on registry 1.2.0 (220 % of one core ~145 s into the outage) and
  PASSES on 1.4.1 (record T13n), on 1.5.0 (record T13t) and on 1.7.0
  (record T13ze). It stays
  `#[ignore]`d by decision (~3.5–5 min of wall clock) and is RUN BY HAND at
  every iroh version move through panoptest's `discriminate-ignored` suite: a
  version without the fix (registry 1.2.0) must fail it and the new one pass it.
  iroh is visible to `cargo deny check advisories`: a fixture advisory naming
  every iroh version fails the registry lock and passed the old path-patched one
  (record T13n; `p9` keeps the path-patch blind spot, `future/0172`). Each iroh
  version move is a security-sensitive review: diff `Cargo.lock` by edges, run
  the repro both ways, read what moved in `noq*` and `iroh-relay`, and show that
  the new version interoperates with the fleet's deployed seats and relays
  (panoptest `iroh-interop-matrix`, `tools/iroh-interop`, re-pinned to the two
  versions).
- **The mesh endpoint resolves names through the system's nameservers only:
  iroh's public resolver fallback is off, and a system resolver failure is a
  resolution failure.**
- **The relay ceiling is enforced seat-side (byzantion/5.3, ADR 0019).** A
  seat's effective relay set = the snapshot's authorized set ∩
  `relay_selection` (absent = all-authorized — the transparency default;
  selection is mutable policy BENEATH the ceiling and can never widen it);
  config `relay_urls` is BOOTSTRAP-ONLY (honored at installed epoch 0;
  post-install an out-of-ceiling bootstrap relay is dropped loudly by URL —
  and the boot install runs BEFORE bind, so the bind posture derives from
  the installed ceiling, never from config once one exists). Composed relay
  hints — directory-derived, static `[[mesh.peers]]`, AND the coordinator
  client's config-sourced hint (the third dial site, discovered and covered
  at the 5.3 close) — outside the ceiling are STRIPPED at dial time, never
  dial-refused (no DoS lever; `relay_hint_stripped` once per (peer,
  epoch)). A relay URL that LAN discovery returns never reaches a dial: the
  endpoint drops every one, permitted or not, because the mDNS record is not
  signed, and keeps the direct addresses. A LAN peer that answers on no direct
  address is therefore reached only through a relay that the directory or the
  config names; the seat's self-published `relay_url` derives from the effective
  set per publish (first entry; none ⇒ absent). Within-posture ceiling
  changes apply LIVE (`insert_relay`/`remove_relay`, executed on ONE
  ordered task so an add/remove pair can never reorder across installs);
  the 0→n posture flip is stage-until-rebind (the recorded floor —
  `RelayMode::Disabled` constructs no relay transport), while n→0 removals
  land live and leave the relay transport behind as the WARN-logged rebind
  remnant: the seat has no home relay then, but that transport still uses a
  relay that a dial names, which is why hints are stripped, and one that iroh
  remembers for a peer (`owed/release-readiness/t13/203`)
  (an as-built recast of the staged symmetric "0↔n stages" reading).
  De-authorized relays are sweep-covered within one poll tick on LIVE-PATH
  attribution (the shipped ledger-6 shape; the map-removal fallback stays
  on the shelf): a registered connection whose SELECTED path transits an
  out-of-ceiling relay terminates (close 5, reason `relay_deauthorized` —
  parity with the revocation sweep); `Unknown` (unmeasured) never
  terminates, and the no-selection Relay/Mixed shapes fail closed toward
  terminate. URL comparison is parsed-`RelayUrl` equality, never raw
  strings. An empty INSTALLED ceiling is the signed LAN-only posture
  (`RelayMode::Disabled`; admission unchanged — admission-beats-discovery
  stands).
- **The proxd mesh supervisor owns live-connection enforcement
  (byzantion/1.3).** On snapshot-epoch advance, connections whose peer left
  the `AuthorizedSet` are torn down in BOTH directions (we-dialed and
  they-dialed; one registration point covers both); the revocation sweep
  runs on EVERY poll tick, never only on snapshot change (the
  admit-vs-register race — exposure bounded to one poll interval); the
  daemon pins the caller-owned install-iff-greater epoch contract
  (equal/lower refused, the set kept; a list below the floor set at start is
  refused too, also while no set is installed). Its ONE same-epoch exception is the
  member-cert ceiling heal (release-readiness T8.3; inside the gate since T8
  D2(b)): the gate's same-bytes re-evaluate. While the installed set holds a
  cert dropped for the remaining-life ceiling and the clock would now admit
  it, the gate re-verifies the SAME installed bytes. The mode takes no bytes
  and commits only while the installed bytes are byte-identical to those it
  verified, at the unchanged epoch. No new bytes, no epoch move; audited as
  `snapshot_installed{source=reevaluate}`; a refused rebuild keeps the set and
  is not retried. It heals a clock that was BEHIND the signer's; a cert
  dropped as expired (a clock that was ahead) and every other drop stay
  sticky until a newer epoch. The relay heals the same way (§the base
  coordinator). **Mesh dispatch exists and is
  envelope-gated (byzantion/3.2, `future/0022` discharged).** Supervised
  connections carry presence, and — on `proxenos/stoa/1` only —
  envelope-gated dispatch: every stoa operation presents a signed capability
  envelope verified against the seat's OWN installed `AuthorizedSet` under
  the five-clause contract (the phase-3 PRD's normative section), wrapping
  the SAME grant the local gate demands. Clauses 2 and 4 are judged at the
  verifier's clock: an issuer whose certificate has lapsed is refused
  `unknown_issuer`, and a verifier whose own certificate has lapsed refuses
  every envelope that reaches clause 4 `audience_mismatch`, as if the lapsed certificate had never
  entered the set.
  These verdicts judge the envelope. The peer that carries the request is
  checked first (coordinator-roles part 1, corrected 2026-12-16,
  `rr-coord-roles-refusal-log-1`): one that has been removed, whose certificate
  has lapsed, or that holds no capability key gets no answer on stoa or
  inference, with one WARN per connection and neither `mesh.envelope_denied`
  nor `mesh.inference_denied`.
  NO session is ever minted for a
  fleet peer (`open_session` stays `local_os`-bound; the mesh ingress
  attributes via `Requestor::FleetPeer` without one); envelopes never wrap
  `CapabilityIssue`; cross-host re-delegation is default-deny
  (`future/0006`/`0033` triggers recorded). The stoa ALPN is bound IFF a
  handler is configured (fail-closed); presence connections still close
  unexpected streams unread. Inbound `proxenos/coord/1` on the daemon
  endpoint is SERVED as of byzantion/5.4 (`serve_coordinator`, default
  false — the phase-2 tripwire retired deliberately with ADR 0020, exactly
  as the plan of record instructed). The stoa stream semantics are a
  two-way door behind the ALPN version; the envelope wire format is FROZEN
  from birth (domain-separated signature, golden-vectored; a
  trust-affecting change is a new envelope `format_version`).
  Presence (up/degraded/gone) is observation-based (the
  `TerminationReason` idiom) and ADVISORY — a ROUTING INPUT as of
  byzantion/4.2 (candidacy + near-miss only, never authorization: the
  envelope at serve time and membership at admission stay the only
  gates). Cross-node pool visibility is P2P over stoa (`query_pools`, the
  `op` vocabulary append): the fleet view is RAM-ONLY,
  `device_uuid`-keyed (the peer's `NodeId` is display-only — it is NOT
  fleet-unique), verify-on-ingest (`Local`-sovereignty rows only), lost
  on restart by design; pool/model metadata NEVER transits the
  coordinator or the directory. `query_pools` serving/requesting audits
  are COALESCED per (peer, boot) — the kernel-initiated puller rides
  all-`None` actors BY DESIGN (the `mesh.snapshot_*` precedent; tag-96's
  real-actors rule is unchanged for session-initiated ops); denials
  audit per-event. Its envelope wraps `PoolManage` (the local pool-read
  gate's grant) at the SHORT per-op TTL (`FLEET_VIEW_ENVELOPE_TTL_SECS`);
  `PoolObserve` is the recorded org-tier split.
  Mesh configuration is the `[mesh]` table in `<state_dir>/config.toml` and,
  under it, the join's settings file (file-only launch defaults; the presence of
  either = mesh on; a mesh-less build refuses either loudly);
  `verifier_policy` absent = `Production` (the explicit dev opt-in is
  `"allow-dev-software"`, WARN-logged; the startup line names the resolved
  policy). The transport secret is file-custodied
  (`<state_dir>/mesh/transport.key`, never logged) with owner-only custody
  ENFORCED at startup on both platforms (byzantion/7.3, `future/0036`
  discharged): unix `0600` + refuse-group/world + refuse a file whose owner
  is not the process's effective user (a root-owned file included; owed
  t9/103); on macOS also refuse a file carrying any extended allow entry,
  its own or inherited (deny entries pass; owed t9/110), the state directory
  judged the same way ↔ Windows owner-only DACL +
  refuse any grant beyond owner/SYSTEM/Administrators (the Win32-OpenSSH
  posture; the check cannot exclude SYSTEM/Administrators — a file ACL is no
  boundary against the OS TCB; same `InsecurePermissions` refusal as unix's
  mode check, the error naming the offending principal), and refuse a file
  owned by anyone but the daemon's account, SYSTEM or Administrators (owed
  t9/111). Creation is custody-at-birth on both:
  0600 at `open(2)` / `proxenos_ipc::create_owner_only_file` (a share-nothing
  handle whose protected owner-only DACL — owner + SYSTEM — is set before
  anyone else can open the file). The Win32 ACL helper lives in
  `proxenos-ipc` (`file_acl.rs`, beside the M12.5b pipe SDDL code);
  proxenos-mesh stays `unsafe`-free. DPAPI-wrapping the file is DECLINED
  (phase-7 ledger 2 — parity beats asymmetric strength); the at-rest-wrap
  tier is `future/0032` VBS/VSM. Production ALPNs are
  namespaced `proxenos/<service>/<version>` and the registry is
  APPEND-ONLY: `proxenos/presence/1` (bound, M1.3); `proxenos/coord/1`
  (bound — the coordination service: served by `proxenos-agora` AND, as of
  byzantion/5.4, by the daemon supervisor IFF `serve_coordinator`
  (fail-closed; ADR 0020); spoken client-side by every seat);
  `proxenos/a2a/1` (**UNBOUND** — bound byzantion/3.2 to the fleet operations until stoa, owed
  release-readiness t13/104, moved them to `proxenos/stoa/1`; this build has no constant for it
  and does not offer it. That binding was a mis-implementation of the string's reserved purpose,
  corrected while only the company's own seats spoke it (rr-fleet-plan2-2): a correction, not a
  precedent, and the registry stays append-only. Reserved for real A2A); `proxenos/inference/1`
  (BOUND, byzantion/4.3 — the envelope-gated fleet inference data plane,
  ADR 0017; offered IFF `serve_inference` is configured, fail-closed;
  chunked-symmetric framed streams with progress heartbeats; the stream
  semantics stay a two-way door behind the ALPN version);
  `proxenos/agent/1` (**RETIRED** — bound gortyn/4.1 to mesh agent forwarding until stoa, owed
  release-readiness t13/104, renamed it `proxenos/ssh-agent/1`; this build has no constant for it
  and does not offer it. Never bound again (rr-stoa-agent1-retired-1));
  `proxenos/ssh/1` (**BOUND**, gortyn/1.1, ADR 0029 — the fleet-SSH stream
  bridge's admission point; offered IFF a `MeshConfig` `ssh_handler` is
  configured — fail-closed on the SERVING direction; since gortyn/2.1 P2-1
  the OUTBOUND dial leg registers `Serving::Nothing` with no handler at all,
  the inference `WeDialed` exemption's ssh twin (a dialer-only seat serves
  nothing on the connection, and its entry is still covered by the
  kind-agnostic membership and ceiling sweeps). The open frame is at most
  4 KiB; a larger one ends its stream without a decision. Pinned by
  `an_open_frame_at_the_limit_is_served_and_the_bytes_behind_it_are_spliced` and
  `an_open_frame_over_the_limit_ends_only_its_own_stream`. An admitted stream SPLICES
  (gortyn/2.1 P2-3; the gortyn/1.1 park is gone and the Chunk-D teardown
  instrument now measures a real spliced session): the acceptance carries
  the seat's sshd host public keys (`SshAccepted.host_keys`, field 1
  appended from empty — an EMPTY set from an old-binary target makes the
  dialer refuse pre-splice, version-skew fail-closed) and a seat-local
  destination the daemon dispatches FROM `target_service` (one arm today:
  `"ssh"` → loopback `127.0.0.1:{ssh_target_port}`, default 22 — the ADR
  0031 devcontainer hook is a new arm there, never a mesh change); the
  serving loop then goes raw, copies both directions with half-close
  propagation, and hands byte/duration/path telemetry to
  `SshHandler::stream_closed` EXACTLY once per stream through a drop guard,
  so teardown and task abort report like a normal EOF (the sweep's kill must
  not lose the flow record; the discriminating test aborts a live splice and
  still receives the record).
  On Windows an admitted stream reaches only the process of the running
  `sshd` service (`future/0284`): the owner of every listener that could take
  the connection is checked before the counted use is spent, and the owner of
  the connection itself before any byte is copied. If the first check fails,
  the stream is refused; if the second fails, the connection is dropped unused.
  An unreadable answer counts as a failure. This holds at every grant posture.
  On macOS and Linux nothing is checked.
  THREE guards keep its `sweep` clause from applying ssh admission policy to
  every connection kind, and **only one of them is checkable** — a
  distinction the staged text got backwards and the splices corrected. The
  clause IS scoped to `ConnKind::Ssh`, but that scoping is not what protects
  the other kinds: the clause only fires on a connection whose
  `admitted_services` is non-empty, and that list is empty on every non-ssh
  connection, so splicing the `ConnKind::Ssh` conjunct out **alone
  SURVIVES**. What actually protects presence, stoa, coord and inference is
  that their lists STAY empty — now an enforced guard at the ONE write site
  rather than a property of a careful sender: `Event::SshAdmitted`'s arm
  refuses to record an admitted service on a non-`Ssh` connection. Splicing
  THAT guard is what kills the discriminating test, which aims an
  `SshAdmitted` at a live COORD connection. The THIRD conjunct (gortyn/2.1
  P2-1) is direction: the clause applies to `Direction::TheyDialed` entries
  only — TARGET-SIDE BY STATEMENT, because the `ssh-admission` grant it
  re-checks names the SERVING seat as its subject, and judging a dialer's
  own outbound entry by the dialer's plane would tear down a healthy dial
  leg on any seat that both serves and dials. Unlike the kind conjunct this
  one IS directly discriminable: its test injects the state the record-site
  guard forbids (a `WeDialed` ssh entry with a recorded admission — the
  guard gained the direction half at the same one-write-site) and asserts
  the grant sweep spares it while membership revocation still kills it. All
  three guards are kept; of the first two only the write-site one is
  load-bearing, and a future reader must not "simplify" away the ones doing
  the work. Note also the predicate split: retention asks
  `covered` (ledger and staleness skipped by design), admission asks `verify`
  (a new operation — budget spent, staleness enforced). The Rust seam
  (`SshHandler`) is NOT frozen by the ALPN registration — only the string
  is); `proxenos/stoa/1` (**BOUND**, release-readiness t13/104 — the fleet operations: one seat's
  envelope-gated audit and pool reads of another, moved from `proxenos/a2a/1` with their frames,
  envelope and gates unchanged; offered IFF a handler is configured, fail-closed; the stream
  semantics stay a two-way door behind the ALPN version); `proxenos/ssh-agent/1` (**BOUND**,
  release-readiness t13/104, ADR 0029 — the ssh-agent-forwarding tenant, renamed from
  `proxenos/agent/1` (bound gortyn/4.1–4.2) with its frames byte-identical; offered IFF a
  `MeshConfig` `ssh_agent_handler` is configured, the `ssh/1` fail-closed rule verbatim, and set
  only when `serve_ssh_agent` is configured AND the seat has a resolvable upstream: a Unix
  socket, or on Windows the OpenSSH agent's pipe (every platform since gortyn/8.2; the HCS
  SANDBOX tier's typed refusals stand, §Sandboxing). FRAMED prost, never 0-RTT; it publishes NO
  directory service string (unlike `presence`, `stoa`, `inference` and `coord`), because a seat
  that holds keys must not advertise that it does. The mesh crate carries the wire and stays
  GRANT-BLIND: every authorization question belongs to the injected handler);
  `proxenos/keryx/1` (**BOUND**, `future/0102` — seats hand each other the member list and
  the grant set; offered IFF a `MeshConfig` `keryx_handler` is configured and the seat has a
  capability key, fail-closed. It publishes no directory service string: whom a seat asks
  follows from its own member list, never from a word in the directory. The mesh crate
  carries the wire and stays GRANT-BLIND).
  The directory service-string registry gained `a2a` beside `presence` (byzantion/3.2 —
  self-published IFF the seat serves a2a; advisory only); `inference`
  joined at byzantion/4.2 (self-published IFF the seat serves fleet
  inference; advisory only — NO model IDs or namespace strings ever enter
  the directory, ADR 0018); `coord` joined at byzantion/5.4
  (self-published IFF the seat serves the embedded coordinator; advisory
  AND consumed — derived coordinator polling); `stoa` joined at release-readiness t13/104
  (self-published IFF the seat serves stoa; advisory reachability only, never authorization), and
  `a2a` is UNBOUND since then (this build does not publish it; reserved for real A2A, with
  `proxenos/a2a/1`).
  The observability contract's event registry is APPEND-ONLY;
  byzantion/1.4 appended the periodic advisory `path_report` (one per
  supervised connection per keepalive interval, target `mesh` at DEBUG —
  lifecycle events stay INFO), advisory telemetry only, never a state or
  routing input; the in-process consumer arrived at byzantion/4.2:
  per-peer smoothed RTT feeds the fleet view as the ADVISORY
  `network_distance` input (telemetry semantics unchanged — advisory,
  never a state or authorization input).
  byzantion/2.1 added the coordinator source (`[[mesh.coordinators]]`,
  plural, file-only) beside the file source — every source feeds the ONE
  caller-owned install gate (highest valid epoch wins; the three snapshot
  events carry the append-only
  `source ∈ {file, coordinator, publish, reevaluate, kept, peer}`
  field — `publish` from byzantion/5.4's inbound-publish source — and the
  daemon's audit pump appends the three `mesh.*` kinds off the supervisor's
  `MeshEvent` feed, kernel-initiated).
  `MeshSnapshotRejectedPayload.suppressed` is tag **3**, append-only and
  proto3-default-absent, so a throttled writer's rows stay byte-identical to
  a pre-`0.24.1` writer's; no audit KIND was added, so the CI-checked total
  stays **57**. `mesh.snapshot_rejected` EMISSION is bounded at the gate,
  per source, and for `peer` (`future/0102`) per handing member — a fingerprint memo of the last emitted
  `(candidate bytes, reason)` plus a budget that refills on the supervisor
  tick, with the rolled-up `suppressed` count riding the next emitted row so
  the chain never under-reports silently. The one exception is a refused
  same-bytes ceiling re-evaluate's row (`source=reevaluate`, release-readiness
  T8 D2(b)): no remote source drives it, so it bypasses the budget, and the
  gate's per-epoch latch bounds it to one row per installed epoch. Three of the sources are
  remote-driven and unbounded (coordinator `Notify` re-polls, inbound
  `Publish` per stream, a member's lists on `proxenos/keryx/1`) and the audit chain has NO retention, prune, or
  vacuum path, so an unbounded refusal row is a permanent disk fill plus a
  growing `verify_chain` cost; the `tracing::warn` at each refusal stays
  unconditional. The bound lives on the SHARED gate rather than per caller
  so one mechanism covers every mesh source. It does NOT reach the gortyn
  grant plane: `install_grant_set` is a different crate's gate sharing no
  code with this one, deliberately (a mesh-off daemon has no supervisor,
  and `proxenos-mesh` shares machinery with `proxenos-agora`, which must
  never write a seat's chain). `GrantSetSource::Peer` (`future/0102`) has a
  budget of its own there: three rows in ten minutes for each member. When
  `GrantSetSource::{Coordinator, Publish}` are wired, the same is an
  OBLIGATION to build at that gate (`future/0077`), never a property
  inherited — latent for them today only because nothing offers a set from
  them. Derived
  dialing from membership ∩
  directory (the static list is the manual override; since byzantion/5.4 a
  serving seat's OWN directory feeds it too, and coordinator fetch targets
  derive the same way — membership ∩ directory-`coord`, static
  `[[mesh.coordinators]]` demoted to bootstrap + manual override); mDNS
  LAN discovery defaults to the PLATFORM default when mesh is on — ON
  everywhere EXCEPT macOS, where a private 5353 socket collides with the
  always-running system `mDNSResponder` and breaks all Bonjour (fix/macos-mdns;
  `LAN_DISCOVERY_DEFAULT`); `lan_discovery = false` disables it anywhere and
  `lan_discovery = true` opts back in on macOS — a stated local-segment
  broadcast concession, admission-gated; the announcement carries direct
  addresses and no relay; a mesh with a relay never depends on
  it (peers are found via the relay + coordinator); a mesh with NO relay finds
  a peer only by it or by the `direct_hints` on that peer's `[[mesh.peers]]`
  entry, which hold only until that peer restarts (proxd binds no fixed port),
  so a Mac there with no current hints is not found until it sets
  `lan_discovery = true`; on macOS that Mac also needs proxd's Local Network
  permission, without which it reaches no peer on the LAN, and macOS asks for
  it (a refusal is switched back on in System Settings → Privacy &
  Security → Local Network). The service name `proxenosv1` is
  append-only like the ALPN registry. The macOS-native delegated responder
  (`DNSServiceRegister`/`Browse`, coexists with `mDNSResponder`) is
  `future/0054`.
- **A member with no capability key coordinates and does nothing else.** A member whose
  certificate in the installed snapshot carries an empty capability slot is a *keyless
  member*. A seat (a) refuses every connection a keyless member dials to it, on every
  protocol it offers, `proxenos/coord/1` included; (b) dials a keyless member for
  `proxenos/coord/1` only; (c) closes, on the sweep that closes a removed member's
  connections, every supervised connection whose peer has become keyless; and (d) denies
  an operation when its enforcing seat or the peer the operation names is keyless. A seat
  that is itself a keyless member dials for (b)'s protocol only and, on the same sweep,
  closes every supervised connection it dialled. A connection it serves under a grant
  loses that cover by (d) and closes on the same sweep, except an SSH connection under the
  `audit` posture; the seat's log says `keyless(local)` and the peer reads `revoked`.
  Outbound stoa connections are included in (c)'s supervision; outgoing coordinator
  clients remain outside it. The transport admission hook decides (a), (b) and the keyless
  seat's own dials, on the endpoint id, the negotiated protocol, the dialling side and the
  seat's own installed slot. A handshake alone licenses neither a serving task nor a later
  request. An ordinary seat's accepted connection cannot start a serving task until
  registration returns the current predicate's positive answer; ordinary serving APIs
  cannot bypass that handoff. On a seat, every fresh request it serves, and every
  independent protocol action on a connection it serves, requires a current carrier
  admission ordered against installed-set publication; keyless or absent carriers receive
  no new admission, irrespective of SSH enforcement posture. Work admitted before
  publication may still finish or have effects; closing the connection does not roll them
  back. Agora's explicit policy retains its existing admission. An ordinary seat dial
  yields no usable connection before current registration's positive result, through a
  handoff ordinary callers cannot bypass; a missing reply gives no permission. Outgoing
  coordinator clients use the explicit coordination-only route. Every mesh endpoint
  carries the rule unless its bind names an exemption, and every membership view states
  its answer to the rule's question: there is no default answer. A stream a coordinator
  opens on a connection the seat dialled (Notify) is not a connection to the seat and is
  unaffected. Keylessness is read from the installed snapshot, never from a request, a
  directory entry or the peer; it marks no role and identifies no coordinator. A keyed
  daemon keeps both its seat and coordinator roles. The rule is the seat's:
  `proxenos-agora`'s coordinator endpoints state their exemption and keep their existing
  membership, slot and entitlement conditions, with no new keylessness restriction.
- **Seats hand each other the member list and the grant set** over `proxenos/keryx/1`
  (`future/0102`). It is distribution only: only the phone signs, and what arrives goes
  through the same install gate as a file, strictly newer or not at all. No coordinator
  carries a grant set.
  *Proof first.* Each side shows a capability envelope that wraps the grant `keryx` and
  whose issuer is the machine at the other end of this connection. Neither says what it
  has before it has judged the other's proof. A proof is dated 24 hours back and 24 hours
  ahead, so that a seat whose clock is wrong by less than a day still hears of a
  revocation. It counts for the key that made it: each later send asks the installed list
  again, on dialed connections too.
  *Then the list, then the set.* The seat with the lower number asks, and the other one
  gives. A seat gives no set while its own gate has refused a newer list that the root
  signed, nor, when the set came from its own file, before the list file has been polled
  once after it. It gives only the set that it has said in this exchange, and only while
  the list is the one it has said; a set that came in between waits for the next
  exchange. A seat takes no set from one that says it has a newer list, unless its own
  gate has refused that list, or a higher one, signed by the root. It takes only the set
  that was said. A seat remembers that it refused a list until it restarts, longer only
  for a list in its own files; it learns it again when a seat offers that list again,
  which can take an hour. A set that the root signed for one seat only is not given.
  *Equal numbers.* The same payload is no event. Another payload at the same number is a
  conflict: each seat keeps its own, and only a higher number ends it.
  *The setting.* `[mesh] serve_signed_state`, absent = on. With `false` a seat gives
  neither file; it still takes both and still says what it has. A seat that serves as a
  coordinator still gives the list to those that ask the coordinator.
  *Records.* The receiving seat's install and refusal rows carry `source=peer` and name
  the giving seat; the refusal rows are bounded per giving seat. The giving seat writes a
  `mesh.stoa_served` row, `op = serve_grant_set`, before the first byte: it shows that a
  set was offered, not that it arrived. There is one per member and set while the seat
  runs, and a restart can write it again. If the row cannot be written, the set is given
  all the same, with a WARN: a seat that cannot write its log must not keep a revoked
  grant alive on the others.
  *Limits.* Accepted exchanges: one at a time per member (the next waits up to 60 s for
  its place) and 16 in all, 60 s each once begun, the first frame within 5 s. A dialed
  exchange also has 60 s. Frames of 4 KiB, 8 MiB only for a file this seat asked for;
  one file taken at a time, and four given, at most one of them to the same member. An
  exchange waits up to 15 s in all for the place to take a file, first come, first
  served. A member that holds that place for more than 5 s and brings nothing of use, or
  that brings a bad file, is left alone for 30 s, then for twice as long each time, up
  to 10 minutes, until it brings a good one; a quick answer of no use costs it 30 s each
  time. The same file goes to a member again only after a pause that grows in the same
  way. No word of a member makes this seat ask it again sooner than after 30 s; when this
  seat's own place for taking stayed taken, it asks again after 5 s.
  *What it does not do.* A seat that is off, or that no seat with the newer files can
  reach, keeps what it has. A seat on a build without this protocol, or without a
  capability key, takes nothing by it. A taken-over seat can say anything about itself
  and can hold a file back; it cannot forge one or bring an older one back. Every member
  with a capability key can read the whole set.
  Pinned by `neither_side_says_its_state_before_both_proofs_are_judged`,
  `a_proof_is_the_peers_own_and_for_this_protocol`,
  `a_keryx_proof_is_dated_a_day_back_and_a_day_ahead`,
  `a_peer_that_left_or_has_another_key_gets_no_file_and_no_state`,
  `the_newer_set_goes_over_after_the_newer_list`,
  `a_newer_set_is_in_force_and_saved_on_the_other_seat`,
  `a_set_is_not_taken_without_its_list`,
  `a_set_is_given_only_when_nothing_is_missing_here`,
  `a_set_that_came_in_the_middle_of_an_exchange_is_not_given`,
  `a_set_that_is_not_the_one_said_is_not_installed`,
  `a_conflict_of_sets_does_not_stop_the_newer_list`,
  `a_scoped_set_and_a_seat_that_does_not_give`,
  `a_given_set_has_one_row_for_each_member`, `each_member_has_its_own_refusal_rows`,
  `each_member_has_its_own_rows_for_refused_sets`,
  `the_place_for_taking_has_a_queue`,
  `the_same_file_goes_to_a_member_again_only_after_a_pause`,
  `a_seventeenth_exchange_is_closed_as_busy`,
  `a_member_s_second_exchange_waits_for_its_first` and
  `only_the_frame_after_an_own_want_may_be_long`.
- **The ssh host-key pin store is daemon-owned, known_hosts-formatted, and
  fail-closed (gortyn/2.2 P2-11, PRD decision 4).** `<state_dir>/ssh/host-pins`
  holds one entry per TARGET `device_uuid` (the cert-bound identity, stable
  across transport-key rotation): `<uuid>.mesh <type> <base64>` lines plus a
  `# pinned <uuid>.mesh <rfc3339>` comment — OpenSSH known_hosts format, a
  recorded deviation from the phase plan's `host-pins.toml` (one whitespace
  parser, no serde in the kernel, and the operator's re-pin remedy is stock
  `ssh-keygen -R <uuid>.mesh -f <path>`). The material is the target's sshd
  PUBLIC host keys as served in `SshAccepted.host_keys` under channel auth —
  never private, never inspected beyond string equality. Served material is
  refused PRE-LOCK and pre-write unless every non-empty line is exactly
  `"<type> <base64>"` (two whitespace-separated tokens), the set holds at
  most `MAX_SERVED_KEYS = 16` lines (sshd serves one key per `HostKey`
  type), and each line is at most `MAX_SERVED_KEY_BYTES` — 16 KiB, against
  a ~2.8 KiB worst-case 16384-bit RSA key. The refusal is `internal`
  naming only the 1-based position (and, for the size bound, the length):
  never the peer's bytes. The ceilings are load-bearing because the served
  set's only OTHER bound is the mesh decision frame's 4 MiB cap — an
  admitted target could otherwise persist megabytes of well-formed lines
  under its own uuid into the file that EVERY later dial and tag-103 read
  re-parses, whole, under the store's process-wide mutex. The node.rs table,
  AT THE HOST DOOR (`pin_or_verify`): no entry → the served set is pinned and
  the dial proceeds; entry EQUALS
  the served set (exact set equality of canonicalized `"<type> <base64>"`
  lines, order- and duplicate-insensitive) → proceed; entry DIFFERS (any
  rotation, addition or removal — never a per-type merge, never silent
  growth) → the door refuses PRE-SPLICE naming the seat, the pinned-at
  time, the file and the remedy; entry removed → the next HOST dial re-pins.
  *Scoped (gortyn/phase-5, 2026-09-28):* the egress `.mesh` branch never
  writes a pin. It refuses an absent pin at its local pre-check
  (`mesh_seat_unpinned`, before `allowed`, with no mesh contact) and verifies
  with `verify_only` after the dial; a pin removed after that pre-check or a
  mismatch is a step-8 `403` (`mesh_host_key_unverified`), a verification
  fault a step-8 `502` (`mesh_dial_failed`; `future/0214`), and a local read
  fault is the existing `internal`. Both doors share the store's format, its
  canonical key-set comparison and its served-key bounds (gortyn/5.2 P5-3a;
  `verify_only_answers_every_row_and_never_writes`).
  Every call re-reads the file under one process-wide mutex, so a manual
  removal is honoured without a restart; writes are atomic (exclusive
  `.tmp` + rename), the directory 0700 and the file 0600 on Unix (owner-only
  DACL on Windows). A file that cannot be read or parsed (a non-comment
  line that is not `<uuid>.mesh <type> <base64>`) is a fault the door maps
  to `internal` — NEVER "no pin". The store rides `Kernel::ssh_pins`, a
  `OnceLock` set on EVERY daemon (mesh or not — the `fleet_view` idiom, not
  a 16th constructor argument); unset only in kernel-level tests, where
  BOTH ssh doors answer `unavailable` — an unset seam refuses, it never
  dials unpinned. Pinned by the `ssh::pin_tests` table (first-connect pins,
  order/duplicate-insensitive verify, rotated/added/removed mismatch naming
  `pinned_at`, removal re-pins and drops the orphan comment, manual removal
  without restart, empty served set refused, malformed line fails closed
  naming the line, owner-only modes), by
  `a_malformed_served_key_is_refused_before_it_can_poison_the_store` (both
  malformed shapes at the same index, each naming position 2),
  `the_served_key_count_ceiling_is_exactly_sixteen`,
  `the_served_key_size_ceiling_is_exactly_sixteen_kib`,
  `ssh_dial_refuses_malformed_peer_keys_without_poisoning_the_store` (the
  wire door refuses pre-switch, no bytes cross, RPC mode survives), and
  the daemon e2e that reads tag 103 on a fresh mesh-less daemon (proves
  the production `set`).
- **The fleet-SSH dial door (IPC tag 102) refuses ENTIRELY pre-switch and
  relays the target's refusal only from the registered vocabulary
  (gortyn/2.2 P2-7/P2-9).** The tag-91 contract verbatim: every rung answers
  an Error frame in RPC mode and leaves the connection dispatching; the
  empty OK IS the switch to `SshClientFrame`/`SshServerFrame`. The ladder
  ORDER is normative: `target_device_uuid` not a uuid → `bad_request`;
  `target_service` outside `TARGET_SERVICES` (one home for the vocabulary,
  `""` ⇒ `"ssh"`) → `bad_request`; the target is this seat's own device →
  `bad_request` (gortyn/5.3 P5-15, the same `is_own_seat` as the branch's row
  6c; a seat that cannot name itself skips the rung and the dial decides —
  before it, iroh's refusal to connect to its own endpoint surfaced as a
  misleading `unavailable`); `Kernel::ssh_dialer` unset (mesh off, or
  the opt-out build) → `unavailable`; `Kernel::ssh_pins` unset →
  `unavailable`; the client-supplied `SshDial` capability
  (`check_supplied_capability`, target-covering, `"ssh_dial"`) → its own
  codes; then the seam's documented map — `UnknownPeer` → `not_found`,
  `Unavailable` → `unavailable`, `Refused` → `permission_denied`,
  `Protocol` → `internal`; then the pin check (mismatch →
  `permission_denied` naming the seat, the pinned-at time, the file and the
  `ssh-keygen -R` remedy — `failed_precondition` does not exist: the eight
  wire codes are append-only and this is a trust refusal, not a transient;
  the dialed stream is dropped pre-splice, landing the zero-byte
  `clean = false` flow row by design); then, only when a revocation moved the
  capability engine's generation or the pass's expiry passed since the
  capability rung, the same capability re-checked → its own codes, the dialed
  stream dropped pre-splice (owed/release-readiness/t13/14; the door subscribes
  to the generation before the capability rung, and a first-seen host key the
  pin rung wrote stays pinned). A `Refused` reason reaches the
  operator BYTE-EXACT iff it is a registered `DenyReason` string
  (`GRANT_DENIAL_REASONS`) that a target can honestly author — gortyn/1.1's
  twelve, `target_service_unverified` and `no_capability_key`. After
  `target_service_unverified` alone the door adds this seat's own sentence for
  it, never the target's words. The four
  local-only approval outcomes (`LOCAL_ONLY_REASONS`,
  gortyn/phase-6) are refused like any peer-authored string: an
  `ssh-admission` verdict never asks a human, so a target answering
  `approval_declined` is lying or skewed. Any such string is
  replaced by the project-authored `unregistered_refusal_reason` — the
  tag-98 `gate_reason` rule, so future/0096's legibility is discharged for
  the whole vocabulary without ever printing untrusted bytes. Post-switch:
  chunks ≤ 64 KiB both ways, enforced asymmetrically BY VOCABULARY — an
  oversize inbound chunk ends the relay `closed{error}`, while an oversize
  `output_chunk` ends it CLIENT-side with no frame at all (`SshClientFrame`
  has no close arm) and the client exits 255, which ssh reports as "proxy
  command exited with status 255"; `SshClosed.reason` ∈ {`eof`, `error`,
  `shutdown`, `capability_revoked`, `capability_expired`} is
  append-only and `closed` is always the final frame; the last two since
  owed/release-readiness/t13/14: the relay re-runs the door's capability check
  whenever a revocation moves the engine's generation and once the pass's
  expiry passes (wall-clock slices of at most 1 s); a `revoked` refusal closes
  `capability_revoked`, an `expired` one `capability_expired`, any other
  refusal `error`; the byte counts are
  the door's own tallies; a vanished client gets no frame and the door
  FINs the mesh stream. A client that does not read gets none either when its OK still
  waits, as at tag 91, or when `closed` cannot be sent within 10 s. The door resets
  the mesh stream instead when a refusal ends the relay, or when an admitted stream is
  dropped before the relay starts, also for a client that has vanished. The relay runs
  INLINE on the connection task (the
  attach-relay precedent) so the dialed stream's flow-audit guard drops
  before the daemon's connection drain reaches the flow-audit pump; the
  session closes with reason `ssh_closed`. NO new audit kind: the trail is
  `capability.issued` (the mint) + `capability.checked` (the door) +
  `ssh.stream_closed` (the guard) — the 58 total stands. Seq-2 grants are
  UNCOUNTED on this door (`GrantLedger` untouched, no per-dial budget): the
  named deferred pair is counted ssh budgets + the tag-99 spent-count read.
  Pinned by `ssh_dial_refusals_come_before_any_mode_switch` (every rung's
  code AND message — the self rung's included, with a non-covering
  capability — then a `Ping` still answers), `two_door_self_target`, the unset-seam tests, the
  relay/counts/EOF/shutdown/oversize tests,
  `a_live_ssh_relay_is_cut_when_its_dial_capability_is_revoked_from_another_session`,
  `a_revoke_during_the_dial_refuses_before_the_switch`,
  `a_revoke_elsewhere_leaves_a_live_ssh_relay_up`,
  `a_live_ssh_relay_is_cut_when_its_dial_capability_expires`,
  `revoking_the_parent_of_the_dial_capability_cuts_a_live_ssh_relay`,
  `closing_the_session_that_holds_the_parent_cuts_a_live_ssh_relay`, the pin-semantics wire test,
  `ssh_dial_error_wire_codes_are_the_pinned_table`,
  `refused_reason_relay_is_registry_gated`, and the mesh-less daemon e2e
  (tag 103 answers EMPTY, tag 102 answers `unavailable`).
  **The ladder runs from two doors (gortyn/phase-5).** Tag 102 and the egress
  `.mesh` branch share one dialer, one capability class (`SshDial`, tag 27)
  and one pin store, with ONE trust-policy divergence: the branch refuses an
  unpinned seat before any mesh contact and never pins, where this door dials
  and pins on first connect (above). Two further differences are by design,
  each pinned, and are not trust divergences. The branch alone carries the
  per-sandbox and the per-target cap (`MESH_STREAM_LIMIT`,
  `MESH_TARGET_STREAM_LIMIT`, §Sandboxing's bounds bullet). And the
  precedence differs: the branch checks its capabilities first (row 6 the
  `NetworkPolicy`, row 6a the `SshDial`) and then its local rungs (seam,
  self, pin, cap), where this door checks self and the seam before the
  capability. So where two faults coincide, each door answers its own
  first — self or no seam plus a non-covering capability is `bad_request` /
  `unavailable` here and `policy_disagrees_with_capability` at the branch.
  Neither door dials itself. The whole table is pinned against both doors
  over ONE rig — one fake dialer, one pin store, one grant plane
  (`mesh_branch.rs`'s nine `two_door_*` tests: the divergence, self, seam
  unset, dial errors, mismatch, pin-store fault, the branch-only cap, the
  capability each door checks, and each door's precedence) — and the
  branch's own order by `row_6a_refuses_a_seat_with_no_registered_ssh_dial`
  and `the_local_rungs_refuse_before_allowed_and_never_dial`.
- **The base coordinator is distribution + naming — never enforcement, never
  a signer (byzantion/2.1, `proxenos-agora`).** Agora joins each mesh as an
  ORDINARY member (its own transport key + phone-signed cert; no root key, no
  other device's key) and serves the authority-keyed latest `SignedSnapshot`
  over `proxenos/coord/1`. It verifies on ingest against its pinned anchor
  and applies the caller-owned install-iff-greater, with the seat's one
  same-epoch exception, the same-bytes ceiling re-evaluate (release-readiness
  T8 D2(b)): once this box's clock admits a ceiling-dropped cert, the sweep tick
  re-verifies the installed bytes (a hosted slot at most once in 60 s, and
  beside the run loop), and pushes the unchanged epoch so coord connections
  re-check membership —
  hygiene, not trust:
  consumers ALWAYS re-verify against their own pinned root under their own
  explicit policy (H9). Any member may publish (the artifact is
  self-authenticating). Push-on-change is a latency optimization, NEVER the
  only path — the poll is the reconcile backstop, and fetch reconciles BOTH
  directions (a server behind a client's claimed epoch pulls from that
  member). **Agora never persists received membership or directory state**:
  RAM-only; boot state is deployment-injected and read-only to the service;
  the event-log destination is deployment-configurable. The freshness
  limitation is stated: a stale restart delays updates within the
  poll/reconciliation bound, and a coordinator that withholds them delays them
  for as long as a seat has no other source; neither can ever forge, roll back,
  or re-admit past consumers' own verification.
- **The coordinator serving half is embedded in proxd as of byzantion/5.4
  (ADR 0020) — under the ZDR guard, structurally.** ONE state, ONE gate:
  the embedded coordinator serves the seat's OWN installed set/bytes (no
  second root, policy, or epoch); inbound `Publish` feeds the seat's
  install gate (`source = "publish"`, append-only) with the immediate
  sweep; served traffic (fetch/directory) is NEVER audited and emits NO
  MeshEvents — a per-fetch entry in the durable chain would itself retain
  the conceded metadata envelope; serving telemetry is tracing-level
  (target `agora`). The crate hosting the serving half (`proxenos-mesh`)
  takes NO `proxenos-store`/`proxenos-audit` edge — CI-pinned (the
  `cargo tree` deny-step; agora likewise). The RELAY half NEVER enters
  proxd (minimal blast radius — the standalone agora binary stays the
  infrastructure persona; coordinator-only mode is its formalized LAN
  shape). Coordinators self-advertise the append-only directory service
  string `coord`; seats derive coordinator fetch targets from membership ∩
  directory (hosted: populated only post-binding-fetch — the 10.6b ordering
  rule in the hardening bullet below; static `[[mesh.coordinators]]` =
  bootstrap + manual override). Where listings differ on a peer's row, a live
  one, which came over the seat's present session with its coordinator, counts
  before one kept from an earlier session, and within each kind the peer's own
  word about itself comes first. Who is followed as a coordinator is another
  question. A member that the seat had a session with is followed until a live
  listing names it and none says that it serves, and for 72 hours after its last
  session even then (the time that a machine sleeps does not count on macOS and
  Linux); a listing that does not name it drops nobody. The seat keeps this in
  memory only: a restart, or the loss of its own key, forgets it. A member that
  the seat never reached is followed as the live listings that name it say, or
  as the kept ones do where none does; one that says it serves is enough. Coord
  serving is membership-admission-gated only —
  deliberately NO capability envelope (it distributes self-authenticating
  artifacts and exercises no authority).
- **The hosted multi-tenant relay is the standalone agora binary's
  entitlement-gated fork (byzantion/10.2, ADR 0028 decision 7).** Absent
  `[relay.entitlement]` the single-mesh `run` is byte-identical to pre-10.2;
  present, `run_hosted` generalises the one phone-signed gate into an **N-slot
  registry keyed by `root_pub_hash = SHA-256(root_pub_sec1)`** — the SAME value a
  verified relay-voucher names (`proxenos_mesh_cert::root_pub_hash`, the 10.1
  voucher↔coordinator-authority join, single-sourced), so a slot's voucher and
  its coordinator fill resolve to ONE slot. **Admission is the SINGULAR
  predicate**: a valid `tier=paid` voucher for root R AND R's endpoint in R's own
  verified snapshot — there is **no exempt path and no universal key** (the
  boot-seeded operator slot is a membership *bootstrap*, still voucher-gated).
  QUIC address discovery is not admission: it is served to any prober with no
  voucher and no membership, and it admits nobody to the relay. Nor is the
  snapshot door, where a relay runs one: within its connection bounds (below), it
  completes a handshake with an endpoint of any id and reads one submission from
  it before any voucher or membership check, and it admits nobody to the relay
  either. A
  `MeshSlot` IS a per-root `AgoraState`, so a slot installs only against ITS OWN
  pinned root — a mesh-A snapshot can never install into slot B (verify-on-ingest
  is the isolation fence; registry routing is a convenience). Two bounded per-slot
  relaxations: the **warming window** (a still-empty slot provisionally admits any
  voucher-valid connection for `warming_secs` so a seat can ride a connection to
  (re)publish its snapshot; the membership sweep evicts squatters on fill
  (`revocation_disconnect`), a still-empty lapsed window drops the provisional
  admits (`warming_expired`); a boot-seeded slot is pre-filled ⇒ never warms) and
  the **entitlement horizon** (a lock-free `AtomicU64` `fetch_max` ratchet **per
  SLOT, not per-connection** — a live iroh connection never re-presents its token;
  the sweep disconnects a slot's connections once `now > horizon +
  sweep_slack_secs`, `entitlement_disconnect`). `get_or_create` is
  **purchase-gated** — only the voucher-verified path (or the boot seed) mints a
  slot, the coordinator only ever fills an existing one.
  Every intake of a slot's install gate (the boot seed, re-evaluation, a member's
  publish and the snapshot door) takes its final decision as ONE step at the slot's
  one entrance, serialized with installs, re-evaluation and slot pruning; pruning
  detaches a slot only under that step's lock, and the epoch floor is read and
  raised inside it. A member's publish commits only into a slot still registered at
  that step, and one that came during the warming window of an empty slot may still
  fill it. For a filled slot the gate asks the cheap questions first: the same bytes are
  "already current"; then, for a list that a member publishes, its size; then the root's
  signature alone; then the epoch; then, for a member's list again, the number of its
  certificates; and only a newer list has its certificates verified. That pass runs off
  the runtime's workers, one at a time for a mesh and on at most half of the cores for
  the box (at least one), and holds its permits until it ends. The boot file's list is
  asked no question first and takes no turn: the run loop verifies it itself, at
  start-up and on SIGHUP. A list that a member publishes holds at most 2,048
  certificates and 1 MiB; a larger one is refused without a pass, unless it is the list
  that the slot holds already. A mesh has one place for a list that waits for its turn,
  within a bound on the bytes that wait on the box. The list keeps that place whether or
  not its publisher still waits; the publisher hears "busy" after 10 s if the pass has
  not begun. Only a list with a higher epoch takes the place over, if there is room for
  its bytes; any other list, but a copy of the one that waits, is refused as busy at
  once. Once a mesh stands in the box's queue, its pass starts after at most one pass of
  each other mesh. An empty slot is filled only if one of those who sent the list is a
  member by it. If the last published list that failed its pass for a fault of its own
  is published again, it is refused with the same reason, without another pass, for at
  most 10 minutes; the snapshot door neither asks nor fills this memory. An offer at the
  snapshot door waits at most 10 s and keeps no place; without a turn it gets the door's
  one refusal. An early check can only refuse or answer "already current"; nothing is
  installed on its word, since the pass checks the root's signature again and the one
  step under the lock asks again what can have changed (the bytes that the slot holds,
  the epoch, the floor, and whether the slot is still registered), and a pass that ends
  after a newer install commits nothing. A hosted
  relay may also run the **snapshot door** (ADR 0028's door amendment): a second
  endpoint, under its own key and a member of no mesh, that admits NOBODY. A paid
  voucher plus a root-signed, strictly newer snapshot that names the
  handshake-proven submitter in the exact verified set committed installs through
  that same step, only into a slot still registered AND FILLED, under the current
  epoch/floor checks. The door never creates or fills a slot and never serves a
  read. It has two answers, "installed" and "already current", each only to a
  submitter the corresponding verified set names; equality is checked over one
  coherent installed state. EVERY refusal is one identical answer, an equal or older
  epoch included. It checks the root's signature alone, then the epoch, before any
  certificate, and charges nothing per root. Before any handshake, the box's door
  endpoint caps live connections per validated source address, and so does its
  coordinator endpoint when its own key sets a share (off by default), keeping
  nothing after they close; the cap is a relay setting of its own, with its
  own off. The relay's own refusal state is counts only; with the opt-in event
  file on, a refusal's event names the endpoint and the slot, never an address, a
  record like a debug line. Transport state and the standing epoch floors are
  separate RAM state, with retention stated in the ADR.
  ONE unified sweep, run on every install, on a heal that installs and on a
  connection marked for closing (this one over its own mesh alone; each via a
  wake `Notify`) AND the periodic tick, with precedence
  **entitlement-expiry > warming > membership > ceiling**; dead slots are pruned
  on the tick (the boot slot never). The deny grammar is parsing-stable — `entitlement:
  missing voucher` / `invalid voucher (<why>)` / `voucher expired` (each an
  `entitlement_deny` event), beside `unauthorized: endpoint not in mesh
  membership` (a `deny`) for a valid voucher whose endpoint is not a member, and
  `unauthorized: mesh at capacity` (a `deny`) for a member that the mesh's
  ceilings refuse. The JSONL event sink (`events.rs`) gains a skip-if-none `slot` attribution so the
  four single-mesh kinds (`allow`/`deny`/`disconnect`/`revocation_disconnect`)
  emit byte-identically and the seven hosted kinds (`entitlement_deny`,
  `entitlement_disconnect`, `slot_created`, `slot_filled`, `warming_expired`,
  `slot_pruned`, `ceiling_disconnect`) carry it — NEVER an audit kind (kinds stay 51). Every event is
  also traced regardless of the sink, at `debug`. The journal subscriber
  (`logging.rs`, `future/0188`) holds three lines no `RUST_LOG` can move: below
  `error` it admits only agora's own targets (`agora`, `proxenos_agora*`); it
  prints no span fields; and it prints only the fields named in its allow-list
  of identity-free names (`JOURNAL_FIELDS`), on every line, at every level, so a
  device or slot id (`peer`, `endpoint_id`, `slot`, `connection_id`, or any
  unlisted name) never reaches it. Two lines there tell of the handshake slots,
  each at most once a minute for each endpoint and with counts only: that every
  slot, or the direct dials' part of them, is held, and that relayed dials were
  left unanswered. The second counts
  attempts since its last line: a dial that sends again counts again, and the
  rest of a short burst can go unwritten. One more line, `mesh_at_capacity`,
  says that a mesh's ceiling refused a member's connection: at most once a
  minute for each mesh, with a count and no name.
  Two more tell of a hosted coordinator's sessions:
  `coord_sessions_at_capacity`, that some were ended because the box was full,
  and that dials were left unanswered because too many closed sessions still
  count. Each comes at most once a minute, with a count and no name. So
  unsetting `events_jsonl` keeps the paying roster off disk at any filter. An
  identifier written into a message's text is not covered; the build-time
  identifying build is release-readiness T8.6's. `membership_is_empty`
  (the warming predicate's input) reports non-empty on a poisoned lock — fail
  closed. Everything is RAM-only; the ZDR guard stays green (no
  `proxenos-store`/`proxenos-audit` edge). Config: `[relay.entitlement]` (an
  Option on `RelaySection`, `deny_unknown_fields`; `warming_secs` default 120,
  `sweep_slack_secs` default 86400) **requires `[coordinator]`** (startup bail —
  slots fill ONLY via coordinator publish; an empty `issuer_pubs` also bails).
  `issuer_pubs` pins WHATEVER issuer the operator trusts (raw 65-byte SEC1 files,
  plural for rotation) — the property that makes a self-hosted multi-tenant relay
  (own issuer, own entitlement service, zero Proxenos involvement) the **sovereign
  twin of the managed tier**; its docstring carries the one footgun — pinning the
  Proxenos issuer key donates your box to every paying Proxenos mesh (pin your
  own). No IPC tag, grant, proto, migration, or new dep in the root workspace
  (the phase closed at 0.22.0 with the wire footprint still zero).
- **The 10.2 hosted-gate hardening (post-review 2026-07-23; the PRD's H1–H4).**
  Four residuals folded into the as-built above, each normative:
  **(H1 — no paid-status enumeration oracle, for a FILLED slot.)** The hosted
  coord router
  (`serve_conn_routed` Phase 1) answers a fetch that resolves a real slot the
  peer is NOT admitted to **byte-identically to the unknown-authority arm**
  (`fetch_unknown_authority()`, loop continued) — never a close — so a
  non-member cannot distinguish "root X has a slot" (= is a customer) from "no
  slot"; slot existence stays an ADR 0012 §2 operator-only concession.
  `CLOSE_REVOKED` is reserved for Phase 2's teardown of an already-bound member
  (epoch advance, the periodic admission recheck, or the pre-dispatch check —
  byzantion/10 audit P12).
  **AS-BUILT residual (byzantion/10 audit P13), normative: the property does
  NOT hold while a slot is WARMING, and cannot be made to.** Warming means
  membership is empty, which is exactly what admits any voucher-holder, so the
  server holds no bit distinguishing a bootstrapping member from a prober —
  there is nothing to branch on. Withholding the warming fetch instead is not
  available: `coordinator.rs` sends `Publish` only inside the `SendMeYours`
  response arm, so a seat that never receives a fetch answer never publishes,
  the slot stays empty, the window lapses, and prune drops it — permanently.
  Routing `Publish` in Phase 1 to compensate would itself create an oracle,
  since Phase 1 refuses every publish identically today. The residual is
  bounded three ways and pinned by
  `foreign_slot_fetch_is_withheld_when_filled_and_leaks_while_warming`: a
  FILLED slot (every working paying mesh) still answers the withheld frame; the
  window is exactly H4's already-accepted one, now
  `warming_secs + PHASE2_ADMISSION_RECHECK` (and at most `PHASE1_BIND_DEADLINE`
  for a prober that never binds); and the bar is possession of
  `root_pub_sec1`, the same bar at which the entitlement service already splits
  404-never-subscribed from 403-lapsed (`future/0046` §11 Q3, open and
  accepted). Design record + the structural closure that would make H1
  unconditional:
  [`future/0058`](../future/0058-coordinator-publish-requires-an-admitted-fetch.md).
  **(H2 — the relay self-admits its OWN colocated coordinator.)** In hosted
  mode the coordinator endpoint dials its own relay voucher-less; the gate
  short-circuits `admit_entitlement` to Allow for EXACTLY the process's own
  coordinator transport `endpoint_id` (threaded from `run_hosted` into
  `with_entitlement`), before the voucher check. NOT an operator exempt-root —
  the id is the relay recognizing ITSELF, never configuration — so ADR 0028
  decision 7's no-exempt-ROOT rule is intact. H2's arm is AS-BUILT a
  gate-level unit test — the flip's precondition, asserted by
  `colocated_coordinator_survives_the_flip` (access.rs) — plus the m105a live
  stand-up (the rig's coordinator self-dials its own gated relay, the fsn1
  config shape); both ran at the pin BEFORE the 2026-08-06 flip, and fsn1's
  coordinator served epoch 17 through its own gated relay after it.
  **(H3 — a (re)created slot's epoch floor survives prune.)** `SlotRegistry`
  keeps a process-lifetime `root_pub_hash → max epoch ever installed` map that
  `prune()` NEVER clears. **AS-BUILT (byzantion/10 audit P1): the floor is a
  REPLAY bar, and the install-iff-greater rule is a separate comparison** —
  `AgoraState::install_floored` refuses `candidate < floor` OR
  `candidate <= installed`, never one `<=` against `max(installed, floor)`. A
  revoked ex-member's retained stale self-including snapshot + a free voucher
  cannot re-seed a pruned-then-recreated slot, because such a snapshot
  necessarily predates the epoch that revoked them; the mesh's OWN current
  epoch, equal to the floor, still refills the slot, which the folded `<=`
  refused — a permanent lockout recoverable only by an agora restart or a phone
  ceremony. Floor 0 (every single-mesh caller) stays behavior-identical to
  plain `install`. **Honest limit: the floor survives
  PRUNE, not process RESTART** — a hosted relay's revocation view is
  best-effort and resets at restart (the ZDR cost); the SEAT's own admission,
  not the relay's, is the security boundary.
  **Second honest limit, recorded with the split (byzantion/10 audit P32): the
  at-floor admit is safe only while the floor TRACKS the mesh's epoch.** `floor`
  is the max epoch THIS RELAY ever installed, not the mesh's signed epoch. If a
  revocation ceremony advances the mesh while its seats are offline — which is
  exactly the idle window `prune` requires — the relay's floor stays at the
  pre-revocation epoch, and the revoked device, which is inside its own retained
  snapshot at that epoch, can obtain a voucher (`/v1/voucher` is
  unauthenticated), be warming-admitted to the recreated slot, and refill it.
  Filling ENDS warming, so seats added at the revoking epoch or later are then
  refused on both planes and cannot publish the newer snapshot to correct it,
  until the floor is cleared. It is a race, not a certainty — an
  honest seat that reconnects first publishes the newer epoch and the stale
  snapshot is refused below it — and the same stale view persists anyway on a
  slot that never pruned. The folded `<=` refused this case, at the price of
  refusing every honest refill as well; both readings are recorded rather than
  one being asserted as costless. **Recovery is SIGHUP**
  (`SlotRegistry::clear_epoch_floors`, wired to the hosted run loop's existing
  SIGHUP arm) — exactly the clearing a restart already performs, without
  dropping every other tenant's connections to recover one. So the floor
  survives PRUNE and is reset by RESTART **or SIGHUP**; triggering either needs
  shell on the relay host, so the lever confers nothing an operator did not
  already have. Design record and the structural closure that would remove the
  residual:
  [`future/0058`](../future/0058-coordinator-publish-requires-an-admitted-fetch.md).
  **(H4 — warming is bounded-concurrency, and that is ALL it is.)** A
  voucher-holder is not a member (`/v1/voucher` is unauthenticated, root keys
  are semi-public), so warming admits are capped at
  `WARMING_MAX_CONCURRENT = 2` per slot, counted as DISTINCT ENDPOINTS
  (`unauthorized: warming window at capacity`, a `deny` event — the
  `unauthorized:` family; the parsing-stable grammar gains no new prefix). The
  cap never applies to members. **AS-BUILT residual (byzantion/10 audit P2),
  normative: the cap protects no one in particular.** It bounds concurrency and
  nothing else — during warming membership is EMPTY by construction, which is
  exactly what admits any voucher-holder, so the relay holds no bit by which it
  could prefer a bootstrapping member over a squatter, and any cap K is filled
  by K free endpoint keys. Counting endpoints rather than connections raises a
  squatter's cost from K connections to K keypairs and keeps an honest member's
  own NAT rebind off its second seat; it is defence in depth, never a guarantee
  for the member. Because an already-seated endpoint always clears the endpoint
  count, a SECOND ceiling carries the connection bound the first one drops:
  `WARMING_MAX_LIVE_CONNS = WARMING_MAX_CONCURRENT * 2` — each seated endpoint
  may hold one active connection plus one replaced-but-not-yet-unregistered one,
  which is exactly the honest NAT rebind the endpoint count exists to admit.
  Both are needed, and the reason is a dependency fact rather than a
  preference: `iroh-relay` does not CLOSE the connection it replaces (it parks
  it on an unbounded `inactive` list and reaps it only cooperatively, via the
  keepalive or the active connection ending), so nothing below us bounds a peer
  that keeps its replaced connections open. A filled slot has ceilings of its
  own, checked and taken under the slot's one lock: 512 connections for the mesh
  and 8 for one endpoint. At either, an endpoint that already has an unmarked
  connection is seated and its oldest is marked, and the sweep, woken at once,
  closes it; at the mesh's ceiling an endpoint with none is refused (`unauthorized: mesh at
  capacity`). Marked connections count toward a hard end, 640 for the mesh and
  16 for one endpoint, past which everyone is refused. They count connections,
  not machines. The single-mesh relay has none: it serves one owner. TWO
  residuals
  stand, both bounded by the window and both only on a MEMBERLESS slot:
  ~`warming_secs` of free relay transit per prune→recreate cycle, and DENIAL OF
  BOOTSTRAP — a squatter at the cap keeps the victim's real seat out of the only
  path by which an empty slot can be filled, and re-takes the seats on its own
  reconnect timing when the window lapses. Both cost possession of
  `root_pub_sec1`, the same actor bar as `future/0046` §11 Q3 (a different
  property class — that one accepts a disclosure, this one a bounded denial);
  neither is eliminated, because eliminating them needs a member signal warming
  does not have.
  **(The hosted-directory ordering rule — byzantion/10.6b, the flip's one
  defect.)** A hosted coordinator's directory is populated only after a
  session's binding fetch — the slot-resolving router refuses directory ops
  until a fetch binds the slot — and derived dialing (membership ∩ directory)
  depends on that directory, so a seat-side publisher MUST publish after its
  first successful fetch, never as the session's first frame (`future/0059`,
  fixed at `74e9c47`; the pre-fix order left a hosted mesh's directory
  permanently empty and took fleet presence dark for ~45 minutes at the flip —
  asserted per router persona by
  `the_real_client_publishes_its_node_addr_to_a_hosted_directory` and
  `the_real_client_still_publishes_to_a_single_mesh_directory`, and the
  byzantion/10.2 lesson stands: the hosted fork widened only the server side;
  seat-side state needs hosted end-to-end coverage too).
- **A BYO self-hosted relay is private by construction — privacy is the
  membership gate, not the voucher (byzantion/10.2, as-built).** There is no
  allow-all path: `MeshAccessControl` admits only endpoints in the phone-signed
  `AuthorizedSet`, an empty set admits nobody, and startup refuses to bind without
  a verifying boot snapshot (stock `iroh-relay` defaults to `AllowAll`; ours never
  has). The voucher gates who PAYS; membership gates who gets IN — so the "wardrive
  and use it free" worry has no surface. The honest limit, stated: a relay's
  EXISTENCE stays discoverable (public DNS/TLS + ADR 0015's liveness-to-any-prober
  concession) — discovery is possible, USE is not. With `[relay.tls]` set, the
  relay also tells any prober that prober's own address by QUIC address discovery,
  and relays nothing for it.
- **The mesh-status read (byzantion/6.1, ADR 0021).** `query_mesh_status`
  (IPC tag 98, `PoolManage`-gated — the tag-97 twin; the `PoolObserve`
  split stays the recorded org-tier trigger) surfaces the seat's OWN
  mesh state out of the supervisor loop via the `Event`-reply idiom:
  per-peer presence (state + `GoneReason` string + last-transition
  timestamp + RTT + last path kind/relay — RAM-only advisory retention,
  observation-based, never authorization inputs, reset at restart), the
  installed epoch + membership, the relay ceiling + `relay_selection` +
  the effective set + bootstrap/staged posture, and the coordinator
  SERVING flag. It never dials, never mints, and adds NO audit kinds.
  **It exposes nothing about served coordinator traffic** — no fetcher
  roster, no fetch counts (the ADR 0020 ZDR posture; the org-era
  durable-evidence trigger recorded there governs any revisit). A
  mesh-off daemon answers `enabled = false`, never an error.
  **Each of the seat's own coordinator targets says whether it holds the
  installed member list** (`has_installed_list`, owed release-readiness/t9/99):
  the coordinator's own answer to the seat's last poll, which the daemon compares
  by epoch, not by contents. Absent means not known: no session, no recent answer, a
  newer list there, a refused fetch, or nothing installed here. Nothing in the
  daemon branches on it.
  **byzantion/10.5a appends per-relay display health**: a four-field tail
  (`gated`/`gate_reason`/`tier`/`tier_expiry`) on every effective row, plus a
  separate `bootstrap` list (field 7) for the epoch-0 config relays the
  ceiling cannot yet describe. Both are proto3 tail-only, so a pre-10.5a
  writer decodes as "no health known" — never as gated. The two lists stay
  distinct messages rather than one flagged message so `effective` keeps its
  signed-provenance invariant by construction: every effective row derives
  from a ceremony artifact, every bootstrap row from operator config.
  **With that append the reply is no longer purely seat-observed.**
  `gate_reason` is the RELAY's own refusal text, or the seat's own error when
  nothing was refused — the second remote-authored
  string on tag 98, structurally identical to `gone_reason`'s peer-authored
  close text and handled the same way. The phase-10 PRD's hardening **H8**
  governs it (NOT ADR 0015's H8, which is presence/keepalive; the
  `proxenos-mesh` crate names the PRD where it means this one). It is UNTRUSTED display
  data, bounded where it ENTERS the seat rather than only where it is drawn:
  every `classify_deny` arm truncates at `GATE_REASON_MAX = 512` bytes on a
  char boundary (pinned by
  `a_relay_authored_reason_is_bounded_at_the_seat`), and the app truncates
  again far harder (`GATE_DETAIL_MAX = 200` bytes, with an ellipsis) and
  classifies the deny into a closed enum with project-authored copy, so the
  raw string reaches the pane as `title=` detail and never as the headline.
  **Three things branch on it, and that is stated rather than denied**: `gated`
  is the seat's classification of the relay's OWN prefix, so a ceiling relay
  does choose its deny class. An `entitlement:` refusal (1) raises the pane's
  banner on missing access, (2) fires the seat's forced voucher refetch — rate-limited
  to one per relay per 10 min — and (3) satisfies one of the clauses of the
  endpoint-rebind trigger, which when the others also hold DROPS every live QUIC
  connection on this seat. The third is the consequential one and is bounded by
  the other clauses. The seat keeps a record of what its live endpoint may have
  presented to a relay since it was bound: the voucher of the bind, each later one
  that went into the relay map, and no voucher once the service has declined the
  mesh or a member list has brought a new managed relay. The record holds only
  what a relay judges, never a voucher, and is not logged. First, the stored
  voucher must be one that a relay could answer differently than something in that
  record: there was none, or its issuer key, tier, root or format version is
  another, or one in the record has expired and the stored one has not, or one in
  the record was issued later than the stored one, or it is valid at least 24 h
  longer than one of them (`REBIND_MIN_GAIN_SECS`). Second, no rebind may be
  running, and `REBIND_MIN_INTERVAL_SECS` must lie between two rebinds, measured
  as a distance: a seat clock set back by more than that stops nothing, and by
  less frees nothing. So a managed relay that refuses every voucher costs one
  rebind a day while the service grants seven-day vouchers from one key, this
  seat's clock leaves them at least a day, and no member list brings a new managed
  relay. Otherwise only the interval bounds it. A finished rebind forgets the
  refusals that the old endpoint met; a failed one keeps the record. Pinned by
  `a_rebind_is_worth_it_only_if_a_relay_could_answer_differently`,
  `a_rebind_is_worth_it_against_any_voucher_that_may_have_been_presented`,
  `a_relay_that_goes_on_refusing_costs_one_rebind_a_day`,
  `a_new_managed_relay_that_refuses_is_worth_a_rebind`,
  `a_rebind_that_fails_forgets_no_voucher_and_can_be_tried_again` and
  `a_seat_clock_that_was_set_back_holds_up_no_fetch_and_no_rebind`.
  The residual is inherent and accepted — a relay in the ceiling is already
  phone-authorized, the banner leads only to project-authored copy,
  and no admission, routing, or authorization input reads
  the string. What IS
  structurally denied is the app promoting a relay into the BILLING class from
  text: `classify_gate` reads the wire `gated` bit ALONE for that, and consults
  the string only to split the two non-billing classes (`unauthorized:` from
  transient), so a relay answering `gated = false` with `entitlement: pay me`
  classifies as transient — pinned by
  `the_deny_class_matrix_separates_billing_from_everything_else`. The honest
  limit: the seat's bound is
  LENGTH only — no charset or control-character filter — and what stops markup
  is the pinned CSP plus the framework's auto-escaping, leaving text-level
  social engineering as the accepted residual. The `tier`/`tier_expiry` half is
  still the seat's OWN state — its cached voucher, decoded WITHOUT verification
  because the seat pins no issuer key, reported only while unexpired
  (byzantion/10 audit P21), display only, never admission.
  **gortyn/2.2 appends field 10 `bound_addrs`**: the transport's bound
  sockets rendered `ip:port` exactly as bound (a wildcard bind reports as
  `0.0.0.0:P` / `[::]:P`; the reader rewrites), advisory and append-only
  like the rest, filled by the daemon's `MeshStatusAdapter` from
  `bound_sockets()` captured once at startup — never by the supervisor loop
  — so a same-host peer discovers this seat's port from the read instead of
  from logs (pinned by `mesh_status_adapter_fills_bound_addrs_at_construction`
  and the two-seat e2e's non-empty assertion).
  **Field 11 `last_host_resume` is appended the same way** (2026-09-26):
  the host's most recent wake from sleep as proxd detected it
  (`resumed_at`, `slept_secs`: wall-clock time the monotonic clock did not
  see), absent until a suspend is seen and forgotten at restart. It is filled
  by the same adapter, read per call from the `host_clock` watch task's
  slot — never by the supervisor loop. Advisory and display-only: it
  explains a burst of peers going `gone` after a laptop seat wakes, and
  nothing branches on it (pinned by
  `mesh_status_adapter_reports_the_last_host_resume`).
- **The NodeAddr directory is advisory — never authorization, never
  identity.** Entries are self-published about-self by members —
  `{endpoint_id, services (ALPN-segment strings; the service-string registry
  is append-only), relay_url, published_at}` — and NEVER carry member IPs
  (`direct_hints` lives only in the operator's `[[mesh.peers]]` config).
  Agora prunes non-members on every epoch advance. A seat compares each listing
  with the entry it would publish now and publishes again when the two differ:
  after a list that changed its first relay, after a refusal, and when the
  coordinator lost the row. An entry that is refused, or never listed as
  published, is tried again after waits that grow to about a minute. Names
  derive from the VERIFIED snapshot (device_uuid→EndpointId is phone-signed in
  the cert) —
  the published map is a view of signed membership, never a coordinator
  assertion. Consumers MUST NOT gate authorization, admission, or identity on
  directory content.
- **The signer owns epoch monotonicity (byzantion/2.3).** Proxenos Root signs
  exactly `last_signed + 1` against its own on-device baseline (epoch +
  member list); a ceremony request carries desired membership plus a fresh
  ceremony id (replay identity, nothing more) — never an epoch, never
  prior-snapshot context — so the authority cannot be replayed into signing a
  rollback, and the operator-approved diff is computed against the phone's
  OWN records. A replayed request artifact is refused mechanically (the
  on-device ledger names the epoch it signed); an unchanged membership under
  a fresh ceremony id is the validity-refresh re-mint, not a replay. On
  baseline loss the app warns loudly and requires manual epoch confirmation;
  it never guesses. Root-pub QR-DISPLAY is the ceremony channel
  authentication (output-only; QR-scanning stays out of the trust-critical
  app).
- **A `device_uuid` is permanently bound to its first enrollment, and is
  the phone-minted canonical UUID (gortyn/1.1, ADR 0030 — as built at the
  epoch-18 transition ceremony, 2026-08-10).** It is simultaneously the
  member name and the seat scope a factor-signed grant names, so reviving a
  retired identifier would be a **silent grant transfer** — every grant
  scoped to it would follow it onto new hardware. The rule is now
  structural, not procedural: the phone allocates the UUID at approval
  (`SecRandomCopyBytes` + RFC 9562 v4 bits, collision-refusing), a removed
  member can never return as `existing`, and retired identifiers persist as
  (uuid, last-petname) tombstones in the phone Baseline — a ceremony
  presenting one refuses BY NAME, making G5's revival detectable on the
  signing device rather than merely forbidden. The name-era identifiers
  (`mac`, `odin`, …) retired wholesale at epoch 18 and are tombstoned;
  audit rows written before the cutover carry them forever (the documented
  seam — nothing renames the past). `AuthorizedSet::from_snapshot` keeps
  the seat half: a second cert bearing an admitted `device_uuid` drops
  entirely, **keep-first with a WARN** (neither its endpoint nor its
  capability key admits — the mix-and-match state the signed snapshot
  exists to prevent), and at v3 a duplicate EndpointId or capability key
  across DISTINCT device_uuids refuses the whole snapshot. The phone's
  request decoder also refuses one member's endpoint as another member's
  capability key; the verifier compares the two only within one certificate.
- **A cert's key slots are validated structurally by the validator, not by
  their eventual consumers (gortyn/1.1).** A non-empty `capability_pubkey`
  MUST be exactly 32 bytes, a canonical Ed25519 encoding, and a point of
  **exactly prime order** (`is_valid_capability_pubkey`) — refused as
  `WeakCapabilityKey` at both mint sites AND independently at `verify_cert`,
  so a root-signed payload that never passed a mint guard still fails; an
  EMPTY slot stays a fielded shape and skips the rule. `endpoint_id` MUST be
  32 bytes at `verify_cert` (`MalformedEndpointId`), no longer deferred to
  `to_id32`. Envelope clause 3 verifies with **`verify_strict`**, never the
  permissive `verify`. Both order clauses are load-bearing and neither
  implies the other: the identity point is torsion-free, and a mixed-order
  key is not low-order. Rationale, the reproduced forgery, and the residual:
  [`mesh-cert-crypto-review.md`](mesh-cert-crypto-review.md) finding 6.
  A weak-keyed cert DROPS at set-build (fail-closed, logged) rather than
  refusing the snapshot — one bad cert is never a fleet-wide
  authorization-DoS lever. This is strictness-only verifier policy: no
  format bump, and no live member is affected (an honest key is `[s]B` and
  therefore always prime-order — proved against the epoch-18 fleet by the
  env-gated `the_live_snapshot_still_installs_under_the_weak_key_rule`).
- **Every mesh-cert payload verifier verifies the RECEIVED payload bytes —
  never a canonicalization (gortyn/1.1).** `verify_cert`,
  `AuthorizedSet::from_snapshot`, `verify_revocation`, `verify_envelope`,
  `verify_voucher`, and `verify_grant_record` / `verify_grant_set` all check
  the signature over `label || payload` exactly as carried; semantics come
  from the permissive prost decode, so an unknown payload field that a
  future signer SIGNED verifies on today's verifier and is semantically
  inert — the forward-compat posture (an appended tag may only be an
  additive fact; a constraint append fails open on old verifiers and
  therefore must be a format-version bump, the fail-closed direction), and
  on the cert plane the mixed-fleet property (the phone signs, seats verify,
  and they update on different cadences). Both refactor shapes that would
  kill this — verify over a re-encode of the decode (which also silently
  ACCEPTS unsigned in-payload appends), and a strict
  received-equals-re-encoded refusal — are pinned off per format by the
  a_resigned_unknown_* acceptance family: the grant test
  (`a_resigned_unknown_payload_field_verifies_with_known_field_semantics`;
  record and set arms, the unknown-field record NESTED in the set so a
  record-only canonicalization cannot hide behind the set's silent record
  drop), the snapshot test
  (`a_resigned_unknown_snapshot_payload_field_installs_with_known_field_semantics`;
  the unknown-field cert must INSTALL — certs drop silently at rebuild — and
  the unknown-field revocation must keep verifying, since a revocation
  failure hard-fails its whole snapshot: a canonicalizing
  `verify_revocation` is a fleet-wide authorization-DoS lever), and the
  cert, envelope, and voucher twins. The BINDING rule is deliberately the
  strict opposite (`decode_binding` refuses `NonCanonicalBinding` —
  `an_appended_unknown_tag_is_refused`): binding bytes are rendered to a
  human before signing, so a non-rendered appended field there is a
  smuggling channel, not evolution — the same reasoning that keeps the v4
  ceremony request's smuggled-key refusal strict. The A3 golden vectors must
  carry an unknown-payload-field ACCEPTANCE fixture so second
  implementations inherit the rule
  (`crates/proxenos-grants/tests/vectors/README.md`).
- The ceremony request schema is **version 5 (gortyn/1.1 Chunk E — the
  v4 device-identity split of ADR 0030 decision 5, verbatim, plus the
  REQUIRED grant block below)**: membership splits STRUCTURALLY into `existing` (a
  canonical device UUID + keys — accepted only against the phone's own
  baseline, tombstones refused by name) and `new` (keys + an optional
  `proposed_petname`, bounded by the frozen scalar rule + 64 UTF-8
  bytes + non-empty-after-trim; NO caller uuid — a smuggled `uuid` key
  REFUSES rather than being decoder-ignored, and the phone allocates
  the identity at approval via `SecRandomCopyBytes` + RFC 9562 v4
  bits, collision-refusing against baseline ∪ tombstones). Both member
  arrays and `relays` are **REQUIRED — may be empty** (absence is a
  stale composer, refused loudly; LAN-only stays the explicit empty
  ceiling; the Mac-side composers keep the `--relay …` XOR `--lan-only`
  discipline; the phone's diff screen stays the second gate).
  `installed_epoch` is REQUIRED — the anti-rollback floor: the phone
  signs at `lastSignedEpoch + 1` and REFUSES, never skips ahead, when
  that is ≤ max(the fleet's installed epoch, the operator's
  reconciliation confirmation) — a restored or rolled-back baseline
  must SURFACE. The composer's integer is binding UPWARD only (the
  session-H revision of ADR 0030 d5: the original both-directions
  claim was circular in the full-restore case — the baseline that
  "already floors" is the thing a restore rolls back); the DOWNWARD
  guarantee is the restore WITNESS: a third keychain item
  (`ceremony-restore-witness`, constant bytes,
  `WhenPasscodeSetThisDeviceOnly` — the one accessibility class never
  included in any backup), re-armed by every baseline save. Records
  present (decoded blob, corrupt blob, or surviving anchor) beside an
  absent witness ⇒ `restoreUnreconciled`: signing refuses until the
  operator confirms the fleet's installed epoch from a trusted seat;
  the confirmation is transient (never persisted, never in the replay
  digest). Fresh root creation writes an epoch-0 baseline before any
  ceremony (its grants plane absent = never signed, the seq-0 reading);
  an existing root with neither blob nor
  anchor is therefore TOTAL LOSS, not fresh provision, and signing
  refuses until the operator independently confirms BOTH signer-owned
  last-signed counters (epoch + grant seq). Those values reconstruct the
  lost phone record; neither comes from the request. On every loss path,
  a request carrying `existing` members refuses — only the all-new
  identity-reset shape signs (no trust-the-composer recovery, decision
  9).
  Proxenos Root accepts v5 ONLY (v1–v4 → `unsupportedVersion`, loudly,
  naming the version — a stale composer refuses by version, and the
  fleet's composers refuse to emit anything older).
  **The v5 grant block** (`grants`) is REQUIRED — never null, never
  absence-as-meaning (a missing key is a stale composer, refused): a
  CLOSED `op` discriminant, `{"op":"none"}` (the plane structurally
  untouched — no set signed, `lastSignedSeq` unmoved, membership signs
  normally) or `{"op":"replace", installed_seq,
  refresh_interval_secs?, records[]}` where `records` is the COMPLETE
  desired standing set (revocation by omission; `[]` legal =
  revoke-everything, gated on an ENGINE-enforced acknowledgment even
  when recovery lost the inventory and its prior count is unknown).
  Decoding IS the validation, one level deeper than v4: every level
  enumerates its present keys and refuses an unknown one BY NAME; the
  signer-owned fields (`seq`, `issued_at`, `issued_at_unix`,
  `scope_device_uuid`) refuse by PRESENCE with their own reasons — the
  phone signs at `lastSignedSeq + 1` from its OWN baseline, stamps its
  own clock, and the one-set-per-fleet scope is structurally
  inexpressible end to end (no scope parameter exists on the grant
  ABI). Every mint rule is mirrored pre-validation (id grammar,
  canonical UUIDs, the closed class vocabulary with
  `privileged-command` refused as codec-less, windows under the
  MIRRORED per-class ceilings, `human_in_loop` REQUIRED never
  defaulted, binding sets sorted strictly ascending BY UTF-8 BYTES and
  refused-not-repaired, wildcard pair rules, the `endpoint_host`
  composition triple, JSON-safe integers, the record ceiling); the
  crate re-enforces authoritatively at mint. The grant-seq floor is
  the epoch floor's twin (`grantSeqBehindFleet`,
  refuse-never-skip-ahead against max(request `installed_seq`, the
  human's reconciliation value)); a record binds a seat this ceremony
  signs as `existing` (tombstoned and leaving seats refuse by name; a
  `new` member is unnameable); the restore-reconciliation gate demands
  BOTH human floors (epoch from the Fleet pane + grant seq from the
  Grants pane) — a same-device restore rolls the grant records back
  with the membership records, and the recording save re-arms the
  witness, so the grant floor reconciles at the first post-restore
  ceremony whatever the op. The v5 replay digest appends the grant
  block after the relays (LP(op); for replace BE64(installed_seq) ‖
  refresh presence(+BE64) ‖ BE64(count) ‖ record entries sorted by
  entry bytes, every field folded with presence bytes and counted-LP
  binding blocks in prost-tag order) — a delta in ANY grant field is a
  DIFFERENT ceremony, and the v5 domain prefix separates all prior
  ledger entries. The baseline's grant record (`grants` +
  `knownUserIDs`, the anchor's `lastSignedGrantSeq` arm, the
  revoked-ids display memory) follows the Codable-OPTIONAL precedent;
  anchor regression on the grant seq is the same LOUD identity event;
  recovery seeds seq continuity from the anchor — or from the
  independently confirmed last-signed seq on bare total loss — with the
  inventory honestly lost under the rebuilt banner. The approval surface is a
  DIFF against the phone's own baseline (REVOKED first and always
  expanded; counts on the approve button; field-level old → new rows
  on CHANGED cards; the three PRD-verbatim duties — the
  dynamic-pointer row, the cadence row, the "any principal, including
  agents" subject line — pinned by the committed render fixture
  `grant-approval-render-v1.json`); ONE `.userPresence` evaluation
  covers certs + snapshot + grant records + set, and the signed
  `grant-set-<seq>.bin` exports beside the snapshot under the same
  drops-together persistence. Relay entries pre-validate on-phone
  through the shim with the mint's own set check (the phase-5 rider as
  amended: each entry a canonical https URL (non-empty host, no trailing
  dot, no userinfo/query/fragment) already in its canonical spelling,
  its host lowercase LDH labels, none starting or ending with a hyphen,
  within DNS's length limits (63 bytes a label, 253 in all), or a
  dotted-quad IPv4 address, names and
  regions in the grant-id grammar; across the set, unique names and
  URLs unique after parse, a duplicate refused by its position); the
  crate re-validates authoritatively at mint through
  the shim, which force-stamps the
  relay roles (the phone check is UX-loud pre-validation, never the
  enforcement). The v4-era digest construction (kept VERBATIM under
  v5, before the appended grant block above) folds — after the
  ceremony id — the REQUIRED `installed_epoch` (8-byte BE; the floor
  is part of what the ledger remembers) and three COUNT-prefixed
  sorted blocks: `existing` (uuid + both keys), `new` (proposed
  petname + both keys — the imported artifact's bytes are the
  ceremony; on-phone petname edits land in the petname map, never
  rewrite the ledger), then the relay entries — all under the
  version-interpolated domain prefix, so no version's digests can
  collide with an earlier version's ledger entries, a delta in ANY of
  epoch/petname/relays/which-array is a DIFFERENT ceremony, and count
  prefixes make the block boundaries unambiguous. Relay diffs render as their
  OWN rows, never member churn (adds/removes/changes keyed by the
  stable name — URL rotation under a name is a change, not
  remove+re-add; an empty requested ceiling shows the explicit
  "LAN-only" banner). The baseline's relay set is Codable-OPTIONAL: a
  pre-phase-5 stored baseline decodes with it `nil` (= never-recorded ⇒
  the first v3 diff shows every relay as an ADDITION), and the recorded
  EMPTY set stays distinguishable from `nil` — and the gortyn/1.1
  petname map + tombstone set follow the same Codable-OPTIONAL
  precedent. So does the key history (owed t9/51): each signing records
  the endpoint and capability key that a member held until that request
  changed either one or left the member out, and the review names the last
  known holder, in each of the two roles, of every new or changed one. It
  warns and refuses nothing, is never signed or exported, and its stored
  names never change. Where the history starts late, the review says that
  earlier keys are not on record whenever a new or changed endpoint or key
  has no known holder. If such a value has a known holder in one role only,
  the review names that one and does not say that an older holder in the
  other role may be missing. The first signing after a lost record adds
  nothing.
  The signer still owns epoch monotonicity against its own baseline
  (`installed_epoch` only FLOORS it); the replay-ledger
  mechanism is unchanged, and the store gains the decision-16 monotonic
  guard: a SECOND keychain item (`ceremony-baseline-anchor`) records
  the high-water epoch + the FULL ledger-key and tombstone-uuid sets
  (full sets, not counts — a substituted ledger re-arms specific
  replays), and a decode that regresses any of the three throws a
  distinct `regressed` error routed LOUD — an identity event, never
  mapped to the loss path, never silently accepted. A full same-device
  restore moves both items together by design; that case belongs to
  the restore witness + reconciliation above (the baseline/anchor/root
  items ride encrypted and iCloud backups UID-wrapped and DO restore
  same-device; the 2026-09-30 hardware drill, `future/0069` (resolved),
  saw the same from an unencrypted Finder backup, and saw Finder's
  "Restore Backup" erase first so the restored SE root could not sign —
  the matrix is `mesh-cert-crypto-review.md` → "Platform custody").
  Recovery of a corrupt-or-absent blob beside a
  surviving anchor SEEDS the rebuild from the anchor
  (`recoveryBaseline`: epoch = max(anchor, confirmation) — the manual
  confirmation honored only upward; ledger keys under sentinel epoch
  0, so replay refusal survives the loss; tombstone uuids with nil
  petnames; no key history, and the review of a new machine says that the
  phone has no member list to compare its keys with) — a bare rebuild
  would regress against the union-advanced
  anchor forever (the session-G brick); membership is not recoverable,
  so recovery ceremonies remain the all-new identity-reset shape.
  **Signed artifacts persist**
  (`future/0044` resolved at byzantion/5.2): every signed epoch's
  root-pub + snapshot land under the app's
  `Documents/SignedArtifacts/epoch-<N>/` (public material only — no
  secrets) with a standing per-epoch export list DECOUPLED from import
  state; no subsequent import — including the monotonic-guard replay —
  may clobber a signed snapshot's export.
  **A signing works from what its review showed.** `sign` reads the
  record, the anchor and the witness once and refuses, before any key
  prompt, when they are not what the review was made from. It uses the
  stored root and never creates one. Its files are written and read back
  outside the export list, then the record is saved, then the files move
  to the list in one step. What a stop of the app, or an error of the
  save, leaves in between is settled from the phone's records, after an
  error at once, else at the next start, import or signing: a recorded
  signing's files are listed, and files that the records show were never
  recorded are removed. Where the records cannot tell, the files wait,
  unlisted, until the next recorded signing; a new signing of the same
  request takes their place. Nothing is signed while files that must be
  listed or removed cannot be. An epoch is refused when the list holds a
  folder of it, or of a later one, that this root signed, that does not
  say which root did, or that cannot be read; an empty folder does not
  count. Nothing is signed while the list itself cannot be read. A list
  that cannot be read, and files that cannot be settled, are told at a
  start and at an import. Another root's folder of the same epoch is kept
  beside the list's folders as `earlier-epoch-<N>-<time>`, not listed.
  The tests are in
  `SigningStateTests.swift`: `aReviewOfOtherRecordsIsNotSigned`,
  `aSigningNeverMakesARoot`,
  `theNextStartHasEveryRecordedFileAndNoOther`,
  `aSaveErrorAfterTheRecordListsTheFiles`,
  `nothingIsSignedWhileEarlierFilesCannotBeRemoved`,
  `nothingIsSignedWhileEarlierFilesCannotBeListed`,
  `anEpochWithThisRootsFilesIsNotSignedAgain`,
  `laterFilesBarAnEarlierEpoch`, `aFolderThatCannotBeReadBarsItsEpoch`,
  `anEmptyFolderBarsNothing`, `nothingIsSignedWhileTheListCannotBeRead`,
  `filesWaitBesideLostRecordsUntilTheNextSigning`,
  `theSameRequestSignedAgainReplacesItsWaitingFiles` and
  `anotherRootsFilesAreSetAside`. Capability-key custody is the
  transport-key idiom: `<state_dir>/mesh/capability.key`, hex-seed, never
  logged, the same owner-only enforcement on both platforms (0600, owned by
  the process's effective user and, on macOS, carrying no extended allow
  entry / owner-only DACL — byzantion/7.3,
  the same functions); the at-rest-wrap tier is `future/0032`.
  The app carries a SECOND composer (byzantion/6.4, ceiling-only over
  the unchanged membership): it emits the same v5 schema — `existing[]`
  verbatim from tag 98 plus the tag-98 `installed_epoch`, `new` always
  present-and-empty, never a petname, and `grants` pinned to
  `{"op":"none"}` (other ops INEXPRESSIBLE by construction: the app
  stays mesh-cert- and grants-free; the spike CLI is the only grant
  composer) — under the same mint-mirror
  validation and the same explicit-LAN-only discipline;
  `spikes/iroh-mesh` remains the reference implementation and composer
  parity is fixture-pinned in the app core's tests. The phone's diff +
  replay ledger remain the gate; the app never signs and holds no key
  custody.
  LLM Root is a third composer, for a renewal, for one added machine or
  for the relay that its build names: it prepares the request from its
  own record (`existing[]` and `relays` as recorded, `grants` pinned to
  `{"op":"none"}`), in memory, and it passes the same decode checks and
  review. It shares no definition and no fixtures with the other two,
  because its request never leaves the phone. `new` is empty, or holds
  one member. For a machine, no request with it exists before the person
  has entered the eight words which that machine shows for its two keys.
  The only other member it can hold is the coordinator of the build's own
  relay: it has no capability key, and its id is built in beside the
  relay's address (`ProxenosRelay.swift`, pinned by
  `assert-bounded-egress.sh`). Only the request for that relay adds to
  `relays`, and it adds only that relay. `existing[]` leaves out only a
  machine that was added on this phone, whose join code was never entered,
  and that the person chose to take out; the review shows it as removed.
  Its `installed_epoch` is the
  epoch this phone last signed: it says nothing about the fleet and its
  floor can never refuse, so on this path only what the phone keeps
  itself surfaces a restored or rolled-back record: the restore witness,
  the anchor and the list of signed files.
- **The seat boundary is ENFORCED at the mesh ingress as of byzantion/3.4**
  (v1.0/8r discharged from paper): the recorded m34 run
  (`results/M3.4.jsonl`) proved envelope-gated cross-node dispatch with
  `Requestor::FleetPeer` attribution on the serving seat's chain under
  `Production` and the durable SE root, refusal arms live. The host listener
  gained nothing (the standing invariant); per-principal authority crosses
  nodes ONLY as a signed envelope.
- **The fleet inference data plane is envelope-gated and sweep-covered
  (byzantion/4.3, ADR 0017).** Every inference stream presents a
  `MeshInference`-wrapped envelope (grant tag 25, model-pattern-attenuable)
  verified under the five-clause contract at stream START (per-op TTL
  `INFERENCE_ENVELOPE_TTL_SECS`); stream LIFE is governed by the sweep —
  inference connections register in the supervisor registry BOTH directions
  (`ConnKind::Inference`) and a revoked peer's in-flight generation dies
  mid-stream. The requester forwards the body VERBATIM (the ONE model
  rewrite happens on the serving seat); the serving seat RE-RUNS the
  ingress header strip and attaches only its OWN backend credential under
  the appended `credential.resolved` consumer `mesh_dispatch`; hosted pools
  are never offered cross-node (fail-closed both sides); fast-reject covers
  saturation/validation ONLY (a cold pool serves through the load under
  heartbeats); refusal reasons and frame tags are append-only from birth;
  before-first-byte failover means before-`InfRespHeader` — after it,
  verbatim, mid-stream death included. The supervisor loop never pumps
  inference bytes. Daemon-initiated mints (`query_pools`, inference) carry
  the nil-UUID `on_behalf_of` sentinel — an interpretation of the FROZEN
  envelope format, never a change to it. The fleet model namespace is
  native `model_variant_id` strings verbatim, union-merged, alias-mediated
  (ADR 0018 — no node qualifiers, no synthetic IDs).
- **One member's inference requests have limits at the serving seat.** The
  header is judged before the body is read: envelope, grant, pool, model and
  saturation. The same checks run once more when the body is there, because
  authority is never cached; a refusal leaves one `mesh.inference_denied` row,
  whichever of the two made it. One member has at most 256 connections that are
  served; more are told `saturated` or closed. Its request bodies together hold
  at most 256 MiB. A body counts once, by its length, until its last copy is out
  of memory; proxd may hold two copies of it. While a frame of a body is on its
  way, the largest size of one counts. A body without room is refused
  `saturated`; it does not wait. The header has 30 s and 256 KiB, each frame of
  the body 60 s and 1 MiB plus 1 KiB. A request takes its place in the backend's
  budget in one step, after its body is read, and keeps it while a cold model
  loads. An answer ends when its requester does not take the next part of it
  within 60 s, and the request's place is free. For its own requests a seat takes
  response frames of at most 2 MiB. Pinned by
  `a_header_is_judged_before_its_body_is_read`,
  `a_grant_withdrawn_while_the_body_comes_is_refused`,
  `one_request_leaves_one_row`,
  `a_member_over_its_bytes_is_told_saturated`,
  `a_member_over_its_connections_is_told_saturated`,
  `a_silent_header_or_body_ends`,
  `one_place_is_taken_once_while_a_model_loads` and
  `a_response_frame_over_two_mib_is_a_broken_answer`.
- **Fleet-aware routing is recorded-live as of byzantion/4.4**
  (`results/M4.4.jsonl`): the brokered flagship served cross-node under
  `Production` + the durable SE root — remote candidates ranked by the
  neutrality-pinned engine, dispatched over `proxenos/inference/1` with
  FleetPeer attribution on the serving chain, the epoch sweep killing a
  revoked peer's generation mid-stream, and the coordinator learning
  nothing. The host listener gained nothing; the egress proxy is untouched;
  `endpoint_url` never crossed a node boundary.
- **Fleet discovery is recorded-live as of byzantion/5.5**
  (`results/M5.5.jsonl`): a relay region was authorized and later
  de-authorized by phone ceremony alone — zero seat config edits, zero
  seat restarts, the ceiling stripping unauthorized hints and the sweep
  tearing down de-authorized paths — and a proxd-embedded coordinator
  distributed an epoch with the standing relay's agora out of the loop,
  under `Production` + the durable SE root, with the serving seat's state
  dir byte-unchanged and the audit kind set untouched (51). Recorded
  as-built (not masked): a v1 laggard refuses a v2 push by SIGNATURE, not
  by version name (the version-first gate is a v2-verifier property — the
  version-naming refusal is the v2-verifier direction); and the
  de-authorization sweep landed as the pre-recorded map-removal FALLBACK
  shape (iroh 1.0.1's cached relay path outlives `remove_relay` for a peer
  stuck on the de-authorized relay — the sweep's purpose, severing the
  authorized-relay path on epoch advance, holds; re-establishment is via
  the standing relay once the peer advances epoch). Full close text in the
  PRD 5.5 section.
- **The fleet UI is recorded-live as of byzantion/6.5**
  (`results/M6.5.jsonl`): the operator drove the real fleet from the
  control-plane app on macOS AND Linux — live offline detection with
  reasons and timestamps, per-peer path attribution, a relay-selection
  change applied through the config file + restart with the staged
  state rendered honestly, and a ceiling ceremony composed in-app and
  signed on the phone as a real epoch advance — with the audit kind
  set untouched at 51 and the daemon's only growth one read RPC.
- **fsn1 is GRADUATED — the standing relay's posture is the durable SE root
  under `Production`, permanently (byzantion/2.4).** The M1.2/M1.5
  graduation trigger (fsn1 moves to a durable hardware root when the
  coordinator automates membership distribution; SE + `Production`, whole —
  a policy hybrid is incoherent) is DISCHARGED: the SAME M1.5 Secure-Enclave
  root signed epochs 2 and 3, agora distributed them fleet-wide, and
  `verifier_policy` was absent everywhere (`results/M2.4.jsonl`). The rule
  the graduation leaves behind: fsn1 never returns to a software root or an
  explicit dev policy — the software-posture rollback was deliberately
  retired on-box (no restore path exists); any membership change is a phone
  ceremony (the signer owns epoch monotonicity) + agora distribution, or a
  deployment-authored boot-file refresh — never a posture downgrade.
  Re-rooting fsn1 onto a `dev_software` provision or re-adding
  `verifier_policy = "allow-dev-software"` to its config is a structural
  regression, not an ops action.
- **v2 trust is hardware-rooted (ADR 0014 decision 1).** The enclave operational key is
  the root (depth-1); there is **no escrow secret in v2** — nothing exists that can be
  remotely exfiltrated to forge mesh trust.
- **Phone loss is re-pair — a first-class stated outcome (ADR 0014 decision 1).** The lost
  phone was the root CA; the user re-roots on a new phone (fresh enclave key) and re-pairs
  devices. This is the honest cost of hardware-bound keys, designed and presented as a
  stated outcome — NOT a failure mode.
- **Seed-escrow recovery is reserved and deferred (ADR 0014 decisions 2, 4).** Depth ≥ 2
  (ADR 0011) plus a reserved cache counter/epoch field hold the structure so adding
  recovery later is a per-user opt-in, never a fleet re-pair or format break; the
  mechanism itself is `future/0035`, designed-complete and built on demonstrated demand.

## Factor-signed grant plane (gortyn/phase-1, ADR 0029)

The seat-side half of the factor-grant plane: how a signed grant set is
installed, what the seat records about it, how the three enforcement points
turn a verdict into a refusal, and how an operator reads it back. The grant
*format* rules stay in §Mesh — this section is the plane that consumes them.
**The ceremony rail is the plane's ONLY production mint path** (gortyn/1.1
Chunk E): a real set exists solely because the phone signed a v5 ceremony's
`replace` block — the spike CLI composes, the phone's diff approves, the
engine signs at its own `lastSignedSeq + 1`, and delivery is a file
at `[grants].set_path` of one seat, from which the others take it
(`proxenos/keryx/1`), or of each seat, per the grant-ceremony runbook
(`docs/prds/gortyn/phase-1-grant-ceremony-runbook.md`); no seat-side or
daemon path mints a set, and `dev_software` signing stays test-rig-only.

- **Enforcement posture is three-valued and defaults OFF.** `[grants].enforce`
  is `off` | `audit` | `on`; an absent table means `off`, which computes no
  SIGNING or EGRESS verdict — those two paths serve as a daemon built before
  the plane existed would. ssh ADMISSION is the exception on every posture: a
  serving seat (`serve_ssh = true`) evaluates and enforces admission at `off`
  and `on` alike (gortyn/2.4 recorded its real-fleet posture at `off`), and
  `audit` WIDENS it (an uncovered member dial is admitted advisory; the
  revocation sweep's retention clause collapses to keep). Peer SIGNING is the
  second exception (gortyn/4.2, decision 4): a `Requester::Peer` verdict — a
  sign asked over `proxenos/ssh-agent/1` — is computed and enforced at `off`,
  `audit` and `on` alike, and its retention never collapses to advisory keep;
  the exception is a property of the requester TYPE, never a posture read, so
  the local door's `off`/`audit` behaviour is untouched — pinned by
  `a_peer_requesters_verdict_is_enforced_at_every_posture`,
  `a_covered_peer_request_signs_at_every_posture` and
  `retention_never_spends_has_no_advisory_collapse_and_fails_closed`. `audit`
  computes the whole verdict, records it, and serves anyway — it is not a
  nicety but the instrument that finds a string-matching defect on a live seat
  without an outage, and the arming runbook
  (`docs/prds/gortyn/phase-1-grant-arming-runbook.md`) makes it a REQUIRED
  step for a seat with a non-local-sovereignty backend; an all-local,
  ssh-only seat arms directly with a positive control at `on` (a mis-composed
  signing grant fails silently there — filtered + pre-check refused, no
  `grant.denied`).
  Every posture's verdict is about a peer the installed set admits. A peer
  that has been removed, whose cert has lapsed, or whose cert holds no
  capability key is refused before any verdict, at `off`, `audit` and `on`
  alike, on ssh admission and peer signing both, with no refusal row and one
  WARN per connection (coordinator-roles part 1, corrected 2026-12-16,
  `rr-coord-roles-refusal-log-1`).
  `enforce != "off"` with the mesh off REFUSES STARTUP (the
  `refuse_mesh_config_if_unbuilt` precedent): ADR 0029 decision 3 makes current
  fleet enrollment a precondition for every class, so arming without it could
  only ever deny. Honour the intent or refuse it loudly; never accept it and do
  nothing.
- **The plane exists on every seat; the INSTALLER is mesh-gated.** A mesh-less
  seat still builds a plane and still answers the read — honestly, with nothing
  installed — because a structurally absent plane could not say so. Install is
  gated because it needs two artifacts only a mesh seat has: the pinned root
  anchor to verify against, and a snapshot-bound `device_uuid` to scope-verify
  with.
- **Install is install-iff-STRICTLY-greater on `seq`, and an equal one never
  installs** (ADR 0029 decision 4). Revocation is by omission, so two different
  sets sharing a sequence are two different answers to "what is authorized
  here", and honouring the second would undo a revocation without ever going
  backwards. A refused candidate leaves the installed set standing. Byte-
  identical redelivery is the CALLER's to absorb (the file poller's unchanged-
  bytes memo, the `last_snapshot_bytes` split), which is also what holds the
  audit chain to one row per delivered artifact rather than one per tick.
  **A strictly-newer install WAKES the mesh sweep** (gortyn/1.1 Chunk D,
  decision 4's install trigger as-built): `install_grant_set` fires
  `GrantSweepClient` → `Event::GrantSetInstalled` → an immediate `sweep()`,
  the coordinator-snapshot immediate-sweep mould — placed on the ONE install
  gate so every delivery source (the operator's file, the seat's own kept set,
  another seat) inherits it, fire-and-forget (a stopped supervisor holds no live
  connections). `SshAdmitted` rechecks retention immediately after recording
  so an install wake that overtakes admission cannot miss the live stream;
  the every-tick sweep remains the load-bearing backstop. Measured on the
  spike's live leg: 3,872 µs from install start to teardown with the tick
  parked; the backstop alone tears down within one tick
  (`results/M1.1-d.jsonl`, G3).
- **A PARK is not a rejection.** Before a membership snapshot binds this seat's
  endpoint, no set can be scope-verified at all. That is the ordinary state of
  every seat between startup and the supervisor's first tick, so the bytes are
  neither judged nor consumed, and nothing is audited — auditing it would put a
  row on every unenrolled seat's every poll tick.
- **The seat names itself by SOLE binding, never by reverse lookup.**
  `AuthorizedSet::sole_device_uuid_of` answers `None` on zero matches **and on
  a tie**: picking either would let a seat claim a name the fleet did not
  uniquely give it. The plane's subject is the identity store's sole seat user
  by the same rule — `None` for an empty OR an ambiguous `users` table — seeded
  at startup and otherwise latched by the first handshake, which RE-READS that
  source rather than trusting the peer it just authenticated. An unownable seat
  authorizes nothing.
- **The staleness predicate has ONE implementation**
  (`proxenos_grants::set_freshness`), shared by the verdict path and the read.
  Age equal to the ceiling is fresh; forward-dating past
  `GRANT_SET_FORWARD_SKEW_SECS` is stale; a set forward-dated beyond the
  allowance reports `age_secs = 0` **and** `stale = true`. Callers pass the
  EFFECTIVE ceiling — `min(signer-declared, locally-configured)`, narrow-only.
  A second copy of the comparison in a display path would be a policy fork
  wearing a diagnostic's clothes.
- **The three `grant.*` set-lifecycle kinds are append-only**
  (`grant.posture_resolved`, `grant.set_installed`, `grant.set_rejected`), all
  kernel-initiated. `grant.posture_resolved` fires EVERY boot in every posture
  including `off` — that is what puts a disarm on the tamper-evident chain
  rather than only in a rotating log. `grant.set_rejected`'s `reason` is
  append-only from birth (the `GrantError::reason()` strings plus `decode` and
  `rollback_refused`; gortyn/phase-8's Astra round appended `custody_refused`
  and `read_failed`, for a polled file that is there but was never read, once
  per refused file and never at boot, where the read refuses startup instead;
  `future/0102` appended `same_seq_other_content`, for another root-signed set
  at the installed one's sequence, once per content while that set is
  installed: the installed set stays, and only a higher sequence replaces it,
  after a restart too as long as the seat's own copy holds it),
  and its two sequence fields are populated ONLY on
  `rollback_refused` and `same_seq_other_content`, the two arms where the
  candidate is authenticated — elsewhere copying a `seq` out of an unverified
  payload would put
  attacker-chosen data on the hash chain. `grant.set_installed` carries the
  pinned `authority_key_hex` it verified against (a swapped anchor is otherwise
  indistinguishable from a legitimate install) and the `revoked_grant_ids` the
  install omitted (revocation is BY OMISSION, so the diff is the
  `mesh.peer_removed` obligation discharged as a field — one signed statement
  stays one row). Install audits FIRE-AND-FORGET after the swap: refusing an
  install because the audit write failed would keep the OLDER set, which means
  keeping strictly MORE authority. `source` has the value `kept` for a set that
  a start installs from the seat's own kept file; and on `rollback_refused`,
  `current_seq` is the installed sequence, or the run's floor while no set is
  installed.
- **The installed-grants read (IPC tag 99) is a LOCAL read that adds no new
  authority.**
  `SystemMetadata`-gated behind a single `require_grant_read` wrapper, RAM-only,
  no dial, no mint, and no `grant.*` kind of its own — the tag-97/98 rule that
  reads are not consequential operations. It is still ATTRIBUTED: the
  capability gate appends its own `capability.checked` / `capability.denied`, so
  "no audit" means no kind of this subsystem's, never no attribution. Nothing
  installed is a SUCCESS with the set absent; a kernel with no plane is
  `unavailable`, because a daemon always builds one.
- **The read is an inventory, not a verdict.** It returns EVERY verified record
  in the installed set — a fleet-wide set carries other seats' records, and
  verification applies no per-seat filter — in the SIGNED order, never sorted or
  filtered. Filtering would hide exactly the mis-scoped grant an operator opened
  it to find; sorting would destroy the signer's own ordering, which is part of
  what was signed.
  `within_validity_window` means the window alone and is deliberately named so:
  applicability additionally needs seat, subject, class, membership, binding
  coverage, posture, freshness and budget, and no field on the wire summarises
  that. Binding bytes ride only for records inside their window, because
  `valid_at` is the sole door to a binding and that makes a forgotten expiry
  check a compile-time failure for every enforcement caller; since a
  signed-EMPTY binding verifies at the cert layer and fails only at per-class
  decoding, `within_validity_window` — not emptiness — is the discriminator
  between "withheld" and "malformed".
- **`GrantObserve` is the recorded org-tier split, with two triggers; either
  one fires ⇒ mint it BEFORE the change lands.** (1) A second local principal
  appears. (2) **Anyone proposes a grant-read op on the stoa vocabulary** — this
  one FAILS OPEN: the stoa rule that each op's envelope must dominate the same
  grant its local gate demands would mechanically hand such an op
  `SystemMetadata`, so every fleet peer already holding a `query_audit`
  envelope would gain the peer seat's binding graph with no new authorization
  decision anywhere. gortyn/1.1 adds no such op — the vocabulary stays
  `query_audit` + `query_pools` — but the coupling is invisible from the stoa
  side and must not be rediscovered. `proxenos/keryx/1` (`future/0102`) hands a
  grant set to other seats and does not fire trigger (2): it is not a stoa op, and
  it asks for a grant kind of its own, `keryx`, never for `SystemMetadata`. What
  it opens is a decision of its own, not the reach of an older grant: every member
  that proves its capability key can read the grant set over it, and so which seat
  may reach which.
- **There are exactly THREE enforcement points, and they share ONE verify
  path** (ADR 0029, spike gate G1): hosted-inference egress
  (`GrantEgressAuthorizer`, behind `proxenos_endpoint::EgressAuthorizer`),
  `proxenos/ssh/1` admission (`KernelSshHandler::admit`), and ssh signing
  (since gortyn/6.4c `signing_verdict_asking` at the local agent door, which
  may ask, and `signing_verdict_holding` on the `proxenos/ssh-agent/1` tenant;
  `signing_verdict` keeps only test callers). All three go
  through `GrantPlane`, never through `proxenos_grants::verify`/`sign_verdict`
  directly; the local approval path's entries are its `self_seat_verify`,
  `self_seat_spend` and `self_seat_recheck`, the others keep `verify` — the plane is the CONTEXT anti-fork, and a call site that assembles
  its own `VerifyCtx` can pass the CONFIGURED staleness ceiling where the
  EFFECTIVE one belongs, a mistake that type-checks. Each runs its verdict as a
  `tokio::spawn(...).await` over owned values: `verify` commits its ledger spend
  inside `try_spend`, and a dropped `JoinHandle` does not cancel a task, so a
  disconnected client cannot leave a use consumed that nobody observed. A source
  test (`no_daemon_call_site_wraps_a_verdict_in_a_cancelling_combinator`)
  forbids wrapping a verdict in a cancelling combinator: every async
  `GrantPlane` entry, phase 6's two included, and a call anywhere inside a
  `select!` or `timeout(` (the gortyn/6 security review's S4).
- **The egress gate sits ABOVE the credential resolve and its denial is
  failover-eligible.** `ServeError::EgressDenied` maps to the `grant_denied`
  client code and is treated as failover-eligible, so a denied candidate falls
  through to the next one in the chain rather than failing the request — a
  grant that scopes one provider must not take down a request another provider
  could have served. Gate position is load-bearing: denying before the resolve
  means a refused request never touches a credential.
- **The posture collapse happens in ONE place per point, and returns a domain
  type.** Under `audit` a denial is recorded with `advisory = true` and the
  operation proceeds; each point converts `Verdict` to its own
  `EgressVerdict`/`SshAdmission`/`SigningVerdict` at the same place it writes
  the row. The raw `Verdict` is never returned across a seam, because
  `Verdict::Allow` carries a `grant_id` and an advisory denial has none — a
  point that returned it would push the collapse onto its caller and make
  `audit` refuse where the other points allow. The RETENTION predicate
  collapses too: under `audit`, `KernelSshHandler::retains` answers true,
  because a sweep that closed an advisory-admitted connection would make
  `audit` HARSHER than `on` at the connection level — `on` refuses only the
  uncovered stream and the connection stands. Audit observes and never
  enforces, the sweep included; membership teardown is unaffected. **There
  are two exceptions.** A PEER requester — see the key-holding seat below: there
  the collapse is skipped as a property of the requester TYPE, never of a
  posture read. And the Windows check of who holds the SSH port
  (`future/0284`): it judges this machine, not a grant, so it refuses under
  `audit` too, and its row is not advisory.
- **Runtime approval consumes; it never creates (gortyn/phase-6, ADR 0034).** A
  `human_in_loop` record is spendable at runtime only at the local agent door
  of the seat holding an enrolled, user-verified factor (Touch ID at that
  seat, or a YubiKey PIN + touch at that seat), and only after every
  standing candidate. One sheet daemon-wide; asks
  FIFO within a sandbox and round-robin across sandboxes (one place per
  sandbox in the daemon-wide line, `SandboxLine`, and a per-sandbox backoff
  after asks that held the permit and ended without an approval, failures
  before readiness included — Q10; a fresh standing allow neither advances
  nor resets it — R2-Q04); the timeout from enqueue, one of {15, 30, 60, 90}
  s; the use spent after the factor reports it can ask and BEFORE the sheet.
  Every ask that reaches the sheet spends from a finite allowance, answered or
  not; an unlimited allowance consumes no counted budget. A queued timeout, a
  withdrawal before the spend, a deadline expired before the spend and a
  fault before readiness spend nothing (review G5, O1). A successful finite
  spend stays counted if the deadline or a withdrawal then prevents the sheet.
  A spend that errs or finds exhaustion keeps its own reason ahead of a
  retained withdrawal or deadline (R2-Q03). Classification runs afresh under
  the permit before the helper starts — the entry's standing-first pass,
  spending counted standing records as today and never the allowance
  (R3-Q01) — and the spend-last call re-reads the live set after readiness
  (R2-Q01). A valid helper answer is followed synchronously by the full
  non-spending check against the spent record in the live context; a failing
  check denies with the verifier's reason and `approved = true`, without
  selecting another record (R2-Q02, R2-Q05). A later withdrawal affects
  delivery only (Q03). An unanswered, declined, failed or withdrawn ask denies
  with its own reason (`approval_timeout`, `approval_declined`,
  `approval_failed`, `approval_withdrawn`); those four are LOCAL-ONLY: both
  registry-gated relays of a peer's refusal reason refuse them (the dialing
  seat's agent relay gate and the fleet-SSH dial door, tag 102), and the two
  peer-refusal paths that consult no registry, the stoa peer-audit refusal and
  the fleet inference dial, print a peer's words attributed to the peer and
  never write them to this seat's chain (S12). The `proxenos/ssh-agent/1` tenant
  never prompts. The sheet is context, never a diff, and its text is the
  daemon's: one line naming the action (a login's destination and user, or
  the SSHSIG namespace), the asking sandbox and its recipe, the key, and the
  allowance the ask spends or draws on — never the git repository, which ssh
  names only after authentication (`future/0208`). On SIGTERM the sheet is
  dismissed and every ask's row is written by the drain before the store
  closes; launchd's grace for that drain is `ExitTimeOut` 50 in both plists
  (its default is 5 s, measured; `results/M6.5-real-fleet.md`). The tag-28
  revocation lag is the §Capabilities residual (S7, as corrected by SC-Q03).
  **More than one factor (gortyn/phase-7).** The enrolled set may hold more
  than one factor; selection is native-first by kind (`macos_secure_enclave`,
  then `yubikey_piv`, then file-name order), `[approval].prefer_factor`
  moving one kind to the front, and fallback happens ONLY before readiness,
  under ONE deadline and ONE sheet permit, the row naming the factor that
  answered `ready`. A factor's PIN never reaches proxd and never touches disk
  (ADR 0034's custody consequence names the two crash-report exceptions and
  the APDU-tracing one).
  Helpers are resolved by kind beside proxd, never from `PATH`, the
  environment or a flag; every factor is user-verified at ENDPOINT scope (a
  YubiKey PIN + touch at the seat, Touch ID at the seat). Format 1 is
  Mac-only and format 2 is every other kind, whose public key, slot, serial,
  firmware and policy the daemon re-derives from its attestation on every
  read and re-checks with the one two-arm refusal predicate and the decode's
  policy refusal (`attestation_refused`, D1 / #7). The four factor value sets
  gain values only: `factor_kind` `yubikey_piv`; `factor_policy`
  `pin_touch`; `factor_failure` `token_absent`, `token_busy`,
  `smartcard_unavailable`, `pin_required`, `pin_wrong`, `pin_blocked`; and the
  enrollment refusals `bad_token`, `kind_data_mismatch`, `attestation_refused`.
- **The `proxenos/ssh-agent/1` key-holding seat enforces by requester TYPE, not by
  posture, and resolves the requester per REQUEST from ONE snapshot**
  (gortyn/4.2, `proxenos-daemon/src/mesh_ssh_agent.rs`). The local agent door
  (`src/agent.rs`) serves a SANDBOX over a Unix socket and its attribution is
  the listener's; this door serves a PEER SEAT over the mesh and its
  attribution is the CONNECTION's. Everything below follows from that one
  difference.
  **Enforcement (decision 4).** For `Requester::Peer(_)` both posture
  short-circuits are unreachable: `enforced = matches!(requester,
  Requester::Peer(_))` gates them, so neither `off` nor `audit` can be read on
  this path at all. The rule is a property of the TYPE and not a posture
  comparison precisely so that a key-holding seat left at `off` — the default
  — cannot become `ForwardAgent yes` to the whole fleet. Retention does not
  collapse either: coverage loss closes the connection at EVERY posture.
  **The snapshot (decision 3).** ONE `AuthorizedSet` per request serves the
  requester resolution, the cert-EXPIRY check (the tenant's own, on the
  request's snapshot; since `future/0120`'s fix the transport gate, the sweep
  and the grant plane's peer check also judge expiry at the seat's clock), the
  naming gate, the identities
  coverage filter and the verdict's membership. The session holds NO resolved
  uuid: a newer set that re-bound the endpoint to another device must change
  the next request's verdict on the SAME stream. The `_against(set)` siblings
  (`covered_signing_keys_against`, `signing_records_naming_against`) exist for
  this; the live-handle readers are the local door's and must not be shared
  here. No wire field influences the resolution — the TLS-verified peer is the
  only input.
  **The Windows upstream (gortyn/8.1, P8-7a).** `ssh_agent_socket` names a
  Unix socket or a Windows named pipe. On Windows, after the open and before
  the first frame, the dial reads the pipe object's OWNER through the client
  handle and admits only `LocalSystem` or the daemon's own account SID; any
  other owner, or an unreadable one, drops the handle unread and the request
  answers `upstream_unavailable` (both fail closed, WARNed once per process
  per arm). The owner names the server only because the agent's DACL denies
  other accounts `FILE_CREATE_PIPE_INSTANCE` (gortyn/phase-8 review W25); the
  own-SID admission's residual (a process of this account that creates the
  pipe while the agent is stopped) is stated beside the check in
  `proxenos_ipc`'s `pipe_server` module (W24, operator ruling 2026-10-16).
  The `unsafe` lives in `proxenos-ipc`.
  **The two coverage reads are different lists, from the same snapshot.** The
  core's per-request pre-check reads the NAMED keys (prompt-marked included,
  `advisory = false`) so a prompt-only key reaches the verdict and is refused
  `prompt_unavailable` rather than `key_not_covered`; the identities answer
  reads the STANDING union only, so a prompt-only key is WITHHELD from the
  list. One naming read feeds both the P4-15 gate and the P4-18 pre-check, so
  they cannot disagree by construction. The LOCAL door lists a third shape
  (gortyn/phase-6, P6-22, O6): at `on`, three tiers — standing only, mixed,
  allowance only, the upstream order within a tier — and a key a human-in-loop
  record covers carries the fixed pointer in its comment (`proxenos: some uses
  may need human approval` when the sandbox may ask, `… may not be available to
  this sandbox` when its axis is `deny` or no factor is enrolled, each ending
  `why: /run/proxenos/agent-refusal`). The tenant's two-read rule is unchanged.
  **Bounds before any verdict.** A per-peer TURN (the mesh layer's permit,
  taken before the snapshot) lets at most ONE request per requester seat
  reach `served()` or the upstream at a time. It does not bound verdicts: a
  FIN, a reset or a second frame cancels the request and releases the turn
  while its DETACHED verdict runs on, so that verdict carries its
  pending-sign permit into the detached task and holds it until it finishes
  (the gortyn/4.6 review's ruling on F-21). The daemon-wide bound on
  UPSTREAM agent connections (SR-1's 128, `AGENT_UPSTREAM_CONNECTION_LIMIT`)
  is shared FAIRLY WITH A RESERVE (the ruling on F-19): a peer holding
  fewer than its share (`AGENT_PEER_UPSTREAM_SHARE`, 32, const-asserted
  equal to one door's worth, `AGENT_DRIVEN_LIMIT`) takes a free permit; a
  peer at or past its share takes one only if at least the reserve
  (`AGENT_UPSTREAM_RESERVE`, 32) stays free after the take, else
  `upstream_unavailable`. A lone busy seat therefore keeps its full
  per-peer stream bound while the fleet is quiet, and a beyond-share take
  never consumes the last 32. The residual is stated: four or more named
  requesters each holding their full share still exhaust the 128. The
  upstream slot is a bound BEFORE the verdict too (the ruling on F-18): a
  SIGN on a stream that has no upstream connection yet claims its upstream
  slot beside its pending-sign permit, before the verdict can spend. A
  refusal there is `upstream_unavailable`, written as a budgeted refusal
  row: the stream stays up, nothing is spent and no key is recorded, so a
  retry once a slot frees spends the use exactly once. A
  daemon-wide pending-sign semaphore (`AGENT_PENDING_SIGN_LIMIT`) is the
  fleet-wide multiplier and refuses
  `sign_capacity` on the MESSAGE TYPE byte, before the core parses — a refusal
  discovered after the core produced a `Step::Sign` would have to drop the
  pending (`SignPending` resolves only with a `DenyReason`, and
  `sign_capacity` has no such variant), which poisons the connection. The
  local door takes NO permit from that semaphore: the operator is never
  refused because the fleet is busy.
  **The key record gates the upstream (decision 7).** On an ALLOW the key
  fingerprint is recorded AND acknowledged with the supervisor before any
  upstream contact; until that resolves `Ok` the connection is not provably
  sweepable, so a signature released on it could outlive a revocation. A
  refused acknowledgment resolves the pending, DISCARDS its reply and ends the
  stream having contacted nothing.
  **Refusals cross typed, and a `reply` never carries FAILURE** (P4-20, as
  corrected by the gortyn/4.2 security review). Every refusal this seat makes
  crosses as `refused{reason}`, and the core's FAILURE reply is discarded.
  An UPSTREAM that answers FAILURE is a refusal too: the core maps it to
  `Outcome::Refused{upstream_failed}`, so it crosses typed as
  `upstream_failed` and the byte itself never crosses. The seat sends no
  reply for any refusal, so it cannot manufacture that byte.
  *Corrected 2026-12-16 (coordinator-roles part 1,
  `rr-coord-roles-refusal-log-1`):* this covers the refusals of a requester
  the mesh layer's carrier check admits. Any other requester is not answered
  at all, at open or per request.
  On the dialing
  seat a `reply` whose type is not the one its request expects (FAILURE
  included) is a wire violation, which RESETS the stream and closes the
  local connection. Pinned by
  `a_refusal_crosses_typed_and_never_as_a_failure_reply` and
  `an_upstream_failure_crosses_typed_and_never_as_a_relayed_byte` (this seat),
  and by `a_lost_stream_fails_the_request_closes_the_connection_and_is_never_re_streamed`
  (the dialer's wrong-type reset).
  **Each stream has its OWN upstream connection** (P4-22), never pooled,
  dialed lazily and closed with the stream, with its own broker connection
  state — OpenSSH keeps bind state per agent connection, so sharing it would
  judge one stream's request against another's proved destination.
  **The attested slot is never an authorization input** (ADR 0029 decision 2,
  P4-30). `AgentOpen.principal` is RECORDED on every row and consulted by
  nothing: the verdict is invariant under every value including absent, pinned
  by a table twin over the values a mistake would key on and a proptest twin
  weighted to the same space. It holds under a compromised SANDBOX behind an
  honest seat; under a compromised SEAT it is misattribution, which is why the
  row scopes it by `peer_device_uuid` and no join crosses seats.
  **The protocol core is untouched** (P4-31): the seat re-frames received
  bytes with the core's own encoder and runs its own connection state, and the
  crate's diff over gortyn/phase-4 is empty. No existing gortyn/phase-3
  door test changed: the Rig's `AgentBroker` literal gained a field at
  gortyn/4.3 and another at gortyn/4.6, which also added two tests.
- **The `proxenos/ssh-agent/1` DIALING seat forwards; it never judges, and it
  never re-opens** (gortyn/4.3, `proxenos-daemon/src/agent/forward.rs`; the
  HOST agent door of gortyn/4.4 is a forwarding door too and inherits every
  rule below). A forwarding door is a sandbox's (or the host's) agent socket
  whose keys are ANOTHER seat's; the key-holding seat above is the only
  authority over what it asks.
  **No grant verdict, and the seat's posture is never read.** Grants are
  scoped to the ENFORCING seat, so the door drives gortyn/phase-3's pure
  driver under ONE constant pass-through coverage (`PASS_THROUGH`: no keys,
  `advisory`), at the sign pre-check and at the identities answer alike. A
  forwarded sign is therefore never refused `key_not_covered` locally, and
  the remote identities answer is relayed without a local-coverage filter
  (the driver's hygiene still withholds certificates and rewrites comments).
  Its rows are built with `CoverageCheck::NotRun` and stamped with EMPTY
  `posture`, `key_covered` and `advisory_denial`, because no local verdict
  ran. Pinned by
  `a_door_at_on_with_no_grants_forwards_a_sign_and_relays_identities_unfiltered`
  and by the source scrape
  `the_forwarding_door_never_reads_the_seats_grants_or_its_own_agent`.
  **The filter is the two engine-plane capabilities, per REQUEST, at the ONE
  site both doors share** (`AgentBroker::check_request_capabilities`): tag
  28, then `AgentForward{[its target]}`. Tag 29 is checked only for a
  forwarding scope and only after tag 28 passes, and the REQUIRED value is
  always exactly the one-element set `{target}`. An empty requested set is
  the lattice bottom and would pass against any held forward capability.
  The check re-validates kind, holder and target coverage every time, before
  any mesh contact, whatever the posture; revoking either capability refuses
  an existing connection's next request. The site returns the refusal row
  and the close reason together and holds the only `capability_denied`
  literal in the door's sources. Pinned by
  `a_forward_capability_that_does_not_cover_the_doors_target_refuses_before_any_dial`,
  `revoking_either_capability_refuses_an_existing_connection_and_the_row_names_which`
  and `the_capability_denial_has_exactly_one_producer`.
  **Protocol hygiene stays LOCAL, and only raw agent messages cross.** The
  door runs its own frame decoder ahead of the driver and keeps each raw
  frame. What crosses is `[type] ++ payload`, one length on the wire, and
  only three kinds of message cross: an identities request, a sign request,
  and a session-bind the local driver SERVED (the key-holding seat must see
  it to prove destinations on its own state; the client receives that
  seat's answer to it). A forbidden type, a malformed to-be-signed blob or a
  tainted connection is refused here and puts ZERO frames on the wire. A
  local taint ends the stream and leaves the local connection answering
  `tainted`, exactly as gortyn/phase-3's door does. Pinned by
  `hygiene_refusals_put_nothing_on_the_mesh_and_a_taint_closes_an_open_stream`,
  `the_crossing_set_crosses_in_order_as_raw_messages_with_the_slot`,
  `the_client_receives_the_key_holding_seats_answer_to_a_bind` and the twins
  `the_crossing_predicate_table` + `only_the_three_crossing_types_ever_cross`.
  **One local connection ↔ one stream, for life, NEVER re-opened.** The
  stream opens at the connection's first CROSSING message. A fresh stream
  would reach the key-holding seat without this connection's verified bind,
  and a request bound to a refused destination would be judged unbound. So a
  failed open, a lost stream (gap timeout, dead connection, write failure)
  and a wire violation each answer the pending request with the FAILURE
  byte and CLOSE the local connection. An idle stream that dies closes it
  too. A violation only the door can see (a reply of the wrong type) RESETS
  the stream rather than FINning it. A per-request refusal is final for THAT
  request and leaves the stream and the connection up: no retry, no rewrite,
  and nothing EVER falls back to this seat's own agent. Pinned by
  `a_lost_stream_fails_the_request_closes_the_connection_and_is_never_re_streamed`,
  `a_stream_that_dies_while_idle_closes_the_local_connection` and
  `a_refusal_is_final_relayed_through_the_gate_and_never_falls_back`.
  **The relay gate: a remote reason is recorded only if this seat registered
  it AND this door does not author it** (P4-41 as amended at gortyn/4.4;
  `relayed_reason`). The gate matches the remote string EXACTLY against
  `AGENT_REQUEST_REASONS` and then excludes `DOOR_AUTHORED_REASONS`, the ONE
  list of the five this door authors: `capability_denied` (its own verdict),
  `peer_unreachable`, `self_dial` and `stream_lost` (its own account of the
  path) and `unregistered_refusal_reason` (the gate's own fallback). Since
  gortyn/phase-6 it also excludes `proxenos_audit::LOCAL_ONLY_REASONS`, the
  four approval outcomes only a local ask can author (`approval_timeout`,
  `approval_declined`, `approval_failed`, `approval_withdrawn`; the tenant
  never prompts, so a remote one is a forgery of a human's decision). Anything
  else becomes that fixed fallback string. The accepted set is therefore 38
  of the 47 registered: the broker crate's 40 less those four, plus the two
  only the key-holding seat's serve loop authors (`peer_stream_limit`,
  `sign_capacity`). The gate returns the LOCAL `&'static str` and runs
  before the door's WARN, so a remote refusal reason never reaches this
  seat's chain or a log line. A remote could otherwise write this seat's own
  verdict into its chain, and on the host door that would read as a verdict
  about the owner user's own capability. The client receives only the
  FAILURE byte, whatever the reason. Pinned by
  `the_relay_gate_excludes_exactly_the_reasons_this_door_authors` (the five
  scraped against the door's sources, so a sixth producer cannot land
  unclassified), `the_two_key_holding_reasons_are_authored_by_the_serving_seat`,
  `local_only_reasons_are_exactly_the_approval_outcomes` (the four scraped
  against `DenyReason::as_str`, and the shared verify path shown to construct
  none), `a_remote_approval_outcome_is_recorded_as_unregistered_never_as_a_decision`,
  and the twins `the_relay_gate_table` + `the_relay_gate_never_records_remote_text`.
  **A PATH failure is recorded as the path's, never as the upstream's.** An
  unset forwarder, a failed dial and a failed handshake are
  `peer_unreachable`. A stream that died, whose reply violated the wire,
  whose gap timed out after a request was sent, or that was already over is
  `stream_lost`. A wire violation on the key-holding seat's DECISION frame
  at open is still recorded `peer_unreachable`, but the handshake resets
  the stream and the local connection closes `framing`, not `mesh_closed`
  (the gortyn/4.6 review's ruling on F-17). Neither is ever `upstream_*`:
  the pendings resolve through
  the core's own terminals and the door then overrides the row's
  outcome/reason/detail. Pinned by
  `a_failed_open_is_final_and_a_path_failure_is_never_an_upstream_fault`.
  **A target equal to this seat never dials.** The door names its own seat
  by the key-holding seat's own rule, the SOLE binding of this endpoint in
  the installed membership (`GrantPlane::seat_device_uuid`), so the two ends
  agree. Per request, a match refuses `self_dial` with zero opens, no
  `request_index`, no correlation id and close `mesh_closed`. It runs after
  the capability site, so a self-target whose tag-29 capability does not
  cover it refuses `capability_denied` first; neither dials. The HOST door
  is also refused at startup, after the boot snapshot installs and before
  the bind. The per-request check is the one that holds for the daemon's
  life, because a later install can change the seat's uuid. Residual: an
  endpoint bound to TWO uuids names no seat on either end, so neither
  refuses `self_dial`, and the dial meets the key-holding seat's ordinary
  gates. Pinned by `a_target_equal_to_this_seat_never_dials`,
  `g5_a_self_targeted_door_never_dials`,
  `forward_seat_refuses_startup_when_it_names_the_local_seat` and the order
  scrape `the_local_seat_check_precedes_the_bind_in_main`.
  **Each door's concurrent streams are capped below the key-holding seat's
  per-peer bound, structurally** (P4-45). Both doors share one accept loop
  (`agent::open_door`), which DRIVES at most `AGENT_DRIVEN_LIMIT = 32`
  connections. A queued connection holds no stream and the map is 1:1, so
  one door presents at most 32 streams. The const assertion
  `AGENT_DRIVEN_LIMIT < AGENT_PEER_STREAM_LIMIT` in `agent/mesh_forward.rs`
  fails the BUILD if the door's bound is raised past the peer's
  (`AGENT_PEER_STREAM_LIMIT = 64`). The cap is per DOOR, not per seat. A
  seat running several doors can present more than 64 streams and its
  doors then refuse each other `peer_stream_limit` (`docs/future/0122`).
  Pinned by `a_saturated_door_leaves_a_second_door_able_to_open`.
  **Rows.** Every row a forwarding door writes, the close row included, is
  `direction = dialed` with `peer_device_uuid` = the TARGET from the first
  request, including a request refused before anything crossed.
  `correlation_id` stays empty until an open is ATTEMPTED; `request_index` is
  present only on a request that crossed; `forward_capability` is set
  whenever tag 29 was checked. A sandbox door ALWAYS sends the attestation
  slot and the host door never does, so on an honest seat an absent slot
  means the request came through the host door. That is "host-side" only in
  the qualified sense of the `agent.*` bullet. The slot is recorded and never
  authorizes (P4-30).
- **The three verdict kinds are append-only** (`grant.allowed`,
  `grant.denied`, `grant.set_aging`); their user, session and task actors are
  None — attribution is in-payload, the `mesh.inference_denied` discipline —
  and a verdict a LOCAL sandbox's request drew carries that sandbox in
  `actor_sandbox` (signing since gortyn/5.3 P5-4, inference egress since
  `future/0150`). `GRANT_DENIAL_REASONS`
  (18 strings: gortyn/1.1's twelve, `future/0284`'s
  `target_service_unverified`, coordinator-roles part 1's
  `no_capability_key`, then gortyn/phase-6's four local-only
  approval outcomes, `LOCAL_ONLY_REASONS`) and `GRANT_ENFORCEMENT_POINTS`
  (`inference_egress` | `ssh_admission` | `ssh_signing`) are append-only from
  birth, as is `ceiling_source` (`signer` | `local`). A source-reading tripwire
  scrapes `DenyReason::as_str`'s arms and asserts set-equality with the
  registered const, so a new variant landing without audit registration fails
  CI. `advisory` sits on both verdict payloads so an audit-posture row can never
  read as a refusal that happened. Per-point attribution: ssh admission carries
  the resolved peer uuid beside the hex TLS endpoint; signing carries the
  requester uuid (empty for `Requester::SelfSeat`) and, on the MESH path only,
  the presenting endpoint (`GrantDeniedPayload.presenting_endpoint_id`, hex) —
  the local path still carries none, because that seam receives none, and on
  an unresolvable peer the endpoint is the ONLY identity the row can carry; egress carries neither in-payload; a per-sandbox
  channel's request carries its `actor_sandbox` on the envelope, and a
  host-loopback request carries no actor, because the host listener's one key
  names no caller. gortyn/phase-6 appended fields and no kind:
  `grant.allowed` 7–13 and `grant.denied` 8–19 (`human_in_loop`, the factor's
  `factor_kind` / `factor_policy` / `factor_key_fp` / `factor_registration`,
  `approval_wait_ms`, `approval_timeout_secs`, and on the denial `grant_id`,
  `counted`, `approval_backoff_secs`, `approved` and `factor_failure`).
  `counted` still reports a finite-budget spend; on the denial it is ABSENT
  on an approval-path `ledger_unavailable`, which makes no claim about a spend
  (Q01). `approved` is true only on an approved-then-lapsed denial and absent
  otherwise (R2-Q05). The factor fields record ENGAGEMENT from readiness
  (proxd has read the helper's `ready`), not approval — except a fresh
  standing allow the spend-last call finds after readiness, whose
  `grant.allowed` carries none, since there they would read as a human's
  approval (6.4b's call D). The chain records spends with Q01's lower-bound
  qualification, never a remaining balance (R2-Q08). The four closed factor
  value sets, `factor_kind`, `factor_policy`, `factor_registration` and
  `factor_failure`, sit beside the reason and point sets: append-only, one
  mapping each (`proxenos_grants::approval`'s `FactorKind`, `FactorPolicy`,
  `FactorRegistration`, `FactorFailure`), pinned by
  `the_factor_vocabularies_are_append_only`.
- **A `grant_set_stale` denial is audited once per class, and per requesting
  sandbox within the class, per window; every other reason is unsuppressed.**
  `GrantPlane::should_audit_stale_denial` keys on (class, requesting sandbox)
  within `now / max(effective_ceiling, 1)` — on the CLOCK, so a restart adds at
  most one row per key — and all three audit-writing points call it; a request
  with no local sandbox (ssh admission, a host-loopback or host-door request)
  shares its class's one row. A stale set denies every operation in its class,
  so one identical row per request would bury the chain under a fact its first
  occurrence already states; the sandbox key keeps a per-sandbox read of the
  chain truthful, since every sandbox refused in the window has its row
  (`future/0150`). The keys persist until that class's next stale denial in a
  later window, or a restart, bounded to one window's worth per class.
  **Suppression governs
  the CHAIN only**: the refusal still happens every time. Since gortyn/phase-6
  the window never withholds a row that records a spend (`counted` true, or
  absent after a ledger error) or a human's approval (`approved`); every other
  stale row, an ask's included, keeps its one window (6.4b's call E, the
  security review's S5), pinned by
  `a_stale_set_never_withholds_a_row_that_records_a_spend_or_an_approval`.
- **On the `proxenos/ssh-agent/1` tenant a REMOTE party sets the refusal rate, so
  no-spend refusals are budgeted per (peer, reason) per window** (gortyn/4.2,
  decision 8, `grants/refusal_budget.rs`). The stale-set rule above assumed a
  LOCAL caller — "every other reason is worth a row each time" — and on this
  plane that is false: a member opens streams and sends requests, and each
  refusal that spent nothing would otherwise be a permanent row on an
  append-only chain with one process-wide writer. The budget REPLACES the
  stale-denial window on the mesh path rather than stacking with it, so the
  pair below stays atomic.
  **The unit is an EVENT, not a row.** A refusal writes either one row or a
  `grant.denied` + `agent.request` PAIR, and the pair debits one unit and is
  written or withheld TOGETHER — a budget of B admits B events and therefore
  at most 2B rows, and `suppressed` counts EVENTS. Splitting the pair would
  put half a denial on the chain.
  **Clock-keyed, not tick-refilled**: the bucket index is `now / window`, the
  `should_audit_stale_denial` property, so a restart lands in the SAME bucket
  instead of handing a flooder a fresh budget (the supervisor's
  `RejectionThrottle` gives the count and the roll-up but starts full on a
  tick). The restart residual is stated rather than defended: a restart
  forgets the current window's spend and grants a fresh allowance; persisting
  it would put a write on the refusal path. Within one process, a backward
  clock step cannot re-arm an older window: admissions are clamped to the
  newest window the budget has observed. The gate also samples the clock at
  admission, so the first delayed refusal after a boundary cannot spend the
  previous window's allowance.
  **Never suppressed**: an ALLOW row, any row for a request whose verdict
  SPENT a use, a SERVED row (which reports `suppressed: None`, not `Some(0)` —
  no budget ran for it), and the CLOSE row of a stream that carried a request.
  The last is the stated concession, not an oversight: a NAMED requester keeps
  an unbudgeted permanent-append path, bounded by its own stream and request
  rates and cut at its very next request by omission, and budgeting close rows
  would not close it while a truncated close record is worse than a bounded
  one. The tracing WARN is UNCONDITIONAL at every refusal and happens first;
  only the durable row is budgeted, so a flood stays visible in logs after the
  chain stops growing.
  *Corrected 2026-12-16 (coordinator-roles part 1,
  `rr-coord-roles-refusal-log-1`):* A peer the mesh layer's carrier check
  refuses does not reach this door: this seat's log has one WARN for it per
  connection until it is admitted again.
  **A stale bucket is dropped only once it has nothing left to report**
  (`bucket.window >= window || bucket.suppressed > 0`): the obvious
  drop-every-stale-bucket sweep discards the `suppressed` tally, which is the
  one thing the tally exists to carry across a window boundary.
  **The key space is the bound**: membership × the REGISTERED reason
  vocabulary, `&'static str` from the registered array, so a peer cannot grow
  the map by inventing reasons, and a `PeerRefusalGate` is bound to one peer
  so a cross-peer debit is unrepresentable rather than merely unwritten.
  The numbers are MEASURED, and the measurement is recorded beside them and in
  `docs/prds/gortyn/phase-4-mesh-agent-forwarding.md`: the security-review
  rerun measured 14,754 verdict-denial events/s with every WARN enabled and
  5,544 populated pair rows/s. The conservative bound uses all 47 registered
  reasons (41 until gortyn/phase-6's four approval outcomes and
  `future/0284`'s `target_service_unverified`, none of which this door
  writes; 46 until coordinator-roles part 1's `no_capability_key`, which it
  does write), not the incomplete original seven-reason sample: 56.4
  budgeted refusal rows/s across nine members. These are local measurements and a
  bound on that component, not a total audit/log disk-growth cap.
- **The advisory aging band reports once per installed set, in EVERY posture
  including `off`.** `grant.set_aging` fires when the set's age passes half the
  effective ceiling OR the seat's own cert `not_after` falls within half of it
  — two triggers, neither implying the other. Driven from the POLLER TICK and
  not from a verdict, because a per-verdict check reports exactly the busy seats
  and stays silent on idle ones. `off` is included deliberately: an unarmed
  seat's stale set has never denied anything, so no verdict row exists to notice
  it. The once-per-entry latch is cleared ONLY on `install_if_greater`'s
  `Installed` arm — both triggers grow monotonically, so a refused rollback must
  not re-arm it.
- **The use ledger's retention is a sweep, not a lifetime.** Rows are deleted
  `GRANT_LEDGER_ACCOUNTING_TAIL_SECS` (30 days) after their grant expired, on a
  6-hourly task keyed to the WALL clock — the row's prune key is the grant's own
  signed `expires_at_unix`, so a monotonic clock would compare two different
  time bases, and a last-use key would delete a still-valid partially-spent
  grant's row and re-arm its budget (the decision-9 defect class).
