# owed/release-readiness/t9/50 — the approval screen's information density
> **Status:** Fixed
> **Kind:** deferred-feature
> **Owed-because:** later-phase
> **Blocking:** Before the product's public App Store release; not a Gate BETA criterion, internal or outside (rr-ui-density-2)
> **Filed:** 2026-11-16 — rr-phone-compose-s2 (phone-side compose S2, PR 1, #859), from the operator's rulings rr-ui-density-1 and rr-ui-density-2; number assigned by proxenos-cf
> **Fixed:** PR #958 (2026-12-16) — shipped: each change is a short line that still names the fact
> approved, with its full explanation and whole values on a detail screen one tap away, and an icon
> guide drawn from the same list the rows use; deviation: the phone has no request-building steps
> yet, so owed/release-readiness/t14/02 carries the shared icons to the first one; pins, record T9f,
> at 72d953ea, each a `discriminate-ios` run: splice a (`ba0f0b4e1c7207f7`), the disclosed text's
> typesetting language dropped: `20261217-045633Z-52538-000000` MET, 1 run / 1 failed; splice b
> (`dc1855a596c0a732`), a row's title limited to one line: `20261217-045710Z-53548-000000` MET, 1
> run / 1 failed; splice c (`84df572b6eeafa24`), a localizable literal in the short text:
> `20261217-045824Z-55540-000000` MET, 1 run / 1 failed; splice e (`63fd3c58f270c7d1`), one in the
> disclosed text: `20261217-050628Z-14405-000000` MET, 1 run / 1 failed; controls
> `20261217-045556Z-51460-000000` and `20261217-045750Z-54776-000000`, each VIOLATED, 1 run / 1
> passed

## The gap

LLM Root's approval screen explains each row in full sentences: what a new member holds, what
an endpoint or key change means, why a re-add is flagged. The operator, looking at the renders
at #859's final head, found the text long enough that all but the most technical readers may
skim it or be confused. That is acceptable for the first, technical audience, and the screens
stand for the beta, internal and outside (rr-ui-density-1). The rows' icons (a key, a
crossed-out key, a warning triangle, an antenna and others) the operator likes, and they stay;
but nothing on the screen explains them, and the phone's request-building steps do not use
them. A legend, and the same icons where requests are built, help people learn them.

The operator expects another pass over the interface during the beta.

## Scope

- A shorter text on each row, with an (i) or similar control that discloses the full
  explanation.
- A legend of every icon the rows use.
- The same icons reused in the phone's request-building steps, so a person sees the same mark
  for the same thing when building a request and when approving it.

## Requirements

- The short text must still state the fact a person approves: which member, and which key
  change. A row that hides that fact behind the disclosure is not done.
- The approval screen's glyph check (`ApprovalScreenGlyphs/noRowShowsAGlyphItsValueDoesNotHold()`)
  and source check (`ApprovalRowSources/theRowFilesBuildNoLocalizedText()`) cover both the short
  text and the disclosed text, so neither adds a glyph, cuts a value, or carries a localizable
  literal.

## Close

Closes when every approval row shows a short text with its full explanation behind a
disclosure, the legend lists every row icon, the request-building steps use the same icons, and
the two checks above cover both texts, each proved to discriminate by a splice.
