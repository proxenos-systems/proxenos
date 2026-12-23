# future/0131 — the approval surface after the first renewal-shaped ceremony

> **Status:** Open
> **Kind:** defect
> **Severity:** low
> **Blocking:** After 1.0 (operator, 2026-12-23, rr-recheck-gates-2), in the track ux-phone (T3) of
> the release-readiness PRD (docs/prds/release-readiness/README.md, hoisted
> 2026-10-06); it may come earlier with any phone change. One thing is left: a membership change
> does not say that the relays stay the same. As filed: three things the
> Proxenos Root approval screen did at the gortyn/4 fleet-ops window
> (2026-09-21; 6 revoked, 10 added; the eleven screenshots are
> `docs/prds/gortyn/results/transcripts/M4-ops-phone-approval-*.png`), each
> bearing on what the approver can actually check. (1) **A character that is not
> in the value, inside a fingerprint.** iOS soft-wraps a long `SHA256:`
> fingerprint and draws a hyphenation dash at the break —
> `SHA256:YfTPjsN25zqgpdL623yxFqe0kkpgnw7AFm–` / `AuY9M/KFk` — in the one field
> a human compares character by character. A `SHA256:` fingerprint's base64
> cannot contain `-`, so it is detectable, but only by someone who knows that.
> (2) **The membership section shows no date.** It says "a re-mint refreshing
> validity windows" and "9 unchanged"; the `not_after` the signature commits
> every member to is never rendered
> ([future/0130](0130-member-cert-validity-is-an-unexamined-constant-in-the-signer.md)).
> (3) **A renewal reads as unrelated revocations and additions.** Narrow-only
> makes a window extension omit + new id, correctly, but the screen lists six
> removals and, further down among unrelated additions, six adds; pairing them
> and showing "only the id and the window changed" is what makes the diff
> reviewable rather than an inventory — and it is the approval-surface half of
> [future/0100](0100-ceremony-grant-auto-extension.md). The run compensated
> off-device: a composer-side old→new table, on-device OCR of the screenshots
> compared mechanically against the manifest, and the offline verify of the
> signed bytes.
> **Trigger:** the next change to `GrantDiff.swift` / `MembershipDiff.swift`,
> or the live-factor-channel work, which makes the phone's screen the ONLY
> review surface (no composer-side table beside it).

Remedies, smallest first: render fingerprints in fixed-width chunks with
explicit breaks (no layout-inserted characters; group in fours or eights so
the eye can index); add the new `not_after` to the membership summary line;
pair a revoked and an added record whose class, seat, subject and binding are
equal and render the pair as RENEWED with field-level old → new rows, the way
CHANGED already does; collapse unchanged-shape cards behind a count. Sixteen
cards in one scroll took eleven screenshots to record.

`GrantDiff.swift` is on `assert-bounded-egress.sh`'s byte-unchanged list
because "a quiet edit here changes what a human believes they are signing" —
that is the reason to make this edit deliberately and reviewed, not a reason
to leave it.

## Seen again at gortyn/4.6 (2026-09-23): ceremonies A and B

Two more ceremonies (A: one omission, one addition; B: a member dropped, four
omissions; screenshots `docs/prds/gortyn/results/transcripts/M4.6-ceremony-{a,b}-phone-approval-*.png`).
The soft-wrap dash inside a fingerprint recurred on both. Three renderings are
new:

- **A window that is not a whole number of days renders as raw seconds.** A's
  added record ran 20:01 UTC → 2026-12-20 18:14 UTC, and the screen printed
  `(7596786 s)` where the whole-day records print `(90 days)`.
- **A removed member's petname truncates** — B's one membership row read
  `…3bfe6c8f5291 · bull…` — in the row that names who is leaving the fleet.
- **A membership change shows no relay line**, so B's approval never says the
  relay set was carried unchanged.

The Grants pane's footer and its 8-character ids (the fleet-ops record's
finding 7) are unchanged. The run compensated as before: the composer-side
manifest, and the fingerprints read against the Mac's
`M4.6-ceremony-{a,b}-fingerprints.txt`.


## Seen again (the gortyn/5 fleet-ops window, 2026-09-28)

The seq-9 ceremony (5 revoked, 6 added; `M5-ops-phone-approval-0{1..6}.jpg`)
showed two of the three again (`results/M5-fleet-ops.md` finding 6):
- a non-whole-day window renders as raw seconds, `(7159986 s)`, where a
  whole-day one reads `(90 days)`;
- the soft-wrap dash still lands INSIDE wrapped fingerprints
  (`…Fw-GKcgcfYg`, `…AFm-AuY9M/KFk`).

The compensation was the same: the printed old → new table and the live
host-key fingerprints read from each target beside the diff.

## gortyn/phase-6 (2026-10-07): two remedies shipped, the pair renamed REISSUED

gortyn/6.3's `GrantDiff.swift` edit (this entry's trigger) shipped two of the remedies above:
fingerprints in fixed-width groups of four with explicit breaks, and a revoked record paired with
an added one. The pair is **REISSUED**, not RENEWED: this entry said RENEWED; the phase-6
planning renamed it REPLENISHED (review F18: a new record, not a renewal); the step-back ruling
(2026-09-29) settled on REISSUED, true whether the window, the budget or both changed. The rule
pairs standing records too, and only on unique one-to-one matches (the Codex round's Q09).

At the gortyn/6.5 fleet-ops window (2026-10-06, request 29: 3 added, none revoked, so no
REISSUED card; `M6.3`'s hand-run iOS tests cover it) the fingerprints rendered in groups with no
dash. Still open here: the `not_after` in the membership summary, the relay line, the petname
truncation, and a non-whole-day window as raw seconds, which recurred: `(6480293 s)` and
`(17428 s)` (`transcripts/M6-ops/ceremony/phone/request-29-{3,4}.png`). Two new card findings
from that window are [`0209`](0209-a-mixed-kind-grant-card-reads-as-if-signing-had-destinations.md).

## release-readiness T3 pass 1 (2026-10-12): two more remedies shipped

Two of the four items still open above shipped in T3 pass 1, in the operator's
words of 2026-10-12. **The membership line's date:** every ceremony now shows
"Member certificates: valid N days, until YYYY-MM-DD (UTC).", rendered from
the signer's own `CeremonyEngine.defaultValiditySeconds` (so 0130's 90 days
moves it with no copy edit); the date is computed at render, minutes before
the sign-time `not_after`. **Raw-seconds windows:** `GrantCard.durationText`
prints the two largest units, rounded down, with `about` when the rounding
dropped a remainder (`(6480293 s)` reads "about 75 days"). Pinned by
`ApprovalCopyTests` and `GrantDurationText`. Still open here: the petname
truncation and the missing relay line on a membership change.

## release-readiness/T9f (2026-12-16): the petname truncation is gone

What B's row cut at "bull…" was the first confirmation word, not the petname. Since #859 a removed
member's row shows that text whole, and since #958 a check holds the row to that at five widths and
four text sizes, with a 28-character name; a 64-byte name in that row is not tested. Still open here:
the missing relay line on a membership change.
