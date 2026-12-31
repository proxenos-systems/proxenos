# owed/release-readiness/t13/230 — LLM Root does not hold a typed grant-set number against the signed files on the phone

> **Status:** Owed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** cost
> **Blocking:** Before the public App Store release of LLM Root (operator, 2026-12-30); not a Gate BETA
> criterion, internal or outside.
> **Filed:** 2026-12-31 — #1196, by reading

## The gap

If LLM Root has lost both its record of what it signed and the anchor beside it, the person enters two numbers: the last list and the last grant set that this root signed. `CeremonyEngine.sign` holds the list's number against the signed files that are still on the phone, and refuses one that is too low (`barringEpoch`, `enteredEpochTooLow`). It does not hold the grant set's number against them. It compares that number only with what the request says is installed and with what the person says is installed.

So if a person enters 6 and this root had signed set 7 already, the next grant set is signed as number 7 a second time, with other contents, and the phone says that it signed. The same number is also taken, and held against nothing, when the request does not touch the grant set. The phone then keeps it as its record and does not ask again.

A machine that has the first set 7 keeps it. It refuses the second one as a conflict, and a lower one as older, and says so once in its log and once in its audit log (`crates/proxenos-daemon/src/grants/install.rs`).

- The old set's permissions do not live on through this. On this path every machine gets a new identity, so they no longer count on a machine that has taken the new member list; and the only set that can be signed here is the empty one. On a machine that has not taken that list they still count, with the right number too.

- What stays: every later set is refused on such a machine until its number is higher than the old one's. As long as the phone's number is below the installed one, a request that names the installed number truthfully is refused on the phone too (`grantSeqBehindFleet`), and the app has no way to enter the number again. Until the number has passed the old one, no permission can be given or taken back.

## Bounds

- By reading. Nothing was run.
- It takes two lost records and a wrong number that the person enters. No other party can bring it about.
- If the request says that set 7 is installed, the signing is refused today (`grantSeqBehindFleet`). The gap is open
  when the request names a lower number, or does not touch the grant set.
- If the anchor is still there, the number comes from it, and a lower one that is entered does not count.
- A phone without the files of set 7 cannot know of it, before and after the fix.

## Candidate fix

Do the same as for the list: before the first signature, refuse if a listed folder of this root, or of one that cannot
be told, already holds the file with the number that is about to be signed or a higher one, also when the request does
not touch the grant set. The message is new text in the app and comes to the operator by name; the one for the list's
number is the model. The hint at the field says where to read the number: in the person's notes, and in Grants,
Sequence, on the machines.

1. The test: record and anchor lost, files of sets 6 and 7 on the phone, 6 entered: nothing is signed, and the message
   names 7. The same with a request that does not touch the grant set. With 7 entered, set 8 is signed.
2. `CeremonyEngine.swift` holds the order of the signing steps, and `SignedFiles.swift` moves the files. A change there
   is read whole.
