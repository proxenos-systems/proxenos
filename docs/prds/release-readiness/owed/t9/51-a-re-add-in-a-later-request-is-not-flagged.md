# owed/release-readiness/t9/51 — a removed member's endpoint re-added in a later request is not flagged
> **Status:** Fixed
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** Before the product's public App Store release; not a Gate BETA criterion, internal or outside (rr-859-tworequest-2)
> **Filed:** 2026-11-16 — rr-phone-compose-s2 (phone-side compose S2, PR 1, #859), from the operator's rulings rr-859-tworequest-1 and rr-859-tworequest-2; number assigned by proxenos-cf
> **Fixed:** PR #1120 (2026-12-27) — shipped ios/ProxenosRoot/ProxenosRoot/MembershipDiff.swift::lastHolders; deviation wider than the item (one history of every endpoint and key that a member gives up, by a change too, read in both roles), and it cannot name what was given up before the history starts, nor say that an older holder in the other role may be missing when only one is on record; pin ios/ProxenosRoot/ProxenosRootTests/RemovedMemberReadd.swift::aMachineRemovedEarlierIsNamed; run 20261228-022740Z-3698-000000 MET 0/1; applies when a request is reviewed on a phone whose record has a key history

## The gap

#1120 closed it. This is what was so before.

LLM Root's approval screen warned when a new entry re-added the endpoint of a member that the
same request removed, with a different capability key or none (rr-859-row-1, rr-859-row-2). It
looked only at the members that request removed. The phone's record kept nothing else to
compare against: a removed member left a tombstone holding only its id and last name
(`Baseline.Tombstone` in `ios/ProxenosRoot/ProxenosRoot/Baseline.swift`), with no endpoint
and no key.

So if one request removed a machine and a later request added its endpoint back with a
different key, or with none, the later request showed a plain "New machine — keys match no
current member". A key could be dropped or swapped across two approvals with no warning on
either screen. The engine does not refuse the path in either form (rr-keyless-b-1), before or
after the fix.

## What was built

Each signing records the endpoint and key that a member gives up, by a change or a removal, in
one history (`keyHistory` in the phone's record). The review looks up every new or changed
endpoint and key there and among the current members, in both roles, and names the last holder.
It warns and refuses nothing. The request decoder also refuses one member's endpoint as another
member's capability key (rr-operator-readd-later-3, rr-operator-readd-later-4).

## Limits

- What was given up before the history starts cannot be named: before the first request signed
  with the fix, up to and including the last one that an older app signed, or up to and
  including the first one signed after a loss of the record. Where nobody is named, the review
  says from which epoch on it holds earlier keys, or that it has no member list. The gap
  accrued until then: a tombstone from before the fix has no endpoint and no key.
  `docs/security-posture.md` keeps this limit.
- If a value was held in both roles and only one holder is on record, the review names that one
  and does not say that an older holder in the other role may be missing.
- Not run: a real device.

## Close

The item asked for the re-add warning in a later request in each case, pinned by tests for each
case and for a record written before the change, and proved through splices that remove the
stored state and its read. The tests are in `ios/ProxenosRoot/ProxenosRootTests/`, each splice is
one `discriminate-ios` run in a simulator:

- Key dropped, replaced, added, and unchanged: `aMachineRemovedEarlierIsNamed` in
  `RemovedMemberReadd.swift`.
- A record written before the change: `anEarlierBuildsRecordsAreReadAndWrittenBackTheSame` and
  `aRecordWithoutAHistorySaysSo` in `StoredRecordFormat.swift`.
- The stored state taken out: nothing recorded at a removal
  (`20261228-002523Z-89179-000000`), nothing recorded at a change
  (`20261228-002500Z-82795-000000`).
- Its read taken out: the review reads no entry of the history (`20261228-022740Z-3698-000000`).
- Its order changed: the oldest entry counts (`20261228-002616Z-6845-000000`), the history is
  asked before the current members (`20261228-002645Z-17752-000000`).

Each of the five failed its test, 1 selected and 1 failed. The run with the read taken out was
made after #1120 merged and is not among the 54 runs that #1120 lists; the other four are.
