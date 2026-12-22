# owed/release-readiness/t11/03 — native Linux needs pidfd_open but no startup probe checks it
> **Status:** Fixed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** later-phase
> **Filed:** 2026-10-26 — PR #762's `/review high opus` (run 40226937176, F5), out of that PR's scope; arbiter ruling rr-t11-01-3; number claimed by proxenos-cf
> **Fixed:** PR #988 (2026-12-21) — shipped crates/proxenos-sandbox/src/backend/host_posture.rs::own_pidfd and Refusal::NoPidfd: proxd opens a pidfd on itself at startup, and without one every container create is refused unavailable with the fix, in both modes, named in the posture line and by proxenos-doctor sandbox; deviation none; pin crates/proxenos-sandbox::host_facts_reads_the_pidfd_probe, runs 20261222-011342Z-3487803-000000 MET 0/1 and 20261222-011354Z-3493026-000000 MET 0/1; pin crates/proxenos-sandbox::the_pidfd_probes_name_the_blocked_call, run 20261222-011308Z-3473094-000000 MET 0/1; pin crates/proxenos-sandbox::scenario_table, run 20261222-004001Z-3148402-000000 MET 0/1; pin crates/proxenos-sandbox::a_degraded_host_refuses_create_typed_before_allocating, run 20261222-004038Z-3163165-000000 MET 0/1; applies when proxd runs the native-Linux container tier


## The rollback half (shipped; the item stays Owed)

Operator ruling 2026-10-26 (option (b)) split this item: the rollback ships on its own, the probe/posture half stays owed here.

- **Shipped:** e9107c4c, 8f768021 and the #766 review-fix commit (2026-10-26) — after the row is inserted, a zero init pid or a failed `pidfd_open` no longer returns through `?`: `create`'s rollback (`roll_back_unsupervised`) closes the row ONLY on an observed death. For a positive pid it stops the container with destroy's production stop (`stop_container`: libcontainer's cgroup-scoped `kill(all=true)`, the bounded death watch, `delete` only once the init is observed dead); Dead closes the row `Killed { 9 }` and removes the three dirs first (as `close_with_stop` orders it, so a failed row write leaves the row ACTIVE with the dirs gone, for reconcile). Unconfirmed, Unaddressable and a non-positive pid (nothing to observe: `/proc/0` reads as dead, so no stop runs) leave the row ACTIVE with every dir for the next start's reconcile, with a WARN, and the caller's error adds that the sandbox may still be running and its row stays active for proxd's next start to reconcile; for a positive pid that reconcile retries the stop (through the libcontainer state, or the identity-checked cgroup, when either is readable by then) and otherwise orphans the row `backend_unreachable` and kills nothing, so on Unaddressable a container that is still running stays running unless that evidence has changed; a row whose pid is 0 reads as `pid_dead` there and is only `delete(true)`d (audited `pid_dead`). Until then the container has no supervisor and no wall-clock enforcement, and `destroy` on its id finds no active entry and returns without stopping it (`owed/release-readiness/t11/08`; the item's remaining probe half removes the repeated trigger on a host without `pidfd_open`). `Orphaned` is destroy's verdict, the operator's handle; this path is nobody's request, so it follows the wall-clock arm (rulings rr-t11-03-1, narrowed by rr-t11-03-5 after #766's review). The pending nonce and credentials are dropped on every exit, and no audit entry is written (no `sandbox.created` exists to close, the future/0155 rollback's precedent). Deviation: the seam is `cfg(any(test, feature = "test-seams"))`, not `cfg(test)` alone, lit for the crate's own integration binary by a self dev-dependency (the pattern proxenos-credentials, proxenos-grants and proxenos-ssh-agent-broker already use), because the live suite links the library without `cfg(test)` (the gortyn/phase-6 close text's enabler sentence gains a dated note). Residuals: the `insert_sandbox` error arm still kills without observing, so a kill that silently fails there leaves a container with no row, which reconcile cannot find (left untouched by ruling rr-t11-03-1); the future/0155 append-failure arm still orphans on Unaddressable (`owed/release-readiness/t11/07`; fixed 2026-10-29 in #773: the row stays ACTIVE with its entry); a non-death rollback's ACTIVE row is entry-less and unsupervised until the next start (`owed/release-readiness/t11/08`); the failed-row-write exit is unpinned. Pinned by the live `a_failed_pidfd_open_tears_the_container_down` (row `Killed { 9 }`, init dead, the three dirs gone, `assert_torn_down`, no `sandbox.*` entry; one user and session; under `PROXENOS_REQUIRE_LIVE_SANDBOX` a create that never reaches the arm fails it), red on odin under splice S1 (the arm back to `opened?`): `left: None`, `right: Some(Killed { signal: 9 })`; and by three hermetic pins on a fixture holding exactly what the arm holds (the row, the pending nonce and credentials, the three dirs), each asserting `!dead`, an empty `teardown_snapshot`, every dir kept, the row ACTIVE and no terminal event: `an_unconfirmed_create_rollback_keeps_the_row_and_the_state_for_reconcile` (red under S6, Unconfirmed read as a death: `assertion failed: !dead`), `an_unaddressable_create_rollback_keeps_the_row_and_the_state_for_reconcile` (red under S4, Unaddressable read as a death: `assertion failed: !dead`) and `a_zero_pid_create_rollback_observes_nothing_and_keeps_the_row` (red under S5, the zero-pid guard disabled: its stop stub panics, "a zero pid must not reach the stop"; and under S2, the dirs removed ahead of the non-death return: "…/sandboxes/<id> is reconcile's to remove"), each hand-spliced on odin.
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
