# owed/release-readiness/t1/07 — #820's last review rounds: minors in the re-root runbook, the rehearsal and the T1-03 record
> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** second-opinion
> **Gate:** before W3
> **Filed:** 2026-11-06 — PR #820's narrow review over `10124154..0ea1c2f8` (run 42319682495) and the small round over `0ea1c2f8..b459b731` (run 42322402868), rr-w3-ceremony-fixes builder (rulings rr-w3-ceremony-fixes-9, -10, -12)

*Filed as one item by ruling (rr-w3-ceremony-fixes-9, -10): after #820's review cap, the late rounds' minors are ONE owed item, not more fixes, gated before W3 (the operator's call). Of the narrow round's ten findings, g9 (an unchecked `E2` reaching fsn1's shell) was ruled a MAJOR candidate and fixed in #820 (`b459b731`), and g4 was not a gap (an unmerged record corrected before merge); the other eight are below (1–8), with the two minors of the small round over `b459b731` (9–10; its k1 was ruled MAJOR and fixed in #820, and its k7, a simplification, was below the severity floor).*

## The gap

The findings, against `0ea1c2f8` (paths relative to the repo root):

1. **The pre-R4b reachable case is stated as a rule.** `docs/prds/release-readiness/README.md`'s W3
   paragraph says that before R4b, with the service reachable, a seat "was admitted in the new
   root's slot instead". `docs/future/0215-voucher.md` records that as one run, where the boot
   refresh minted the new voucher before the relay connected. A slower refresh could seat it in
   the old slot.
2. **Two measurements are merged into one claim** (the PRD paragraph). "(8a's case)" and "with
   the entitlement service unreachable" are attached to "R4b's own repro", but future/0215's
   repro installed the new-root voucher through `RelayAuthClient::set` and records no
   reachability condition. In the unreachable case no later new-root voucher could be minted.
3. **The same merge in `reroot-runbook.md` §8 step 3** ("a seat admitted on the old voucher with
   the service unreachable stayed in the old root's slot: in R4b's repro …").
4. **§3.6's refusal is silent** (`reroot-runbook.md` §3.6). When the `C` guard refuses, the
   chain prints nothing and leaves any earlier `fsn1-agora-paths.txt` in place, which §3.6's
   "EXPECT two lines" could then read. §10 re-derives and re-checks `C` and fails closed.
5. **8b's reference voucher pick** (`tools/reroot/rehearse-loopback.sh` 8b). It is resolved with an
   unbounded `find … | head -n 1`, with no empty-result check, while 8a uses a glob. The fix
   is to resolve it once, before 8a, and reuse it.
6. **`not_same_file` treats a cmp error as success** (the rig's helper). A missing reference
   file (cmp exit 2) passes the check. The reference was copied from that same path a few lines
   earlier under `set -e`, so the case does not arise today.
7. **The rig's header and §15 step 8 do not mention 8b's new cache assertion.** Only the step-8
   comment and the T1-03 README do.
8. **The T1-03 record says "inside the coordinator's lock window" without a citation.** The
   grant is the coordinator's ledger (16:22–17:30 PST); the record cites no lock log.
9. **§10's EXPECT gives the wrong cause for an empty `E2`** (`reroot-runbook.md` §10). "An
   empty one means a record is not in the expected form" also covers `E2`, which comes from
   §7's record, not §3.6's; the cause for an empty `E2` is that §7's record is missing.
   (#820's small round, run 42322402868, k4.)
10. **The `E2` stand-in rows are folded into the path-change re-check sentence** (§10's
    checked-note). They came from later, separate stand-in rounds (the `E2` guard, then the
    verify link), and the sentence does not name the zsh control result (k6).

## Bounds

Docs and the rehearsal rig only. No daemon code is involved. None of the findings changes what
an operator is told to do at W2 or W3: §8.3 still says to clear the voucher, §10's refusals
still precede any change on fsn1, and the rehearsal passes on the cited head.

## Candidate fixes

- 1–3: state the two pre-R4b measurements separately. R4's 8a: service unreachable, admitted
  in the old slot. R4b's repro: a later new-root voucher installed directly did not move it
  within 20 s. Call the reachable result one run that raced, not a rule. The live text is the
  operator's to approve.
- 4: end §3.6's chain with `|| echo REFUSED: stop and ask`, and remove or rename a stale record
  first.
- 5–6: resolve the A voucher path once, before 8a, checked non-empty; make `not_same_file`
  require a readable reference file.
- 7: add 8b's cache check to the rig's header and §15 step 8.
- 8: cite the grant (the coordinator's log) or drop the claim.
- 9: give an empty `E2` its own cause ("§7's record is missing").
- 10: one dated sentence of its own for the `E2` rounds, with the zsh control result.
