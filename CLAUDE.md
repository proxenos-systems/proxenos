# Project Proxenos — agent guide

This file is loaded automatically into every agent session in this repo, so
every line costs every session. Growth rule: a subtree headline goes into its
`.claude/rules/` file; a cross-cutting rule goes into the checklist below, ≤ 4
wrapped lines per bullet (`tracker.mjs lint` enforces the checklist shape);
`tools/context-footprint/measure.py --claude-md` prints size + monthly cost.
Read the specs this file points at before making non-trivial changes.

<!--
Maintainer notes (stripped from agent context; visible on Read):
- Structure: a checklist bullet is a headline of ≤ 4 wrapped lines
  (clauses beyond that go into docs/architecture/invariants.md, same commit);
  a closed phase gets no status line (the phase↔version table in
  docs/versioning.md is the record); subtree-only conventions overflow into
  path-scoped .claude/rules/ files, never into new sections here; a new
  checklist H3 is a deliberate edit of CLAUDE_MD_CHECKLIST_H3 in
  tools/tracker/tracker.mjs.
- The authoritative material: README.md; docs/foundation/phase-*-*.md +
  phase-*-summary.md (substrate); docs/architecture/principles.md +
  amendments/ (design-level); docs/architecture/invariants.md (the complete
  normative rules — the checklist below only points there); docs/decisions/
  (ADRs); docs/prds/ (product PRDs).
- The workspace-version and audit-kind citations below are CI-checked
  (docs_cite_current_* in proxenos-audit); the kind count is deliberately
  cited twice (Status + Audit & identity).
-->

## Status (snapshot — `git log --oneline` is authoritative)

**Open: none** — gortyn phases 1–8 CLOSED (`0.24.0`–`0.31.0`;
`docs/prds/gortyn/`); phase-8 = Windows fleet-SSH parity (verdict MET with
stated deviations, `M8.5.jsonl`). Release readiness (PR #519) is next.

Registered audit kinds total **63**; workspace version **0.31.1** (a
patch after the gortyn/phase-8 close). Closed phases:
`docs/versioning.md` (phase↔version table) + the PRD as-builts
(`docs/prds/*/`, `docs/foundation/phase-N-summary.md`).

## Release-engineering follow-ups (pre-1.0)

Pre-1.0 compromises and the soft-public-availability gate:
[`docs/release-engineering-followups.md`](docs/release-engineering-followups.md).

## Naming conventions

- **`Proxenos`** prose/headers · **`proxenos`** code/paths/crates ·
  **`PROXENOS_`** env-var prefix · **`proxd`** the daemon binary (`proxd-*`
  bootstrap helpers) · **`proxenos-*`** every other workspace crate, binary,
  and in-guest component. NOT `Proxenus` / `Proxeny` / `Proxenia` / `Proxen`.
- **Generation codenames** are Greek **poleis in Greek-alphabet order**
  (`argos` Α · `byzantion` Β · `gortyn` Γ): lowercase in qualifiers/paths,
  Title-case in prose; `vX.Y` is reserved for SemVer; **`πρόξενος`** is doc
  flavor only, never spec text. Full story: `docs/naming.md`.

## Phase & milestone references

**Never write a bare "Phase N"** — qualify the track: `foundation/phase-4`,
`v1.0/phase-8`, `byzantion/phase-9`, `gortyn/phase-4`. Milestones are dotted
`phase.milestone`, qualified outside their own phase doc (`v1.0/3.4`). Track
tables: `docs/prds/*/README.md` + `docs/foundation/`. `v1.0` names the product
generation, not the SemVer version (we are pre-`1.0`).

## Versioning conventions

Full text + the phase↔version table: [`docs/versioning.md`](docs/versioning.md).

- **We follow [SemVer](https://semver.org/): the version reflects API
  stability, not the roadmap generation** (`1.0.0` = first stable public
  release).
- **A phase close bumps the minor, once** (in the closing merge); patches are
  fixes / docs / housekeeping between closes. **A version rev's close includes
  its artifacts**; a bump updates the Status citation in the same commit.
- **The minor is a monotonic progress marker, NOT a phase index**; **roadmap
  generations map to SemVer majors** (argos → `1.0.0`; byzantion → `2.0.0`).
- `capability_templates.introduced_in_version` is forensic-only — nothing
  branches on it at runtime.
- A phase close's docs commit runs `tools/context-footprint/measure.py
  --claude-md --since <the previous close's bump commit>` and moves that
  phase's subtree headlines into its `.claude/rules/` file.

## Prerequisites

Rust pinned in `rust-toolchain.toml` (MSRV **1.92**); plus `protoc` (install
matrix: README.md → "Building from source"). The full gate and CI also need
system `libz3`, for the prover's SMT tests (its `smt` feature, off by default).

## Acceptance gate

The gate runs on the tree that will be pushed: a local round's gate counts when
the commit holds the tree it gated, and the full gate runs before a PR's first
push and before claiming ready, docs-only PRs included
(`docs/build/review-process.md`):

```
scripts/gate.sh          # full gate: lockfiles, fmt, clippy, spike check, nextest, doctests, doc, app-desktop
scripts/gate.sh fast     # inner-loop: lockfiles, fmt, clippy, spike check, nextest (skips doctests, doc, app)
```

The **test runner is cargo-nextest, not `cargo test`**, and **doctests run
separately** (the `compile_fail` doctests are normative guards). A green local
gate is not a green Linux or Windows gate: on a **non-Linux host the privileged
sandbox tests cfg-out and false-pass** (the REAL gate runs on a native-Linux
devbox — [`tools/fleet/README.md`](tools/fleet/README.md)), and a
`cfg(unix)`-gated item named from a shared file compiles on macOS AND Linux
but fails on Windows — `scripts/gate.sh win` is the local check (the pre-push
hook runs it); a multi-session branch opens its PR DRAFT at its FIRST push.
Details: the `testing` skill.

## Normative invariants (checklist)

These rules cannot be quietly changed. **If a normative spec looks wrong, stop
and ask before changing it.** Each line below is the *rule's headline only*;
the full text, rationale, and enforcement live in
[`docs/architecture/invariants.md`](docs/architecture/invariants.md) under the
matching section. When you add or change an invariant, write it **in full
there** and add/update **one line** here — never grow a multi-paragraph block
back into this file.

Subtree headlines live in path-scoped rules, loaded when a matching file is
read — read the rule file itself before Bash-only, docs, or CI work on that
subtree: `.claude/rules/vm-backends.md` (Firecracker + Windows HCS) ·
`mesh.md` (mesh + grant plane) · `app-distribution.md` (app, Linux
packaging, release) · `licensing.md` · `docs-tracker.md` · `claude-review.md`
(the on-demand PR review).

### Audit & identity
- Normative specs (SQL schemas, public Rust signatures, `.proto` in the phase
  docs) are normative; internal impl shape is the agent's discretion.
- Migrations are append-only (squashed into `0001_initial.sql` at the
  0.0.1→0.0.2 boundary); migration checksums are computed with `\r` dropped,
  and `Store::open` heals ONLY a CRLF checkout's raw stamp (all or nothing).
- The audit hash format (`compute_entry_hash`) is permanent — a new format
  means `audit_entries_v2`, never an edit to the function.
- `GENESIS_HASH` ↔ the genesis hex literal in `0001_initial.sql` stay in lockstep.
- Every `// AUDITED:` marker ↔ a registered `AuditPayload`; registered kinds
  total **63** (test `proto_audited_markers_match_registered_kinds`; the
  docs-cited count is CI-checked).
- A retired audit kind stays registered and counted (its rows still decode);
  `append` refuses it (`AuditError::RetiredKind`) and its name is never reused
  (`mesh.a2a_*`, retired for `mesh.stoa_*`).
- IPC error codes are append-only — exactly the **8** strings; every
  `*Error`→wire mapping targets these.
- `auth_methods.parameters` is canonical JSON from a `BTreeMap<&str,&str>`;
  don't change the producer.
- A proto3 scalar whose ZERO is a meaningful value carries explicit presence
  (`optional`), never an overloaded default.
- Every consequential audit event carries a requestor — the threaded
  `(actor_user, …)` tuple + the typed `Requestor` enum; no path collapses
  attribution to "the local operator" or assumes one user. `UserId` is the
  seat abstraction; multi-seat is additive, zero-migration.
- `<state_dir>/config.toml` is the ONE sanctioned daemon-behaviour addition
  (precedence flag ▸ env ▸ file ▸ default; launch-defaults only); the app's config
  write surface is KEY-SCOPED and enumerated: `http_listen`, `http_listen_require_key`
  + `[mesh].relay_selection` (format-preserving `toml_edit`, app core only).
- Join, leave and daemon startup share exclusion before reads or mutations;
  base join refuses installed roots and uses default trust paths; leave
  removes only proven join-owned files and proxd's own kept member list and
  kept grant set.
- Windows state-dir custody: the state dir and store files (by name), and
  `config.toml`, the mesh trust chain, `ssh\host-pins` and `http-listen.key` (on
  the read handle) are judged (owner + DACL) before use; only NotFound is
  absent; a loose relay voucher cache is replaced or deleted, never refused.
- Only the account proxd runs as creates an empty store's owner; a proxd that
  runs as LocalSystem creates none, and any other peer is only looked up
  (`future/0301`).

### Capabilities
- The capability framework is the architectural keystone (Principle 16): every
  consequential operation is capability-mediated — adding one without a check
  is a structural violation.
- `CapabilityCheckPass` has no public constructor; only
  `CapabilityEngineImpl::check` builds it.
- The `Attenuable` partial order is canonical; `attenuate` is bounded (child ≤
  parent).
- `CapabilityGrant` / IPC `oneof body` tags are append-only — grant variants
  22–29 (tag 6 retained decode-only), message-field and sandbox-proto tags
  too; the full tag map lives in invariants.md §Capabilities.
- `SandboxLifecycle` carries two attenuation axes: the allowed-isolation-tier
  set and `allow_writable_binds` (absent on the wire ⇒ `true`).
- `grant_kind_str` / `binding_kind_str` discriminants are append-only.
- `path_kind_str` / `backend_kind_str` are append-only AND the one mapping for
  their enum — never `{:?}` into a log line or a wire field.
- Capability templates are append-only; owner set = **8** (a fresh owner
  session's `capabilities_issued` = **7**); `SandboxExec` is NOT seeded —
  minted per-sandbox like `CredentialUse`.
- `CapabilityIssue` is intentionally UNBOUNDED in v1 (ADR 0007 D2); do NOT add
  a delegation bound to the wire RPC.
- `capability.*` audit kinds and `capability.denied` reason strings are
  append-only.
- Async jobs add no authority and no audit kinds: the submit doors run the
  sync internals verbatim; jobs are in-memory, session-scoped,
  restart-non-surviving.
- A closed session mints no capability: `revoke_session_capabilities` seals
  the session before its snapshot, and every capability mint path refuses a
  sealed session under the same lock.
- No daemon code path assumes a specific harness is the caller (Principle 17);
  harness-specifics live in adapter shims, never in dispatch/routing.
- The seat boundary is the mesh ingress, NOT the host listener: per-principal
  auth is the `Requestor::FleetPeer` signed envelope; the host listener has one
  key that names no caller, and never gains seat/RBAC logic (the IMDSv1 trap).

### Credentials
- `Secret` has no `Display` / `Serialize` / `PartialEq` / public-field access;
  `Debug` redacts.
- Inbound secret `bytes` are `std::mem::take`→`Zeroizing` at the dispatch
  boundary.
- Backend-first ordering for `enroll`/`rotate` (compensating delete if the
  metadata write fails after the backend write).
- The backend reference is OPAQUE to the broker: `account_for` is the ONE
  derivation, idempotent, and never re-implemented broker-side.
- `use_handle` re-validates `authorizing_capability` on every call; the check
  order is load-bearing.
- `ttl_seconds` is range-checked at the dispatch door and the broker's expiry
  arithmetic is CHECKED — never a panic, never an already-expired mint.
- Service-name segregation: prod `"proxenos"`, tests `"proxenos-test"`.
- `credential.*` / `handle.*` kinds, `handle.use_denied` reasons, and the
  `credential.resolved` consumer set are append-only; `resolve_for_daemon` is
  daemon-internal, never reachable from IPC dispatch.
- The broker never stores a subscription OAuth token: `enroll` AND `rotate`
  hard-refuse `sk-ant-oat*`; subscription auth is the config-dir MOUNT pattern,
  interactive-only / never strategos-driven.
- The interactive-broker recipe is the ONE scoped exception to "a brokered
  recipe takes no credential" (`future/0030`); `claude_code_variant` still
  refuses a credential on a normal brokered recipe.
- Credential bytes never reach the OCI spec env / kernel cmdline: routed via
  the post-handshake `CredentialEnv` control frame, enqueued before the channel
  is exposed to `exec_in`.

### Sandboxing
- v1.0 ships harnesses in sandboxes by default (Amendment 06); a sandbox's only
  daemon byte-path is its per-sandbox control-channel-only listener — the
  shared host socket is NEVER bind-mounted in (ADR 0007 D1).
- Tag 50 is reserved permanently; `SandboxControlFrame.body` tags are
  append-only.
- PTY attach (tag 91) adds no new authority: gated exactly like exec, refusals
  BEFORE the mode switch; a revoke, an expiry or a failed re-check ends a live
  one; no reattach in v1.0 (`docs/future/0019`).
- A captured exec keeps at most one IPC frame of output (less 64 KiB), a setup
  command's report 48 KiB: the end of each stream stays, the longer one gives
  way first, and the report says how many bytes were left out.
- Writable ssh-hook binds, any `~/.ssh` or state-dir bind, and runtime-dir binds
  that reach its listeners (the dir, an ancestor, or a listener socket;
  read-only included) WARN at create (N12), never refuse; lexical, on the path as
  given and as resolved. Owner-authority listeners live in the runtime dir only.
- A container starts only when its init is in the sandbox's own cgroup, read
  between create and start; another or an unreadable one: killed, and the create
  refused (`unavailable`).
- A bind's host path holds no link: the create core follows root's own links in
  root's folders and refuses any other, its target named (every link on Windows);
  looked at only at create.
- A container sandbox's bind source is a directory or a regular file; a socket,
  pipe or device node, or a path proxd cannot check, is refused at create. That
  is the tier's own rule: N12 still only warns, so a single listener socket is
  warned about and then refused there.
- Every guest mount path is validated at create (registry + each backend door;
  recipes at register, update and launch): absolute, normal form, not `/` nor at
  or under `/dev`, `/proc`, `/sys`, printable ASCII without `:`, `"` or
  whitespace — refused, never rewritten.
- `NetworkingMode::Host` is refused at the create door on every platform and
  tier (`bad_request`).
- A recipe launch refuses any role's host path inside or containing the managed
  harness collection, unless it is the HARNESS role's path to the recipe's own folder
  (lexical; configured, bound and canonical collection spellings). Stricter than
  N12's warn on purpose; raw create is unchecked (not a boundary).
- A harness image (`<collection>/<recipe id>/harness_image`, `.vhdx` on HCS) is
  created, locked, attached and deleted by proxd alone: no host component mounts
  or interprets its FILESYSTEM (antivirus still reads the bytes); raw create
  cannot name one.
- A harness image: one VM writes it at a time; the guest syncs it on every exit
  and every proxd stop flushes it first, bounded, then kills (WARN).
- A VM-tier env literal is ONE kernel-cmdline token to both readers (R24): no
  whitespace, control, `"`, or character whose UTF-8 holds a byte the guest
  kernel's `isspace` accepts (0xA0 included) — refused `bad_request` at
  create; non-ASCII rides whole on every VM tier, Firecracker included.
- The seccomp profile is allow-list; adding a syscall is security-sensitive.
- Rootless is the shipped mode (ADR 0008); root is unsupported for this release;
  the Linux container tier is OFF unless opted in (ADR 0038). A host missing a
  probed prerequisite refuses create typed (`unavailable` + the fix), named in
  the startup posture line (WARN if degraded) — never a silent unconfined run.
- `TerminationReason` is observation-based (`exit_code = -1` the sentinel);
  `destroy()` and the native-Linux, AVF and HCS wall-clock arms close a row only
  on an observation (unconfirmed or `/proc` unreadable, NOT death: ACTIVE;
  destroy Errs, the arms retry); unaddressable destroy is `Orphaned`, never `Killed`.
- `reconcile_at_startup` orphans ALL Linux daemon-restart survivors; native-Linux
  kills are cgroup-scoped AND the cgroup is identity-checked (Firecracker:
  `.claude/rules/vm-backends.md`) — never a raw `kill(pid)` (bar an init refused at
  or before its start), nor a path merely derived from a possibly-recycled PID.
- `SandboxControlHello.nonce` is never persisted; a restart forfeits it.
- proxd writes no literal environment variable into a sandbox's row, neither its
  name nor its value.
- Supervisor-vs-`destroy()` cleanup ownership is claimed under the per-sandbox
  `ExitGate`; the winner owns the ROW, not uniformly the stop.
- `ExitGate` scope: Firecracker's potentially unbounded reap is deliberately
  outside; other backend-specific awaited cleanup remains inside, including
  Windows helper shutdown (`docs/future/0090`).
- Every Unix accept loop (IPC, per-sandbox, per-VM mux, shared egress, the host
  agent door) holds one spare descriptor across `accept(2)` — best effort, never
  a guarantee — absorbs transient/exhaustion faults, and ends only on a fatal
  one (WARN or above) or, for a 9p share, with its one mount (invariants.md).
- The `sandbox.*` / `network.*` / `backend.*`+`pool.*` audit kinds and their
  reason/discriminant sets are append-only.
- The 2 `agent.*` kinds + the closed-reason set are append-only;
  `capability_denied` is single-sited — tag 28, then a forward's exact-target
  `AgentForward{[target]}`, at the ONE site every door shares; the presence cap
  is re-checked per REQUEST before any upstream contact, posture-blind.
- SSH-agent brokering: attribution is the LISTENER's on every local tier and the
  CONNECTION's on the `proxenos/ssh-agent/1` tenant, never a byte or a peer
  credential (VM guest relay adds no authority, absent ⇒ fail-closed; client
  files ride tag 17; HCS refuses typed); no idle deadline by decision.
- The SSH refusal notice (`/run/proxenos/agent-refusal`) holds one line per (key,
  reason), newest first: at most 16 covered keys have their own, the rest share one
  per reason; registered words only, no guest byte but the named key's fingerprint.
- Egress is the only off-box BYTE STREAM (bar the tag-29 agent-forward door):
  **CONNECT-passthrough only**, host+port enforced, labels declared (ADR 0037),
  MITM refused (`future/0013`); `<uuid>.mesh` by membership, `SshDial`-gated; a
  name resolves ONCE before `allowed`, a floored answer refused (`future/0158`).
- An egress refusal is the proxy's own bodiless reply, before any splice: its
  phrase is `proxenos: <registered reason or .mesh token>`, never a host or a
  sandbox- or peer-chosen byte; not MITM (`future/0214`).
- Egress is bounded in time before the decision: `HEAD_READ_DEADLINE` on the CONNECT
  head and `RESOLVE_DEADLINE` on the name's resolution (its lookup keeps the
  connection's permit until the OS resolver gives up).
- Egress is bounded in count: one daemon-wide `MAX_INFLIGHT_EGRESS` semaphore taken
  in every accept loop (all four backends), held for the connection's whole life; a
  `.mesh` CONNECT also per sandbox (`MESH_STREAM_LIMIT = 4`, peak measured 1) and
  per target seat (16).
- macOS vsock splits control (52000) from data (52001 egress · 52002
  inference · 52007 SSH agent, ONE number shared with Firecracker's mux); a
  further data-plane port needs the same documented justification.
- AVF: spec mounts → virtio-fs + guest tmpfs via cmdline tokens; RO comes from
  `EROFS`, not in-guest landlock/seccomp; the guest image is unpacked again when
  its SHA-256 changes.
- Daemon runtime needs `libseccomp.so.2`; the `libcontainer`/`libcgroups`
  registry pins (`=0.7.0`) and the `objc2-virtualization` pin (`=0.3.2`, proxd's
  ONE Virtualization.framework edge, `proxenos-avf`) are each a security review.
- The macOS guest image is a multi-stage Debian-trixie Containerfile pinned by
  digest in lockstep with `assets/base-image/`.

### Backends, pools & recipes
(Full text: invariants.md §Sandboxing pool/adapter/recipe bullets; deep-dives
`backends.md` / `pool-registry.md` / `harness-recipes.md`.)
- Pool-registry contract: liveness is advisory, never ground truth; the three
  status axes are orthogonal; pools are created ONLY by the probe write
  surface; `endpoint_url` never crosses a node boundary.
- A probe NEVER faults a model in to measure it; a `BackendAdapter` is the
  ONLY component that talks to a backend endpoint; down-backend probes are
  no-churn.
- Hosted pools are always `Resident`; credential failure IS probe failure
  (retry ONCE); resolved secrets never reach logs/errors/audit; no static
  price tables.
- Destructive-empty binds EVERY adapter, and a PARTIAL catalog is the same
  fault: no probe client follows a redirect, and every non-terminal pagination
  exit is an `Err`.
- The local engines are `Local`; LM Studio / vLLM / llama.cpp are dual-flavor
  — admitted on BOTH `flavor_admits_kind` arms and routing without
  `allow_hosted` (guard tests each); per-adapter probe rules are normative in
  invariants.md.
- Harness recipes: `recipe_launch` pre-issues EXACTLY the recipe's declared
  grants — never an unbounded factory; the 4 `recipe.*` kinds are append-only;
  a recipe's id is stable for its life (an edit is an in-place `UpdateRecipe`,
  CAS on the loaded content hash); the default seed is silent + sentinel-gated.
- Tier-aware role mounts are per-ROLE; every builder requests the VM floor; on
  Linux the container tier is opt-in (`[sandbox] allow_container`), refused
  typed without it.
- On Firecracker and HCS the harness role is the recipe's harness image (guest
  tmpfs when the lifecycle lacks `allow_writable_binds`).

### Routing & inference endpoint
(Full text: invariants.md §Routing + §Inference endpoint; deep-dives
`routing.md` / `endpoint.md`.)
- The engine is the pure `decide()` (hard filters → six-factor scorer → ranked
  chain + explanations); the hosted gate is structural, not a preset;
  `AliasTarget::Any` declares NO class floor; the fleet factors stay
  neutrality-pinned per ADR 0017.
- `calibrate_pool` (tag 86) is throughput's only writer and the one
  dispatch-reachable `resolve_for_daemon` caller.
- The egress proxy is NOT on the inference path and is never modified for
  inference; client auth dies at ingress; the model rewrite is the ONLY body
  mutation; NO mid-stream failover; `RouterState` counters balance on every
  exit path.
- The per-sandbox inference channel exists iff the recipe targets `proxenos://broker`
  (fail-closed on both backends); the host listener is loopback-only, gated by the
  Origin/Host allow-list, then by one key that only the operator can read (on by default;
  every route but `/healthz`; `future/0179`); NO_PROXY is injected, never assumed.
- One sandbox's inference channel holds at most 256 open requests, 256 MiB of
  request bodies and 288 HTTP/1 connections; a request over a limit waits up to
  30 s, then gets a 429. No limit for all sandboxes together, none on the host
  listener.
- A request body is checked whole by serde_json and never parsed into a tree;
  below its top level every byte goes out as it came; the key
  `$serde_json::private::RawValue` is refused. One body read at a time per
  sandbox, per mesh member and for the host listener.
- `route.decided` attribution is structural (an append-only payload field, not
  a kind); the resolver consumer set
  (`backend_probe`/`pool_calibrate`/`endpoint_dispatch`/`mesh_dispatch`) is
  append-only.
- ONE inference body cap (`proxenos_types::MAX_REQUEST_BODY_BYTES`) across all
  three planes, request AND response; the over-cap refusal is flavor-shaped.
- A known-but-down backend answers 503, never 404 (`future/0194`): a Local
  backend reading `Unreachable` here or on a present peer, gated as if up,
  with `Retry-After`; on an absent peer, the peer-unreachable 503 (not for
  `Any`); a class alias keeps the 404 (t13/33).

## Workflow conventions

- For any new milestone or non-trivial change, **propose a plan first** and
  wait for explicit greenlight; read [`docs/plan-template.md`](docs/plan-template.md)
  first: its **hard-requirement** blocks are warrant · disclosure · evidence
  (always) + data inventory · custody · approval surface · session plan (when due).
- After implementation, run the acceptance gate locally before claiming ready.
- A parallel batch follows [`docs/parallel-batch-protocol.md`](docs/parallel-batch-protocol.md):
  fan out to author, integrate into ONE branch; `main` still moves once.
- Merging to `main` (only through the merge queue, bar its documented
  rollback), local commit drafts and compaction:
  [`docs/build/agent-workflow.md`](docs/build/agent-workflow.md).
- **A deferral found during a phase is an owed item**
  (`docs/prds/<track>/owed/<phase>/`), never `docs/future/`; the close triages each.
- **A numbered normative item does not close without a per-item close-text
  line** (what shipped, the deviation, the pinning test *proved to
  discriminate*); a named test alone is not proof. A measured correction of a
  fact classifies EVERY prose-sweep hit (`docs/plan-template.md` §Evidence).
- **Exception: a fix no test can pin by design** (a build setting) closes with
  `pin none <reason>; run none`, its evidence written in the item; a fix a test
  could pin but does not stays Owed (`tools/tracker/README.md`, "The close line").
- A discrimination proof is a panoptest run, cited by run id and counts: a hand
  splice is a patch `git apply`'d, then `discriminate` (Linux-only pins: on a native-Linux devbox);
  a generator's mutant runs via `mutants-one-workspace`. A prose "red" proves
  nothing: zero-selected must read as an instrument error (`testing` skill).
- **Show the commit message for review before running `git commit`.**
- **A commit body says what changed and why**, the gate and CI results as
  printed, deps and deviations. A fact about a run elsewhere goes once into the
  record or owed item that needs it; the body points there. It names each
  changed file or group once, in a line or two, and does not restate what the
  code or its comments already say.
- **A fix for a bug that reached `main` names its origin**: an
  `Introduced-in: #NNN` trailer (the PR, or a commit when no PR; the scope
  stays as usual). `git log --grep '^Introduced-in:'` counts escaped bugs,
  which panoptest's metrics cannot: they measure tests getting stronger.
- **A commit resting on a ruling names it in a `Ruling: <id>` trailer**, and the PR
  carrying the change adds the ruling's entry as a fragment under `docs/decisions/pending/`,
  folded into `rulings.md` at the bump (entries immutable; paraphrase only). The ledger
  is a record, not a spec: look up one id, never read it whole.
- Run `/code-review` and other review workflows from a session on the tier
  just below the top (costliest) unless the review is what the budget is for:
  workflow agents inherit the session's model.
- **Explore model by task:** when a locate/list search is broad enough to
  delegate, spawn Explore with `model: haiku`, effort `high` (pinned); re-read
  what you act on, and treat its "doesn't exist" and "only these" as unverified.
  Behaviour, analysis and absence questions stay on the default model.
- **PR review**: post `/review [delta] [effort]` where
  `docs/build/review-process.md` sets one (PR open; each earned `delta`) without
  waiting for the operator; the round before each push and the threads after
  it are there too. A Fable review is the operator's call, and a third or
  later `delta` on one PR needs the operator's go-ahead.
- **Review question for every per-request resource** (connection, stream,
  task, permit, counter): where is it released on each exit path, and which
  test pins that release? (`RouterState`'s balance rule, generalized.)
- One commit per logical unit of work.
- **A background loop a session starts names its end** (a deadline or a stop
  command) and is confirmed stopped at session close; the SessionStart hook
  `.claude/hooks/orphan-process-report.py` names survivors to the next session.

## Code conventions

- **No premature abstraction.** No traits before a second implementer; no
  generic parameters before a second call site; no helper functions before a
  second user. Three similar lines beats a one-off macro.
- **No new or widened hand-written parser or reader** of a structured format
  (YAML, TOML, JSON, shell, logs, workflow or config text), in any repo or step,
  without the operator's approval, asked first with a well-maintained
  off-the-shelf option named. A hand lint over config text is fixed by its
  words, never hardened.
- Comments explain *why*, not *what*. Names carry the *what*.
- Flag new deps before adding. Already-registered `[workspace.dependencies]`
  entries are fine to wire in via `workspace = true`.
- `unsafe` only in `proxenos-ipc`, `proxenos-sandbox`,
  `proxenos-agent-entrypoint`, `proxenos-hcs`, `proxenos-avf`, and the two
  out-of-workspace C-interface shims `ios/mesh-cert-ffi` and `macos/proxenos-factor-ffi`; each
  block has a `// SAFETY:`.
- Every authored source file carries the SPDX + copyright header (CI `license`
  job).
- `time` crate (not `chrono`); RFC 3339 `Z` via
  `OffsetDateTime::now_utc().format(&Rfc3339)` — the audit hash and the
  `audit_entries.timestamp` column commit to the same byte string.
- Test fixtures in `src/` are named `Rig`, never `Harness` (a domain type).
- App-frontend conventions: `.claude/rules/app-frontend.md` (under `app/`).

## Tooling notes

- **sqlx without the compile-time query macros** (runtime API;
  `sqlx::migrate!` is fine). `Store::open` (and `Store::open_prepared`, its
  startup form) is the only migrations path; startup and every `proxd`
  subcommand that changes the state dir take the early lock beside the state
  dir first, then `daemon.lock` (tests: `tempfile::TempDir`), bar
  `proxd http-key renew`, which puts one whole file in place beside a running
  daemon; never bypass `SqliteAuditLog::open` (the genesis-hash check).
- **Property tests** live in `crates/<name>/tests/*_proptest.rs` (case count in
  code, `ProptestConfig::cases`; `PROPTEST_CASES` overrides; commit
  `proptest-regressions/`); table-driven twins live in `*_table.rs`. Both kinds
  should exist for any non-trivial invariant.
- **Run the full affected crate (or the workspace) before claiming the gate is
  green — never just `--lib`** (it skips `tests/*.rs`).

## Where to look

`README.md` (overview, crate layout, deps) · `docs/architecture/invariants.md`
and the per-subsystem deep-dives beside it · `principles.md` + `amendments/` ·
`docs/foundation/` (substrate summaries) · `docs/prds/*/README.md` (phase
plans) · `crates/*/README.md` · `docs/decisions/` (ADRs) ·
`docs/future/` (known minor issues; header schema in
`tools/tracker/README.md`) · `git log` + `git show <sha>`.
