# owed/release-readiness/t1/05 — The §14 certs-only fallback would carry revoked uuids if the installed snapshot listed any
> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** later-phase
> **Filed:** 2026-11-06 — PR #817's review (run 42162201654, finding 5), rr-w3-ceremony-fixes builder

*2026-11-06, ruled by the operator (rr-beta2-sync-13): severity low; it does not block W3 by itself. The fix is a §14 STOP line (the operator approved the exact wording, rr-w3-ceremony-fixes-1); the `compose-request` code refusal is deferred, below.*

## The gap

`../../reroot-runbook.md` §14 (the same-root certs-only re-mint) builds its
request from every `dump-old.json .members[].device_uuid`, each passed as
`--existing`. `members[]` is the unfiltered view: it includes
revoked-but-carried certs (`spikes/iroh-mesh/examples/dump_members.rs`, the
module doc; the runbook's §3.2 says the same). The composer's revoked skip
covers only `--new-root` (`spikes/iroh-mesh/src/bin/mesh_root.rs` ~:387-400;
`--transition` keeps B4's recorded hand-strip and passes no revoked list), so
on this path nothing leaves a revoked uuid out of `--existing`.

## Bounds

Traced at `be3c0604` (rr-arbiter-session):

- The phone's FFI signs snapshots with NO revocation list
  (`ios/mesh-cert-ffi/src/lib.rs` ~:430-433: "Revocation is deliberately
  absent from the ABI"), so a phone-signed installed snapshot lists none, and
  §3.2's `revoked_device_uuids` reads empty on the house fleet.
- The phone's preflight refuses a tombstoned or non-member `existing` uuid
  (`ios/ProxenosRoot/ProxenosRoot/CeremonyEngine.swift` ~:73-84), so a uuid
  the phone already tombstoned is refused at import.

The gap opens when an installed snapshot first carries a revocation list.

## Candidate fixes

- A §14 STOP line: if §3.2 recorded any `revoked_device_uuids`, stop. (The
  ruled fix.)
- A `compose-request` refusal of an `--existing` uuid that the installed
  snapshot lists as revoked. DEFERRED (rr-beta2-sync-13) to the first
  phone-driven revocation ceremony, the trigger the FFI's comment records:
  before it no installed snapshot carries a revocation list.
