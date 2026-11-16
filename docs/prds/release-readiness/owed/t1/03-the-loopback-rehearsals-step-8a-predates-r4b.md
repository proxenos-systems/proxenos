# owed/release-readiness/t1/03 — The loopback rehearsal's step 8a still expects the old root's voucher to be admitted
> **Status:** Fixed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** later-phase
> **Filed:** 2026-11-05 — PR #817 (the beta-2 ← main sync), rr-beta2-sync builder
> **Fixed:** PR #820 (2026-11-07) — merged at `d04b9e0f` (the date is UTC); the operator's ruled fix (rr-beta2-sync-13), the first three candidates: `tools/reroot/rehearse-loopback.sh` step 8a asserts R4b's outcome (the seat's WARN that the cached relay voucher is not presented at the first bind, agora's `missing voucher` deny, the withheld voucher removed, no admission in slot A or B), 8b asserts the slot-B admission with the A voucher withheld and then gone from the cache, and `cleanup()` removes the socket base with `rmdir` only (`f8f8af0f`, `ce6a9e34`, `e8a70a23`); the runbook's §8 step 3 and §15 step 8 and the PRD's W3 paragraph are rewritten from the re-measurement in the operator-approved wording (rr-w3-ceremony-fixes-1, -7, -8; `6dc86390`, `9e9f76db`); deviations: the pre-R4b old-slot admission is stated only with the entitlement service unreachable, a condition the first approved sentences had dropped (`9e9f76db`), and the fourth candidate (classify every prose-sweep hit) has no record in the tree, so it is not claimed; proof: the rehearsal on `e8a70a23` (tree `c79b24a4`), mac-dev, 2026-11-06 16:37 PST, PASS steps 1–11, 39 OK lines, no socket dir left (`../../results/transcripts/T1-03/rehearsal-e8a70a23.txt`), where the pre-fix rig failed at 8a in all three runs of 2026-11-05 (the gap below); no splice: a manual rig, and its run is its evidence.

*The severity (medium), whether this gates W3 (the arbiter recommends it does), the runbook wording and the fix are the operator's calls, pending; medium is the filer's proposal.* *(Ruled 2026-11-06: the dated note below.)*

*2026-11-06, ruled by the operator (rr-beta2-sync-13): severity medium; it gates W3. The fix is the first candidate list below: 8a flipped to R4b's outcome, 8b–11 re-run and recorded, the runbook's §8 step 3 and §15 step 8 and the PRD's W3 sentences rewritten from the new measurement (the operator approved the exact wording, rr-w3-ceremony-fixes-1), and the socket base removed in `cleanup()`. The step count: the earlier runs' 22 OK lines are steps 1–7 plus step 8's lock release, so "passed steps 1–7" stands. The wording changed by #820's review round 1 and its delta was approved too (rr-w3-ceremony-fixes-7, -8).*

*2026-11-06: steps 8b–11 were measured after the fix, PASS 1–11 (`../../results/transcripts/T1-03/`); 8b with the old voucher put back. The "never ran" below is the filed text, kept.*

## The gap

`tools/reroot/rehearse-loopback.sh` (R4's loopback proof, run again by W3)
fails at step 8a on beta-2 itself. Measured 2026-11-05 on mac-dev, three runs
(cited by tree):

- Twice on #817's merged tree (`5ec2b039`, head `a4854cda`).
- Once as the control, on beta-2 `142a1fdf` exactly, in a clean detached
  worktree with its own build.

Each run passed steps 1–7, then failed:

    FAIL  timed out after 60s waiting for: 8a: entitlement service unreachable,
          seat2 (root B on disk, A voucher cached): admitted in slot A

Steps 8b–11 never ran, so they are unmeasured on either tree.

The cause is R4b (`docs/future/0215`), commits `1802a2bb`, `9b7a3823` and
`63d0191a` (2026-10-11). On the beta integration line, the rehearsal entered
at `81143ba8` (#586, 2026-10-12 00:38 PDT) and R4b at `119917af` (the main
merge carrying #585, 2026-10-12 01:28 PDT), 50 minutes later. The rehearsal
was not re-run after that, and its 8a expectation was never updated for R4b.
At boot, the seat judges the cached voucher against the root it pinned. A
voucher for another root is "not presented at the first bind" (the code is at
`crates/proxenos-mesh/src/supervisor.rs` at the R4b comment). Each run showed
the same evidence:

- seat2's log has `WARN mesh: the cached relay voucher is not presented at the
  first bind reason="it names another mesh root"`;
- agora records only `entitlement_deny … "missing voucher"` for seat2's
  endpoint.

The trap 8a was built to show, a forgotten voucher clear seating a switched
seat in the old root's slot, is closed by R4b. The rehearsal still asserts the
pre-R4b outcome (`allowed_in "$EP2" "$HASH_A"`).

Stale prose stating the pre-R4b result:

- `../../reroot-runbook.md` §8, the "Why the clear is not optional"
  paragraph: "Measured on loopback (§15 step 8): with the entitlement service
  unreachable, a seat restarted on the new root with the old voucher was
  admitted in the old root's slot (8a)".
- §15 step 8: "with the entitlement service unreachable it was admitted in
  slot A (8a)".
- The rehearsal's own step-8 comment.

- `../../README.md`'s W3 paragraph (the cached-voucher sentences): "Measured
  on loopback (R4's rehearsal, step 8): with the entitlement service
  unreachable, a seat restarted on the new root with the old voucher was
  admitted in the old root's slot (8a)". It frames the trap as "a proxd
  without R4b's guard", but the measurement it cites does not reproduce on
  either tree.
- The R4 commit `99abfde5`'s body states the same 8a result. That is
  history, so it is not edited.

No R4 close text or `results/` record cites the step-8 measurement (checked
2026-11-05 at `78cfe913`). R4 has only its done-when line in the PRD's
§First milestones, and `results/` holds no R4 record. So no closed claim
needs a dated note. Whatever cites 8a when R4 closes takes this item's
re-measurement.

## Bounds

The behaviour is the safer one: the stale voucher is withheld, the managed
relay denies, and the seat waits for this root's voucher. The gap is in the
evidence and the prose. W3 runs this rehearsal and the runbook, and both still
describe and assert the old behaviour. Nothing here was caused by #817: the
control on `142a1fdf` fails identically, and the R4b code is byte-identical
on beta-2 and main.

## Candidate fixes

- Flip 8a to R4b's outcome: no admission in slot A, plus the WARN line and
  the `missing voucher` deny, then re-run 8b–11 and record them. 8b may also
  move: with the voucher withheld, the seat's admission into slot B depends on
  the boot refresh alone.
- Rewrite the runbook's §8 clear-rationale paragraph and §15 step 8 from the
  new measurement. Keep the clear as defence in depth, but stop naming the
  trap as measured.
- The rig's EXIT trap kills its pids but never removes the per-seat socket
  base (`mktemp -d /tmp/rr-sock.XXXXXX`), so every run leaves one
  `/tmp/rr-sock.*` directory behind (#817's review, finding 9). Add its
  removal to `cleanup()`.
- Classify every prose-sweep hit ("admitted in the old root's slot",
  "slot of the voucher's root", "the trap") per plan-template §Evidence.
