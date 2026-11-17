| Id | Date | Decision |
|---|---|---|
| rr-859-decode-comment-1 | 2026-11-17 | Operator: the request decode's comment, which still says its key rules pre-validate what the certificate mint enforces, is left as it stands in this PR, and that is said: owed t9/48 notes it and rewords it with its fix, and the PR lists it as a known gap. [§](#rr-859-decode-comment-1--the-decode-comment-is-left-and-said-so) |
| rr-t948-blocking-1 | 2026-11-17 | Operator: owed t9/48 (a request carrying a capability key the certificate shim refuses is approved, then fails at sign) blocks nothing. [§](#rr-t948-blocking-1--owed-t948-blocks-nothing) |
| rr-859-guard-2 | 2026-11-16 | Operator: approved by name the guard script's entries for the mint comment's second rewording: the signing engine file's new blob listed against the beta branch's base and main's, both citing the commit that holds it, with the earlier entries for the first rewording kept as history. [§](#rr-859-guard-2--the-guard-entries-for-the-second-rewording) |
| rr-859-note-2 | 2026-11-16 | Operator: approved, word for word, one sentence added to each of the eight dated notes in the closed byzantion phases, after the note's key-removal refusal: a request can still drop a key by removing the member and re-adding its endpoint as a new member, warned within one request and not across two (owed t9/51). [§](#rr-859-note-2--the-byzantion-notes-name-the-re-add-path) |
| rr-859-comment-2 | 2026-11-16 | Operator: approved by name replacing the last three lines of the signing engine's mint comment (rr-859-comment-1) with five that say the request's decode checks a present key's form and refuses one equal to its member's endpoint or repeated across members, but does not run the shim's own checks; no code changes. [§](#rr-859-comment-2--the-mint-comment-reworded-again) |
| rr-859-tworequest-2 | 2026-11-16 | Operator: owed t9/51 blocks the product's public App Store release; it is not a Gate BETA criterion, internal or outside. [§](#rr-859-tworequest-2--the-two-request-re-add-fix-blocks-the-public-app-store-release) |
| rr-859-tworequest-1 | 2026-11-16 | Operator: the PR states that the re-add warning covers one request only, with no code change in it; the phone remembering a removed member's endpoint and key state, so that a re-add in a later request is flagged, is tracked as owed t9/51. [§](#rr-859-tworequest-1--the-re-add-warning-covers-one-request-only) |
| rr-ui-density-2 | 2026-11-16 | Operator: owed t9/50 blocks the product's public App Store release; it is not a Gate BETA criterion, internal or outside. [§](#rr-ui-density-2--the-density-work-blocks-the-public-app-store-release) |
| rr-ui-density-1 | 2026-11-16 | Operator: the approval screens stand for the beta; a later change, tracked as owed t9/50, gives each row a shorter text with a control that discloses the full explanation, a legend of every row icon, and the same icons in the phone's request-building steps. [§](#rr-ui-density-1--the-approval-screens-stand-for-the-beta-and-get-shorter-rows-later) |
| rr-859-row-heading-1 | 2026-11-16 | Operator: in the three re-add cases of rr-859-row-2, the new-member row's heading reads, in approved words, that the machine is re-added and its endpoint matches a removed member; every other new-member row keeps its heading. [§](#rr-859-row-heading-1--the-re-add-rows-heading) |
| rr-859-row-style-1 | 2026-11-16 | Operator: the re-add warning keeps the builder's look, bold text with an orange warning icon. [§](#rr-859-row-style-1--the-re-add-warning-keeps-its-warning-look) |
| rr-859-row-2 | 2026-11-16 | Operator: the re-add warning of rr-859-row-1 also shows, in approved words, when the new entry holds a different key than the removed member did, and when it holds a key where the removed member held none. [§](#rr-859-row-2--the-re-add-warning-covers-a-replaced-or-added-key) |
| rr-859-guard-1 | 2026-11-16 | Operator: approved by name adding, in this PR, the guard script's entry for the beta branch's later merge to main: the signing engine file's change listed against main's base as well as the beta branch's, both citing the commit that holds the reworded file, with the older main-merge entry kept and marked as no longer matching. Its entries are kept as history and no longer match since rr-859-guard-2. [§](#rr-859-guard-1--the-main-merge-guard-entry-added-now) |
| rr-859-comment-1 | 2026-11-16 | Superseded by rr-859-comment-2. Operator: approved by name a three-line rewording of the signing engine's mint comment, which wrongly said the request decode had already validated every present key; no code changes. [§](#rr-859-comment-1--the-mint-comment-reworded) |
| rr-859-refusal-1 | 2026-11-16 | Spent. Operator: on the PR's review, kept rr-keyless-f-4 as ruled: the key-removal refusal names a member by its local name, or by its long id when none is recorded, and is not edited. |
| rr-859-row-1 | 2026-11-16 | Operator: the approval screen adds a warning line, in approved words, to a new member that holds no key when a member the same request removes had the same endpoint and held a key; widened the same day by rr-859-row-2. [§](#rr-859-row-1--a-warning-when-a-removed-members-endpoint-returns-without-its-key) |
| rr-859-note-1 | 2026-11-16 | Operator: approved a dated note, in exact words, after each paragraph of the closed byzantion phases that states a ceremony member's capability key is required, saying the phone now accepts a keyless member; the old text is left as it stood. Extended by rr-859-note-2. [§](#rr-859-note-1--a-dated-note-where-closed-phases-state-the-key-is-required) |
| rr-s2-fragment-3 | 2026-11-16 | Spent. Arbiter: confirmed by hash the text of the phone composer's first PR's ledger fragment before its first commit, as a paraphrase of the rulings it names; not a merge clear. |
| rr-s2-fragment-2 | 2026-11-16 | Spent. Arbiter: the sweep of that fragment's draft found the earlier corrections made and asked for one more, to the question recorded for rr-voiceover-check-3; nothing was committed before the confirmation (rr-s2-fragment-3). |
| rr-s2-c-entries-1 | 2026-11-16 | Spent. Arbiter: verified the guard script's two approved-changes entries for the keyless guarded edit before their commit: one hunk inside the approved-changes list, six lines added and none removed, no other line of the script moved, and the base blobs (the beta branch's, unchanged at its current head), the new blobs and the holding commit re-taken by the arbiter; the commit message states the script diff's hash and the guard table's result, and the ids its comment cites have rows in the same fragment. |
| rr-s2-c-approve-1 | 2026-11-16 | Operator: approved by name the keyless guarded edit as one 312-line diff of the phone's request and signing-engine files, with its three comments and the blank-name fallback, after it ran green uncommitted; it is committed exactly as approved, and any later change to a guarded line comes back to the operator. [§](#rr-s2-c-approve-1--the-keyless-guarded-edit-approved-by-name-after-its-green-run) |
| rr-s2-c-blankname-1 | 2026-11-16 | Operator: in the key-removal refusal, a recorded name made only of spaces counts as no name, so the refusal shows the member's long id (adds to rr-keyless-f-4). [§](#rr-s2-c-blankname-1--a-name-of-only-spaces-counts-as-no-name-in-the-key-removal-refusal) |
| rr-s2-c-comments-1 | 2026-11-16 | Operator: three code comments in the keyless guarded edit that were not among the lines approved by name (on refusing a dropped key, on keyless members never colliding in the uniqueness check, on the digest's selective framing) are kept. [§](#rr-s2-c-comments-1--three-comments-beyond-the-approved-lines-stay-in-the-keyless-guarded-edit) |
| rr-s2-c-run-1 | 2026-11-16 | Spent. Operator: the keyless guarded edit, which matched the lines approved by name item by item but had never run green, is applied uncommitted and the full phone test suite is run first; the operator then approves by name the lines that passed, and a run that forces a change to a guarded line comes back to the operator before anything else. |
| rr-panoptest-counts-1 | 2026-11-16 | Spent. Arbiter, a provisional filing call: the script-judged discriminate suites (discriminate-ios, discriminate-doc) record their verdict with an empty counts field, because their scripts judge the counts themselves; the gap gets three homes: an issue on the outside test tool, worded generically; owed t9/44 (hardening, Blocking none), so that both suites are rewired once the tool can take a script's counts; and a line in the phone composer's first PR saying its cited counts are read from each run's own output log. |
| rr-s2-proofs-4 | 2026-11-16 | Spent. Arbiter, provisional pending the PR's review round, after a note from another session that the earlier acceptance rested on one opened result file and that a run failing for another reason could pass for a catch: all 38 proof runs were checked at their raw logs, and rr-s2-proofs-3 stands. Each run has its own id at the same head, one count line and exactly one test started; the 13 controls passed on a clean tree; the 25 splice runs each failed only the selected test, in that pin's own file, with the applied patch byte-equal to its kept patch; no log shows a build failure or crash; the one thrown error is the fail-closed pin's intended refusal of a missing file. |
| rr-s2-proofs-3 | 2026-11-15 | Spent. Arbiter, provisional pending the PR's review round: the phone composer's first PR's proof list is accepted: at one head holding the renderer change of rr-approval-screen-form-5, through panoptest's discriminate-ios suite, 13 controls (one per pin) read not caught and 25 splice runs from 21 patches each read caught, matching the predictions the builder and a fresh verifier froze before any run, 38 of 38; the verdicts carry no counts, so the counts are read from the run logs. This meets the proof-list precondition for the guarded edit. A check of the verifier's own record the same night confirmed it read nothing of the builder's predictions. |
| rr-s2-hyphen-time-2 | 2026-11-15 | Arbiter, on the operator's direction (relayed) to track the hyphen work and spend less time on it: the approval screen's wrapping at the largest text sizes is tracked in one umbrella owed item, t9/42, with no Blocking line, and the phone composer's first PR finishes its ruled fix and takes hyphens and wrapping no further; a new finding becomes a line on that item, unless the screen shows a glyph not in the value, which still stops the work. [§](#rr-s2-hyphen-time-2--the-approval-screens-wrapping-is-tracked-in-one-owed-item-and-the-first-pr-takes-it-no-further) |
| rr-s2-hyphen-time-1 | 2026-11-15 | Spent. Operator, relayed through the coordinating session: hyphen and wrap findings on the approval screen are tracked, and the phone composer's first PR spends no more time on them; rr-s2-hyphen-time-2 rules on how that is read, and owed t9/42 carries it. |
| rr-approval-screen-form-5 | 2026-11-15 | Arbiter, provisional pending the PR's review round: the screen-wide pin's cut check read every row as cut because the test renderer first measures each text on one line; the renderer now fixes its height to the content, with a comment saying why, and every cited splice run is at a head that holds the change. [§](#rr-approval-screen-form-5--the-screen-wide-pin-renders-at-the-contents-height) |
| rr-petname-field-2 | 2026-11-15 | Partly superseded by rr-s2-hyphen-time-2. Arbiter, provisional pending the PR's review round: the petname-field gap of rr-petname-field-1 is filed in the release-readiness owed t9 directory (t9/41), Blocking none, paraphrase only, in a docs commit of its own within the phone composer's first PR. |
| rr-petname-field-1 | 2026-11-15 | Spent. Operator: the new-member row's editable petname field, pre-filled with the name a request proposes, which no check covers and which scrolls a long proposal's tail out of view, stays as it is in the phone composer's first PR, and the gap is recorded as an owed item (t9/41) that does not gate; the arbiter had recommended leaving it with no item. |
| rr-approval-screen-form-4 | 2026-11-15 | Arbiter, provisional pending the PR's review round, within the operator's delegation of the mechanism: the screen-wide pin also requires that no line is truncated, at every row type and both text sizes; counts keep their locale formatting inside verbatim text; the source check reads every SwiftUI view that takes a localizable title. [§](#rr-approval-screen-form-4--the-screen-wide-pin-also-refuses-a-cut-line) |
| rr-approval-screen-form-3 | 2026-11-15 | Arbiter, provisional pending the PR's review round: an enforced source check, a unit test over the three approval-row source files, fails on a localizable string literal handed to a text view there and fails closed on a file it cannot read; it closes the residual of rr-approval-screen-form-2 with no operator choice needed. [§](#rr-approval-screen-form-3--a-source-check-keeps-localizable-literals-off-the-approval-rows) |
| rr-approval-screen-form-2 | 2026-11-15 | Arbiter, provisional pending the PR's review round: the no-hyphenation setting does not reach a text built from a string literal, which carries the app's own language; the approval rows' literal texts become verbatim text with the same words, the one container setting stays, and renders of rows that never hyphenated must be byte-identical before and after. [§](#rr-approval-screen-form-2--approval-rows-use-verbatim-text-so-the-setting-reaches-them) |
| rr-voiceover-check-3 | 2026-11-15 | Operator: the phone composer's first PR may merge without a VoiceOver check; they check VoiceOver on the approval rows on a TestFlight build after the merge, and anything found is fixed then; this does not withdraw rr-voiceover-check-1's condition. Arbiter: that check is how the condition is met. [§](#rr-voiceover-check-3--voiceover-is-checked-on-a-testflight-build-after-the-merge) |
| rr-voiceover-check-2 | 2026-11-15 | Spent. Arbiter: the accessibility language under the no-hyphenation setting could not be measured in a test (every case, positive controls included, exposed no accessibility elements), so the build continues; the PR text says VoiceOver was not run and the language not read, never that it is unchanged, and the internal-tester caveat says VoiceOver on the approval screen is unchecked until the operator's phone check. The caveat it describes now stands in the release plan's DIST-13. |
| rr-voiceover-check-1 | 2026-11-15 | Operator: VoiceOver reading the approval rows is checked on a real phone before the outside-tester gate lifts, not before the phone composer's first PR merges, which may merge on its test result; the arbiter had recommended the check before the merge. [§](#rr-voiceover-check-1--voiceover-on-a-real-phone-before-outside-testers-get-the-build) |
| rr-approval-screen-plan-1 | 2026-11-15 | Spent. Arbiter: greenlit the plan for the screen-wide fix: a no-change extraction of the approval rows into one view; the setting applied once on that view's body; the relay row's one-line limit and middle truncation removed; the premise check kept only as a premise check, with a comment stating its limit (it also reads false for a language that still hyphenates), the glyph count being the pin of record; the sign button inside the rule and the baseline status outside it (it shows no value a request supplies); the accessibility language measured before the setting lands, or else a device check put to the operator; Introduced-in #56 and #64 on the two fixes; the changelog line accepted. |
| rr-approval-screen-form-1 | 2026-11-15 | Arbiter, provisional pending the PR's review round, on the operator's delegation of the mechanism: the approval screen stops inserted hyphens with a typesetting language that has no hyphenation rules, chosen over zero-width breaks after both were rendered; the pin of record counts added glyphs over every row type at the narrowest width and two large text sizes, and requires none. [§](#rr-approval-screen-form-1--no-hyphenation-through-a-typesetting-language-without-rules) |
| rr-approval-screen-1 | 2026-11-15 | Operator: the phone composer's first PR carries one rule for the approval screen: no glyph that is not in the value on any row a person approves from (relay rows, member rows, confirmation words, names), held by one machine check; it replaces the per-row relay fix, and the mechanism is the arbiter's to pick from renders. [§](#rr-approval-screen-1--no-added-glyph-on-any-row-a-person-approves-from) |
| rr-relay-row-4 | 2026-11-15 | Spent. Arbiter, provisional: removing the relay row's one-line limit was not enough, since the text system hyphenates a wrapped address and an inserted hyphen is legal in a hostname, so the screen would show a host that is not the signed one; two throwaway forms are spiked and rendered (a typesetting language without hyphenation; zero-width breaks), with no UIKit bridge and no non-public API, the member rows are measured in the same pass, nothing of the relay fix is committed until the form is ruled, and the form goes to the operator with the renders, since it changes what the operator chose. |
| rr-relay-row-3 | 2026-11-15 | Spent. Arbiter: in the builder's renders the relay-row defect is worse than the description the operator ruled on (a changed relay's row showed one address, hiding the new one and the arrow between them); the ruled fix stands, its pin covers the changed row too, and the changelog line is reworded to say that an address, and a changed relay's old and new addresses, were cut to fit one line. Corrected the same evening: the first renders used an invented host; renders on the two relay addresses the repo already uses show the same defect, and no other address was surveyed. |
| rr-relay-row-2 | 2026-11-15 | Spent. Arbiter, provisional pending the PR's review round: the relay row's extraction into its own view lands first as a no-change commit; the phone composer's first PR may add a third changelog fragment (section Fixed) with the builder's line; the relay fix carries Introduced-in #64. |
| rr-relay-row-1 | 2026-11-15 | Partly superseded by rr-approval-screen-1. Operator: the approval screen's middle cut of a long relay address, which predates the phone composer's first PR, is fixed in that PR by removing the relay row's one-line limit and middle truncation so the whole address shows, with a pin proved to discriminate and an Introduced-in trailer naming the origin; no owed item. |
| rr-keyless-row-pin-1 | 2026-11-15 | Spent. Operator: the new-member row's pin does not catch a limit of two or more lines on the endpoint and key lines (which could hide the tail of a 16-character value at large text sizes); the gap is stated in the PR description and filed as owed t9/39, with no refactor in the phone composer's first PR. |
| rr-s2-proofs-2 | 2026-11-15 | Spent. Arbiter, provisional pending the PR's review round: the compose build's proof plan is accepted with one change: a test-only pin that a member row is at least as wide as its whole detail, proved with the 20-character cap spliced back, and one attempt at a test-only pin for a new member's key, endpoint and enrolment lines before any gap is stated (if it cannot discriminate, the gap goes in the PR description, an owed item and to the operator); every proof then runs through the panoptest discriminate-ios suite at one head, as rr-s2-proofs-1 requires, before the guarded edit. |
| rr-s2-proofs-1 | 2026-11-15 | Spent. Arbiter, applying the repo's rule that a discrimination proof is a panoptest run cited by run id and counts: every proof the phone composer's first PR cites, the earlier ones included, is re-run through the discriminate-ios suite from its kept patch before any close text, evidence record or PR description cites it, and before the guarded edit; the earlier hand runs stay as history and are never cited as proof; commit messages that already cite one are not amended, and the PR's evidence record carries the run ids; a proof the instrument cannot run stops the build, and an exception would be the operator's. The operator raised it from another session's note; the arbiter had noticed the gap and not told them. |
| rr-s2-rows-shape-1 | 2026-11-15 | Spent. Arbiter, provisional pending the PR's review round: the 20-character cap is deleted from the member row outright, since its only two callers (the removed-member row and the endpoint-change row) both drop it, replacing the parameter form of rr-keyless-g-4-impl-1 and rr-root-removed-row-1 with their substance unchanged; the fix carries Introduced-in #197, the PR where the defect originated. The unguarded commits before the guarded edit go in order: that fix; rr-keyless-g-4's 16-hex line and test; a no-change extraction of the three rows into views in a new unguarded file; the style commit with its snapshot (rr-keyless-row-style-1). The snapshot renders each row at the narrowest supported width with every detail whole (a system ellipsis fails it), and until it exists the first two commits say they rest on the copy-function tests. |
| rr-root-removed-row-1 | 2026-11-15 | Partly superseded by rr-s2-rows-shape-1. Arbiter, provisional pending the PR's review round, told to the operator; no veto was given: the removed-member row, which a 20-character cap cut so that all four confirmation words were hidden on the row a person reads before approving a removal (internal TestFlight build included), is fixed in the phone composer's first PR as its own commit with an Introduced-in trailer, the row joins the new snapshot, and every other use of that row is checked. |
| rr-keyless-g-4-impl-1 | 2026-11-15 | Partly superseded by rr-s2-rows-shape-1. Arbiter, provisional pending the PR's review round: removing the member row's 20-character cap on the endpoint-change row, through a new parameter, is inside rr-keyless-g-4, since the cap would have hidden the ruled 16-hex line; the cost shown to the operator (one line) was low by a few lines, and the operator was told. |
| rr-keyless-row-style-1 | 2026-11-15 | Operator: the new-member row's capability line is prominent but not a warning: the no-key line in full-contrast text with a neutral icon, the key line monospaced like the existing added-key row, and a snapshot of the row, keyed and keyless, for the review round. [§](#rr-keyless-row-style-1--the-capability-line-is-prominent-not-a-warning) |
| rr-keyless-g-4 | 2026-11-15 | Operator: every endpoint-change row on the approval screen shows 16 hex characters on both sides, keyed or not, as one unguarded line with its test in its own commit before the guarded edit; this replaces the 8-character change rows rr-keyless-g-3 kept. [§](#rr-keyless-g-4--every-endpoint-change-row-shows-16-hex-characters) |
| rr-keyless-docheader-1 | 2026-11-15 | Operator: approved by name one sentence added to the replay digest's doc comment in the guarded request file, describing the digest's framed form for a request with a keyless member and its unchanged form for a fully keyed one; the lines above it are unchanged. [§](#rr-keyless-docheader-1--one-approved-sentence-in-the-digests-doc-comment) |
| rr-s2-mayedit-1 | 2026-11-15 | Spent. Arbiter, provisional pending the PR's review round: the phone composer's first PR may add one changelog fragment, its text accepted as written, landing after the guarded edit with its two 16-character figures checked against what that edit renders. |
| rr-keyless-g-3 | 2026-11-14 | Operator: a new member's row shows 16 hex characters of its endpoint id, matching the capability key's short form, in the first PR's unguarded row; existing members' change rows keep their 8-character forms. [§](#rr-keyless-g-3--a-new-members-endpoint-shows-16-hex-characters) |
| rr-keyless-f-4 | 2026-11-14 | Operator: the key-removal refusal names the member by the name the operator gave it on this phone, and by its long id only when no name is recorded. [§](#rr-keyless-f-4--the-key-removal-refusal-names-the-member-by-its-local-name) |
| rr-keyless-g-2 | 2026-11-14 | Operator: the short form of a new member's capability key is 16 hex characters in the first PR's row; the eight key-binding words go to the join design as a candidate. [§](#rr-keyless-g-2--the-capability-keys-short-form-is-16-hex-characters) |
| rr-keyless-f-3 | 2026-11-14 | Operator: the new-member row's no-key line is the wording an independent reader wrote after checking the code, interim until seats enforce that a keyless member may only coordinate; it replaces rr-keyless-f-1's no-key line. [§](#rr-keyless-f-3--the-no-key-line-is-the-independent-readers-wording-for-now) |
| rr-keyless-approval-1 | 2026-11-14 | Operator: approved by name the keyless change's exact edits to the two guarded files (the request file's items 1 to 5, the signing engine's items 6 to 9), with the new-member row, the changed tests and one guard entry per file; a line not named returns as a new question. [§](#rr-keyless-approval-1--the-approval-by-name-of-the-keyless-change) |
| rr-keyless-c-1 | 2026-11-14 | Operator: a direction: the phone accepts a keyless member in any role as planned, and a plan is directed for a seat-side rule giving an empty capability slot one meaning everywhere, so that a keyless member can coordinate and do nothing else. [§](#rr-keyless-c-1--any-member-may-be-keyless-on-the-phone-and-a-seat-side-rule-is-planned) |
| rr-keyless-d-1 | 2026-11-14 | Operator: the replay digest uses selective framing: a fully keyed request digests as today, and a request with any keyless member uses a new domain with length-prefixed key slots; four checks are owed before the guard entry. [§](#rr-keyless-d-1--selective-framing-for-the-replay-digest) |
| rr-keyless-f-2 | 2026-11-14 | Operator: approved an exact refusal text for a request that would remove a recorded member's capability key, drafted by the arbiter and later read as accurate by an independent reader. [§](#rr-keyless-f-2--the-words-of-the-key-removal-refusal) |
| rr-keyless-f-1 | 2026-11-14 | Operator: the new-member row's capability line, with a key, names the capability key followed by its short form; the no-key line picked with it was withdrawn and replaced by rr-keyless-f-3. [§](#rr-keyless-f-1--the-new-member-rows-capability-words) |
| rr-keyless-g-1 | 2026-11-14 | Operator: the new-member row shows a short form of a new member's capability key in the first PR, rather than stating the gap as a limit. [§](#rr-keyless-g-1--a-new-members-row-shows-its-keys-short-form) |
| rr-keyless-e-1 | 2026-11-14 | Operator: an empty capability key becomes absent at construction, in the request type's initializers and decoders, so "no key" has one spelling. [§](#rr-keyless-e-1--an-empty-key-becomes-absent-at-construction) |
| rr-keyless-b-1 | 2026-11-14 | Operator: the phone refuses a request that removes an existing member's capability key, at import and again at signing, rather than rendering the removal. [§](#rr-keyless-b-1--removing-a-members-capability-key-is-refused) |

### rr-859-decode-comment-1 — the decode comment is left, and said so

- **Date:** 2026-11-17
- **Decided by:** operator
- **Status:** in force
- **Question:** The outside review noted that the request decode's comment, in the guarded request file (this PR's approved keyless edit changes other lines of it, not that comment), still says its key rules pre-validate on the phone what the certificate mint enforces; owed t9/48 shows that is not so for a key the certificate shim refuses. Is the comment reworded in this PR, or left?
- **Decision:** Left: the comment stays as it was, and the outside-review fixes make no further edit to the request file. Owed t9/48 gains a sentence that the comment is still inaccurate and is reworded by that item's fix, its Close says so, and the PR lists it as a known gap.
- **Why:** The reason the arbiter put to the operator: rewording it would need a new guard entry and a re-run of that file's proofs, for a comment that t9/48's fix, which adds a check at the same spot, rewrites anyway. The operator gave none of their own.
- **Supersedes:** none

### rr-t948-blocking-1 — owed t9/48 blocks nothing

- **Date:** 2026-11-17
- **Decided by:** operator
- **Status:** in force
- **Question:** Owed t9/48 was filed with the arbiter's default Blocking line, None, which the operator could set. Does it block anything?
- **Decision:** None: t9/48 blocks no gate or release. Its Blocking line now cites this ruling instead of the arbiter's default.
- **Why:** The arbiter gave no reason beyond the item's own facts: a request with such a key fails closed, and its fix is a line in a guarded signing file, which needs the operator's approval by name. The operator gave none of their own.
- **Supersedes:** none

### rr-859-guard-2 — the guard entries for the second rewording

- **Date:** 2026-11-16
- **Decided by:** operator
- **Status:** in force
- **Question:** Do the guard script's approved-change entries for the reworded mint comment (rr-859-comment-2) go in as proposed, the earlier entries kept?
- **Decision:** Yes, the exact diff as shown: the new engine blob listed against the beta branch's base and against main's, both citing the commit that holds it; the two entries for the first rewording (rr-859-guard-1) stay as history, and the note on the older main-merge entry names the new blob.
- **Why:** The reason the arbiter put to the operator: the entries list the approved comment change against beta-2's base and main's, in the form approved for the previous entries. The operator gave none of their own.
- **Supersedes:** none

### rr-859-note-2 — the byzantion notes name the re-add path

- **Date:** 2026-11-16
- **Decided by:** operator
- **Status:** in force
- **Question:** The dated notes of rr-859-note-1 say the phone refuses a request that drops the recorded key of a member that stays in the mesh. That is exact, but they say nothing of removing a member and adding its endpoint back as a new one, which still drops a key. Add a sentence, or reply only?
- **Decision:** One sentence, in approved words, added to each of the eight notes directly after that refusal: a request can still drop a key that way; the approval screen warns when both are in one request and not when the re-add comes in a later request (owed t9/51). The rest of each note is unchanged, re-wrapped to the block.
- **Why:** The reason the arbiter put to the operator: the note is exact, but a reader of the closed phases learns of no way a key can still be dropped. The operator gave none of their own.
- **Supersedes:** none

### rr-859-comment-2 — the mint comment, reworded again

- **Date:** 2026-11-16
- **Decided by:** operator
- **Status:** in force
- **Question:** The mint comment approved under rr-859-comment-1 says the decode checks only that a present key is 32 bytes of hex, while the import also refuses a key equal to its member's endpoint and a key repeated across members. Reword it, or reply only?
- **Decision:** Replace the comment's last three lines with five, in approved words: the request's decode checks a present key's form (32 bytes of hex) and refuses one equal to its member's endpoint or repeated across members; it does not run the shim's own checks, which can still refuse a key at the mint, and the sign then fails with the shim's error. Comment lines only, in the guarded engine file.
- **Why:** The reason the arbiter put to the operator: the approved comment's "only" was false, since the decode also refuses a key equal to its member's endpoint and a key repeated across members. The operator gave none of their own.
- **Supersedes:** rr-859-comment-1

### rr-859-tworequest-2 — the two-request re-add fix blocks the public App Store release

- **Date:** 2026-11-16
- **Decided by:** operator
- **Status:** in force
- **Question:** What does owed t9/51 block?
- **Decision:** The product's public App Store release. It is not a Gate BETA criterion, internal or outside.
- **Why:** The reason the arbiter put to the operator: beta meshes are test meshes, so the fix should land before customers' real meshes accrue removals, each of which leaves a record the fix cannot flag afterwards. The operator gave none of their own.
- **Supersedes:** none

### rr-859-tworequest-1 — the re-add warning covers one request only

- **Date:** 2026-11-16
- **Decided by:** operator
- **Status:** in force
- **Question:** The re-add warning shows only when one request removes a member and re-adds its endpoint with a changed key. Across two requests the second reads as a plain new machine, because the phone keeps no endpoint or key for a removed member. How is that handled?
- **Decision:** The PR's text states the one-request limit. An owed item (t9/51) tracks the phone remembering a removed member's endpoint and key state. No code change in this PR. The outside review's brief names the gap.
- **Why:** The reason the arbiter put to the operator: closing the gap is a stored-shape change written at signing in a guarded file, needing by-name approval and its own proofs. The operator gave none of their own.
- **Supersedes:** none

### rr-ui-density-2 — the density work blocks the public App Store release

- **Date:** 2026-11-16
- **Decided by:** operator
- **Status:** in force
- **Question:** What does owed t9/50 block, given it blocks neither beta?
- **Decision:** The product's public App Store release. It is not a Gate BETA criterion, internal or outside.
- **Why:** The reason the arbiter put to the operator: the coordinator's proposal, matching the operator's stated worry about less technical users. The operator gave none of their own.
- **Supersedes:** none

### rr-ui-density-1 — the approval screens stand for the beta and get shorter rows later

- **Date:** 2026-11-16
- **Decided by:** operator
- **Status:** in force
- **Question:** With the final-head renders of the approval screen in front of them, do the screens stand, and what should change later?
- **Decision:** The screens stand for the beta (TestFlight). A later change is tracked as owed t9/50: a shorter text per row with a control that discloses the full explanation, a legend of every row icon, and the same icons in the phone's request-building steps. It does not block the internal or outside beta; the operator expects another pass over the interface during the beta.
- **Why:** The operator's own: the present text is long enough that all but the most technical readers may skim it or be confused, which is acceptable for the first, technical audience; reusing the icons where requests are built helps people learn them.
- **Supersedes:** none

### rr-859-row-heading-1 — the re-add row's heading

- **Date:** 2026-11-16
- **Decided by:** operator
- **Status:** in force
- **Question:** On a re-add row the heading said the machine's keys match no current member, while the warning under it named a member the request removes with the same endpoint. Change the heading in those cases?
- **Decision:** Yes, in the three re-add cases only, to approved words (the arbiter's, shown to the operator as such) saying the machine is re-added and its endpoint matches a removed member. Every other new-member row keeps its heading.
- **Why:** The reason the arbiter put to the operator: the old heading read as if nothing matched while the warning under it named a match. The operator gave none of their own.
- **Supersedes:** none

### rr-859-row-style-1 — the re-add warning keeps its warning look

- **Date:** 2026-11-16
- **Decided by:** operator
- **Status:** in force
- **Question:** The re-add warning's words were approved; its look, bold text with an orange warning icon, was the builder's choice, on the row where rr-keyless-row-style-1 kept the no-key line out of warning colours. Keep the look?
- **Decision:** Keep it as built.
- **Why:** The reason the arbiter put to the operator: the warning shows only on a remove-and-re-add with a changed key, so the reason for keeping the no-key line out of warning colours does not apply. The operator gave none of their own.
- **Supersedes:** none

### rr-859-row-2 — the re-add warning covers a replaced or added key

- **Date:** 2026-11-16
- **Decided by:** operator
- **Status:** in force
- **Question:** A note to the operator showed that the re-add warning of rr-859-row-1 missed two cases the continuity marker also misses: the removed member's endpoint back with a different key, and a keyless member's endpoint back with a key. Warn in those too?
- **Decision:** Warn in all three cases, each with its own approved words after the same opening: the key dropped (rr-859-row-1's line, unchanged), replaced, or added. When the keys match, or neither side has one, the continuity marker already shows a re-enrollment, so no fourth case exists. The membership diff and the signing engine are not changed.
- **Why:** The reason the arbiter put to the operator: a key changed in place on a member that stays gets its own row, and the same change by remove-and-re-add read as an unrelated machine. The operator gave none of their own.
- **Supersedes:** none

### rr-859-guard-1 — the main-merge guard entry, added now

- **Date:** 2026-11-16
- **Decided by:** operator
- **Status:** in force
- **Question:** The PR's review found that the keyless change leaves the guard script's existing entry for the beta branch's merge to main unable to match, since main's signing engine file differs from the beta branch's, so that merge would fail the guard or need an entry added in a hurry. Add the entry now, or owe it?
- **Decision:** Add it now, approved by name: entries for the signing engine file's change against both the beta branch's base and main's base, both citing the commit that holds the reworded file (rr-859-comment-1); the earlier main-merge entry stays, with a comment that it no longer matches that merge. The request file needs no entry: its blob on main equals the beta branch's base.
- **Why:** The reason the arbiter put to the operator: nobody has to add the entry under time pressure at that merge, and it approves no new bytes, since both halves of the diff it covers are changes the operator had already approved. The operator gave none of their own.
- **Supersedes:** none

### rr-859-comment-1 — the mint comment, reworded

- **Date:** 2026-11-16
- **Decided by:** operator
- **Status:** superseded by rr-859-comment-2
- **Question:** A comment in the guarded signing engine's mint says the request decode already validated every present key, so the certificate shim's own checks could never fire on an imported request. The PR's review showed it is false, and was before the keyless change: the decode checks only the key's length and hex, and the shim can still refuse it. Reword it now, or owe it?
- **Decision:** Reword now, by name: the three comment lines say that the decode checks only that a present key is 32 bytes of hex, that the shim's own checks can still refuse one at the mint, and that the sign then fails with the shim's error. No code changes. The behaviour itself, a request approved and then refused at the sign, is owed as t9/48.
- **Why:** The reason the arbiter put to the operator: the outside review reads this file next and the comment's claim is false; the change is three comment lines with no code, and its cost was named (a new approved version of the file, new guard entries, the proof batch re-run). The operator gave none of their own.
- **Supersedes:** none

### rr-859-row-1 — a warning when a removed member's endpoint returns without its key

- **Date:** 2026-11-16
- **Decided by:** operator
- **Status:** in force
- **Question:** The PR's review found that a request can drop a member's capability key without the keyless change's refusal: it removes the keyed member and adds its endpoint back as a new member with no key, and the new-member row says nothing to connect the two. Show it on the screen, refuse it in the signing engine, or owe it?
- **Decision:** A warning line on the new member's row, in approved words, shown when the entry holds no key and a member the same request removes had the same endpoint and held a key. It names that member as the rows do. The membership diff and the signing engine are not changed, and the request is not refused, so the remove-and-re-add path of rr-keyless-b-1 stays open and is now visible.
- **Why:** The reason the arbiter put to the operator: it keeps the path the operator chose for converting a keyed member, and the person approving sees it. The operator gave none of their own.
- **Supersedes:** none

### rr-859-note-1 — a dated note where closed phases state the key is required

- **Date:** 2026-11-16
- **Decided by:** operator
- **Status:** in force
- **Question:** The byzantion/3.3 and 5.2 close texts still state that a ceremony member's capability key is required, and the keyless change lets the phone accept a member without one. How is that recorded without rewriting a closed phase?
- **Decision:** One dated note, approved word for word, after each of the eight paragraphs that state the rule, in the byzantion/phase-3 and byzantion/phase-5 documents and the byzantion README. It says the phone now accepts a keyless member, mints its certificate with an empty slot, and refuses a request that drops the recorded key of a member that stays in the mesh; that the seat-side rule is planned, not built; and that the old text stands as it was at its close. The arbiter narrowed one phrase from the builder's draft, shown to the operator as the arbiter's.
- **Why:** The reason the arbiter put to the operator: the close texts are history and stay, and the note must not claim more than the phone does, since a key can still be dropped by removing a member and re-adding its endpoint (rr-859-row-1). The operator gave none of their own.
- **Supersedes:** none

### rr-s2-c-approve-1 — the keyless guarded edit, approved by name after its green run

- **Date:** 2026-11-16
- **Decided by:** operator
- **Status:** in force
- **Question:** The keyless guarded edit, one 312-line diff of the phone's request and signing-engine files, ran green uncommitted under rr-s2-c-run-1: all 235 phone tests passed, and the arbiter re-took the diff's hash after the run and found it unchanged. The first run had failed one of the edit's own new tests, whose search looked for the wrong bytes and whose own control failed too; the fix was to that test file only and made the test stricter. Each part of the diff matches the exact change approved on 2026-11-14 and 2026-11-15. Does the operator approve this diff by name?
- **Decision:** Approved by name: that diff, with the three comments of rr-s2-c-comments-1 and the blank-name fallback of rr-s2-c-blankname-1 in it. In the request file, a member's capability key may be absent, an empty and a missing key are one value from construction on, several keyless members no longer collide, the key-required error is removed, and the digest uses the framed domain only when a request holds a keyless member, with the sentence of rr-keyless-docheader-1 word for word. In the signing engine, a keyless member gets an empty key slot at signing and is recorded as absent, and a request that would remove a key the phone's record holds is refused at import and at signing with the words of rr-keyless-f-2. Conditions: the builder commits exactly that diff to the two guarded files, its commit message read first; runs the egress guard between its two commits; and adds the approved-changes entry only after showing the arbiter each file's committed diff against these lines. Its discrimination proofs follow. Any later change to a guarded line comes back to the operator.
- **Why:** The operator gave no reason of their own; they approved after the diff ran green uncommitted and the arbiter had checked it line by line against the approved change.
- **Supersedes:** none

### rr-s2-c-blankname-1 — a name of only spaces counts as no name in the key-removal refusal

- **Date:** 2026-11-16
- **Decided by:** operator
- **Status:** in force
- **Question:** The key-removal refusal names the member by the local name recorded on the phone, or by its long id when no name is recorded (rr-keyless-f-4). The built code also treats a recorded name made only of spaces as no name and shows the id. Keep that?
- **Decision:** Yes. A recorded name that is empty after its spaces are trimmed counts as no name, and the refusal shows the member's long id.
- **Why:** The operator picked the recommended option. The arbiter's reading of rr-keyless-f-4 the day before had already counted a missing, empty or space-only name as no name, matching the phone's own petname rule, which refuses a name that is empty once trimmed.
- **Supersedes:** none

### rr-s2-c-comments-1 — three comments beyond the approved lines stay in the keyless guarded edit

- **Date:** 2026-11-16
- **Decided by:** operator
- **Status:** in force
- **Question:** The guarded edit for keyless members, in the phone's request and signing-engine files, carries three comments that were not in the text approved by name: one above the refusal of a dropped key, one above the existing members' uniqueness check, and one in the replay digest. Keep or strike them? Striking them changes no behaviour.
- **Decision:** Keep all three. They explain, in turn, why a dropped key is refused, why keyless members do not collide in the uniqueness check, and why one keyless member moves a request's digest to the framed form. The approval by name of the edit as a whole waited for its test run (rr-s2-c-run-1) and came in rr-s2-c-approve-1.
- **Why:** The operator picked the recommended option.
- **Supersedes:** none

### rr-s2-hyphen-time-2 — the approval screen's wrapping is tracked in one owed item, and the first PR takes it no further

- **Date:** 2026-11-15
- **Decided by:** arbiter, on the operator's direction relayed by the coordinating session (rr-s2-hyphen-time-1)
- **Status:** in force
- **Question:** A note from another session found that the screen-wide fix still lets a long word split mid-word with no mark at the largest text sizes, at about ten characters a line on the narrowest phone. The operator, through the coordinating session, asked that the hyphen work be tracked and that less time be spent on it. Is the coordinating session's reading of that direction right, and where is the work tracked?
- **Decision:** The reading is right. One umbrella owed item, t9/42, tracks the approval screen's wrapping at the largest text sizes: the unmarked mid-word split and any later hyphen or wrap finding, looked at on a real phone in the same check as VoiceOver. It has no Blocking line; the phone look is a note on the item, not a new gate condition. The phone composer's first PR finishes its ruled fix and runs no further hyphen or wrap spikes, form changes or re-measurement. A new finding becomes a line on t9/42, unless the screen shows a glyph that is not in the value, which still stops the work. The unmarked split adds no glyph, so it sits inside the operator's screen-wide rule as worded (rr-approval-screen-1). Owed t9/41 and t9/42 may share one docs commit.
- **Why:** The operator's direction to track the work and spend less time on it. The arbiter let the two items share a commit because both are approval-screen display gaps filed by the same PR, and it saves a step.
- **Supersedes:** rr-petname-field-2 (in part: the petname item's commit of its own)

### rr-approval-screen-form-5 — the screen-wide pin renders at the content's height

- **Date:** 2026-11-15
- **Decided by:** arbiter (provisional, pending the PR's review round)
- **Status:** in force
- **Question:** Once the screen-wide pin also checked for cut lines (rr-approval-screen-form-4), every row type read as cut at both text sizes, relay or not, while the renders showed the text whole, and the stop rule halted the work. Is that a row fault or the instrument?
- **Decision:** The instrument. A test renderer given only a width first lays each text out on one line to measure it, and that measuring pass reads as truncated; the real layout draws whole. The fix is in the test only: the pin's renderer fixes its height to the content, with a comment saying why, and the diagnosis record is kept. Measured with the fix, the pin passes everywhere (no added glyph, nothing cut), and with the relay row's two old modifiers spliced back it fails at exactly the three relay cases at both sizes. Every cited splice run is at a head holding this change, since it changes the instrument under all of them, and the fresh verifier writes its own predictions from the code, not from the builder's list.
- **Why:** The stop rule found an instrument fault, the fix was made in the test, and the fixed instrument was shown to fire on a real cut. The one-line measuring pass can add no hyphen, so the added-glyph counts were never affected.
- **Supersedes:** none

### rr-approval-screen-form-4 — the screen-wide pin also refuses a cut line

- **Date:** 2026-11-15
- **Decided by:** arbiter (provisional, pending the PR's review round), within the operator's delegation of the mechanism
- **Status:** in force
- **Question:** The builder found that the glyph-count pin cannot see a cut line, since a truncated line drops characters and adds none, and raised four more points: the petname field, which no check covers; locale number formatting under verbatim text; the reach of the source check; and fixture coverage.
- **Decision:** The pin of record also requires that no line is truncated, at every row type and both text sizes. It lands with the relay fix; measured there, every case must read uncut, and a non-relay case that truncates stops and comes to the arbiter before any row changes. The petname field goes to the operator (rr-petname-field-1). Counts keep their locale formatting inside the verbatim text, as today. The source check reads every SwiftUI view that takes a localizable title; a custom view taking one stays outside it, as stated. The added fixture records are accepted.
- **Why:** The operator's rule is about what a person approves from, and a cut hides characters of the value; one assertion in the one pin over every row type is that rule's general form.
- **Supersedes:** none

### rr-approval-screen-form-3 — a source check keeps localizable literals off the approval rows

- **Date:** 2026-11-15
- **Decided by:** arbiter (provisional, pending the PR's review round)
- **Status:** in force
- **Question:** rr-approval-screen-form-2 left a residual: a localizable literal added later to an approval row would escape the setting unless a fixture happened to draw it. Close it with an enforced check, or put the choice to the operator?
- **Decision:** An enforced source check. A unit test reads the three approval-row source files and fails on any text or label view whose first argument holds a top-level string literal, unless it is marked verbatim or as a String; a second test checks the scanner on samples. It runs in CI's existing iOS simulator unit-test job and locally, with no CI or script edit. It fails closed: a source file it cannot read is a failure. The PR states what it does not cover: files outside those three, a localized key built some other way, and what a String value contains.
- **Why:** None stated beyond the ruling.
- **Supersedes:** none

### rr-approval-screen-form-2 — approval rows use verbatim text, so the setting reaches them

- **Date:** 2026-11-15
- **Decided by:** arbiter (provisional, pending the PR's review round), within the operator's delegation of the mechanism
- **Status:** in force
- **Question:** The screen-wide no-hyphenation setting did not reach every text: rows built from string literals still showed added hyphens. Why, and what changes?
- **Decision:** A text built from a string literal is a localizable key that carries the app's development language and ignores every language override. The one container setting stays, and every such literal on the rows a person approves from becomes verbatim text with the same words. Renders of cases that never hyphenated must be byte-identical before and after. The glyph count stays the pin of record at zero added glyphs, and a splice turning the enrolment line back into a literal joins the proofs. The remaining risk, a later literal on these rows, is closed by an enforced source check if one is cheap and has a natural home (rr-approval-screen-form-3); otherwise the choice goes to the operator. The PR text states both halves of the rule. The form that breaks between characters is not adopted, since it carries the same risk.
- **Why:** The builder measured the cause: under the setting, a verbatim text or a String value read zero added glyphs, and a literal did not.
- **Supersedes:** none

### rr-voiceover-check-3 — VoiceOver is checked on a TestFlight build after the merge

- **Date:** 2026-11-15
- **Decided by:** operator; arbiter (the reading that this check meets rr-voiceover-check-1's condition)
- **Status:** in force
- **Question:** The phone composer's first PR could not measure the accessibility language in a test (rr-voiceover-check-2). Does the PR wait for a VoiceOver check on a phone?
- **Decision:** No. The PR may merge; the operator checks VoiceOver on the approval rows on a TestFlight build after the merge, and anything found is fixed then. This does not withdraw rr-voiceover-check-1's condition. The arbiter's reading: the check on the operator's own TestFlight install is how that condition is met.
- **Why:** The operator gave no reason.
- **Supersedes:** none

### rr-voiceover-check-1 — VoiceOver on a real phone before outside testers get the build

- **Date:** 2026-11-15
- **Decided by:** operator
- **Status:** in force
- **Question:** The no-hyphenation setting may change the language in which VoiceOver reads the approval screen. That was unmeasured, and the simulator has no VoiceOver. Should there be a check on a real phone, and when?
- **Decision:** Before the outside-tester gate lifts. The phone composer's first PR may merge on its test of the accessibility language (if the test cannot measure it, the PR says so, and the phone check still stands). Having heard VoiceOver read the approval rows on a real phone running the merged screen-wide fix becomes a condition for any outside tester's build.
- **Why:** The operator picked the offered option against the arbiter's recommendation (a check before the merge) and gave no reason; the option's stated benefit was a faster merge, and its stated cost that a fault found later needs a follow-up change.
- **Supersedes:** none

### rr-approval-screen-form-1 — no hyphenation through a typesetting language without rules

- **Date:** 2026-11-15
- **Decided by:** arbiter (provisional, pending the PR's review round), on the operator's delegation in rr-approval-screen-1
- **Status:** in force
- **Question:** Two mechanisms stopped the inserted hyphens in the builder's experiments: a typesetting language with no hyphenation rules, and zero-width breaks between characters with the raw value as the accessibility label. The operator left the pick to the arbiter, after the renders. Which?
- **Decision:** The typesetting language with no hyphenation rules. Its pins: the glyph count over every row type at the narrowest width and two accessibility text sizes, requiring no added glyph; and a premise check that the system reports no hyphenation for that language, kept later only as a premise check (rr-approval-screen-plan-1). Zero-width breaks are not built. The builder sends a short plan before building.
- **Why:** One setting instead of a change to every value; each address starts its own line, where zero-width breaks ran addresses together; and no clash with a zero-width space arriving in a request. Its weakness, stated: it rests on the system having no hyphenation rules for that language, and a pin catches a change in CI, not on a shipped build running a newer system.
- **Supersedes:** none

### rr-approval-screen-1 — no added glyph on any row a person approves from

- **Date:** 2026-11-15
- **Decided by:** operator
- **Status:** in force
- **Question:** The phone's approval screen inserts hyphens that are not in the value: in relay addresses, in names, and in the confirmation words at the largest text size. How wide should the fix in the phone composer's first PR be?
- **Decision:** The whole approval screen. That PR carries one rule: no glyph that is not in the value appears on any row a person approves from (relay rows, member rows, confirmation words, names), held by one machine check over all of them. It replaces the per-row relay fix and widens the PR. The operator left the mechanism to the arbiter, to pick after the builder's renders and report with its reasons (rr-approval-screen-form-1). The outside-tester condition of rr-voiceover-check-1 attaches to this screen-wide fix; the release plan carries it as DIST-13.
- **Why:** The operator picked the recommended option. The reason on record is the arbiter's: an inserted hyphen cannot be told apart from a real one, and in a hostname it is legal, so the screen could show a value that is not the one signed.
- **Supersedes:** rr-relay-row-1 (in part: the fix's form, removing the relay row's two modifiers)

### rr-keyless-row-style-1 — the capability line is prominent, not a warning

- **Date:** 2026-11-15
- **Decided by:** operator
- **Status:** in force
- **Question:** As first landed, the new-member row's capability line showed the no-key sentence as grey footnote text and the key's short form in a proportional font. A relay's coordinator holds no key by design, so a warning colour would show on every ceremony that adds the relay. How should the line look?
- **Decision:** Prominent, without a warning colour: the no-key line in full-contrast text with a neutral icon, the key line monospaced like the existing added-key row, and a snapshot of the row, keyed and keyless, for the review round. The words do not change.
- **Why:** The operator picked the arbiter's recommendation, which differed from the builder's choice of an orange warning; the reason given was the relay coordinator above.
- **Supersedes:** none

### rr-keyless-g-4 — every endpoint-change row shows 16 hex characters

- **Date:** 2026-11-15
- **Decided by:** operator
- **Status:** in force
- **Question:** After the keyless change, a keyless member's endpoint change, most likely a relay's coordinator, would show 8 hex characters per side and no key-binding words, since a member with no capability key renders no words; rr-keyless-g-3 had kept existing change rows at 8. How should endpoint-change rows read?
- **Decision:** 16 hex characters on both sides of every endpoint-change row, keyed or not: one unguarded line in the view file with its test, in its own commit in the phone composer's first PR before the guarded edit. The cost shown (one line) proved low by a few lines, since the member row's 20-character cap had to go too (rr-keyless-g-4-impl-1, rr-s2-rows-shape-1); the operator was told.
- **Why:** The operator picked the recommended option and gave no reason; the option's stated reason was one rule for every row.
- **Supersedes:** rr-keyless-g-3 (in part: existing members' endpoint-change rows keeping 8 characters)

### rr-keyless-docheader-1 — one approved sentence in the digest's doc comment

- **Date:** 2026-11-15
- **Decided by:** operator
- **Status:** in force
- **Question:** The builder asked to add one sentence to the replay digest's doc comment in the guarded request file. It was not among the lines approved by name. Approve it?
- **Decision:** Approved by name, as an exact sentence. It tells a reader that a request holding a keyless member is digested in its own framed form, so a missing key cannot shift where entries begin, and that a fully keyed request is digested as before, so older ledger entries still match. It is inserted into the comment and re-wrapped; the lines above it are unchanged. It adds to rr-keyless-approval-1's named lines, and the guard entry covers the changed comment lines.
- **Why:** The operator picked the recommended option; the arbiter had checked the sentence against the plan's item 5 (rr-keyless-d-1).
- **Supersedes:** none

### rr-keyless-g-3 — a new member's endpoint shows 16 hex characters

- **Date:** 2026-11-14
- **Decided by:** operator
- **Status:** partly superseded by rr-keyless-g-4
- **Question:** rr-keyless-g-2 sets 16 hex characters for a new member's capability key, but the same row showed only 8 hex characters of the endpoint id, and for a keyless member, such as a relay's coordinator on an imported request, that prefix is the only value on the row the request supplies. How long should it be?
- **Decision:** 16 hex characters, matching the key's short form: a one-line change and its test in the unguarded view file, added to the first PR. The older change rows for existing members keep their 8-character forms, since they also show the eight comparison words. No guarded line changes.
- **Why:** The operator picked the recommended option. The reason on record is a note from another session, which the arbiter checked: the offline-search weakness that moved the key's short form to 16 applies equally to the endpoint prefix.
- **Supersedes:** none

### rr-keyless-f-4 — the key-removal refusal names the member by its local name

- **Date:** 2026-11-14
- **Decided by:** operator
- **Status:** in force
- **Question:** The refusal of rr-keyless-f-2 names the machine, and the phone's existing refusals print the machine's long id in that place. Which should it show: the local name, the id, or both?
- **Decision:** The name the operator gave the machine on this phone, and the long id only when no name is recorded. The lookup runs inside the two guarded loops that item 9 already edits (the import check and signing), and adds nothing else to that file. This refusal then reads differently from the file's older ones, which print ids. A later change to the text, which sits in a guarded signing file, needs another approval by name.
- **Why:** The operator picked the recommended option. A note from another session raised the point; the arbiter had left out the id when reporting that the wording stood.
- **Supersedes:** none

### rr-keyless-g-2 — the capability key's short form is 16 hex characters

- **Date:** 2026-11-14
- **Decided by:** operator
- **Status:** in force
- **Question:** How long is the short form of a new member's capability key (rr-keyless-g-1)? On precedent, short comparisons suit cases where an attacker gets one guess; where an attacker can search offline, short forms have failed; the project's own level is 64 bits (the eight key-binding words, the 16-hex root fingerprint).
- **Decision:** 16 hex characters on the first PR's new-member row; the arbiter later set its rendering, 16 characters then an ellipsis, as the existing added-key row shows a key. The eight key-binding words go to the join design as a candidate, and so does the operator's thought of checking a match with the phone's camera, unruled.
- **Why:** The operator picked an offered option after the arbiter's answer on precedent, and gave no reason; the option's stated reason was that 16 characters match the existing added-key row and the project's 64-bit level.
- **Supersedes:** none

### rr-keyless-f-3 — the no-key line is the independent reader's wording, for now

- **Date:** 2026-11-14
- **Decided by:** operator
- **Status:** in force
- **Question:** rr-keyless-f-1's no-key line was withdrawn after an independent read found that it overclaimed. Which wording replaces it?
- **Decision:** The wording the independent reader wrote after checking the code, approved as an exact string (the plan's item 11 holds it). In substance, it names the three kinds of request other machines refuse from a member with no key, and says the member can still connect and use its grants. It names today's three operations and needs updating if one is added. It is interim, until seats enforce that a keyless member may only coordinate (rr-keyless-c-1).
- **Why:** The operator picked the recommended option. The earlier line said a keyless member could not sign requests as itself, which an ordinary reader takes as unable to make requests in its own name; that is false, since a keyless member keeps its transport key and is named from the verified connection for SSH, the agent door and its own coordinator directory entry.
- **Supersedes:** rr-keyless-f-1 (in part: the no-key line)

### rr-keyless-approval-1 — the approval by name of the keyless change

- **Date:** 2026-11-14
- **Decided by:** operator
- **Status:** in force
- **Question:** The compose plan for keyless members, with the operator's answers to its open questions (rr-keyless-a-1 to rr-keyless-g-2), names exact edits to two guarded files. Does the operator approve the compose build making exactly those edits?
- **Decision:** Approved. The request file, items 1 to 5: the capability key becomes optional; an empty key stays out of the uniqueness set; one spelling at construction and decode; the comments and the unused error; selective digest framing. The signing engine, items 6 to 9: an optional key at mint, stored as absent; one comment; refusing a key removal at import and at signing, with the refusal text of rr-keyless-f-2. Also covered: the unguarded new-member row with the key's short form, the changed tests, and one guard-script entry per guarded file. The membership-diff file is not edited, and item 10 (rendering a removal) is not built. Conditions: the build starts once the answers are folded into the plan and its kickoff is cleared; a line not named returns as a new question; before each guard entry the builder shows the arbiter that file's diff against these lines, and the four digest checks of rr-keyless-d-1 must have run. Not covered: the seat-side rule and the default-on coordinator, which are separate plans. Later rulings add to the named lines: rr-keyless-f-4, rr-keyless-docheader-1 and rr-s2-c-comments-1; the built diff was approved by name in rr-s2-c-approve-1.
- **Why:** The operator approved the edits as posed. The review history shown with the question: the outside reviewer's last report on this plan was a block on two sentences; it then wrote the corrections itself, they were committed unchanged, and the previous arbiter declared the plan clear on that basis without a further outside read. The day's wording picks were read by an independent subagent, not by the outside reviewer, which reads the built PR at code-complete with the merge held (rr-astra-review-1).
- **Supersedes:** none

### rr-keyless-c-1 — any member may be keyless on the phone, and a seat-side rule is planned

- **Date:** 2026-11-14
- **Decided by:** operator
- **Status:** in force
- **Question:** The keyless plan lets any member be keyless. The operator asked whether coordinators should hold any authority at all, and said that a member without a key should be able to coordinate and nothing else, while a keyed daemon that also coordinates does both; the current set-up read to them as unnatural. What is the rule's reach?
- **Decision:** A direction in two steps, which the operator said matched what they had in mind. First, the phone change goes ahead as planned: it accepts a keyless member and refuses a key removal, and the review's no-key line states only what seats enforce today. Second, a plan is directed for a seat-side rule that gives the empty capability slot one meaning everywhere: seats refuse a keyless member at every door they serve, the grant plane refuses a grant naming one, and a keyed daemon that also coordinates is unchanged; no request field, no schema change and no meaning for the reserved role field. The arbiter later added that the rule is read in both directions, covering what a seat dials a keyless member for as well as the doors it serves. The plan returns with its warrant, exact normative text and size, starting with a read of what a relay's coordinator needs from seats. This approves no seat-side text, and the signed-role option is not taken. Two thoughts the operator raised are recorded as ideas, not rulings: a managed relay's coordinator picked for the operator, and a self-hosted relay's coordinator switched on as one step of adding its host.
- **Why:** The operator wants the meaning of no key to hold by construction, not to rest on the absence of grants.
- **Supersedes:** none

### rr-keyless-d-1 — selective framing for the replay digest

- **Date:** 2026-11-14
- **Decided by:** operator
- **Status:** in force
- **Question:** The phone's replay digest, which the phone keeps to itself and which never crosses a wire, frames each member's capability key as a raw slot. How is a request with a keyless member digested?
- **Decision:** Selective framing, the plan's item 5: a fully keyed request digests exactly as today, and a request with any keyless member uses a new domain with length-prefixed key slots. Four checks are owed in the first PR before its guard entry: the example key through the crate, both request forms signed independently, the replay attempt, and historical keyed digests matching byte for byte.
- **Why:** The operator accepted the arbiter's recommendation after first asking for the gap to be sized against the plan template's warrant questions, and gave no reasons of their own.
- **Supersedes:** none

### rr-keyless-f-2 — the words of the key-removal refusal

- **Date:** 2026-11-14
- **Decided by:** operator
- **Status:** in force
- **Question:** What does the phone say when it refuses a request that would remove a recorded member's capability key (rr-keyless-b-1)?
- **Decision:** The arbiter's plainer draft, approved as an exact string; the plan's item 9 holds it. It says that the request would remove the named member's capability key, and that the phone's record holds a key for that member while the request has none. Who it names is set by rr-keyless-f-4, and a name of only spaces counts as none (rr-s2-c-blankname-1).
- **Why:** The operator picked the recommended option, provisionally until an independent read of the strings came in; that read found this one accurate.
- **Supersedes:** none

### rr-keyless-f-1 — the new-member row's capability words

- **Date:** 2026-11-14
- **Decided by:** operator
- **Status:** partly superseded by rr-keyless-f-3
- **Question:** What words does the new-member row's capability line use, with a key and without one?
- **Decision:** The arbiter's plainer drafts. With a key, the line names the capability key followed by the key's short form (rr-keyless-g-1, rr-keyless-g-2). The no-key line picked here was withdrawn by the arbiter within the hour, after an independent read found that it overclaimed, and rr-keyless-f-3 replaced it. Both picks were provisional until that read.
- **Why:** The operator picked the recommended option; the independent read found the key-present line accurate.
- **Supersedes:** none

### rr-keyless-g-1 — a new member's row shows its key's short form

- **Date:** 2026-11-14
- **Decided by:** operator
- **Status:** in force
- **Question:** The plan's standing review showed nothing of a new member's capability key. Show a short form of the key on the row, or state the gap as a limit?
- **Decision:** Show a short form on the new-member row in the first PR, in the unguarded view file, a scope addition to that PR. Its length was left open and set by rr-keyless-g-2. A short form is a spot check, not proof.
- **Why:** The operator picked the recommended option.
- **Supersedes:** none

### rr-keyless-e-1 — an empty key becomes absent at construction

- **Date:** 2026-11-14
- **Decided by:** operator
- **Status:** in force
- **Question:** Where does an empty string for the capability key become the one spelling of no key: at construction, in the review comparison, or at each entry point?
- **Decision:** At construction, the plan's item 3 as written: the request type's three initializers and three decode paths turn an empty string into an absent key. No stored-data migration and no edit to the baseline file (by reading, not compiled).
- **Why:** The operator picked the recommended option. With it, the refusal of rr-keyless-b-1 keeps the guarded edit to two files.
- **Supersedes:** none

### rr-keyless-b-1 — removing a member's capability key is refused

- **Date:** 2026-11-14
- **Decided by:** operator
- **Status:** in force
- **Question:** With members allowed to hold no capability key, what does the phone do with a request that drops the key of an existing member whose record has one: refuse it, or render it as a row saying the capability key was removed?
- **Decision:** Refuse it, at import and again at signing (the plan's item 9, not item 10). The guarded edits stay in two files, given that the empty key becomes absent at construction (rr-keyless-e-1). The stated cost: a coordinator that already has a key cannot be converted in place; it stays keyed, with owed t13/85 and rr-compose-path-3 still applying to that mesh, or is removed and re-added as a new identity. A removal row could follow later as its own named change.
- **Why:** The operator picked the recommended option.
- **Supersedes:** none
