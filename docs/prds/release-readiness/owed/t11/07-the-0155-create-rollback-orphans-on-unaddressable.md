# owed/release-readiness/t11/07 — future/0155's create append-failure arm orphans on Unaddressable on a non-operator path
> **Status:** Fixed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** later-phase
> **Filed:** 2026-10-26 — PR #766's `/review medium opus` (run 40438224814, finding at native_linux.rs:1067) raised it for the t11/03 rollback; this is the same shape in the arm #766 leaves unchanged; arbiter ruling rr-t11-03-5; number claimed by proxenos-cf
> **Fixed:** PR #773, bcc098b5, f9878d74 and e3f866fc (2026-10-29) — merged 8265f17c; the item's first candidate fix, as the Shipped section below states: `close_with_stop` takes a `CloseFor`, and create's future/0155 rollback (`roll_back_failed_append`) passes `CreateRollback`, so on Unaddressable it claims nothing, tears nothing down and keeps the row ACTIVE with its entry and both dirs for its supervisor and wall clock, while `destroy()` still orphans; the rollback forfeits the pending handshake before the stop; deviation: none. Pinned by `backend::native_linux::tests::an_unaddressable_create_rollback_keeps_the_sandbox_for_its_supervisor` (`proxenos-sandbox`, `cfg(target_os = "linux")`), proved to discriminate on odin (record T13s) in a tree that equals main 024850cb at every path outside `.claude/` and `.codex/` (the staged tree, compared at 17:31 PST after both runs, with the splice reversed and the base sha confirmed, read MISMATCH: those folders' 33 tracked paths were not staged; the tree at run time is inferred from that comparison and the staging, not measured then; `results/transcripts/T13s/odin/treecheck/`; owed/release-readiness/t9/64): splice A (`8181d91492bb35aa`, the rollback passes `CloseFor::Destroy`) discriminate `20261118-011102Z-2828988-000000` MET, 1 selected / 1 failed, first at `native_linux.rs:4958` (the caller's "may still be running" suffix missing); control `20261118-011016Z-2814289-000000` VIOLATED, 1 selected / 1 passed. The odin tree has no `.git` (staged as remote-gate stages it), so neither run records a head or a dirty flag, and `proof_table_check.py` v6.3 reads DIFF on exactly those fields (and the index pair that follows from them), every other field matching: the rows are read row by row; the patch was applied there at the spliced sha recorded on mac-dev and reversed to the base sha. A first odin attempt read instrument_error (cargo-nextest not on PATH: the toolchain env was not sourced), kept in the record. Residuals as the Shipped section states (the live create path is not driven on Unaddressable; owed t11/09 and t11/10).

## Shipped

Arbiter rulings rr-t11-07-0 (the plan), rr-t11-07-1 (the suffix's gating), rr-t11-07-2 (Status stays Owed) and rr-t11-07-3 (the suffix's text), operator present, recorded in the arbiter's questions file (`.claude/rr-questions.md` in the primary checkout, outside the tree, as for t11/03's rr-t11-03-* rulings); provisional pending the PR's review round.

Dated (2026-11-17): the operator decided the fate rr-t11-07-2 left to the close triage and closed the item Fixed (rr-owed-verify-fates-1).

- **Shipped:** bcc098b5 (2026-10-29). `close_with_stop` takes a `CloseFor` (`Destroy` | `CreateRollback`). `destroy_with_stop` passes `Destroy`, and its Unaddressable outcome (`Orphaned`, teardown, both dirs removed, `sandbox.destroyed`) is byte-unchanged. `create`'s future/0155 append-failure arm passes `CreateRollback` (since the delta, through `roll_back_failed_append`): on Unaddressable it takes the Unconfirmed exit — nothing claimed, no teardown, no dir removed, the row ACTIVE with its active entry, an INFO (the stop's "NO kill issued" WARN stays the close's one WARN; the arm's own WARN on `Err` still fires) and an internal `Err` naming "no kill issued", which the rollback's WARN carries; the caller reads the suffix below (the pinned text). Because this arm runs after the entry, attribution, accept loops and supervisor exist, the kept entry keeps the pidfd observer, the wall-clock arm (its own Unaddressable retry) and `destroy` on the sandbox, so t11/08's entry-less shape does not arise here and the Bounds' question about the supervisor after `teardown` is moot (no teardown runs). While the entry is still present after the close's `Err` (Unconfirmed or Unaddressable), `create`'s caller reads "audit append: <e>; sandbox <id> may still be running; its row stays active for its supervisor and wall clock"; the claimed-then-row-write-failed `Err` (sandbox stopped, entry gone) keeps the bare "audit append: <e>". The kickoff's "same suffix as #766" is met as the same disclosure in text that is true for this arm (rr-t11-07-1/-3). The rollback appends no audit event, as before (no `sandbox.created` to close); the kept entry is closed later by the supervisor or the wall-clock arm (`sandbox.unexpected_termination`) or by an operator destroy (`sandbox.destroyed`), each for a sandbox with no `sandbox.created` (future/0155 now names this third path). No normative text changed: CLAUDE.md's "unaddressable destroy is `Orphaned`" and invariants.md's destroy text describe `destroy()`, unchanged; the rollback now reads Unaddressable as invariants.md's wall-clock arm does. Deviation: none.
- **Review rounds** (#773 `/review high fable`, run 40939116507, then its delta, run 40942633156; rulings rr-t11-07-6 and rr-t11-07-8, provisional pending the narrow delta): the future/0155 arm's body is `roll_back_failed_append`, a method with an injectable stop (the shape of `roll_back_unsupervised`). BEFORE the stop it unregisters the egress entry and drops the sandbox's pending handshake nonce and credentials (`forfeit_pending_handshake`, which every create failure path now shares), then runs the `CreateRollback` close. So a hello that arrives after the forfeit cannot complete, and no `CredentialEnv` is sent to it. A hello that took the nonce before the forfeit ran (at any point before it) keeps its control channel, and is sent its `CredentialEnv` only if it also took the credentials before the forfeit, as on every future/0155 path. Before this PR the Unaddressable outcome tore the pending handshake down with everything else, and the Unconfirmed rollback kept it (pre-existing). Round 1 first put the forfeit inside `close_with_stop`, after the stop; the delta found that a hello could land in the stop's ≤5 s window, and it moved out, ahead of the stop. `close_with_stop` and `destroy` keep main's behaviour except for `CloseFor`'s Unaddressable arm. Assumed, not checked: whether the handshake's `use_handle_from_sandbox` would refuse anyway once `recipe_launch` revokes, and what the entrypoint does when its hello is refused. Firecracker's twin is `owed/release-readiness/t11/09`.
- **Pinned by** hermetic tests on the `register_live_sandbox` fixture, through `roll_back_failed_append` with injected stop evidence:
  - `an_unaddressable_create_rollback_keeps_the_sandbox_for_its_supervisor` and `an_unconfirmed_create_rollback_keeps_the_sandbox_for_its_supervisor`: the caller's suffix ("may still be running"), the stop RAN with the pending nonce and credentials both already gone, the active entry PRESENT, row ACTIVE, the bundle and container-root dirs kept, egress unregistered, the nonce and credentials gone, no terminal event;
  - `an_observed_create_rollback_closes_the_row_and_says_only_the_audit_error`: an observed death closes the row `Killed { 9 }`, with the bare audit error;
  - `an_unaddressable_destroy_still_orphans_beside_the_rollback`: the same Unprovable evidence through `destroy_with_stop` gives `Ok`, row `Orphaned`, entry and both dirs gone, `sandbox.destroyed`.
  Each is proved to discriminate by hand splice on odin at the round's head:
  - S8, the forfeit removed, and S9, the forfeit moved after the close: both keep-tests red (at the stop `Some((true, true))`, not `Some((false, false))`); S12, only the credentials' removal moved after the close: both red (`Some((false, true))`); S13, the close skipping the stop for a rollback: all three rollback tests red (the two keep-tests on `None`, the stop never ran);
  - S10, the suffix's entry-present gating inverted, and S11, `CloseFor` ignored: red on the suffix (S11 on the Unaddressable test only);
  - S2, the rollback reading Unaddressable as a death: the Unaddressable test red;
  - S3, destroy passing `CreateRollback`: the destroy test red ("an unaddressable destroy orphans and returns Ok").
- **Residuals:** the live create path is not exercised on Unaddressable (it needs the libcontainer state to fail to load moments after start; the hermetic pins drive the same method with injected evidence). The sandbox runs without its egress policy until it ends (unregistered before the close, as for an Unconfirmed rollback, future/0155's stated residual; fail-closed). A hello that took the nonce before the forfeit keeps its control channel (above); gating the handshake on create's completion is `owed/release-readiness/t11/10`.

## The gap

The rule this touches is CLAUDE.md §Sandboxing: "`TerminationReason` is
observation-based … unaddressable destroy is `Orphaned`, never `Killed`".
`Orphaned` is destroy's verdict: a destroy is the operator's handle on the
sandbox. A path nobody asked for keeps the row ACTIVE on the same evidence.
That is the wall-clock arm's reading, as stated in `close_with_stop`'s comment
(`crates/proxenos-sandbox/src/backend/native_linux.rs`, the `DestroyOutcome::Unaddressable` arm of `close_with_stop`).

`NativeLinuxBackend::create` runs a rollback when its `sandbox.created` append
fails (future/0155: the arm in `create` that follows the `sandbox.created` append and calls `close_with_stop(sandbox_id, Self::stop_container)`). That rollback is
`close_with_stop`, destroy's own gated close. On `Unaddressable` it:
- closes the row `Orphaned`;
- tears down the host state;
- removes the bundle and container-root dirs.

`Unaddressable` means the libcontainer state did not load and the pid's
cgroup could not be proved to be this sandbox's, so no kill was issued. A
container still running at that point is then left with no ACTIVE row. The
next start's reconcile walks only ACTIVE rows, so it never finds that
container.

#766 fixed the same shape in the t11/03 rollback, which now closes a row only
on an observed death (ruling rr-t11-03-5). It left this arm unchanged by that
ruling: the arm's `Orphaned` mapping was ruled with the operator's non-veto,
so it is reconsidered here, not patched in passing.

## Bounds

- Reaching it needs two faults at once:
  - the `sandbox.created` append fails;
  - the stop that follows finds nothing addressable. `Container::load` fails
    on a container that started moments earlier, AND the cgroup identity
    check refuses.
- The sandbox is confined throughout. No run becomes unconfined.
- Keeping the row ACTIVE (the candidate fix below) buys a retry, not a
  kill: the next start's reconcile kills through the libcontainer state, or
  the identity-checked cgroup, only when either is readable by then;
  otherwise it orphans the row `backend_unreachable` and kills nothing.
- The supervisor is already spawned in this arm. Whether it still observes
  the init's exit after `teardown` has removed the entry is not checked here.

## Candidate fixes

- Give the append-failure arm the t11/03 rollback's reading. On a
  non-operator close, `Unaddressable` keeps the row ACTIVE with every dir for
  reconcile. That means a close-with-stop variant, or a flag, so that only
  `destroy()` orphans.
- Or keep the arm as it is and state the residual in future/0155's record.
