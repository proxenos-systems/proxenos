# future/0067 — fleet rollback drill (or a dedicated testing fleet)

> **Status:** Resolved
> **Kind:** hardening
> **Blocking:** **Track Apple-team cutover + the beta ring (T1+T2)** of the release-readiness PRD
> (docs/prds/release-readiness/README.md, hoisted 2026-10-06), where it is
> answered by the beta ring's dress rehearsal on the test mesh. The epoch-17
> rollback window closed 2026-08-10 (kits deleted on the operator's word after
> B5), so the fleet's staged rollback flow — per-seat binary swap + snapshot
> reinstall + the fsn1 gate restore — retired without ever being EXERCISED: B4
> went cleanly enough that no kit was used. Operator-stated intent from the
> window-close decision: rather than ever rolling back across an identity
> boundary again, either drill the mechanical flow on a same-format epoch or
> stand up a dedicated testing fleet so flag-day rehearsals stop borrowing the
> production fleet. Natural trigger: before the next flag-day-shaped change (a
> cert/snapshot format v4, a coordinator migration). The early-September
> validity-refresh ceremony is NOT one — same format, ordinary epoch advance.
> **Resolved:** release-readiness/W2 (2026-11-11) — the second shape below, a testing fleet. In the
> re-root rehearsal on the test mesh, one macOS seat went back from the new root to the old one and
> then forward again; both passed. Deviation: no older program version was put back, and the relay's
> rollback was not tried. pin none a drill leaves no code; run none. Closed 2026-12-23 on the
> operator's decision (rr-recheck-gates-2). See "Closed" at the end.

The B4 runbook (§12) distinguishes fleet rollback (binaries + retained
snapshot; sound within one format generation) from a phone-baseline restore
(an identity reset, never rollback). Only the first is drillable, and it has
now never run end-to-end. Two shapes discussed at the window close:

- **A rollback drill**: on one expendable seat (a `-dev` selfhost), stage a
  kit the way §3 did, advance an epoch, then execute the restore path and
  measure what breaks — exercising the same-format case the runbook's §12
  describes, without an identity boundary in play.
- **A dedicated testing fleet**: a second root (its own phone baseline or a
  YubiKey signer, [`future/0063`](./0063-yubikey-recovery-signer-track.md))
  with two or three disposable seats,
  so future format flag-days rehearse the full compose→approve→cutover→
  rollback arc without touching production identities. Subsumes the drill
  and de-risks every future ceremony change, at the cost of standing
  infrastructure.

Either satisfies the intent; the testing fleet is the durable version. Not
scheduled — record here so the intent survives the session that decided it.

## Closed (2026-12-23)

The release-readiness W2 rehearsal ran the drill on 2026-11-11, on the test mesh: a separate fleet
with its own root, so no production identity was in play. The steps were those of the re-root
runbook (`docs/prds/release-readiness/reroot-runbook.md`): the switch to the new root (§8), the
rollback (§13), then the switch again.

- **Result:** on 2026-11-11 one macOS test seat went back to the old root and then forward to the
  new one. Both passed. The runbook's as-run note (§15) says so too.
- **Not covered:** going back to an older program version on a seat, and the relay's rollback (the
  gate restore on the relay's side). The other test seats only went forward.
