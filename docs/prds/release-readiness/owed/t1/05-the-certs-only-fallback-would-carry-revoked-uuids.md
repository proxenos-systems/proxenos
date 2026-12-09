# owed/release-readiness/t1/05 — The §14 certs-only fallback would carry revoked uuids if the installed snapshot listed any
> **Status:** Fixed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** later-phase
> **Filed:** 2026-11-06 — PR #817's review (run 42162201654, finding 5), rr-w3-ceremony-fixes builder
> **Fixed:** PR #820 (2026-11-07) — merged at `d04b9e0f` (the date is UTC); the operator's ruled fix (rr-beta2-sync-13), the first candidate in the approved wording (rr-w3-ceremony-fixes-1): the re-root runbook's §14 opens with a STOP paragraph that reads `jq -e '.revoked_device_uuids | arrays | length'` from §3.2's record, expects `0`, and stops on any other answer or none (`040d3317`; the missing-field case hardened in `ce6a9e34`); deviation: the second candidate, a `compose-request` refusal of an `--existing` uuid that the installed snapshot lists as revoked, stays deferred to the first phone-driven revocation ceremony (rr-beta2-sync-13), and per rr-r6-t1-05-1 is its own owed item, `owed/release-readiness/t9/35`, so it outlives this dir's close; proof: §14 is the fallback W3 did not need, so the line has never run in a ceremony; read-only on 2026-11-15, the line answered `0` with exit 0 against W3's §3.2 record (`dump-old.json`, written 2026-11-13; W3's private record, cited, not copied); no pin: a manual runbook line.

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

Traced at `be3c0604` (the arbiter session):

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
