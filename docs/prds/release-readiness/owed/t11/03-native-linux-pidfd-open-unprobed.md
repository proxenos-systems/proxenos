# owed/release-readiness/t11/03 — native Linux needs pidfd_open but no startup probe checks it
> **Status:** Owed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** later-phase
> **Filed:** 2026-10-25 — PR #762's `/review high opus` (run 40226937176, F5), out of that PR's scope; arbiter ruling rr-t11-01-3; number claimed by proxenos-cf


## The rollback half (shipped; the item stays Owed)

Operator ruling 2026-10-26 (option (b)) split this item: the rollback ships on its own, the probe/posture half stays owed here.

- **Shipped:** e9107c4c (2026-10-26) — after the row is inserted, a zero init pid or a failed `pidfd_open` no longer returns through `?`: `create` stops the container with destroy's production stop (`stop_container`: libcontainer's cgroup-scoped `kill(all=true)`, the bounded death watch, `delete` only once the init is observed dead) and closes the row on what `classify_destroy` observed — `Killed { 9 }` on a dead init, `Orphaned` when nothing was addressable, and on an unconfirmed stop the row stays ACTIVE with every dir for the next start's reconcile (WARN); the pending nonce and credentials are dropped in every case, the three dirs only on an outcome that closes the row (removed before the row write, as `close_with_stop` orders it, so a failed write leaves the row ACTIVE with the dirs gone, for reconcile), and no audit entry is written (no `sandbox.created` exists to close, the future/0155 rollback's precedent; arbiter ruling rr-t11-03-1); deviation: the seam is `cfg(any(test, feature = "test-seams"))`, not `cfg(test)` alone, lit for the crate's own integration binary by the workspace's first self dev-dependency, because the live suite links the library without `cfg(test)`; residual: the `insert_sandbox` error arm still kills without observing, so a kill that silently fails there leaves a container with no row, which reconcile cannot find (left untouched by ruling rr-t11-03-1); pinned by the live `a_failed_pidfd_open_tears_the_container_down` (row `Killed { 9 }`, init dead, the three dirs gone, `assert_torn_down`, no `sandbox.*` entry), proved to discriminate on odin by splice S1 (the arm back to `opened?`): red at the row assertion, `left: None`, `right: Some(Killed { signal: 9 })`; and by the hermetic `an_unconfirmed_create_rollback_keeps_the_row_and_the_state_for_reconcile` (row ACTIVE, the three dirs kept, the pending nonce and credentials dropped), red on odin under splice S2 (the dirs removed ahead of the Unconfirmed keep: `left: (false, false, [false, false, false])`, `right: (false, false, [true, true, true])`), and `an_unaddressable_create_rollback_orphans_the_row_and_releases_the_state`, red under splice S3 (Unaddressable mapped to `Killed`: `left: Some(Killed { signal: 9 })`, `right: Some(Orphaned)`); the failed-row-write exit (a WARN, the row left ACTIVE) is unpinned.
- **Still owed:** the posture-line reason and the typed refusal: no startup probe checks `pidfd_open`, so a host without it is offered the container tier and every create starts a container, then fails with the untyped `SandboxError::Backend("pidfd_open: …")` (now rolled back).
## The gap

The rule this touches is CLAUDE.md §Sandboxing: "A host missing a probed
prerequisite refuses create typed (`unavailable` + the fix), named in the
startup posture line — never a silent unconfined run."

The native-Linux backend opens a pidfd for every sandbox's init right after
libcontainer's `start()`, and its supervisor watches that pidfd
(`crates/proxenos-sandbox/src/backend/native_linux.rs:848`,
`pidfd_open(pid, PidfdFlags::NONBLOCK)`). No startup probe checks for it. On a
host where `pidfd_open` with `PIDFD_NONBLOCK` is unavailable, the startup
posture line offers the container tier anyway, and every create starts the
container and then fails with an untyped `SandboxError::Backend("pidfd_open:
…")`. That happens on:
- a kernel below 5.10, because of the flag (pidfd_open(2));
- a seccomp profile that blocks the call.

The Firecracker backend had the same gap. PR #762 closed it there with
`probe_pidfd`, a fourth check in its `tier_decision`, so the micro-VM tier is
absent with a named reason.

## Bounds

- Before the rollback half shipped (above): the create returned an error,
  but the container was already running: `pidfd_open` follows
  `start_container` (:710) and `insert_sandbox` (:800) and returned through
  `?` with no rollback, so the sandbox stayed up, confined but untracked (an
  ACTIVE row, no supervisor, no wall-clock, no attribution; the pending nonce
  and credentials not dropped) until the next start's reconcile killed it. It
  was not an unconfined run.
- The gap is the missing posture-line reason and the untyped error; the
  missing rollback has shipped (above).
- The container tier is off unless opted in (ADR 0038).
- Rootless is the shipped mode (ADR 0008). ADR 0008's kernel discussion
  starts at Linux 5.19 (`docs/decisions/0008-rootless-by-default.md:62`).
  Whether any supported host sits below 5.10 has not been checked. A
  seccomp-restricted host (a container, a hardened profile) can lack the
  call on any kernel.

## Candidate fixes

- (Shipped, above.) Roll back on the failure as the `insert_sandbox` error arm does (kill and
  delete the container, drop the pending nonce and credentials) and record the
  row's end, alongside either fix below.
- Reuse `probe_pidfd`'s shape in native Linux's startup probe set: a
  `pidfd_open(getpid(), NONBLOCK)`, with no `waitid` needed there, so that the
  posture line names the missing prerequisite and create refuses typed. If
  the two backends then share the probe, that meets the no-premature-
  abstraction rule: it would have two users.
- Or map the create-time failure to the typed `FeatureUnsupported` with the fix
  text, and leave the posture line silent. That is smaller, but it leaves the
  invariant's posture-line half open.
