# future/0067 — fleet rollback drill (or a dedicated testing fleet)

> **Status:** Open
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
