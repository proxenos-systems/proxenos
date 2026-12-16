# Rulings ledger

Commit messages and docs cite rulings by id (`rr-process-4`, `grant-plane-19`,
`rr-avf-port-s1-7`). A ruling is a decision on one question that came up during
the work: a design choice, a review finding's fate, a process rule. It is
smaller than an ADR. This file, with the fragments under `pending/` that the
next version bump folds in, is where every cited id resolves. A ruling records
the call made at the time, on what was known then. Its Why is the reason given,
not a claim that it was right. Many were close calls, and any of them may be
superseded by a later ruling.

This file is a record, not a spec. An entry's Status says whether it still
binds; a spent or wholly superseded entry binds nothing, and a partly superseded
one binds only what remains. Where docs or code carry what a ruling requires,
read them for the current text; if they disagree with what an entry still binds,
raise it rather than pick one. Look up one id by its row or its `### <id>`
heading, here or in `pending/`; to add an entry, read these rules and
`pending/README.md`. Don't read the whole file into context.

## Rules for this file

1. **One entry per ruling id, newest first.** The summary table and the
   sections are both ordered by the ruling's date, newest at the top; within one
   track on one date, the higher number goes first. The fold places a
   fragment's entries the same way; where date and track leave the order open,
   a later merge goes above an earlier one.
2. **Every id gets a table row**: every id cited anywhere, and every id an
   entry names (a supersede target, say), cited or not. **A section only where
   the decision still matters**, meaning it still constrains code, docs or process. A spent ruling
   (a plan greenlight, a commit-message approval, merge words, a one-round
   review triage) is a row only, and the row's Decision cell carries it.
3. **Entries are immutable once merged**, a fragment's from its merge; the
   edits below are made wherever the entry lives. The one allowed edit is the
   `Status` value, from `in force` to `superseded by <id>`, or to `partly superseded by
   <id>` when the new ruling replaces only part of the old one; a later partial
   supersession appends its id by the same edit (`partly superseded by <id>[;
   <id>…]`, in date order). A changed decision is a new entry whose `Supersedes` names the old id
   (`<id> (in part: <what>)` for a partial one), and the same PR flips the old
   entry's Status. A row-only entry carries its status as the Decision cell's
   first words (`Spent.`, `Superseded by <id>.`, `Partly superseded by <id>.`,
   `Source not recovered.`), and that marker is the one allowed edit to the row.
   One more edit is allowed, append-only: when an entry misstates its own source
   record, a line `- **Correction (YYYY-MM-DD):** <what the record actually
   says>` is added at the end of the section, or a dated correction sentence at
   the end of a row-only entry's Decision cell. A correction never records a
   changed decision; that is a new entry. Nothing else in a merged entry is ever
   rewritten.
4. **Paraphrase only.** No quoted words from the person who ruled and no text
   copied from a chat. Leave out private values: email addresses, account, key
   or team identifiers, network addresses or hostnames beyond the fleet names
   the repo already uses, key or certificate bytes, vault or keychain names,
   session links. A ruling on a trademark, naming, distribution-region, legal,
   patent or commercial matter gets a neutral row with no reasons. A PR that
   adds or corrects an entry gets a privacy read of each such entry in its
   review round; the lint catches value-shaped leaks only, never paraphrase.
5. **Never invent a ruling.** An entry comes from the decision's own record. If
   that record is missing, the row says `source not recovered` and gives
   nothing else.
6. **An entry rides the PR that carries the ruling's change.** The PR that
   implements a ruling adds its entry, as a fragment (rule 7); no later catch-up
   PR. The 2026-11 backfill of every id already cited in history is the one
   exception.
7. **New entries land as fragments.** A PR writes its new entries to a new file
   of its own under `pending/` (its README has the format), never to a fragment
   already on main. The version-bump commit folds them in, filling each Lands
   in from git; until then this file and `pending/` are one ledger.
8. **A commit that rests on a ruling names it in a trailer**: `Ruling: <id>`,
   exactly one id per line, repeated for several. It goes after
   `Co-Authored-By:` and before `Draft-Provenance:` (which stays the last line,
   `.githooks/commit-msg`). CI's docs-tracker job runs `node
   tools/tracker/tracker.mjs rulings` on every PR and queue entry, which fails
   when a trailer is not exactly one id, when its id has no row here or in
   `pending/` at the PR's head, or when a line starting `Ruling:` sits outside
   the trailer block, where git does not read it. Older commits' few body-prose
   `Ruling:` lines lie outside every PR's range and stay as history.

Field meanings:
- **Decided by:** `operator` (the maintainer) or `arbiter` (the delegated
  reviewer: it rules on plan shape, evidence form and commit messages, and on
  operator questions while the operator is away; the operator can overrule it).
- **Status:** `in force`, `spent` (applied once, constrains nothing now),
  `superseded by <id>`, `partly superseded by <id>[; <id>…]` (ids in date
  order; the parts no newer entry names still stand), or `source not
  recovered`.
- **Correction:** a dated, appended note fixing a summary that misstates its
  source record (rule 3); the original text stays above it.
- **Lands in:** the PR(s) that carry the change. An entry folded from a
  fragment names one PR, the one that brought the fragment onto the branch the
  fold ran against. An earlier entry for a ruling first applied on a release
  branch names that PR, plus "reaches main with #NNN".

## Summary

| Id | Date | Decision | Lands in |
|---|---|---|---|
| rr-fc-version-floor-6 | 2026-11-10 | Spent. Arbiter: on #842's review delta, the Firecracker version rule (the pinned line, its v1.16.2 floor and the pure check of a `--version` line) moves to one file in the sandbox crate, re-exported under its existing names, which `proxenos-doctor` compiles in via `#[path]` as it already does for the host posture classifier; the doctor's hand copy and its drift checks are deleted, and the shared table runs in both binaries. | #842 |
| rr-fc-version-floor-5 | 2026-11-10 | Spent. Arbiter: on #842's review delta, the byzantion/8.5 and byzantion/9.6 evidence runners' require-tier export (rr-fc-version-floor-3, in part) is withdrawn, since it recorded an absent or refused tier as a failed arm instead of deferred; the runners keep main's preflight, with a header comment naming the floor. | #842 |
| rr-fc-version-floor-4 | 2026-11-10 | Spent. Arbiter: on #842's review, the Firecracker version check refuses a leading-zero patch (`v1.16.02`) and keeps refusing SemVer build metadata (`v1.16.2+build`); both shapes get table rows and a sentence in the predicate's doc, and the property test encodes the rule. Both shapes are hypothetical. | #842 |
| rr-fc-version-floor-3 | 2026-11-10 | Partly superseded by rr-fc-version-floor-5. Arbiter: on #842's review, the byzantion/8.5 and byzantion/9.6 evidence runners go back to their coarse `v1.16.x` preflight and export `PROXENOS_REQUIRE_FIRECRACKER_TIER=1`, so the daemon's probe is the one floor rule and a VMM it refuses fails the run instead of deferring every arm. | #842 |
| rr-owed-t13-81-3 | 2026-11-10 | Spent. Operator: approved owed t13/81's Blocking line and the PRD's DIST-12 line as worded. | #840 |
| rr-owed-t13-81-2 | 2026-11-10 | Operator: owed t13/81 (a killed ssh leaves its mesh dial running on Unix) is filed at severity low and blocks Gate BETA for outside distribution (DIST-12): it is fixed before a macOS or Linux proxd bundle goes outside the PBC. [§](#rr-owed-t13-81-2--owed-t1381-blocks-gate-beta-for-outside-distribution) | #840 |
| rr-fc-version-floor-1 | 2026-11-10 | Operator: the daemon's startup probe and `proxenos-doctor` raise the accepted Firecracker VMM floor to v1.16.2 now, and invariants.md's pin sentence states that floor beside the unchanged `v1.16.x` line, naming GHSA-48ww-rqpp-2mgm. Arbiter: a pre-release at the floor (`v1.16.2-dev`) is refused, and 1.17.x stays refused. [§](#rr-fc-version-floor-1--firecrackers-accepted-floor-is-v1162-and-the-invariants-say-so) | #842 |
| rr-licence-texts-36 | 2026-11-09 | Operator: `ios/mesh-cert-ffi/build-ios.sh` refuses before building when cargo-about or node is missing; `PROXENOS_ALLOW_NO_LICENCES=1` opts out for a build that stays inside the PBC (CI's ios lane, the simulator tests). Arbiter: every run removes the script's own earlier XCFramework and generates the texts before building, so a run that cannot produce them leaves nothing to link. The real guard is an archive-time check the beta-branch Settings-page PR adds; until then the first external TestFlight cut is checked by hand. [§](#rr-licence-texts-36--llm-roots-build-refuses-without-its-licence-texts) | #836 |
| rr-process-11-7 | 2026-11-09 | Spent. Arbiter: on #835's review delta, three ledger findings are fixed before merge rather than by later Correction lines: the -3 row records the summary line it approved, the rr-process-11 Decision names the commit that holds the approved wording and where its corrections are listed, and the -6 row follows; the delta's other findings were answered without a change. | #835 |
| rr-process-11-6 | 2026-11-09 | Spent. Operator: on #835's review, the review-round pre-check line stops summarizing the review-process third-party paragraph and becomes a pointer that tells the pre-check to read that paragraph and rate by it. Arbiter: the review-round skill's other MAJOR wording and the PR review request stay unchanged, fixed on report, since review-process is the authority; the rr-process-11 Decision states which wording was approved. | #835 |
| rr-process-11-5 | 2026-11-09 | Spent. Operator: approved a wording of the review-round pre-check line that carried the review-process third-party paragraph's limit to findings that nothing we ship reaches today; rr-process-11-6 replaced that line before it merged. Arbiter: the -2 and -3 rows name the two documents instead of the kickoff's labels; the plan-template's Warrant line template and checklist stay unchanged, fixed on report if a plan slips past; the round's other points were not findings. | #835 |
| rr-process-11-4 | 2026-11-09 | Spent. Arbiter: the local pre-check's finding that a ruling id cited in this PR's commit body had no ledger row is fixed with row-only entries for the session's rulings, and the rr-process-11 Decision is corrected to say only the plan-template text gives a security or privacy fix priority. | #835 |
| rr-process-11-3 | 2026-11-09 | Spent. Operator: on two points from the local review round, the plan-template third-party text's lead sentence gains the clause that a check the repo could later remove still answers the extra lines, so a checker that adds no permanent mechanism is reached; and the review-round pre-check prompt gains one line rating a finding about third-party packaging and metadata by the review-process third-party paragraph, a line rr-process-11-6 later replaced with a pointer to it. The fixer's other points were left as approved. | #835 |
| rr-process-11-2 | 2026-11-09 | Spent. Operator: approved changing the plan-template third-party text's self-reference from this paragraph to this rule in both places, so its safeguard covers the whole block. | #835 |
| rr-process-11-1 | 2026-11-09 | Spent. Arbiter: greenlit the session's plan for landing rr-process-11 as one docs-procedure PR, with no CLAUDE.md checklist line (none was asked for, and it would be normative text of its own). | #835 |
| rr-process-11 | 2026-11-09 | Operator: a check on what third parties publish about their packages answers three more Warrant lines before any design and gates only a deal breaker (plan-template); a review finding in that area that nothing we ship reaches is fixed or filed, never a MAJOR unless it would be a deal breaker (review-process); neither text lowers a security or privacy matter. [§](#rr-process-11--checks-on-what-third-parties-publish-about-their-packages-gate-only-a-deal-breaker) | #835 |
| rr-licence-texts-35 | 2026-11-09 | Spent. Arbiter: the replace built under rr-licence-texts-34 was accepted as inside that ruling (ring without a clarification, the shared-slice pin for curve25519-dalek, the one dropped cargo-about diagnostic, the tag line in docs/build/release.md), and the fresh PR's ledger form was approved with four fixes. | #836 |
| rr-owed-t13-80-2 | 2026-11-09 | Operator: website PR #4's beta subscription-records row keeps its wording, deletion on request included; before owed t13/80's fix, a deletion request on any entitlement host, every one on a beta host, is done by hand with the procedure written in that item. No runbook step, no backport to beta-2, no separate owed item. [§](#rr-owed-t13-80-2--a-deletion-request-before-owed-t1380s-fix-uses-its-by-hand-procedure) | #834 |
| rr-owed-t13-80-1 | 2026-11-09 | Operator: owed t13/80 (a deletion request misses a moved subscriber's older row) is filed at severity medium, the fix not built, and blocks Gate RELEASE: it is fixed before the first paid public App Store release, whose privacy text promises deletion on request. Website PR #4 is not held for it. [§](#rr-owed-t13-80-1--owed-t1380-blocks-gate-release) | #834 |
| rr-licence-texts-34 | 2026-11-09 | Operator: the third-party licence texts come from cargo-about, run with --fail over each artifact's manifests under about.toml's accepted list and sha256-pinned clarifications naming crates' own licence files, plus each bundled npm package's root licence files; the checker, its exceptions, the checked-in texts, the COPYRIGHT handling, its tests and its splice suites go; a lapsed clarification is listed in CI's job summary and read at every tag, never failing a build; a runtime npm dependency missing from the full build's bundled list fails the check; a fresh PR from main, with #833 closed unmerged as its archive. The arbiter added the npm licence check and the README's statement of what ships. [§](#rr-licence-texts-34--the-licence-texts-come-from-plain-cargo-about-with-clarifications-and-the-checker-goes) | #836 |
| rr-licence-texts-33 | 2026-11-09 | Spent. Arbiter: the t13/59 PR's -31 and -32 ledger entries were approved with three fixes; -32 stands with the corrected count of 20 notices, which the arbiter reports to the operator. | #833 |
| rr-licence-texts-32 | 2026-11-09 | Superseded by rr-licence-texts-34. Operator: ring 0.17.14's ISC notices from its own source-file headers are checked in exactly as cargo-about extracts them, with its LICENSE-other-bits shipped and the entry tied to the exact version; checking in notices a package's own source files carry, for the exact version, exactly as extracted, is a maintainer entry. (Text: #833, closed unmerged.) | #833 |
| rr-licence-texts-31 | 2026-11-09 | Superseded by rr-licence-texts-34. Operator: the licence check guards only against our own errors: each package's own licence files ship as carried and the tool stops judging their content; every AND conjunct still needs a text, and every licence or notice file, at any depth, ships or is a finding; the tool supplies a generic text only for Apache-2.0 and MPL-2.0, any other id refused and not waivable. Stop rule: after this round's fix commit and its one narrow delta plus lens read, a finding holds the PR only if the tool drops or substitutes a text or notice that exists, or it hits a package we ship; anything else goes to one owed hardening item. (Text: #833, closed unmerged.) | #833 |
| rr-licence-texts-30 | 2026-11-09 | Spent. Arbiter: the t13/59 PR's -29 ledger entry was approved with three fixes, and the narrow-delta round's placeholder fix bounded so each appendix heading exempts only its own licence's sample lines, once. | #833 |
| rr-licence-texts-29 | 2026-11-09 | Superseded by rr-licence-texts-34. Operator: all ten findings of #833's narrow delta are fixed in one commit, each failing closed where it can, then read by one more narrow review delta over that commit and by one read with a single lens: find an input that passes silently. Arbiter's additions: the placeholder fix may not depend on position, and each silent-pass shaped fix gets a table row. (Text: #833, closed unmerged.) | #833 |
| rr-licence-texts-28 | 2026-11-09 | Spent. Arbiter: the t13/59 PR's ledger entries for -25 and -26, and the changed -17, -19 and -22 entries, were approved with four fixes and five small ones. | #833 |
| rr-licence-texts-27 | 2026-11-09 | Spent. Arbiter: the t13/59 PR's ledger entries for -22, -23 and -24 were approved with three fixes. | #833 |
| rr-licence-texts-26 | 2026-11-09 | Superseded by rr-licence-texts-34. Operator: every COPYRIGHT file a shipped package carries is pinned by a checked-in sha256 after a person reads it, so a new or changed one fails the check and prints the line to paste; the licence-name list stays as a second signal, deciding which files also need a written reason; the twelve provisional waivers of rr-licence-texts-19 are ratified; built in #833 and read by its narrow delta. (Text: #833, closed unmerged.) | #833 |
| rr-licence-texts-25 | 2026-11-09 | Operator: the PRD's outside-distribution list gains DIST-11: owed t13/78 is fixed before the first tagged release whose DMG or AppImage goes outside the PBC, and gates neither a hand-built beta DMG or AppImage, nor an external TestFlight build of LLM Root, nor the tag's proxd bundle, which carries no frontend build; the first approved line wrongly said the tag workflow builds no proxd bundle and was replaced the same day. [§](#rr-licence-texts-25--dist-11-scopes-t1378-to-a-tagged-release-whose-dmg-or-appimage-goes-outside) | #836 |
| rr-licence-texts-24 | 2026-11-09 | Superseded by rr-licence-texts-34. Operator: getset 0.1.7's own LICENSE, GitHub's MIT template with its copyright line unfilled, ships exactly as the crate carries it, hash-pinned, with a waiver stating that fact; a template-text waiver on a package's own file becomes a maintainer entry in the licence tool's README, while template text the tool itself supplies stays refused; getset joins t13/75's upstream asks, and nobody asks upstream without the operator's go. (Text: #833, closed unmerged.) | #833 |
| rr-licence-texts-23 | 2026-11-09 | Superseded by rr-licence-texts-34. Operator: the delta review's MAJOR on #833 (a plain base text covering a WITH conjunct) is fixed with the delta's minors in one commit, followed by one review delta over that commit only; a further MAJOR comes back to the operator. (Text: #833, closed unmerged.) | #833 |
| rr-licence-texts-22 | 2026-11-09 | Arbiter, provisional until the delta round and the operator's confirmation on return: on #833's review, the licence check raises `no-text` for every AND conjunct of any expression shape that gets no text, proved by a cited splice run; brotli-decompressor's reviewed BSD-3-Clause file replaces the generic MIT text, within rr-licence-texts-8's maintainers' rule, and the check refuses any shipped text that keeps a template placeholder; owed t13/78's gate was left to the operator, who ruled it Gate BETA, outside distribution (severity low). [§](#rr-licence-texts-22--every-and-conjunct-needs-a-text-and-no-shipped-text-keeps-a-template-placeholder) | #836 |
| rr-licence-texts-21 | 2026-11-09 | Spent. Arbiter: the t13/59 PR's ledger sections were approved with five wording fixes, and the licence tool's COPYRIGHT detector reads each licence family on its list by its SPDX id form too, before the push. | #833 |
| rr-licence-texts-20 | 2026-11-09 | Spent. Arbiter: the t13/59 PR's ledger entries were not approved as first drafted: every binding row gets a section and a spent one its `Spent.` marker, -17's and -14's additions are attributed to the arbiter and the builder, and -16 gains the review-clear wait from a standing direction. | #833 |
| rr-licence-texts-19 | 2026-11-09 | Superseded by rr-licence-texts-34. Arbiter, provisional until the PR's review round and the operator's confirmation on return: for now every foreign-terms waiver goes to the operator first; procfs and procfs-core get hash-pinned foreign-terms waivers with facts-only reasons, under -17's pick; the 11 gtk-rs crates and utf8_iter (whose COPYRIGHT names a public-domain and CC0 dedication the detector's name list lacked, now added) get the same, not ruled by the operator, in their own commit with the gtk-rs line for counsel's list (t13/71), ratified or struck before any merge words. The operator ratified the twelve waivers of items 3 and 4 under rr-licence-texts-26, later the same day, remotely; item 2's procfs waivers rest on rr-licence-texts-17's pick, and item 1 stays the arbiter's interim rule. (Text: #833, closed unmerged.) | #833 |
| rr-licence-texts-18 | 2026-11-09 | Operator: the licence check refuses a runtime dependency in `app/package.json` that the Vite build's bundled-package list omits, unless the exceptions file's not-bundled list names it with a reason, so a CSS- or font-only package fails loudly; three loud or fail-closed residuals (the feature guard's false positive on build and dev edges, release.yml's late npm comparison, and ci-app-exec.sh seeing only the mounted workspace) are stated in the PR. [§](#rr-licence-texts-18--a-runtime-npm-dependency-the-build-does-not-bundle-must-be-named-or-the-check-fails) | #836 |
| rr-licence-texts-17 | 2026-11-09 | Superseded by rr-licence-texts-34. Operator: every COPYRIGHT file of a shipped package ships as a notice beside its licence text; the check flags one that names a licence outside the package's declared expression, and such a file needs a reviewed exception pinned to its bytes; procfs's documentation terms join counsel's list (t13/71). Arbiter, provisional until the PR's review round: the check must also not pass silently on a COPYRIGHT file it cannot classify. (Text: #833, closed unmerged.) | #833 |
| rr-licence-texts-16 | 2026-11-09 | Operator: the producer half is tested before it is needed: one branch-bundles.yml dispatch on the PR branch at its green head, one local DMG and one local AppImage build with licence texts required, and the first rc tag's run as the test of release.yml's wiring, said in the PR and the release checklist. The dispatch also waits until the PR's review is CLEAR: a standing direction (2026-10-14) the arbiter applied, not part of this pick. [§](#rr-licence-texts-16--the-producer-half-is-tested-before-it-is-needed) | #836 |
| rr-licence-texts-15 | 2026-11-09 | Superseded by rr-licence-texts-34. Arbiter, provisional until the PR's review round: the licence tool's discrimination proofs run through two panoptest suites in discriminate-doc's form (expect=pass, exit 0 only when the splice is caught, the control VIOLATED, an empty selection or a missing prerequisite an instrument error): discriminate-licences over the table tests and discriminate-licences-check over the real-graph check. The coordinator proposed the form on the precedent of the ee workspace's discrimination suite and the arbiter agreed; a pass-expecting suite read backwards was declined for consistency. (Text: #833, closed unmerged.) | #833 |
| rr-licence-texts-14 | 2026-11-09 | Superseded by rr-licence-texts-34. Operator: the licence tool's npm side keeps every AND conjunct and picks within each OR group, the unchosen-half exemption holds only inside an OR group whose other member ships, and an expression with an AND inside an OR group is refused; whether the tool moves onto an SPDX parser is decided before the repository goes public (owed t13/77). The builder also refuses AND and OR side by side without parentheses, a shape beyond what the operator was shown. (Text: #833, closed unmerged.) | #833 |
| rr-t1-07-3 | 2026-11-09 | Spent. Operator: owed t1/07's shell proofs (the two harnesses, the splice patches and their outputs), which lived only in the builder's worktree, are committed under the release-readiness results before #830 merges, with t1/07's close text pointing there and one delta review of that commit before the PR is final. | #830 (reaches main with #759) |
| rr-licence-texts-13 | 2026-11-09 | Operator: CI's licence-texts job runs on every pull request, queue entry and push to main for now; a self-hosted runner for its pull-request runs is possible through the linux lane's pull-request-only runner variable, and is not applied. [§](#rr-licence-texts-13--the-licence-texts-ci-job-runs-on-every-pull-request-for-now) | #836 |
| rr-licence-texts-12 | 2026-11-09 | Operator: a proxd bundle refuses to package without its third-party licence texts unless PROXENOS_ALLOW_NO_LICENCES=1 marks it for the house's own seats; no CI job sets it. [§](#rr-licence-texts-12--a-proxd-bundle-refuses-to-package-without-its-licence-texts-unless-opted-out) | #836 |
| rr-licence-texts-11 | 2026-11-09 | Operator: a notarized DMG and every AppImage refuse to build without their third-party licence texts; only CI's two internal AppImage builds opt out, with PROXENOS_ALLOW_NO_LICENCES=1; the release doc gives the pinned cargo-about install. [§](#rr-licence-texts-11--a-notarized-dmg-and-every-appimage-refuse-to-build-without-their-licence-texts) | #836 |
| rr-licence-texts-10 | 2026-11-09 | Spent. Operator: the t13/59 PR's first review is `/review high opus`, one round plus one delta. | #833 |
| rr-licence-texts-9 | 2026-11-09 | Operator: each artifact's licence file names where the source of each MPL-2.0 package it carries is published, at the exact version; later, those packages' source joins t13/72's archive beside each bundle. [§](#rr-licence-texts-9--each-artifacts-licence-file-names-where-its-mpl-20-packages-source-is) | #836 |
| rr-licence-texts-8 | 2026-11-09 | Superseded by rr-licence-texts-34. Operator: the routine exception entries land, and a maintainer adds future entries of the same kinds without a ruling (shipping a file the package carries; waiving a file with no licence text, or an alternative the package offers; an upstream text at the exact version), while a licence outside the accepted list, text from another version or source, or a waiver for code that is not compiled goes to the operator; an entry survives a version bump while its pinned files are byte-identical, and a failure prints the entry to paste; an exception for vendored sources holds only while the cargo feature that compiles them stays off; crossbeam-channel's third-party file is waived as a file-scope fact; the five netlink crates ship their own licence file under its real name, MITNFA, accepted for those crates only. Arbiter, not objected to by the operator: the six crates with no licence text of their own ship the closest real text, and asking upstream is a follow-up that blocks nothing. (Text: #833, closed unmerged.) | #833 |
| rr-ios-subscription-period-2 | 2026-11-09 | Spent. Operator, by selection: three calls on the iOS purchase-screen PR. The hand-run splice proofs stand for this PR, and an owed item is filed for a Swift discriminate suite; the introductory line's missing eligibility check is an owed item gating the first App Store release and is not widened into this PR; the three app strings that said "Apple ID" now say "Apple Account", changed here. | #828 |
| rr-licence-texts-7 | 2026-11-09 | Operator: the app's npm licence texts come from the packages its Vite build actually bundles, listed by an inline build hook, and are checked by the same wrapper and rules as the Rust crates; no new dependency. [§](#rr-licence-texts-7--the-apps-npm-licence-texts-come-from-what-the-vite-build-bundles) | #836 |
| rr-licence-texts-6 | 2026-11-09 | Operator: cargo-about stays, with Apache-2.0 first in its order. The wrapper's generic-text rule holds for every licence except Apache-2.0, whose canonical text is accepted when the crate ships no licence file or an Apache-named one; a crate shipping a NOTICE file fails until it is carried; the remaining MIT and BSD misses and the no-file MIT and BSD crates get checked-in exceptions. [§](#rr-licence-texts-6--cargo-abouts-generic-apache-20-text-is-accepted-and-a-notice-file-must-be-carried) | #836 |
| rr-licence-texts-5 | 2026-11-09 | Operator: owed t13/72 gates only the proxd bundles, the AppImage and the DMG, not an external TestFlight build of LLM Root; it is cleared by shipping the components' licence texts in each artifact and publishing each bundle's source for them beside it, with counsel reviewing the result under t13/71; PRD DIST-10 says so. The later session measures first (the AppImage's bundled libraries, whether the exact source versions can be fetched, the archive size), records a manifest per artifact, and carries full source beside each outside bundle, reusing it for an identical manifest. Arbiter, not objected to by the operator: the manifest also lists the Node and Bun binaries copied into the guests, and the plan measures what they bundle. [§](#rr-licence-texts-5--t1372-gates-the-bundles-the-appimage-and-the-dmg-cleared-by-texts-and-published-source) | #836 |
| rr-licence-texts-4 | 2026-11-09 | Operator: the guest images and the AppImage's bundled host libraries become their own owed item (t13/72), gating outside distribution; t13/59's change makes no claim about them. [§](#rr-licence-texts-4--the-guest-images-and-the-appimages-host-libraries-become-their-own-owed-item) | #836 |
| rr-licence-texts-3 | 2026-11-09 | Operator: LLM Root shows its third-party licence texts on a Settings.bundle page, not an in-app screen; this PR's `build-ios.sh` generates the text, and the page is wired in its own PR on the beta branch, where the app as built lives. [§](#rr-licence-texts-3--llm-roots-licence-texts-go-on-a-settings-page-wired-on-the-beta-branch) | #836 |
| rr-licence-texts-2 | 2026-11-09 | Operator: DIST-1 names every outside-distributed artifact (the proxd bundles, the Linux AppImage, the macOS DMG and LLM Root) and the licence texts of its Rust crates and npm packages, plus `NOTICE`; no Appendix B line is added. [§](#rr-licence-texts-2--dist-1-names-each-outside-distributed-artifact-and-no-appendix-b-line-is-added) | #836 |
| rr-t1-07-1 | 2026-11-09 | Operator: owed t1/07's fixes go ahead as planned, with a low-effort review: the PRD and runbook state the pre-R4b voucher measurements apart, 8b's new-slot admission as a race the boot refresh won, not a rule; §3.6 renames an earlier paths record, gives the new one its name only after a two-line count and refuses aloud; §10 names each empty value's cause and dates the E2 stand-in rounds; the T1-03 record cites the coordinator's lock grant; a hand harness with saved outputs proves the rig fixes. [§](#rr-t1-07-1--owed-t107s-fixes-the-pre-r4b-measurements-apart-and-36-refuses-aloud) | #830 (reaches main with #759) |
| rr-licence-texts-1 | 2026-11-09 | Operator: owed t13/59's licence texts come from cargo-about, pinned by version and installed in a separate producer job, never the signing job, under an in-repo wrapper that fails the build in three cases: canonical licence text standing in for a crate that ships a licence file; a file named for a licence outside the crate's metadata expression; a licence file left unshipped that is not the unchosen half of a dual licence. Text inside a generically named file the tool does ship is an accepted residual. iroh-relay's attribution joins iroh's in `NOTICE` in the same PR. [§](#rr-licence-texts-1--cargo-about-under-a-strict-wrapper-produces-the-third-party-licence-texts) | #836 |
| rr-rust-privacy-21 | 2026-11-09 | Spent. Arbiter: on #832's review delta, the in-place edits of the unmerged entries rr-rust-privacy-14 and -16 stand (an entry is immutable from its merge), the -16 row is reworded, and a review run that marks itself incomplete does not count as the PR's delta: it is run again over the whole range. | #832 |
| rr-rust-privacy-20 | 2026-11-09 | Spent. Arbiter, applying the operator's standing approval for delta rounds after an approved first review: #832 gets one review delta. | #832 |
| rr-rust-privacy-18 | 2026-11-09 | Operator: owed t13/76 (a renewal-status notice that overtakes a resubscribe leaves the row inactive) blocks Gate RELEASE: it is fixed before the first paid public App Store release, not before outside distribution. [§](#rr-rust-privacy-18--owed-t1376-blocks-gate-release) | #832 |
| rr-rust-privacy-17 | 2026-11-09 | Spent. Operator: approved the README's billing-retry sentence naming two routes of the accepted residual, and the renewal-status fold applying to an active row only, with the inactive-row gap filed as owed t13/76. | #832 |
| rr-rust-privacy-16 | 2026-11-09 | Operator: a renewal-status notification whose transaction names a later period than an active row holds folds that period with its stamp, closing the one case where a stamp was stored on an active row without the later period its event named. [§](#rr-rust-privacy-16--a-renewal-status-notification-folds-the-later-period-it-names) | #832 |
| rr-rust-privacy-15 | 2026-11-09 | Spent. Operator: this PR gets a medium review of the whole change plus one narrow adversarial read of the deletion rule and the sweep by a fresh reader given no design history. | #832 |
| rr-rust-privacy-14 | 2026-11-09 | Operator: the sweep holds an `app_store` row past its deadline only when it is marked active and the newest Apple-signed artifact folded into it is dated before its period end; every other due row is deleted. [§](#rr-rust-privacy-14--the-sweep-holds-a-row-only-when-apple-signed-nothing-after-its-period-end) | #832 |
| rr-rust-privacy-13 | 2026-11-09 | Operator: before the first paid public release, production's entitlement database gets a short-retention encrypted backup, kept at most a stated number of days, and a restore drill (owed t13/73). The app presenting its purchase at launch was considered and dropped. [§](#rr-rust-privacy-13--production-gets-a-backup-and-a-restore-drill-before-the-first-paid-release) | #832 |
| rr-rust-privacy-12 | 2026-11-09 | Spent. Operator: approved wording in the release-readiness data inventory: one sentence under the table replaces the production backup row, and the beta comp rows' retention cell states the 180-day rule. The beta subscription rows' cell was held there; its final text is rr-rust-privacy-14's. | #832 |
| rr-rust-privacy-11 | 2026-11-09 | Arbiter: discrimination proofs for pins in the `ee/` workspace run through a new `discriminate-ee` panoptest suite, the twin of `discriminate-spike`; provisional until this PR's review round. [§](#rr-rust-privacy-11--a-discriminate-ee-suite-for-proofs-in-the-ee-workspace) | #832 |
| rr-rust-privacy-10 | 2026-11-09 | Spent. Operator: approved the entitlementd README's no-backups paragraph as worded. | #832 |
| rr-rust-privacy-9 | 2026-11-09 | Operator: the retention sweep never deletes an `app_store` row still marked active. Such a row past its deadline is counted at WARN and removed by the operator with `root delete`; dated comp grants stay on the clock. [§](#rr-rust-privacy-9--the-retention-sweep-never-deletes-a-row-still-marked-active) | #832 |
| rr-rust-privacy-8 | 2026-11-09 | Operator: the outside-distribution list gains a head sentence: an item counts as done only when every artifact or host an outside user reaches runs a build that holds it. DIST-4 and DIST-5 take factual corrections only. [§](#rr-rust-privacy-8--the-outside-distribution-list-counts-an-item-done-only-when-it-is-deployed) | #832 |
| rr-rust-privacy-7 | 2026-11-09 | Spent. Operator: after a row is pruned, three effects are accepted as stated residuals, and nothing is kept past the deadline: a renewal notice that arrives before the phone presents the purchase is dropped, a lapsed root answers `unknown_root`, and old rebinds are no longer visible. | #832 |
| rr-rust-privacy-6 | 2026-11-09 | Operator: no backup of the entitlement database on either ring, and the host provider's backups and snapshots stay off; the README says how a lost host is recovered. This replaces an earlier, unrecorded decision to keep one rolling copy. [§](#rr-rust-privacy-6--no-backup-of-the-entitlement-database-on-either-ring) | #832 |
| rr-rust-privacy-5 | 2026-11-09 | Operator: `root delete` refuses a row that still entitles unless a second flag is given, and the refusal states the reason and names the flag. [§](#rr-rust-privacy-5--root-delete-refuses-a-live-row-without-a-second-flag) | #832 |
| rr-rust-privacy-4 | 2026-11-09 | Operator: a subscription row is deleted 180 days after its period end, for every row that has one, with no migration; this replaces the earlier later-of-two-dates rule. [§](#rr-rust-privacy-4--a-row-is-deleted-180-days-after-its-period-end) | #832 |
| rr-rust-privacy-3 | 2026-11-09 | Operator: the mesh endpoint's name resolution is normative text, a mesh-rules headline and an invariants bullet: system nameservers only, iroh's public resolver fallback off, a system resolver failure a resolution failure. [§](#rr-rust-privacy-3--the-mesh-endpoint-resolves-names-through-the-system-nameservers-only) | #832 |
| rr-rust-privacy-2 | 2026-11-09 | Spent. Operator: the proof for owed t13/66 is the Linux capture on odin. macOS and Windows rest on the all-lane pin plus a test run by hand on one seat of each OS, showing the fixed build resolves a name through the system's nameservers; no machine's DNS is changed for a proof. | #832 |
| rr-rust-privacy-1 | 2026-11-09 | Spent. Operator: greenlit the plan for owed t13/66 and t13/67 as one PR into main carrying both items. The desktop-app capture is replaced by the fact that the app links no resolver. | #832 |
| rr-android-s0-5 | 2026-11-09 | Operator: the Android sessions build on main, not on the release integration branch. The one session that must edit the iOS app as built runs on that branch and ends with a single PR into main carrying only its fixture and vector files and their Rust tests. [§](#rr-android-s0-5--the-android-sessions-build-on-main-and-one-sessions-test-files-cross-from-the-beta-branch-once) | #831 |
| rr-android-s0-2 | 2026-11-09 | Operator: a root key made on a sideloaded Android build is the user's own risk; it may not survive a move to the Google Play build, and the session plan does not change for it. [§](#rr-android-s0-2--a-root-made-on-a-sideloaded-android-build-is-throwaway) | #831 |
| rr-android-s0-1 | 2026-11-09 | Operator: greenlit the Android root app's design plan. The ceremony logic is a shared Rust crate under the gate, not a Kotlin port; the first build's key uses a time window opened by one prompt, to be ruled again after two device tests; the first build has no subscription and no network permission; the warning and loss text is approved as drafted. [§](#rr-android-s0-1--the-android-root-app-a-shared-rust-ceremony-crate-a-time-window-key-for-now-no-network-in-the-first-build) | #831 |
| rr-ios-subscription-period-1 | 2026-11-09 | Spent. Operator: approved the wording and scope of owed t13/68 on the iOS purchase screen. The price shows its subscription period; one auto-renew sentence names the subscription settings of the Apple Account, the name iOS 26 uses; the introductory line says "free" only for a free-trial offer, and a paid introductory offer shows no line (the two paid strings are not built); the PR is reviewed once at low effort on Opus 5.5. | #828 |
| rr-android-build-1 | 2026-11-09 | Operator: the Android root app's first build keeps the root key in StrongBox only and refuses other phones, and a TEE custody token gates the public Google Play release; the binding is hand-written JNI glue in an FFI shim moved to a folder both apps share; a destroyed key means a new root and re-pairing, with a warning. [§](#rr-android-build-1--the-android-root-app-strongbox-only-at-first-jni-glue-in-a-shared-shim-a-destroyed-key-means-a-new-root) | #831 |
| rr-t10-android-3 | 2026-11-09 | Operator: the Android root app's minimum is Android 11 (API 30). Custody is stamped from `getSecurityLevel()` from API 31, and on API 30 from the StrongBox request's outcome plus `isInsideSecureHardware()`, refusing a key outside secure hardware. [§](#rr-t10-android-3--the-android-minimum-is-api-30-with-two-path-custody-stamping) | #825 |
| rr-owed-filing-8 | 2026-11-09 | Operator: no issuer-key overlap on either ring at the US move. Each relay switches to the new key alone, and the gap in new relay connections is accepted. [§](#rr-owed-filing-8--no-issuer-key-overlap-at-the-us-move) | #827 |
| rr-owed-filing-5 | 2026-11-09 | Operator: REL-2's home re-number and scrub gate the repository going public, not an external TestFlight build; REL-2's order stands unchanged. [§](#rr-owed-filing-5--rel-2s-re-number-and-scrub-gate-the-repository-going-public) | #827 |
| rr-owed-filing-4 | 2026-11-09 | Operator: a long-lived integration branch takes main at least once a week, and sooner when main merges build, release or lockfile inputs. [§](#rr-owed-filing-4--a-long-lived-integration-branch-takes-main-at-least-weekly) | #827 |
| rr-owed-filing-3 | 2026-11-09 | A distribution-region matter, recorded neutrally. | #827 |
| rr-owed-filing-2 | 2026-11-09 | Spent. Operator: the PRD's outside-distribution lines are numbered DIST-n. | #827 |
| rr-owed-filing-1 | 2026-11-09 | Spent. Operator: the list of what must be done before outside distribution goes into the release-readiness PRD, in the owed-filing PR. | #827 |
| rr-addr-check-1 | 2026-11-08 | Spent. Operator: the address check's `--diff` arm passing on empty input, found on #821, is filed as an owed item (owed/release-readiness/t13/63), not fixed in #821. | #827 |
| rr-t10-android-1 | 2026-11-08 | Spent. Operator: greenlit the T10 Android research plan: the research note lives in the repo beside the PRD skeleton, the store-distribution licensing question appears there as one neutral open line, no prototype code, and one read-only Fable 5.1 adversarial pass over the finished draft. | #825 |
| rr-team-id-swap-2 | 2026-11-08 | Operator: archive.sh refuses every team but the PBC team. A project team that is any other id, the personal team included, is refused by an archive and reported by `--print`. Raised by the arbiter's review of #823's prose commit, since the shape check alone would archive on the personal team. [§](#rr-team-id-swap-2--the-archive-script-refuses-every-team-but-the-pbc-team) | #823 (reaches main with #759) |
| rr-rulings-ledger-40 | 2026-11-08 | Spent. Arbiter: triaged #821's whole-PR review. The trailer check reads rows from the summary table alone, and a range end that names no commit is one line and exit 2, not a stack trace; a fixture pins that an id split across a folded trailer is refused; the citation lint's scope in future/0079 and the offload README's trailer example are brought up to date. Two findings are not changed, with the reasons in their replies. | #821 |
| rr-rulings-ledger-38 | 2026-11-08 | Spent. Operator: a second header paragraph says the file is a record, not a spec. An entry's Status says whether it still binds; where docs or code carry what a ruling requires, they give the current text, and a disagreement with what an entry still binds is raised, not picked; look up one id rather than read the whole file. CLAUDE.md's ruling-trailer bullet gains the same advice in one clause. | #821 |
| rr-rulings-ledger-37 | 2026-11-08 | Spent. Operator: the opening paragraph gains one framing sentence. A ruling records the call made at the time, on what was known then; its Why is the reason given, not a claim that it was right; any ruling may be superseded. | #821 |
| rr-rulings-ledger-35 | 2026-11-08 | Arbiter, ratified by the operator: a later partial supersession appends its id to the Status value, in date order (`partly superseded by <id>[; <id>…]`), by the same one allowed edit, since an entry can be partly replaced more than once; rr-rulings-ledger-3's single id is replaced. [§](#rr-rulings-ledger-35--a-later-partial-supersession-appends-its-id-to-the-status) | #821 |
| rr-rulings-ledger-34 | 2026-11-08 | Spent. Arbiter: triaged #821's delta review, at its cap. The reader now reads a `Ruling` trailer as git does when its value starts on the continuation line or blanks precede the colon, and refuses such a spaced line outside the trailer block; the citation lint compares its ledger exclusion as a `/`-spelled path; stale comments, one bare phase name and one wrap are fixed, and the reader and lint fixes each have a fixture. Two findings are not changed, with the reasons in their replies, and one went to the operator. | #821 |
| rr-beta2-sync-13 | 2026-11-06 | Operator: set the four re-root ceremony items' severities and gates as recommended (t1/03 and t1/06 medium and W3-blocking, t1/04 low and gating W2's saga step, t1/05 low with its compose-request refusal deferred to the first phone-driven revocation ceremony), with every runbook wording shown first and all four fixed in one PR into beta-2. [§](#rr-beta2-sync-13--severities-gates-and-fixes-for-owed-t103-to-t106) | #820 (reaches main with #759) |
| rr-ledger-1 | 2026-11-06 | Operator: every cited ruling id resolves in one public file, docs/decisions/rulings.md, ordered newest first, with immutable entries, a `Ruling:` commit trailer, and a backfill of the ids already cited. [§](#rr-ledger-1--a-public-rulings-ledger-so-cited-ruling-ids-resolve-in-tree) | #821 |
| rr-release-env-27 | 2026-11-06 | Operator: approved h9's text as shown: the release list in release.md's §2 draft check and §3's delete loop reads up to 1000 entries, and §3 says a re-run waits for the `desktop-release` approval again, so §1's checks are repeated before approving it. [§](#rr-release-env-27--the-release-list-reads-up-to-1000-entries-and-a-re-run-repeats-1s-checks) | #819 |
| rr-release-env-25 | 2026-11-06 | Spent. Operator: #819's two MAJOR regressions are fixed now, h1 (the widened release rules kept the old version marker, so an older checkout's hook could again silence the user-scope copy) and h2 (the delta's path anchoring dropped the numeric `/repositories/<id>/` form), and h9 is fixed now with its exact text shown first (approved in rr-release-env-27); the arbiter folded h8 into the same fix, filed the minors as owed t13/62 (low, before 1.0/GA) and ran no further round. | #819 |
| rr-release-env-24 | 2026-11-06 | Spent. Arbiter: in #819's scoped review, h1 and h2 are MAJOR, as regressions of round 1's MAJOR fixes (f2 and f3) caused by the delta's own fixes, and went to the operator (rr-release-env-25); h3 to h7 and h10 are minors for owed t13/62, h8 (the hook header's contract for the same rules) folds into the fix, and h9, in operator-approved text, is the operator's. | #819 |
| rr-release-env-20 | 2026-11-06 | Arbiter: #819's delta, at its cap, has no MAJOR; seven small fixes complete round 1's (among them a numeric version compare before the project hook silences the user-scope copy, and the HTTP guard anchored to the repo path), one GHES gap is a stated known miss and one is not changed. Operator: approved the new §3 recovery text and one more scoped review whose minors become one owed item. [§](#rr-release-env-20--819s-at-cap-fixes-the-3-recovery-section-and-one-more-scoped-review) | #819 |
| rr-release-env-16 | 2026-11-06 | Operator: every finding of #819's first review is fixed except one false positive; curl, wget, http and xh are refused on a GitHub API host plus a guarded path whatever the method; release.md §2 gains a delete-the-drafts line before a re-run; severity for #819's rounds is the arbiter's, who ruled f2 and f3 MAJOR. [§](#rr-release-env-16--819-round-1-every-finding-fixed-other-http-clients-refused-severity-delegated) | #819 |
| rr-release-env-10 | 2026-11-06 | Operator: release.md §0 checks that no signing secret is a repository secret or a shared organization secret, and the hook refuses agent writes to the repo's rulesets, environments, and Actions secrets and variables (API and CLI forms), allowing only `gh secret list` and `gh variable list`. [§](#rr-release-env-10--the-0-secret-scope-check-and-agents-may-not-change-the-releases-own-settings) | #819 |
| rr-release-env-4 | 2026-11-06 | Operator: approved the release text bundle after the arbiter's factual corrections, with one followups sentence in the operator's wording, and the tag-policy job also refuses a tag that is not exactly `v` plus the tagged tree's Cargo.toml version. [§](#rr-release-env-4--the-release-text-bundle-and-every-tag-matches-the-cargotoml-version) | #819 |
| rr-release-env-1 | 2026-11-06 | Operator: a production tag must be on main, which a new secret-less CI job checks, while a pre-release tag may come from beta-2 and is never published; the hook's release rules apply in both scopes; verifier B is checked in; the manual dispatch is dropped; owed t13/60 and t13/61 get their kinds. [§](#rr-release-env-1--tag-classes-both-hook-scopes-verifier-b-in-tree-and-no-manual-dispatch) | #819 |
| rr-rulings-ledger-32 | 2026-11-06 | Spent. Arbiter: swept the 14 entries for the ids #819 cites: accurate against their records and clean on the privacy read, with rr-release-env-4's followups item reduced to rule 4's neutral form. | #821 |
| rr-rulings-ledger-31 | 2026-11-06 | Spent. Operator: approved the full invariant text's wording for the citation lint's corpus, which names the rulings ledger as excepted (rr-rulings-ledger-30); the arbiter approved #821's round-1 fix commit. | #821 |
| rr-rulings-ledger-30 | 2026-11-06 | Operator: the citation lint no longer reads docs/decisions/rulings.md, since a later rename of a name an immutable entry cites could never be fixed there; the docs-tracker scope headline says so. [§](#rr-rulings-ledger-30--the-citation-lint-does-not-read-the-ledger) | #821 |
| rr-rulings-ledger-29 | 2026-11-06 | Operator: ratified two arbiter rulings that each replaced part of an earlier ruling, rr-rulings-ledger-9's strict trailer grammar and rr-rulings-ledger-3's status and row markers; they, and rr-rulings-ledger-6, now name what they replace. [§](#rr-rulings-ledger-29--the-strict-grammar-and-the-status-markers-are-ratified-and-marked) | #821 |
| rr-rulings-ledger-28 | 2026-11-06 | Operator: the trailer check also refuses a line starting `Ruling:` that git does not read as a trailer, in the body or in a last paragraph mixed with prose, since the commit-msg hook accepts it and the check could not see it. [§](#rr-rulings-ledger-28--a-ruling-line-outside-the-trailer-block-is-refused) | #821 |
| rr-rulings-ledger-27 | 2026-11-06 | Spent. Arbiter: triaged #821's first review: the trailer check's blind spot, the ledger's unmarked partial supersessions and the citation lint's reach into the ledger went to the operator (rr-rulings-ledger-28 to -30); the fixtures' git env, bare phase names, two missed path forms, the multi-id Status form, one row's order and the lint summary are fixed in the same commit. | #821 |
| rr-rulings-ledger-26 | 2026-11-06 | Spent. Arbiter: swept the 13 entries for the ids #820 cites: accurate against their records, with rr-w3-ceremony-fixes-8 marked as partly superseding -1 and -7, since a later ruling that replaces approved text supersedes it in part. | #821 |
| rr-rulings-ledger-21 | 2026-11-06 | Operator: the ledger's privacy scan drops its time-of-day, zone and timestamp classes, since every commit already publishes its times and entries are dated by day. [§](#rr-rulings-ledger-21--the-privacy-scan-does-not-scan-times) | #821 |
| rr-rulings-ledger-20 | 2026-11-06 | Spent. Arbiter: loop 2's findings: the unpushed commit's false pre-push claim is fixed by amending its message (same tree), the macOS temp-directory path form the scan missed and the README's overclaim are fixed in the next commit, and the time-class MAJOR went to the operator (rr-rulings-ledger-21), so no third loop runs. | #821 |
| rr-rulings-ledger-16 | 2026-11-06 | Operator: approved the two review-rule lines as drafted: a privacy read of each added or corrected entry in its PR's review round, and the matching pre-check lens line in the review process. [§](#rr-rulings-ledger-16--the-privacy-read-wording-for-new-entries) | #821 |
| rr-rulings-ledger-14 | 2026-11-06 | Operator: the trailer check reads each trailer with its key and strips it, so a bare `Ruling:` trailer reaches the check and is refused; the ledger is read only when the range has trailers, and a missing ledger at head is one finding. [§](#rr-rulings-ledger-14--a-bare-ruling-trailer-is-refused-not-dropped) | #821 |
| rr-rulings-ledger-10 | 2026-11-06 | Operator: the ledger gets an in-repo scan for value-shaped private details in `tracker lint`, plus a privacy read of each new or corrected entry in its PR's review. [§](#rr-rulings-ledger-10--an-in-repo-privacy-scan-plus-a-review-read) | #821 |
| rr-rulings-ledger-9 | 2026-11-06 | Arbiter, ratified by the operator (rr-rulings-ledger-29): the trailer check fails a missing row and any trailer value that is not exactly one id, and reads the ledger at the range's head, not the working tree. [§](#rr-rulings-ledger-9--the-trailer-check-is-strict-and-reads-the-ledger-at-head) | #821 |
| rr-rulings-ledger-6 | 2026-11-06 | Operator: a merged entry that misstates its own source record gets an appended, dated correction note; a changed decision is still a new entry. [§](#rr-rulings-ledger-6--a-dated-correction-note-for-a-misstated-summary) | #821 |
| rr-rulings-ledger-3 | 2026-11-06 | Arbiter, ratified by the operator (rr-rulings-ledger-29): the ledger gains a `partly superseded by <id>` status for a ruling that replaces only part of an earlier one, with Supersedes naming the replaced part; a row-only entry carries its status as the Decision cell's leading marker; every id an entry names has its own entry. [§](#rr-rulings-ledger-3--a-status-for-partial-supersession) | #821 |
| rr-rulings-ledger-1 | 2026-11-06 | Operator: the ledger's plan as proposed: ids cited only on the beta-2 branch are backfilled now, the trailer is documented in CONTRIBUTING.md, a range-scoped check requires a row for every `Ruling:` trailer, and CLAUDE.md gains one workflow line. [§](#rr-rulings-ledger-1--the-ledgers-plan-backfill-scope-trailer-docs-and-a-trailer-check) | #821 |
| rr-w1-9 | 2026-11-06 | Operator: owed t13/60 is fixed before the first release, so every updater signature carries the app version and the app requires it; the release-env PR stays on main with a sync to beta-2 before the first tag; freeze protection is a separate owed item. Another part of the same record concerns distribution and is not summarized here. [§](#rr-w1-9--the-updater-signature-binds-the-app-version-before-the-first-release) | #819 |
| rr-w1-8 | 2026-11-06 | Arbiter: from agents the hook refuses every `gh release` subcommand except `view`, `list` and `download`, and every non-GET `gh api` call on a repo's releases or below, so an agent cannot publish a draft or change its assets after the operator's check. [§](#rr-w1-8--agents-may-only-read-releases) | #819 |
| rr-w1-7 | 2026-11-06 | Operator: the updater signature is rehearsed by hand on both platforms' real artifacts before the first live release, and the first `v*` release is a draft the operator publishes after checking its signatures. [§](#rr-w1-7--the-updater-signature-is-rehearsed-by-hand-and-the-first-release-is-a-draft) | #819 |
| rr-w3-ceremony-fixes-14 | 2026-11-06 | Operator: approved the exact E2 lines with one wording fix: §7 records E2 once, §10 reads and prints it, and a first link before any ssh requires a verified snapshot at exactly E2, above the genesis epoch. Arbiter: approved filing owed t1/07 (ten minors, low, gated before W3). [§](#rr-w3-ceremony-fixes-14--the-approved-e2-lines-recorded-once-checked-above-the-genesis-epoch) | #820 (reaches main with #759) |
| rr-w3-ceremony-fixes-13 | 2026-11-06 | Operator: the k1 MAJOR is fixed now in #820: before fsn1 changes, §10 verifies the snapshot under the new root and matches its epoch to E2, which is set once at §7 and shown on screen; the exact lines first, no further round. [§](#rr-w3-ceremony-fixes-13--the-relay-step-verifies-the-snapshots-epoch-before-fsn1-changes) | #820 (reaches main with #759) |
| rr-w3-ceremony-fixes-12 | 2026-11-06 | Spent. Arbiter: in #820's small delta round, k1 (with k2 and k3) is a MAJOR, because a wrong all-digit E2 naming an old-root snapshot passes every §10 check and agora refuses it only after the install and restart; it went to the operator (rr-w3-ceremony-fixes-13), two minors went to owed t1/07, one rides the fix and one is not changed. | #820 (reaches main with #759) |
| rr-w3-ceremony-fixes-11 | 2026-11-06 | Spent. Operator: approved as shown the §10 text for the g9 fix that rr-w3-ceremony-fixes-10 ruled (the digits-only E2 guard and its quoting), so it was committed and sent to the small delta review. | #820 (reaches main with #759) |
| rr-w3-ceremony-fixes-10 | 2026-11-06 | Operator: g9 is fixed in #820 with a small delta round, so §10 refuses an E2 that is not all digits before any ssh and quotes the snapshot's name for fsn1's shell; owed t1/07, the round's minors, is gated before W3. [§](#rr-w3-ceremony-fixes-10--e2-is-digits-only-before-any-ssh-and-t107-gates-w3) | #820 (reaches main with #759) |
| rr-w3-ceremony-fixes-9 | 2026-11-06 | Spent. Arbiter: triaged #820's narrow review: eight minors go to owed t1/07 (three of them in operator-approved text, whose new wording returns to the operator), one is not changed because the dated-note rule binds only merged records, and g9 (an unguarded E2 on the one-way step) went to the operator, ruled in rr-w3-ceremony-fixes-10. | #820 (reaches main with #759) |
| rr-w3-ceremony-fixes-8 | 2026-11-06 | Arbiter: #820's delta at its cap found no MAJOR and its small findings are fixed with no further round: the pre-R4b condition stated, the config path C required absolute and quoted, §3.6 deriving it like §10, and 8b checking the cache. Operator: approved the wording, including §3.6 carrying §10's guard, and one more narrow delta. [§](#rr-w3-ceremony-fixes-8--the-config-path-is-derived-and-guarded-at-both-steps-and-c-is-quoted) | #820 (reaches main with #759) |
| rr-w3-ceremony-fixes-7 | 2026-11-06 | Operator: approved #820's round-1 fix set as proposed: the rehearsal puts the old voucher back before 8b, §10 derives the config path from the unit and refuses before fsn1 changes, §14's revoked check fails on a missing field, and the rehearsal is recorded as the T1-03 transcript. [§](#rr-w3-ceremony-fixes-7--round-1s-fixes-8b-keeps-the-old-voucher-c-is-derived-the-revoked-check-fails-on-a-missing-field) | #820 (reaches main with #759) |
| rr-w3-ceremony-fixes-6 | 2026-11-06 | Spent. Arbiter: #820's first review had no MAJOR; all ten findings are fixed under the operator's wording approval (rr-w3-ceremony-fixes-7), F1 (the rehearsal's 8b ran with no voucher, so it did not measure its stated claim) is required before final, and the head re-run is committed as an in-tree transcript. | #820 (reaches main with #759) |
| rr-w3-ceremony-fixes-3 | 2026-11-06 | Operator: §10 derives R and S from §3.6's path record, prints them and refuses an empty one, and gains a recovery line: after a failed read-back, re-run the installs and the read-back, and restart only once it passes. [§](#rr-w3-ceremony-fixes-3--r-and-s-are-read-from-the-path-record-and-a-failed-read-back-is-reinstalled-before-any-restart) | #820 (reaches main with #759) |
| rr-w3-ceremony-fixes-2 | 2026-11-06 | Operator: §10's checked note gains a dated re-check sentence, and a fix-forward restores the condition the approved voucher texts dropped: before R4b, the seat was admitted in the old slot only with the entitlement service unreachable. [§](#rr-w3-ceremony-fixes-2--the-pre-r4b-old-slot-admission-needed-the-entitlement-service-unreachable) | #820 (reaches main with #759) |
| rr-w3-ceremony-fixes-1 | 2026-11-06 | Operator: approved the seven W3 ceremony texts for owed t1/03 to t1/06 as written, kept §10's added first step that diffs the live config against §3.6's record before fsn1 changes, and allowed t1/04's guard outputs to be measured on mjolnir. [§](#rr-w3-ceremony-fixes-1--the-w3-ceremony-texts-for-owed-t103-to-t106) | #820 (reaches main with #759) |
| grant-plane-ci-9 | 2026-11-05 | Arbiter: a union merge's added blank separator or structural delimiter, which carries no content, is accepted and named in the merge message; any other new line stays zero-tolerance. [§](#grant-plane-ci-9--a-union-merge-may-add-bare-separator-lines) | #808 |
| grant-plane-ci-6 | 2026-11-05 | Spent. Arbiter: triaged #808's delta review: the shared disk-cleanup lines gain a row in the existing CI gate-table lint, the cleanup step stays as it is with corrected comments, five findings patched and three not changed, and an owed item records the self-hosted runner's disk floor (owed t13/58). | #808 |
| rr-beta2-sync-8 | 2026-11-05 | Spent. Arbiter: all nine findings of #817's first review concern beta-2's existing content, so none is changed in the sync; a MAJOR suspends the sync's merge words only when it is in what the PR changes; two re-root runbook findings go to the operator, and the rest become owed items or notes. | beta-2 78cfe913 (reaches main with #759) |
| rr-beta2-sync-4 | 2026-11-05 | Spent. Arbiter: the splice proof held. The arbiter's own condition is corrected: a splice run reads dirty by construction, because the patch is the dirt, so what counts is a clean control at the head, the splice at the same head with its patch cited, and the file restored afterwards. | beta-2 78cfe913 (reaches main with #759) |
| rr-beta2-sync-3 | 2026-11-05 | Spent. Arbiter: a Re-verified trailer inherited from main, which `touched` refuses once the sync range carries it, is re-proved by a fresh splice of the pin's own claim and an empty signed trailer commit, with the prediction frozen before any run. | beta-2 78cfe913 (reaches main with #759) |
| rr-beta2-sync-1 | 2026-11-05 | Spent. Arbiter: the operator's relayed words count as merge words for the main-into-beta-2 sync sub-PR only, at its builder-declared final head, under stated conditions (green lanes, review closed under the cap, no MAJOR); the operator then confirmed the pre-approval explicitly. | beta-2 78cfe913 (reaches main with #759) |
| rr-iroh-bump-8 | 2026-11-05 | Spent. Arbiter: T13n's record rev stays at the head that carries its close text; the owed t13/59 edit and the record are separate commits, and the record is built only once every check passes at that head. | #816 |
| rr-iroh-bump-6 | 2026-11-05 | Spent. Arbiter: approved the docs commit filing owed t13/59 (the bundles ship third-party licence texts for Firecracker only) after two scope edits: the iOS app is in the item's bounds, and the item's gate recommendation was restated for the operator to rule. | #816 |
| rr-iroh-bump-2 | 2026-11-05 | Arbiter: T13n's cross-version iroh interop matrix is proven by a panoptest suite that wraps the harness and fails unless exactly the expected cells pass, the expected controls fail, and each cell's peers report the versions it names. [§](#rr-iroh-bump-2--the-iroh-interop-matrix-is-a-panoptest-suite-with-exact-counts) | #816 |
| rr-licence-1 | 2026-11-05 | A legal matter, recorded neutrally. | #816 |
| rr-w1-4 | 2026-11-05 | Operator: the release-env PR's hook commit also refuses, from agents, the call that approves a waiting deployment, with self-test rows; it stops mistakes, and a separate agent identity stays the go-public fix. [§](#rr-w1-4--agents-may-not-approve-a-waiting-release-deployment) | #819 |
| rr-w1-3 | 2026-11-05 | Operator: all three guards against a bad `v*` tag: an on-main check at the deployment approval, a tag ruleset with no bypass, and a hook that refuses tagging and release creation from agents; a separate agent identity joins the go-public list. [§](#rr-w1-3--three-guards-against-a-stray-release-tag) | #819 |
| rr-w1-2 | 2026-11-05 | Operator: the nine signing secrets are environment secrets only, in a `desktop-release` environment that admits only `v*` tags and requires the operator's approval, with no admin bypass and none at repo level. [§](#rr-w1-2--the-signing-secrets-live-only-in-a-tag-only-desktop-release-environment) | #819 |
| advlane-15 | 2026-11-04 | Operator: future/0325's entitlementd check refuses any crypto-bigint older than 0.7.10, not only 0.5.x; the arbiter approved the delta round's six other fixes. [§](#advlane-15--0325s-check-refuses-any-crypto-bigint-older-than-0710) | #809 |
| advlane-14 | 2026-11-04 | Operator: future/0325's strings check states version floors (crypto-bigint 0.7.10 or later, tokio 1.53.3 or later) instead of exact versions; the arbiter approved the round's six other fixes. [§](#advlane-14--0325s-version-check-accepts-a-later-build) | #809 |
| advlane-7 | 2026-11-04 | Operator: after the tauri-plugin-dialog 2.8.4 bump, the Linux folder picker is checked on KDE and GNOME as a release-checklist gate, not before merge (future/0326). [§](#advlane-7--the-linux-folder-picker-is-checked-on-kde-and-gnome-before-release) | #807; applied in #809 |
| advlane-4 | 2026-11-04 | Spent. Arbiter: approved the commit message filing owed t9/31 and kept the PR to that one item, with the drill's results in the PR body. | #806 |
| advlane-3 | 2026-11-04 | Operator: ruled the advisories lane's nine gap questions as recommended (a staleness watchdog, the FFI lockfiles scanned, cargo-deny instead of a second feed, response targets, ruled ignores with triggers), and the zvariant reds end by a dependency bump instead of ignores. [§](#advlane-3--the-advisories-lanes-gaps-alarms-coverage-targets-and-standing-reds) | #806; applied in #807 |
| grant-plane-28 | 2026-11-04 | Spent. Operator: the spike keeps cargo's automatic example, test and bench discovery; one residual line in the T13l close text, no owed item and no fix. | #808 |
| grant-plane-27 | 2026-11-04 | Operator: fixed in #808, the review cap reset for this one fix: the spike crate turns off automatic binary discovery and its gate-scope pin reads only the declared binaries. [§](#grant-plane-27--the-spike-crate-declares-every-binary) | #808 |
| grant-plane-25 | 2026-11-04 | Operator: the twelve historical harness binaries in the spike build only with a `harness` feature, so the spike-pins step builds just the library and the two ceremony tools. [§](#grant-plane-25--the-historical-harness-binaries-build-only-behind-a-feature) | #808 |
| grant-plane-24 | 2026-11-04 | Operator: accepted the exact texts that file future/0327 (coord-publish's voucher path is unproven against the real fsn1) and add its line to the release-readiness Gate RELEASE. [§](#grant-plane-24--the-attended-fsn1-voucher-check-is-a-release-gate) | #808 |
| grant-plane-23 | 2026-11-04 | Operator: the ceremony runbook's exit-0 case still refreshes fsn1's boot file before the confirming re-run; the arbiter triaged the review round's other findings. [§](#grant-plane-23--an-exit-0-publish-still-refreshes-fsn1s-boot-file) | #808 |
| grant-plane-21 | 2026-11-04 | Operator: the live ceremony runbook gains an fsn1 step that runs coord-publish against the boot file's snapshot and installs the boot file with no reload; the REL-9 line stands. [§](#grant-plane-21--the-ceremony-runbook-runs-coord-publish-for-fsn1) | #808 |
| grant-plane-20 | 2026-11-04 | Spent. Arbiter: approved the T13l close-text docs commit and the push of #808. | #808 |
| grant-plane-19 | 2026-11-04 | Arbiter: coord-publish's `--voucher` is proven by a hermetic test through a local entitlement-gated relay; the attended check against the real fsn1 becomes a release-checklist item. [§](#grant-plane-19--the-voucher-path-is-proven-against-a-local-gated-relay) | #808 |
| grant-plane-18 | 2026-11-04 | Operator: approved the REL-9 accepted-risk line for owed t13/48, and future/0056 stays Open with a dated note (items 1 and 5 resolved, the rest not release-gating). [§](#grant-plane-18--the-restart-window-is-an-accepted-release-risk-0056-stays-open) | #808 |
| grant-plane-17 | 2026-11-04 | Operator: a scoped spike-pins step runs the ceremony tools' pins in both gate.sh and CI, and the step is itself proven by a splice. [§](#grant-plane-17--the-ceremony-tools-pins-run-in-the-gate-and-ci) | #808 |
| grant-plane-16 | 2026-11-04 | Spent. Arbiter: a retried first publish now says the coordinator already holds that snapshot (exit 2), and the seven historical milestone harnesses became owed t13/51. | #808 |
| grant-plane-15 | 2026-11-04 | Operator: coord-publish's network-derived STALE verdict is deleted; every remaining rule is derived from the two snapshot files or repeats on a re-run. [§](#grant-plane-15--no-network-derived-stale-verdict) | #808 |
| grant-plane-14 | 2026-11-04 | Operator: coord-publish's `--previous` is the snapshot the boot file holds (hosted: the last one published), and the served-epoch refusal ruled in grant-plane-12 is removed. [§](#grant-plane-14--the-previous-snapshot-is-the-boot-files) | #808 |
| grant-plane-13 | 2026-11-04 | Arbiter: `coord-publish --no-previous` against a coordinator that already serves an epoch refuses with exit 2, and a member re-keyed on its capability key alone counts as losing its old key. [§](#grant-plane-13--a-false-first-publish-claim-refuses) | #808 |
| grant-plane-12 | 2026-11-04 | Operator: a second fix round: coord-publish's durable-step text never advises a reload, a failed mint removes exactly the files it created, and a served-epoch refusal (later replaced by grant-plane-14). [§](#grant-plane-12--no-reload-advice-after-a-publish-failed-mints-clean-up) | #808 |
| grant-plane-10 | 2026-11-04 | Spent. Arbiter: approved four commit messages with attribution fixes; the operator set owed t13/48's severity to moderate. | #808 |
| grant-plane-9 | 2026-11-04 | Arbiter: proxenos-agora becomes a path dev-dependency of the spike so coord-publish is tested end to end against the hosted coordinator; a third, test-only install sink is rejected under ADR 0020. [§](#grant-plane-9--the-agora-crate-as-the-spikes-dev-dependency) | #808 |
| grant-plane-8 | 2026-11-04 | Operator: the restarted-relay readmission window becomes owed t13/48 carrying the ADR-level fix candidates, plus an accepted-risk line at REL-9 stating the measured and derived window. [§](#grant-plane-8--the-restarted-relay-readmission-window-owed-item-and-accepted-risk) | #808 |
| grant-plane-7 | 2026-11-04 | Arbiter: within grant-plane-2, each `compose-request --new` seat states `--mint` or `--adopt`, replacing a provenance marker that failed open. [§](#grant-plane-7--each-new-seat-states-mint-or-adopt) | #808 |
| grant-plane-6 | 2026-11-04 | Arbiter: the spike's pins get their own panoptest suite, discriminate-spike, with the same proof contract as discriminate. [§](#grant-plane-6--a-panoptest-suite-for-the-spikes-pins) | #808 |
| grant-plane-4 | 2026-11-04 | Arbiter: the composer's key-source logic lives in a new spike library module and ceremony.rs stays untouched, so beta-2's next merge does not conflict inside reviewed code. [§](#grant-plane-4--the-composers-key-source-logic-lives-in-a-new-spike-module) | #808 |
| grant-plane-3 | 2026-11-04 | Operator: a coord-publish that drops a member exits non-zero naming the durable step unless `--durable-confirmed` is passed, and `--voucher` is in scope. [§](#grant-plane-3--a-revoking-publish-is-loud) | #808 |
| grant-plane-2 | 2026-11-04 | Operator: `compose-request --new` never mints a seat's keys silently: it refuses unless minting is asked for, and checks every seat before it writes any key. [§](#grant-plane-2--the-composer-never-mints-a-seat-key-silently) | #808 |
| rr-avf-harness-image-27 | 2026-11-04 | Spent. Arbiter: proceed on the harness image's live splice batch, with the batch's inputs frozen by hash before the added control runs and a clean-tree control cited as a stored run; the record is built in-tree after merging main into the branch. | #804 |
| rr-b20-record-12 | 2026-11-04 | Spent. Arbiter: triaged #805's last delta: eight patches in one fix commit (the leftover refusal also walks object keys, roots and homes sort together longest first, the self-test uses a fixed local home, the splices are checked in), and the local home's substring refusal stays fail-closed with a workaround note in owed t13/50; no further round. | #805 |
| rr-b20-record-11 | 2026-11-04 | Operator: the local home is always shortened and checked and `--home` adds further homes, and the README's separator parenthesis allows a backslash only for a drive or UNC path; the arbiter approved the round's other patches. [§](#rr-b20-record-11--the-local-home-always-counts) | #805 |
| rr-b20-record-10 | 2026-11-04 | Operator: accepted the replacement shortening sentence for the evidence README, and its two behaviour changes (a path after a space is now refused; a root or home in JSON's escaped-slash spelling is now shortened). [§](#rr-b20-record-10--the-shortening-sentence-for-decoded-values) | #805 |
| rr-b20-record-9 | 2026-11-04 | Operator: the verdicts tool shortens decoded string values with a path-aware prefix check instead of matching boundaries in the JSON text; owed t13/50 stays filed at low as the class record. [§](#rr-b20-record-9--shorten-decoded-values-not-the-json-text) | #805 |
| rr-b20-record-8 | 2026-11-04 | Superseded by rr-b20-record-9. Operator: the deny-list boundary, which still rewrote a home inside paths holding other characters, is replaced by an allow-list (shorten only at a string start or after whitespace, `=` or `:`) in one new commit. | #805 |
| rr-b20-record-7 | 2026-11-04 | Partly superseded by rr-b20-record-8. Arbiter: approved the record commit; a pre-existing bug that rewrote a named home inside a longer path is fixed in this PR (its lookbehind boundary was later replaced), the `--home` trailing-separator strip is dropped, and the remaining boundary edges are filed as owed t13/50. | #805 |
| rr-b20-record-6 | 2026-11-04 | Spent. Arbiter: approved the `--home` commit's message; the verifier's patch, predictions and README are checked in with the record commit. | #805 |
| rr-b20-record-5 | 2026-11-04 | Arbiter: `evidence.mjs verdicts` gains a repeatable `--home` flag so one record can cite runs from two hosts; the operator accepted its README sentence, and owed t13/47 stays open, narrowed. [§](#rr-b20-record-5--verdicts-takes-a-repeatable-home-flag) | #805 |
| rr-b20-record-3 | 2026-11-04 | Spent. Arbiter: the live verifier batch's patches and predictions are checked in as the T13k record's splice transcripts, with a README giving each patch's hash and the runs it was applied in. | #805 |
| rr-b20-record-2 | 2026-11-04 | Spent. Operator: the T13k record is one close-text block in the release-readiness PRD after T13j, covering #801's F2, F6, F7 and F10 and their nine runs; F9's AVF arm stays out. | #805 |
| rr-b20-record-1 | 2026-11-04 | Spent. Arbiter: greenlit the T13k record plan (docs and records only), conditional on the operator's ruling on the record's form, plus a dated line under T13g's notes; F9's AVF arm stays out unless the operator picks it. | #805 |
| rr-crypto-bigint-7 | 2026-11-04 | Spent. Arbiter: of five evidence pins the p256 0.14 migration touched, one rename is re-verified mechanically and the rest by a fresh non-author verifier's splices; the Re-verified trailers ride their own commit, pushed before the review. | #807 |
| rr-crypto-bigint-5 | 2026-11-04 | Operator: a cargo-deny bans guard allows the 0.13 curve stack only along ssh-key's route, and CI's cargo-deny step checks bans, because the RUSTSEC-2026-0387 ignore is keyed by id alone. [§](#rr-crypto-bigint-5--a-bans-guard-pins-the-0387-route-to-ssh-key) | #807 |
| rr-crypto-bigint-4 | 2026-11-04 | Operator: accepted the deny.toml reason line for the RUSTSEC-2026-0387 ignore with a session label removed, and the builder places the advisory-table row; the arbiter approved the other commit messages. [§](#rr-crypto-bigint-4--the-0387-ignores-reason-line) | #807 |
| rr-crypto-bigint-3 | 2026-11-04 | Operator: entitlementd moves to x509-cert 0.3 so its p384 can take 0.14. Arbiter: tokio 1.53.3's deprecated AsyncFd constructors become the unsafe register calls, except at the Firecracker site. [§](#rr-crypto-bigint-3--entitlementd-on-x509-cert-03-and-the-asyncfd-migration) | #807 |
| rr-crypto-bigint-1 | 2026-11-04 | Operator: RUSTSEC-2026-0387 is answered by moving p256, p384 and p521 to 0.14 wherever declared, with ssh-key staying 0.6.7; the other Rust advisories fold into the same PR per crate family. [§](#rr-crypto-bigint-1--the-p256-family-moves-to-014) | #807 |
| rr-main-findings-9 | 2026-11-04 | Operator: reversed the arbiter's disclosed-gap reading for #801's F2 proof; the verdicts the merged PR could not save land in a follow-up PR with a registered record (T13k). [§](#rr-main-findings-9--a-proof-whose-verdicts-cannot-be-saved-is-the-operators-call) | #801; applied in #805 |
| rr-process-8 | 2026-11-04 | Arbiter: a record-bearing PR dropped from the merge queue for an index collision returns to the queue without a fresh ruling when six conditions hold, among them a signed union-only merge of main and passing validate, touched and lint checks on it. [§](#rr-process-8--a-record-pr-dropped-for-an-index-collision-returns-without-a-new-ruling) | #808 |
| rr-process-7 | 2026-11-04 | Operator: record-bearing PRs stop paying a fresh ruling for each merge-queue index collision: a standing ruling pre-approves the union-only merge (rr-process-8), and the evidence tool is to read one registry file per record. [§](#rr-process-7--index-collisions-between-record-prs-get-a-standing-ruling-and-a-tool-change) | #808 (the standing ruling's first use); the tool change has not landed |
| rr-refusal-legibility-17 | 2026-11-04 | Arbiter: before a record is built, every splice site is diffed between its batch head and the pinned head, and a changed one is re-proved there; the operator chose to merge #812 after its record T13m, with the cold takes as their own later record. [§](#rr-refusal-legibility-17--a-record-re-proves-every-splice-whose-site-changed-before-its-rev) | #812 |
| rr-refusal-legibility-16 | 2026-11-04 | Operator: the 16 network denial glosses, the CLAUDE.md egress-refusal bullet and #812's invariants.md lines land in the operator's ruled words; the arbiter approved the commit with the operator's words paraphrased, not quoted. [§](#rr-refusal-legibility-16--the-network-denial-glosses-and-the-egress-normative-lines-are-the-operators-words) | #812 |
| rr-refusal-legibility-15 | 2026-11-04 | Spent. Arbiter: triaged #812's first review round: three closed close texts get dated supersession lines, one function makes every refusal's pointer decision, host matching normalizes once, and a new hermetic Firecracker pin reads the notice from the tag-21 frame; owed t13/56 and t13/57 record the live-coverage gaps. | #812 |
| rr-refusal-legibility-13 | 2026-11-04 | Spent. Arbiter: the AVF boot-line re-capture became owed t13/55 with the test's comments made true, and the HCS live pin went ahead; its mjolnir proof ran through the package-scoped discriminate suite instead of a z3 install. | #812 |
| rr-refusal-legibility-12 | 2026-11-04 | Operator: HCS has no egress refusal file yet, so its refusals carry the reason without the `why:` pointer; giving HCS a run dir is owed t13/52. [§](#rr-refusal-legibility-12--hcs-gets-no-egress-refusal-file-yet-so-its-refusals-carry-no-pointer) | #812 |
| rr-refusal-legibility-1 | 2026-11-04 | Operator: one PR; an egress refusal reads `403 Forbidden (proxenos: <reason>; why: /run/proxenos/egress-refusal)` with no body, a `.mesh` refusal carries a bare token, the notice reaches VM guests on a new tag 21, and the SSH pointer rides every listed key at the local door. The arbiter greenlit the plan's shape. [§](#rr-refusal-legibility-1--egress-and-ssh-refusals-name-their-reason-in-band) | #812 |
| rr-seccomp-23 | 2026-11-04 | Spent. Arbiter: the T13j record's verdicts are written with the home directory set so that odin's home path shortens as the evidence tool requires, disclosed in the record's evidence README; the tool-side fix is an owed item, and the merge and record commit messages were approved with one wording fix. | #803 |
| rr-avf-harness-image-24 | 2026-11-03 | Spent. Arbiter: all seven findings of #804's last delta fixed as proposed; the exit flush's sub-second assert is withdrawn because a measured flush reached 636 ms, and a number below a measured maximum is no bound. | #804 |
| rr-avf-harness-image-21 | 2026-11-03 | Operator: the post-start check claims only that the judged file is held (by the framework, barring a same-uid holder of its descriptor), in both the invariant and the VM-backends headline. [§](#rr-avf-harness-image-21--the-post-start-check-claims-a-held-file) | #804 |
| rr-avf-harness-image-18 | 2026-11-03 | Operator: the harness image's never-release bullet gains one clause pointing at AVF's release-before-attach carve-out. [§](#rr-avf-harness-image-18--the-never-release-bullet-points-at-the-avf-carve-out) | #804 |
| rr-avf-harness-image-16 | 2026-11-03 | Operator: AVF's two carve-outs in the harness image invariant and an AVF headline in the VM-backends rules are written now; the existing refusal discriminant stays while the switch is off. [§](#rr-avf-harness-image-16--the-avf-carve-outs-in-the-harness-image-invariant) | #804 |
| rr-avf-harness-image-15 | 2026-11-03 | Spent. Arbiter: triaged #804's security review: the switch-off merge is clear, the at-cap fixes are approved, and two owed items gate the switch flip. Operator: owed t4/14 absorbs the reserved t4/10, and one gating item's severity is moderate. | #804 |
| rr-avf-harness-image-12 | 2026-11-03 | Spent. Arbiter: accepted the correction that Firecracker plans the agent channel before its image pre-check, and the AVF reorder to match; the remaining residuals go in the PR's security-review section. | #804 |
| rr-avf-harness-image-10 | 2026-11-03 | Operator: the invariant is amended so the macOS guest's rootfs carries e2fsprogs for the harness image. [§](#rr-avf-harness-image-10--the-macos-guest-rootfs-carries-e2fsprogs) | #804 |
| rr-avf-harness-image-6 | 2026-11-03 | Spent. Arbiter: approved three probe and owed-item commits and the re-verification forms. Operator: owed t4/15's severity stays moderate, with the major-if-shipped reading kept in its text. | #804 |
| rr-avf-harness-image-5 | 2026-11-03 | Operator: the format probe showed the framework reads container metadata from the image's content, so #804 lands with the switch off, the finding becomes an owed item, and the probe stays an opt-in measurement. [§](#rr-avf-harness-image-5--content-probing-keeps-the-avf-switch-off) | #804 |
| rr-avf-harness-image-4 | 2026-11-03 | Spent. Arbiter: approved two commits; the flaky late-dispatch wall-clock test, reordered to count the audit after joining its supervisor, ships first as its own small PR, and a changed test body needs a splice rather than a mechanical re-verification. | #802 |
| rr-avf-harness-image-1 | 2026-11-03 | Operator: the AVF harness image attaches by path with explicit full sync and automatic caching, plus a content-probe measurement, behind a switch that ships off. Arbiter: greenlit the plan and ordered a verify-after-start check. [§](#rr-avf-harness-image-1--the-avf-harness-image-attach-shape) | #804 |
| rr-cited-run-verdicts-15 | 2026-11-03 | Superseded by rr-b20-record-10. Operator: approved the README sentence on the shortening's cost: a root or home is shortened only before a separator or the string's end, any other occurrence is refused, and such a run must be re-run from a differently named tree. | #799 |
| rr-cited-run-verdicts-14 | 2026-11-03 | Spent. Arbiter: approved the extra round's fail-closed revert (the home pattern unanchored again, shortening only before a separator or the string's end, any other occurrence refused) and stated the record's weakly graded runs as a deviation; no further round. | #799 |
| rr-cited-run-verdicts-12 | 2026-11-03 | Spent. Arbiter: approved all of #799's delta patches, including per-line checks for every verdicts file beside an open record's own. Operator: one more review round past the cap, limited to the delta's fixes. | #799 |
| rr-cited-run-verdicts-10 | 2026-11-03 | Spent. Arbiter: approved the fix for a collector that accepted only met runs (panoptest's show exits with the stored verdict's code), on condition that the control is re-run on a clean tree. | #799 |
| rr-cited-run-verdicts-9 | 2026-11-03 | Spent. Arbiter: approved two commits with a clause-placement fix; the fix went into a new commit rather than an amend, because cited runs record the earlier head. | #799 |
| rr-cited-run-verdicts-8 | 2026-11-03 | Operator: four fail-closed checks on the verdicts files, each with a one-clause README edit; the arbiter approved the round's patches. [§](#rr-cited-run-verdicts-8--four-fail-closed-checks-on-the-verdicts-files) | #799 |
| rr-cited-run-verdicts-3 | 2026-11-03 | Operator: the five texts describing the verdicts step stand as drafted and cite operator-approved wording. [§](#rr-cited-run-verdicts-3--the-verdicts-wording-is-operator-approved) | #799 |
| rr-cited-run-verdicts-1 | 2026-11-03 | Arbiter: a record's cited runs' verdicts are copied into its evidence directory by `evidence.mjs verdicts`, and validate refuses a missing or wrong line. Operator: owed t9/04 is Fixed in this PR, and the surviving older run data is salvaged. [§](#rr-cited-run-verdicts-1--cited-runs-verdicts-travel-with-their-record) | #799 |
| rr-discriminate-doc-8 | 2026-11-03 | Spent. Arbiter: triaged #800's first review: a dated note under T13h's now-stale close text, fuzz.sh's instrument ending filed as an owed item, and a CI step that runs the doctest instrument's table suite. | #800 |
| rr-discriminate-doc-5 | 2026-11-03 | Arbiter: the doctest instrument refuses a filter that is empty or holds whitespace, before cargo runs. [§](#rr-discriminate-doc-5--a-doctest-filter-is-one-non-empty-token) | #800 |
| rr-discriminate-doc-3 | 2026-11-03 | Operator: both MAJORs are fixed in #800: every libtest result line is summed, and the table suite tells a signal death from an exit code. [§](#rr-discriminate-doc-3--every-libtest-result-line-counts) | #800 |
| rr-discriminate-doc-1 | 2026-11-03 | Arbiter: a doctest instrument fault prints its INSTRUMENT line and kills the script with SIGKILL, so panoptest records an instrument error instead of VIOLATED. [§](#rr-discriminate-doc-1--a-doctest-instrument-fault-kills-itself) | #800 |
| rr-main-findings-6 | 2026-11-03 | Spent. Operator: #801 ships the resolution deadline as ruled and adds no singleflight; owed t13/46 records, with a corrected premise, that a client which abandons a resolving connect leaves its lookup holding the permit, on main as well. | #801 |
| rr-main-findings-5 | 2026-11-03 | Spent. Arbiter: F2's three re-authored splices were re-run by a fresh verifier against predictions frozen beforehand, because their author had chosen, run and judged them; the author's runs are cited as superseded. | #801; applied in #805 |
| rr-main-findings-3 | 2026-11-03 | Operator: the CLAUDE.md egress-bounds bullet splits into two, one for the time bounds before the decision and one for the count bounds, with every clause kept. [§](#rr-main-findings-3--the-egress-bounds-checklist-bullet-splits-into-time-and-count) | #801 |
| rr-main-findings-2 | 2026-11-03 | Operator: an egress connection is answered at the 30 s `RESOLVE_DEADLINE`, but its lookup keeps the connection's `MAX_INFLIGHT_EGRESS` permit until the OS resolver gives up, so concurrent lookups never exceed the cap. [§](#rr-main-findings-2--the-resolution-deadline-keeps-the-permit-through-the-lookup) | #801 |
| rr-main-findings-1 | 2026-11-03 | Operator: #786's eight main-code findings take the recommended routes, and four drafted normative texts land with the code; the arbiter ruled the `Introduced-in` trailers and a measurement before the deadline value stood. [§](#rr-main-findings-1--the-routes-for-786s-main-code-findings-and-their-normative-texts) | #801 |
| rr-nextest-only-5 | 2026-11-03 | Operator: the twelve descriptor-exhaustion decliners (proxenos-ipc's and proxenos-sandbox's eleven) carry the same stated-exception mark as the AVF pair; the arbiter approved the delta round's simplest fixes. [§](#rr-nextest-only-5--the-descriptor-exhaustion-decliners-are-stated-exceptions) | #798 |
| rr-nextest-only-3 | 2026-11-03 | Arbiter: gate.sh refuses before any work when cargo-nextest is missing, and the contributor docs stop naming plain `cargo test` as the gate's test step; the operator reworded the nextest.toml clause on CI's plain-`cargo test` carve-outs. [§](#rr-nextest-only-3--the-nextest-refusal-comes-before-any-work-and-the-contributor-docs-follow) | #798 |
| rr-nextest-only-1 | 2026-11-03 | Spent. Arbiter: approved #798's one commit with three message edits and no wording change. | #798 |
| rr-seccomp-20 | 2026-11-03 | Operator: the container clone rule keeps rr-seccomp-2's shape after splices showed that swapped operands would let every clone through silently; the comment and close text name that mode, and three Linux checks on CI's required lane guard it. [§](#rr-seccomp-20--the-container-clone-rule-keeps-its-shape-after-the-operand-swap-finding) | #803 |
| rr-seccomp-16 | 2026-11-03 | Arbiter: triaged #803's first review, adding a test that the guest's thread and process creation still fall back to `clone`, and set a default that a cosmetic nit on a pinned test is not changed at the cap. Operator: approved the corrected `clone3` fallback sentence. [§](#rr-seccomp-16--the-clone3-fallback-wording-and-cosmetic-nits-on-a-pinned-test) | #803 |
| rr-seccomp-12 | 2026-11-03 | Operator: approved the two invariants.md bullets describing the clone rule in the container profile and the in-guest filter; CLAUDE.md is unchanged. [§](#rr-seccomp-12--the-invariants-wording-for-the-clone-rule) | #803 |
| rr-seccomp-11 | 2026-11-03 | Spent. Arbiter: approved the commit adding one row to the in-guest clone test, which shows every flag bit outside the namespace mask except `CLONE_VM` refused, with its Tests line filled from the odin run. | #803 |
| rr-seccomp-10 | 2026-11-03 | Spent. Arbiter: after the diff review found no hole, the in-guest clone mask gets an upper bound from one more test row in a third code commit, with the earlier splice batch cited and predictions frozen before the next batch. | #803 |
| rr-seccomp-9 | 2026-11-03 | Arbiter: a fresh non-author verifier chooses and writes the splices and their predictions before any run, and the author's session runs them unmodified, under frozen-input conditions. [§](#rr-seccomp-9--the-non-author-verifier-fixes-the-splices-and-the-author-runs-them) | #803 |
| rr-seccomp-8 | 2026-11-03 | Spent. Arbiter: approved #803's first two commit messages with the trailer order fixed (`Co-Authored-By`, the two `Introduced-in` lines, then `Draft-Provenance`), committed only after the odin gate printed its result. | #803 |
| rr-seccomp-7 | 2026-11-03 | Spent. Operator: a Fable 5.1 review of #803's diff runs before the first push, in addition to the usual review at PR open. | #803 |
| rr-seccomp-6 | 2026-11-03 | Spent. Operator: CLAUDE.md's seccomp checklist line stays unchanged because the fix narrows the profile, and the invariants wording comes later as one batch after odin verifies the behaviour (ruled as rr-seccomp-12). | #803 |
| rr-seccomp-5 | 2026-11-03 | Operator: a `clone` carrying a namespace flag is refused with `EPERM`. [§](#rr-seccomp-5--a-refused-namespace-clone-returns-eperm) | #803 |
| rr-seccomp-4 | 2026-11-03 | Operator: `clone` leaves both flat syscall lists, one constant in proxenos-agent-entrypoint holds the namespace mask for both filters, and the allow-list comment says a name leaves only by a recorded tightening. [§](#rr-seccomp-4--clone-leaves-both-flat-lists-and-one-constant-holds-the-namespace-mask) | #803 |
| rr-seccomp-3 | 2026-11-03 | Operator: the in-guest filter restricts `clone` with one argument rule on Filter A's existing entry, not a fourth stacked filter. [§](#rr-seccomp-3--the-in-guest-filter-checks-clone-on-its-existing-entry) | #803 |
| rr-seccomp-2 | 2026-11-03 | Operator: the container seccomp profile allows `clone` only without a `CLONE_NEW*` flag, through one allow rule, with everything else falling to the default. [§](#rr-seccomp-2--the-container-profile-allows-clone-only-without-a-namespace-flag) | #803 |
| rr-avf-port-s3-18 | 2026-11-02 | Operator: two docs edits fold into #796 as one more commit without another review round: AVF's pointer in the VM-backends rules and a dated sentence on owed t4/09's gate. [§](#rr-avf-port-s3-18--avf-loads-the-vm-backends-rules) | #796 |
| rr-avf-port-s3-15 | 2026-11-02 | Operator: cited run verdicts are copied into the record's own evidence by an in-repo step (owed t9/04's fix), not kept alive by raising retention. Arbiter: the record's two-commit shape and one owed item for the unanswered live questions. [§](#rr-avf-port-s3-15--cited-run-verdicts-are-copied-into-the-record) | #796 |
| rr-avf-port-s3-14 | 2026-11-02 | Spent. Operator: owed t4/09 stays open with a dated note correcting its premise (its subject is the unmerged AVF harness-image branch), reversing a same-day close as not applicable; the note rode the record commit. | #796 |
| rr-avf-port-s3-13 | 2026-11-02 | Spent. Operator: the missing live end-to-end AVF stop-timeout test is both a named residual in the record and an owed item (t13/43). Arbiter: approved commit 5's message. | #796 |
| rr-avf-port-s3-12 | 2026-11-02 | Operator: the listener refusal rule is per reason, with a failed dup at ERROR every time; two other flagged phrases stay as approved. Arbiter: two evidence parentheticals in the pin list are corrected. [§](#rr-avf-port-s3-12--the-listener-refusal-budget-is-per-reason) | #796 |
| rr-avf-port-s3-10 | 2026-11-02 | Operator: the iroh bullet's parenthetical drops the removed arcbox-vz and keeps p9. [§](#rr-avf-port-s3-10--the-iroh-bullet-drops-arcbox-vz) | #796 |
| rr-avf-port-s3-9 | 2026-11-02 | Operator: the invariants pin bullet splits at its per-port backlog text, with two new sentences as drafted. [§](#rr-avf-port-s3-9--the-pin-bullet-splits-at-the-backlog-text) | #796 |
| rr-avf-port-s2-14 | 2026-11-01 | Operator: the AVF close precedence keeps Paused above destroy's stop on all three arms, with a test row on the observed-stop arm. [§](#rr-avf-port-s2-14--paused-outranks-the-destroy-stop-on-every-arm) | #796 |
| rr-avf-port-s2-11 | 2026-11-01 | Operator: late stop stores take the cleanup mutex, and the destroy-signalled bullet says what a successful kill call means on AVF. [§](#rr-avf-port-s2-11--late-stop-stores-wait-for-the-cleanup-mutex) | #796 |
| rr-avf-port-s2-9 | 2026-11-01 | Arbiter: a destroy that finds the VM already stopped claims nothing and leaves the exit to the supervisor, as the Firecracker rule does. [§](#rr-avf-port-s2-9--a-destroy-that-finds-the-vm-stopped-claims-nothing) | #796 |
| rr-avf-port-s2-8 | 2026-11-01 | Operator: a destroy whose stop is known sent labels a later stop Killed 9, and the destroy-after-poweroff error is fixed in the same commit. [§](#rr-avf-port-s2-8--a-sent-destroy-stop-labels-the-later-stop-killed) | #796 |
| rr-avf-port-s2-5 | 2026-11-01 | Operator: the listener-backlog bullet's rule sentence and its pin clause are both rewritten to the lock-free as-built. [§](#rr-avf-port-s2-5--the-listener-refusal-is-diagnosed-under-no-lock) | #796 |
| rr-avf-port-s2-4 | 2026-11-01 | Spent. Arbiter: approved the port's third commit with conditions: dated notes in the closed gortyn/phase-3 PRDs naming each retired test's successor, the stale test names in invariants.md stated for a later wording, and no owed item for a lock removed by construction. | #796 |
| rr-avf-port-s2-3 | 2026-11-01 | Spent. Arbiter: the third commit's two pre-check lenses ran on the model already assigned to this PR's safety reviews rather than waiting. | #796 |
| rr-avf-port-s3-8 | 2026-11-01 | Spent. Arbiter: approved the filled test list for the approved pin bullet, with parentheticals mapping the stop-from-worker role to its two tests. | #796 |
| rr-avf-port-s3-5 | 2026-11-01 | Spent. Arbiter: classified the item-1 delta: the T7i record's cited test still discriminates (re-proved), so no MAJOR; record additions take a dated-sentence form, and the operator's table document stays byte-identical. | #796 |
| rr-avf-port-s3-2 | 2026-11-01 | Operator: the invariants close-precedence sentence is replaced in the code's own commit, and "any Paused read" means the supervisor loop's reads, with the two stop-internal reads a named residual. [§](#rr-avf-port-s3-2--the-close-precedence-sentence-and-its-scope) | #796 |
| rr-avf-port-s3-1 | 2026-11-01 | Operator: one pure function decides every AVF supervisor close, and any Paused read counts and stays counted. [§](#rr-avf-port-s3-1--one-pure-function-decides-every-avf-close) | #796 |
| rr-avf-binding-spike-10 | 2026-10-31 | Operator: proceed on the option-D port plan, with the arbiter-drafted wording for invariants.md and CLAUDE.md approved. [§](#rr-avf-binding-spike-10--the-option-d-port-plan-and-its-wording) | #796 |
| rr-avf-binding-spike-8 | 2026-10-31 | Operator: the AVF binding's FFI unsafe lives in a new crate named proxenos-avf. [§](#rr-avf-binding-spike-8--the-avf-binding-lives-in-its-own-crate) | #796 |
| rr-avf-port-s1-13 | 2026-10-31 | Operator: the stop handle owns its VM, and settled takes no argument. [§](#rr-avf-port-s1-13--the-stop-handle-owns-its-vm) | #796 |
| rr-avf-port-s1-10 | 2026-10-31 | Spent. Operator: the simpler fix for a review-round MAJOR: the console tests that lower the descriptor limit decline under plain cargo test, a new test passes the EMFILE error into the lifted conversion instead of exhausting descriptors, and a third pre-check loop runs. | #796 |
| rr-avf-port-s1-9 | 2026-10-31 | Operator: the Windows-tier sentences call proxenos-hcs the tier's sole new allowed-unsafe crate, and ADR 0013 gets a dated note on the fifth crate. Arbiter: the README list is brought up to date. [§](#rr-avf-port-s1-9--the-unsafe-crate-list-after-a-fifth-crate) | #796 |
| rr-avf-port-s1-8 | 2026-10-31 | Partly superseded by rr-avf-port-s1-13. Arbiter: approved the stop-split commit message, including its acceptance of settled borrowing the VM, which s1-13 replaced. | #796 |
| rr-avf-port-s1-7 | 2026-10-31 | Arbiter: sent means known dispatched, in one direction only; the crate docs say so, and the earlier two-way claim is withdrawn. [§](#rr-avf-port-s1-7--sent-means-known-dispatched) | #796 |
| rr-avf-port-s1-6 | 2026-10-31 | Arbiter: the per-VM handle every exit path drops owns the accept tasks, with a live leak check per exit path. [§](#rr-avf-port-s1-6--the-exit-path-handle-owns-the-accept-tasks) | #796 |
| rr-avf-port-s1-5 | 2026-10-31 | Arbiter: the crate's stop splits into a queue dispatch and a separate wait, so a hung queue cannot make an undispatched stop read as sent. [§](#rr-avf-port-s1-5--the-stop-splits-into-a-dispatch-and-a-wait) | #796 |
| rr-avf-port-s1-4 | 2026-10-31 | Arbiter: the pre-push trigger for the live AVF suite gains the new crate's path but not the root manifest or lock; the first two port commits are approved. [§](#rr-avf-port-s1-4--the-pre-push-avf-trigger-covers-the-crate) | #796 |
| rr-avf-port-s1-2 | 2026-10-31 | Arbiter: the crate's stop keeps vendor parity on an Objective-C exception and on a poweroff race, and a logging panic route becomes an owed item. Operator: the console wording names its pipe-to-cloexec gap. [§](#rr-avf-port-s1-2--stop-parity-and-the-console-pipe-gap) | #796 |
| rr-avf-port-s1-1 | 2026-10-31 | Arbiter: the supervisor's VM-queue reads and stop dispatch run on blocking threads; a hung queue's parked thread is an owed residual. [§](#rr-avf-port-s1-1--vm-queue-reads-run-on-blocking-threads) | #796 |
| rr-avf-port-s2-1 | 2026-10-31 | Spent. Operator: #796's review cap restarted with the new build session. Arbiter: the stop handle's drop-order finding is docs only, provided the live stop-timeout leak check includes an unsettled handle and states its measured poll bound. | #796 |
| rr-process-5 | 2026-10-31 | Operator: a builder claims an owed or future number from the coordinator, which checks main and every branch, and writes the placeholder `<track>/NN` until it is assigned, never a guessed number. [§](#rr-process-5--owed-and-future-numbers-come-from-the-coordinator-with-a-placeholder-until-then) | #796 |
| rr-process-4 | 2026-10-31 | Operator: a pin that would need a process-wide effect tests the decision instead, as a table-tested pure function; nextest is the only workspace runner, and plain `cargo test` stays only where CI uses it. [§](#rr-process-4--pins-test-the-decision-and-nextest-is-the-only-workspace-runner) | #798; applied in #796, #804 |
| rr-audit-attribution-40 | 2026-10-30 | Arbiter: a second compile-fail doctest on the module path; the record names the type's crate-private visibility as the guarantee and both doctests as tripwires with their limit stated. [§](#rr-audit-attribution-40--the-serve-consumer-visibility-is-the-guarantee) | #790 |
| rr-audit-attribution-38 | 2026-10-30 | Spent. Operator: the X9 residual (the daemon itself labels a channel's sandbox) stays, and an owed item records a sealed channel-identity constructor as the candidate type-level guard. | #790 |
| rr-audit-attribution-36 | 2026-10-30 | Operator: no seam: the serve door's consumer type and function become crate-private, the tests move onto the real HTTP path, the source scan is deleted, and closed phase texts edited in place are restored with dated notes. [§](#rr-audit-attribution-36--no-seam-the-serve-door-becomes-crate-private) | #790 |
| rr-audit-attribution-34 | 2026-10-30 | Superseded by rr-audit-attribution-36. Arbiter: a raw-byte scan across the crates replaced the narrower source scan for the hidden serve door, and a comment-blanking helper's blind spot became an owed item; -36 removed the door and the scans. | #790 |
| rr-audit-attribution-33 | 2026-10-30 | Superseded by rr-audit-attribution-36. Arbiter: the survivor that called the hidden serve door from the daemon gets a source-scan test rather than a stated residual. | #790 |
| rr-audit-attribution-31 | 2026-10-30 | Arbiter: rr-audit-attribution-30's X3b residual is withdrawn and the mesh serve door fixes its own consumer. Operator: the stale-denial limiter's memory wording is corrected, with no code change. [§](#rr-audit-attribution-31--the-mesh-door-fixes-its-consumer-and-the-limiter-memory-wording) | #790 |
| rr-audit-attribution-30 | 2026-10-30 | Superseded by rr-audit-attribution-31. Arbiter: approved the re-proof commit with two record fixes and accepted X3b as a stated residual. | #790 |
| rr-audit-attribution-27 | 2026-10-30 | Spent. Arbiter: approved the tests-only commit, with two residuals stated in future/0150's as-built: the requester is never matched because no field can express a match, and no test puts a stamped verdict row through SQLite's foreign key. | #790 |
| rr-audit-attribution-25 | 2026-10-30 | Operator: the stale-denial audit limiter keys on class and requesting sandbox, with its bound and restart wording corrected. [§](#rr-audit-attribution-25--the-stale-denial-limiter-keys-on-class-and-sandbox) | #790 |
| rr-audit-attribution-24 | 2026-10-30 | Operator: a dated clause on the audit-kind ledger entry says a local sandbox's verdict carries that sandbox. [§](#rr-audit-attribution-24--a-dated-clause-on-the-audit-kind-ledger) | #790 |
| rr-avf-binding-spike-4 | 2026-10-30 | Spent. Operator: first chose to amend the arcbox-vz pin bullet in the vendored-fix PR; once that fix was tabled, left the bullet as written for the port's plan to rewrite (done under rr-avf-binding-spike-10). | #793 |
| rr-avf-binding-spike-2 | 2026-10-30 | Spent. Arbiter: approved the spike's local commit and put its findings in-tree as two tracked items. Operator: left the FFI home to the port's plan and chose to file the leak now and fix the vendored crate first; that fix was later tabled for the port, and the leak was filed as future/0323. | #793 |
| rr-avf-binding-spike-1a | 2026-10-30 | Spent. Arbiter: accepted a plan addendum adding a ninth contract point, per-VM completion handling, and a run that starts two VMs concurrently. | #793 |
| rr-avf-binding-spike-1 | 2026-10-30 | Spent. Arbiter: greenlit the AVF binding spike plan; every framework call, state() included, goes on the VM's queue, with no upstream contact and libkrun screened but not prototyped. | #793 |
| rr-egress-hardening-24 | 2026-10-30 | Spent. Arbiter: the operator's merge words for #787 carry over to a new final head that merges main and resolves the two index files as a pure union, on conditions (only those files differ from the clean auto-merge, CI green, validate, touched and lint green, a signed merge naming the resolution). | #787 |
| rr-t8-b3-30 | 2026-10-30 | Spent. Arbiter: approved the merge of main into #789 before the record commit, committed only on a passing full gate, with no review on the merge. | #789 |
| rr-t8-b3-29 | 2026-10-30 | Spent. Arbiter: approved T8.4's close-text commit with four wording fixes; the evidence registry entry lands with the record commit, as T8.3's did, because the validator fails a registered record whose file is missing. | #789 |
| rr-t8-b3-28 | 2026-10-30 | Spent. Operator: T8.4 closes with two docs-only commits after the final code head, the close text and then the record; the cross-model review of the formats had already run and found nothing new, and the close text reports it so. | #789 |
| rr-t8-b3-27 | 2026-10-30 | Spent. Arbiter: sequenced T8.4's close: the fuzz runs at the code head, the cross-model review, the close-text commit, CI, then the record commit citing that head; rr-t8-b3-29 moved the registry entry into the record commit. | #789 |
| rr-t8-b3-13 | 2026-10-30 | Arbiter: the three mesh-cert fuzz targets join the repo's fuzz lane and CI's replay; the two-hour runs are direct invocations recorded verbatim, and the lane's time cap is unchanged. [§](#rr-t8-b3-13--the-mesh-cert-fuzz-targets-join-the-repos-fuzz-lane) | #789 |
| rr-t8-b3-12 | 2026-10-30 | Operator: the relay connect token's length cap, checked before any decode, is 4096 characters. [§](#rr-t8-b3-12--the-relay-connect-token-is-capped-at-4096-characters) | #789 |
| rr-zip-advisory-82-2 | 2026-10-30 | Operator: a Windows-only floor dependency keeps zip at 9.0.5 or later, and the updater's default system-proxy feature is turned off. Arbiter: every flipped lock edge is rebound by hand. [§](#rr-zip-advisory-82-2--a-floor-dependency-for-zip-and-no-os-proxy-on-the-updater) | #791 |
| rr-zip-advisory-82-1 | 2026-10-30 | Operator: the upgraded updater's end-to-end test is an owed item (t9/26) due before the first release that turns in-app updates on; the advisory fix merges now. [§](#rr-zip-advisory-82-1--the-upgraded-updater-is-tested-end-to-end-before-in-app-updates-ship) | #791 |
| rr-audit-attribution-16 | 2026-10-29 | Spent. Arbiter: approved the round-1 fix commit; a failed revocation walk still moving the generation is left as a named residual in future/0156 (a spurious re-check, never a missed one), not an owed item. | #788 |
| rr-audit-attribution-13 | 2026-10-29 | Operator: the egress requester rides as a field on EgressOp and is never matched against a binding; the trait signature does not change. [§](#rr-audit-attribution-13--the-egress-requester-rides-on-egressop) | #790 |
| rr-audit-attribution-11 | 2026-10-29 | Spent. Arbiter: future/0155's status stays Open in the as-built commit and flips to Resolved in the commit that cites the discriminating splice runs, because Resolved claims proved pins. | #788 |
| rr-audit-attribution-8 | 2026-10-29 | Operator: approved the W1 and W2 attribution wordings for invariants.md. Arbiter: greenlit the plan, with the session-close cascade appending its remaining rows after a failed append. [§](#rr-audit-attribution-8--attribution-wordings-w1-and-w2) | #788; applied in #790 |
| rr-audit-attribution-7 | 2026-10-29 | Operator: revoke wins when the audit append fails, confirming the arbiter's provisional ruling. [§](#rr-audit-attribution-7--revoke-wins-when-the-audit-append-fails) | #788 |
| rr-audit-attribution-5 | 2026-10-29 | Spent. Operator: owed t13/15's fix folds into the revocation loop rewrite (continue past a root's error, return the first), with t13/15 left for the close triage. | #788 |
| rr-audit-attribution-4 | 2026-10-29 | Superseded by rr-audit-attribution-7. Operator: a revocation and its audit row commit in one transaction, with a new lock order; reopened the same day when its premise proved wrong. | #788 |
| rr-audit-attribution-3 | 2026-10-29 | Operator: a revocation row takes its user from the capability's owner and its session from the argument; no trait signature change. [§](#rr-audit-attribution-3--a-revocation-row-names-the-capability-owner) | #788 |
| rr-audit-attribution-2 | 2026-10-29 | Operator: a failed created append on AVF and HCS unregisters egress, forfeits the pending handshake and closes the VM. [§](#rr-audit-attribution-2--a-failed-created-append-rolls-the-vm-tiers-back) | #788 |
| rr-egress-hardening-20 | 2026-10-29 | Spent. Arbiter: triaged #787's delta: the mesh-shape rule still judging the whole policy at update is stated as a residual and filed as an owed item, with no code change; the other findings fixed or not changed as proposed. | #787 |
| rr-egress-hardening-18 | 2026-10-29 | Operator: rr-egress-hardening-16's refusal of an un-opted private IP literal at the write doors is reverted; LAN literals are judged at dial, so register-then-opt-in works for every row type. [§](#rr-egress-hardening-18--lan-literals-are-judged-at-dial-not-at-the-write-door) | #787 |
| rr-egress-hardening-17 | 2026-10-29 | Operator: an egress CONNECT whose name fails to resolve answers 502, as before #787, with its audit row unchanged. [§](#rr-egress-hardening-17--a-dns-resolution-failure-answers-502) | #787 |
| rr-egress-hardening-16 | 2026-10-29 | Arbiter, confirmed by the operator: at the update door only the destinations an update adds or changes are judged, and closed gortyn/phase-3 close texts get dated as-built notes. [§](#rr-egress-hardening-16--an-update-judges-only-what-it-adds-or-changes) | #787 |
| rr-egress-hardening-14 | 2026-10-29 | Spent. Arbiter, confirmed by the operator: a direct recipe can no longer reach a model server on the host's loopback through egress; the AVF live probe asserts the typed registration refusal, future/0016 gets a dated note naming the two routes (the broker, or a server on the host's LAN address with the private opt-in), and the changelog discloses it. | #787 |
| rr-egress-hardening-13 | 2026-10-29 | Operator: a NAT64 address whose embedded IPv4 is private is classed private, and the eight normative wording items land as drafted; the arbiter greenlit the plan, the allow-private edit path and the re-check of a revoke during resolution. [§](#rr-egress-hardening-13--the-egress-hardening-plan-nat64-and-wording) | #787 |
| rr-egress-hardening-8 | 2026-10-29 | Operator: a literal always-deny IP and `localhost` or `*.localhost` are refused at the write doors, never at decode; stored rows still decode and the dial floor refuses them. [§](#rr-egress-hardening-8--the-write-doors-refuse-loopback-literals-and-localhost) | #787 |
| rr-egress-hardening-7 | 2026-10-29 | Operator: the proxy resolves a name after the policy checks and before the `allowed` row, a denied address is a 403, and two new reason strings are registered. [§](#rr-egress-hardening-7--resolve-once-before-allowed-two-new-reasons) | #787 |
| rr-egress-hardening-6 | 2026-10-29 | Operator: private ranges are refused unless the destination opts in through a new per-destination field, absent meaning deny; the fleet census runs before merge. [§](#rr-egress-hardening-6--a-per-destination-private-address-opt-in) | #787 |
| rr-egress-hardening-4 | 2026-10-29 | Operator: the always-deny address set is loopback, link-local, unspecified, multicast and broadcast, with their mapped and NAT64 forms, and any denied address in an answer refuses the whole CONNECT. [§](#rr-egress-hardening-4--the-always-deny-address-set) | #787 |
| rr-egress-hardening-1 | 2026-10-29 | Operator: the policy matcher applies the host grammar, the CONNECT parser stays loose, and a malformed host gets an audited 403. [§](#rr-egress-hardening-1--the-matcher-applies-the-host-grammar) | #787 |
| rr-endpoint-503-8 | 2026-10-29 | Spent. Arbiter: a failed registry read during the backend-down check answers 500 again instead of 404, because the endpoint cannot tell a model that never existed from one that is restarting; owed t13/29 quotes its three texts exactly. | #786 |
| rr-endpoint-503-5 | 2026-10-29 | Arbiter: a keyed local backend whose credential fails also answers 503 until fixed. Operator: the 503 message names a refused credential, and recording the probe failure's cause is owed. [§](#rr-endpoint-503-5--a-refused-credential-also-answers-503) | #786 |
| rr-endpoint-503-4 | 2026-10-29 | Arbiter, confirmed by the operator: the empty-catalog fix leaves #786 for owed t13/29, a hosted backend never counts as down, and a merge-refused peer view stays 404. [§](#rr-endpoint-503-4--the-empty-catalog-fix-is-dropped-hosted-never-counts) | #786 |
| rr-endpoint-503-2 | 2026-10-29 | Operator: a model on a known-but-down backend answers 503 with Retry-After, never 404, in the approved invariant wording; the arbiter greenlit the plan and its scope questions. [§](#rr-endpoint-503-2--a-known-but-down-backend-answers-503) | #786 |
| rr-panoptest-process-19 | 2026-10-29 | Arbiter: a box tree is staged as remote-gate stages it, touching every source file after each sync so cargo cannot reuse a spliced build; one more defect in the box steps would cut them to a pointer and an owed item. [§](#rr-panoptest-process-19--a-box-tree-is-restaged-with-its-mtimes-bumped-before-each-run) | #783 |
| rr-panoptest-process-17 | 2026-10-29 | Arbiter: on odin or mjolnir a splice is reversed before the next splice or the control and the file's unspliced sha256 is checked, so only one splice is ever in the box tree. [§](#rr-panoptest-process-17--the-box-reverses-each-splice-before-the-next) | #783 |
| rr-panoptest-process-15 | 2026-10-29 | Arbiter: a splice is applied and compared with its patch in the local worktree, and on a box without `.git` the spliced file's sha256 must equal the local one, else the run stops. [§](#rr-panoptest-process-15--a-box-run-checks-the-spliced-files-sha256) | #783 |
| rr-panoptest-process-13 | 2026-10-29 | Operator: a splice trailer needs only a panoptest run id and a closing `at <sha>`, and the dated-scope sentence names the closed records' recorded deviations; the operator also granted one extra review round. [§](#rr-panoptest-process-13--a-splice-trailer-needs-a-run-id-and-a-sha-and-the-dated-scope-names-its-deviations) | #783 |
| rr-panoptest-process-11 | 2026-10-29 | Operator: confirmed the arbiter's ruling that the rule against prose reds applies to proofs made from 2026-10-29 on, with earlier close texts standing as recorded, and the round's seven patches. [§](#rr-panoptest-process-11--the-prose-red-rule-applies-to-proofs-from-2026-10-29-on) | #783 |
| rr-panoptest-process-3 | 2026-10-29 | Operator: a discrimination proof is a panoptest run cited by run id and counts; the CLAUDE.md bullet and the testing skill text were approved as drafted, and the arbiter added a retention rule for cited runs. [§](#rr-panoptest-process-3--a-discrimination-proof-is-a-cited-panoptest-run) | #783 |
| rr-panoptest-process-2 | 2026-10-29 | Operator: mac-dev, odin and mjolnir may each run mutation sweeps as needed, when available and relevant; only boxes shared with CI stay excluded, and panoptest was tried on mjolnir. [§](#rr-panoptest-process-2--mac-dev-odin-and-mjolnir-may-run-mutation-sweeps) | #783 |
| rr-ph8-04-spike-9 | 2026-10-29 | Spent. Arbiter: applying the operator's fate, owed/gortyn/phase-8/04 became Promoted to future/0322, which takes the whole body and an upstream-report section. | #780 |
| rr-ph8-04-spike-6 | 2026-10-29 | Spent. Arbiter: the spike's unpushed docs commit was amended to say what the logs show (two stall points with one shared trigger) before its push. | #780 |
| rr-ph8-04-spike-5 | 2026-10-29 | Spent. Operator: before any upstream report, the finding was checked against a real OpenSSH sshd, a scratch key-only server on mac-dev reached only through a reverse tunnel. | #780 |
| rr-ph8-04-spike-3 | 2026-10-29 | Spent. Operator: a docs PR corrected owed/gortyn/phase-8/04's as-built to the measured cause (the hang is Win32-OpenSSH's own client, not the dial); the upstream issue waited for a newer client's test, and that client could be installed on mjolnir if needed. | #780 |
| rr-ph8-04-spike-1 | 2026-10-29 | Spent. Arbiter: the Windows dial stdio spike ran as planned under stated constraints (a scratch loopback sshd, no installs, no mesh dial, nothing committed); the operator approved the scratch sshd. | #780 |
| rr-reroot-runbook-2-12 | 2026-10-29 | Spent. Operator: #774's last delta findings were fixed in one final commit in their simplest forms, each changed block proved in bash and zsh and read by the arbiter, with no further review. | #774 (reaches main with #759) |
| rr-reroot-runbook-2-9 | 2026-10-29 | Operator: each seat's rollback kit is deleted with the old app at W3's close; the identity map and notes are kept through W4, then deleted, with the redacted ceremony record retained. [§](#rr-reroot-runbook-2-9--the-rollback-kits-are-deleted-at-w3s-close) | #774 (reaches main with #759) |
| rr-reroot-runbook-2-8 | 2026-10-29 | Spent. Operator: a dated restatement of an earlier rollback ruling gained one sentence saying which of the original bullet's words it replaces and which still hold before W3's close. | #774 (reaches main with #759) |
| rr-reroot-runbook-2-7 | 2026-10-29 | Operator: the re-root's fsn1 swap checks the staged files against the Mac's digests before the first install, and the step runs first in the W2 rehearsal. [§](#rr-reroot-runbook-2-7--fsn1s-swap-checks-the-staged-digests-before-the-first-install) | #774 (reaches main with #759) |
| rr-reroot-runbook-2-2 | 2026-10-29 | Operator: the re-root's mjolnir stop kills only the seat's own proxd, never a host-wide kill by name; a regenerated PIV key keeps the PIN and touch policies enrollment requires; the PRD track row cites owed t1/01 and t1/02. [§](#rr-reroot-runbook-2-2--the-mjolnir-stop-is-seat-only-and-a-regenerated-piv-key-keeps-its-policies) | #774 (reaches main with #759) |
| rr-t1-02-4 | 2026-10-29 | Arbiter: #785's ten delta findings are fixed in one commit, each claim narrowed to what the three lock-free kills on record show. [§](#rr-t1-02-4--the-runner-note-claims-only-what-the-three-lock-free-kills-show) | #785 (reaches main with #759) |
| rr-t1-02-2 | 2026-10-29 | Operator: confirmed the withdrawal of an unmerged correction to gortyn/8.5's record, so its original statement stands with a dated note, and the re-root runbook keeps its explicit runner stop. [§](#rr-t1-02-2--the-m85-statement-stands-and-the-runner-stop-stays) | #785 (reaches main with #759) |
| rr-t11-07-10 | 2026-10-29 | Spent. Arbiter: #773's narrow delta was answered in one tests-and-docs commit (the forfeit test now checks that the stop ran with both handshake maps empty, and the Shipped wording matches what is pinned), with owed t11/10 filed for gating a sandbox's handshake on create's completion and no further review. | #773 |
| rr-t11-07-8 | 2026-10-29 | Arbiter: create's append-failure rollback forfeits the pending handshake before the stop, in a method of its own, and destroy stays as on main; the window finding is treated as a MAJOR. [§](#rr-t11-07-8--a-failed-create-forfeits-its-handshake-before-the-stop-in-its-own-rollback) | #773 |
| rr-t11-07-6 | 2026-10-29 | Partly superseded by rr-t11-07-8. Arbiter: on create's rollback, the two no-claim exits drop the pending handshake nonce and credentials, so a sandbox reported as failed cannot complete its handshake; the Firecracker twin is an owed item. rr-t11-07-8 moved the forfeit before the stop. | #773 |
| rr-t11-07-3 | 2026-10-29 | Arbiter: the failed-create error says the sandbox may still be running and its row stays active for its supervisor and wall clock, and no longer says destroy can reach it. [§](#rr-t11-07-3--the-failed-create-error-names-what-still-reaches-the-sandbox) | #773 |
| rr-t11-07-2 | 2026-10-29 | Spent. Arbiter: t11/07's fix PR writes the per-item close-text line and leaves Status Owed, because a fate is the operator's at the close triage. | #773 |
| rr-t11-07-1 | 2026-10-29 | Partly superseded by rr-t11-07-3. Arbiter: when create's future/0155 rollback leaves the sandbox's entry in place, the error returned to create's caller gains a suffix saying the sandbox may still be running; rr-t11-07-3 replaced the suffix's wording, and the gating stands. | #773 |
| rr-t11-07-0 | 2026-10-29 | Arbiter: the shared close takes a `CloseFor` caller parameter, so create's rollback keeps an unaddressable sandbox's row active while destroy is unchanged. [§](#rr-t11-07-0--the-shared-close-knows-whether-a-destroy-or-a-rollback-called-it) | #773 |
| rr-t13-11-27 | 2026-10-29 | Spent. Arbiter: #782's delta was answered by dropping an earlier stop check that no test could pin, so a launch checks its stop at two points (just before the first pre-issue, pinned by its test, and before the create); owed t13/25 filed. | #782 |
| rr-t13-11-21 | 2026-10-29 | Operator: a launch whose caller is gone stops before its pre-issues and its create, fixed in a follow-up PR after #778; the async job keeps its inexact `client_disconnected` label. [§](#rr-t13-11-21--a-gone-caller-stops-a-launch-before-its-pre-issues-in-a-follow-up-pr) | #782 |
| rr-t13-11-19 | 2026-10-29 | Spent. Arbiter: #778's delta was answered in one commit: the job's stop cause keeps two arms (the daemon's shutdown, otherwise the client side) with the reviewers' contradiction stated, the expression inlined and its unit test dropped; the label went to the operator (rr-t13-11-21). | #778 |
| rr-t13-11-16 | 2026-10-29 | Operator: #778 ships the seal without the launch stop check, which becomes owed t13/22. Arbiter: the seal lock's write hold is not narrowed. [§](#rr-t13-11-16--the-seal-ships-without-a-narrower-write-hold-or-a-launch-stop-check) | #778; applied in #782 |
| rr-t13-11-15 | 2026-10-29 | Operator: the daemon-wide seal lock ships with its measured large-close stall, and a narrower lock is an owed item that needs a Linux measurement first. [§](#rr-t13-11-15--the-daemon-wide-seal-lock-ships-as-measured) | #778 |
| rr-t13-11-13 | 2026-10-29 | Partly superseded by rr-t13-11-16. Arbiter: an async job's stop takes its cause from what ended the session: the daemon's shutdown, a request during an exec, or else a client disconnect; rr-t13-11-16 dropped the request-during-exec arm. | #778 |
| rr-t13-11-12 | 2026-10-29 | Spent. Arbiter: an async calibrate job that keeps resolving its backend credential after its session closes is filed as owed t13/18, with no code in #778. | #778 |
| rr-t13-11-9 | 2026-10-29 | Operator: the rule is narrowed to what the code enforces: a closed session mints no capability, and every capability mint path refuses a sealed session. [§](#rr-t13-11-9--a-closed-session-mints-no-capability) | #778 |
| rr-t13-11-7 | 2026-10-29 | Operator: both revoke paths hold the seal lock's write side across their walk, and a new fix found during a round resets the review cap. [§](#rr-t13-11-7--both-revoke-paths-hold-the-seal-lock-across-their-walk) | #778 |
| rr-t13-11-4 | 2026-10-29 | Spent. Arbiter: corrected the plan's consequence: the seal lock is one daemon-wide, write-preferring lock, so a waiting close stalls every new mint in every session; the global lock was kept with both figures to be measured, and the operator judged them in rr-t13-11-15. | #778 |
| rr-t13-11-2 | 2026-10-29 | Operator: the async-jobs invariant's parenthetical is rewritten for the seal, and a new invariant bullet and CLAUDE.md line state the closed-session rule. [§](#rr-t13-11-2--the-async-jobs-wording-and-a-closed-session-rule) | #778 |
| rr-t13-11-1 | 2026-10-29 | Arbiter: the engine seals a closing session before its revoke snapshot, every mint path refuses a sealed session under the same lock, and session close stops a running launch job. [§](#rr-t13-11-1--a-closing-session-is-sealed-before-its-snapshot) | #778 |
| rr-t13-12-16 | 2026-10-29 | Operator: the post-sleep retirement also covers the cached outbound agent connection. Arbiter: several short sleeps are not summed; that shape is an owed item. [§](#rr-t13-12-16--the-post-sleep-retirement-covers-the-cached-agent-connection-too) | #779 |
| rr-t13-12-12 | 2026-10-29 | Arbiter: a host sleep longer than 30 seconds retires the cached ssh connections at wake, signalled from proxd's resume detector to the mesh supervisor. [§](#rr-t13-12-12--a-host-sleep-past-30-seconds-retires-the-cached-ssh-connections-at-wake) | #779 |
| rr-t13-12-11 | 2026-10-29 | Operator: after a host sleep longer than the QUIC idle timeout, a cached ssh connection is never reused; the silence check stays for moves while awake. [§](#rr-t13-12-11--never-reuse-a-cached-ssh-connection-after-a-long-host-sleep) | #779 |
| rr-t13-12-4 | 2026-10-29 | Operator: the cached connection's silence bound is 10 seconds, and the build logs the peer-wide receive count beside it. [§](#rr-t13-12-4--the-cached-connection-silence-bound-is-10-seconds) | #779 |
| rr-t13-12-2 | 2026-10-29 | Operator: a cached ssh connection falls through to a fresh dial only when it has heard nothing from its peer by the bound, and only then is it replaced. [§](#rr-t13-12-2--a-cached-connection-is-replaced-only-when-it-has-gone-silent) | #779 |
| rr-t13-12-1 | 2026-10-29 | Arbiter: the cached ssh exchange gets a bound, after which the leg dials fresh in the same request; a decoded decision is final. [§](#rr-t13-12-1--a-cached-ssh-exchange-is-bounded-and-falls-through-to-a-fresh-dial) | #779 |
| rr-t9-23-19 | 2026-10-29 | Spent. Arbiter: after the tripwire moved, the splice draft PR runs a third time to re-prove the FAIL twin under the new step order, with its prediction recorded first, and the close text cites that run. | #775 (reaches main with #759) |
| rr-t9-23-18 | 2026-10-29 | Operator: the bounded-egress invariant states that CI runs the PR's own copy of the script, and reconciles a later line with listed transitions. [§](#rr-t9-23-18--the-bounded-egress-invariant-states-its-own-copy-limit) | #775 (reaches main with #759) |
| rr-t9-23-17 | 2026-10-29 | Arbiter: the bounded-egress tripwire is the agent-hooks job's last step and runs unless the run is cancelled. [§](#rr-t9-23-17--the-bounded-egress-tripwire-runs-as-the-jobs-last-step) | #775 (reaches main with #759) |
| rr-t9-23-15 | 2026-10-29 | Operator: the declined optimization stays a docs/future entry as a one-off, and there is no new rule: deferrals found during a round stay owed items. [§](#rr-t9-23-15--deferrals-found-in-a-round-stay-owed-items) | #775 (reaches main with #759) |
| rr-t9-23-14 | 2026-10-29 | Spent. Operator: the declined blobless-clone optimization for the agent-hooks checkout gets a docs/future note with its measured cost and the reason it is not built, rather than a reply only; rr-t9-23-15 kept that form. | #775 (reaches main with #759) |
| rr-t9-23-13 | 2026-10-29 | Operator: the invariant and the mesh rules say the signing paths stay byte-unchanged apart from listed, exact transitions. [§](#rr-t9-23-13--the-signing-paths-stay-byte-unchanged-apart-from-listed-transitions) | #775 (reaches main with #759) |
| rr-t9-23-12 | 2026-10-29 | Operator: the script states that CI runs the PR's own copy and review guards edits to it; code-owner review becomes a question for owed t9/24. [§](#rr-t9-23-12--the-bounded-egress-script-is-judged-by-its-own-copy-and-review-guards-it) | #775 (reaches main with #759) |
| rr-t9-23-4 | 2026-10-29 | Operator: a ruled signing-file edit lands first and its approval entry in a second commit of the same PR; a ruleset path rule is measured as owed t9/24. [§](#rr-t9-23-4--a-ruled-signing-file-edit-lands-with-an-approval-entry-in-a-second-commit) | #775 (reaches main with #759) |
| rr-t9-23-3 | 2026-10-29 | Operator: invariants.md says the bounded-egress check runs on the real tree in CI against the change's own base. [§](#rr-t9-23-3--the-bounded-egress-check-is-enforced-in-ci) | #775 (reaches main with #759) |
| rr-t9-23-2 | 2026-10-29 | Operator: check 3 passes a changed signing file only as an exact transition listed in a committed allow-list. [§](#rr-t9-23-2--check-3-passes-a-signing-file-change-only-as-a-listed-exact-transition) | #775 (reaches main with #759) |
| rr-t9-23-1 | 2026-10-29 | Arbiter: the iOS bounded-egress check runs on the real tree as one step of CI's agent-hooks job, failing rather than skipping when it has no base. [§](#rr-t9-23-1--the-ios-bounded-egress-check-runs-on-the-real-tree-in-ci) | #775 (reaches main with #759) |
| rr-zip-advisory-1 | 2026-10-29 | Operator: the zip advisory is fixed by bumping the desktop updater and zip, with the Tauri runtime bump and two new crates in the same PR. [§](#rr-zip-advisory-1--the-zip-advisory-is-fixed-by-an-updater-bump) | #791 |
| app-id-root-13 | 2026-10-26 | A naming matter, recorded neutrally. | #765 (reaches main with #759) |
| app-id-root-11 | 2026-10-26 | A naming matter, recorded neutrally. | #765 (reaches main with #759) |
| app-id-root-9 | 2026-10-26 | A naming matter, recorded neutrally. | #765 (reaches main with #759) |
| app-id-root-6 | 2026-10-26 | A naming matter, recorded neutrally. | #765 (reaches main with #759) |
| app-id-root-4 | 2026-10-26 | A naming matter, recorded neutrally. | #765 (reaches main with #759) |
| cf-764-final-1 | 2026-10-26 | Operator: a docs-procedure PR gets one review and one delta, then stops; a finding that turns on an unmeasured fact becomes a measurement item; the re-root may overwrite the mesh's YubiKey PIV credentials but never touches FIDO. [§](#cf-764-final-1--the-docs-procedure-review-cap-and-the-re-roots-yubikey-scope) | #774 (reaches main with #759) |
| cf-egress-check3-1 | 2026-10-26 | Operator: beta-2's member-cert validity change is an approved ceremony change; phone builds run the bounded-egress check against beta-2, and an owed item runs it in CI. [§](#cf-egress-check3-1--phone-builds-run-the-bounded-egress-check-against-beta-2) | #775 (reaches main with #759) |
| rr-ph8-04-9 | 2026-10-26 | Spent. Arbiter: #767 merges as a scoped partial fix with the owed item updated to the measured localization of the hang; the real fix became a separate spike. | #767 |
| rr-ph8-04-8 | 2026-10-26 | Spent. Arbiter: approved #767's narrow-delta docs and comment commit. | #767 |
| rr-ph8-04-7 | 2026-10-26 | Spent. Arbiter: allowed one docs and comment commit for #767's narrow delta, stating that the read-error half is the reader's inherited, unpinned behaviour; no further round. | #767 |
| rr-ph8-04-6 | 2026-10-26 | Spent. Arbiter: approved the commit message of #767's revert of the round-1 stdin fault split. | #767 |
| rr-ph8-04-5 | 2026-10-26 | Arbiter: on Windows any end of the driver's input, EOF or a read error, ends the dial relay with exit 0; round 1's split that sent a read fault to exit 255 is reverted. [§](#rr-ph8-04-5--any-end-of-input-ends-the-windows-dial-relay) | #767 |
| rr-ph8-04-4 | 2026-10-26 | Spent. Arbiter: approved #767's round-1 fix commit message. | #767 |
| rr-ph8-04-3 | 2026-10-26 | Partly superseded by rr-ph8-04-5. Arbiter: fix shape B stands as a scoped partial: the dial no longer outlives a dead ssh.exe, the docs say the reported hang is not fixed, and a Windows stdin read fault became exit 255 (later reverted). | #767 |
| rr-ph8-04-2 | 2026-10-26 | Arbiter: on Windows the dial ends its relay at stdin EOF with exit 0, while Unix keeps the not-a-netcat contract; the operator approved one measured live session. [§](#rr-ph8-04-2--on-windows-the-dial-ends-its-relay-at-stdin-eof) | #767 |
| rr-reroot-runbook-7 | 2026-10-26 | Arbiter: the re-root runbook's churned topics are cut to facts: the YubiKey line restates the operator's permission to overwrite PIV keys with no added constraint, and the mjolnir stop row is exactly the measured seat-only stop. [§](#rr-reroot-runbook-7--the-re-root-runbooks-churned-topics-are-cut-to-facts) | #764 (reaches main with #759) |
| rr-reroot-runbook-5 | 2026-10-26 | Partly superseded by rr-reroot-runbook-7. Arbiter: ruled #764's delta fixes into one commit, including a new owed dir t1 starting at t1/01 and a retire list given per window; its ban on PIV regeneration during the sitting was withdrawn. | #764 (reaches main with #759) |
| rr-reroot-runbook-3 | 2026-10-26 | Operator: the re-root drops its two mjolnir dial and request checks; W3 carries no record letting mjolnir dial or request, and the host-door pair is not re-armed. [§](#rr-reroot-runbook-3--w3-carries-no-record-that-lets-mjolnir-dial-or-request) | #764 (reaches main with #759) |
| rr-t11-01-11 | 2026-10-26 | Arbiter: the destroy-retry residual is corrected: the late exit loses the destroy's capability and reason, not its actor. [§](#rr-t11-01-11--the-destroy-retry-residual-loses-the-payload-not-the-actor) | #762 |
| rr-t11-01-10 | 2026-10-26 | Operator: the guard that let the destroy-signalled hint decide ownership is dropped, and the retry's gap is a named residual and owed t11/06. [§](#rr-t11-01-10--the-destroy-signalled-hint-never-decides-ownership) | #762 |
| rr-t11-01-9 | 2026-10-26 | Operator: approved the last delta's wording fixes, including CLAUDE.md's restored nonce line. Arbiter: two owed items and a declined helper. [§](#rr-t11-01-9--the-last-deltas-wording-fixes-for-the-firecracker-destroy) | #762 |
| rr-t11-01-6 | 2026-10-26 | Operator: seven corrections to #762's ruled and filed text before it landed, including two new owed items' bounds and severities. [§](#rr-t11-01-6--corrections-to-the-firecracker-destroy-wording-before-it-landed) | #762 |
| rr-t11-03-8 | 2026-10-26 | Spent. Arbiter: #766's narrow delta was answered with six minors in one commit (including the false claim that its self dev-dependency was the workspace's first); a destroy that returns success on an entry-less active row and the unenforced wall time are owed t11/08, accepted by merging, with no further delta. | #766 |
| rr-t11-03-5 | 2026-10-26 | Arbiter: a create rollback closes a row only on an observed death; unconfirmed, unaddressable and a non-positive pid leave it active for reconcile. [§](#rr-t11-03-5--a-create-rollback-closes-a-row-only-on-an-observed-death) | #766; applied in #773 |
| rr-t11-03-1 | 2026-10-26 | Arbiter: native Linux create rolls back through the production stop when `pidfd_open` fails after the row is inserted, with no audit row and the insert arm unchanged. [§](#rr-t11-03-1--the-native-linux-create-rollback-after-a-failed-pidfd-open) | #766 |
| rr-t13-04-14 | 2026-10-26 | Spent. Arbiter: #761's final delta was answered with three fixes in one commit and two findings not changed (the engine never changes a row's expiry, and the cascade already skips revoked roots), with no further round. | #761 |
| t13-04s-5 | 2026-10-26 | Spent. Arbiter: the tunnel close-duration gap across a host suspend is filed as owed t13/16 with the code untouched; the operator chose to run the optional mac-dev arm. | #769 |
| t13-04s-1 | 2026-10-26 | Spent. Arbiter: t13/04's suspend measurement uses an uncommitted in-process test rig instead of a scratch proxd, and the record says so. | #769 |
| owed-t11-01-1 | 2026-10-25 | Operator: Firecracker destroy signals and observes the VMM through a pidfd kept from spawn; a cgroup kill stays a follow-on tied to the jailer trigger. [§](#owed-t11-01-1--firecracker-destroy-uses-a-pidfd) | #762 |
| rr-704-10 | 2026-10-25 | Spent. Arbiter: #757's narrow delta was answered with eight wording fixes in one commit and no further review; owed t11/01 names release-readiness T7 as its owner in the item's body. | #757 |
| rr-704-9 | 2026-10-25 | Spent. Operator: because the signed-commits ruleset rejected a push that brought main's older unsigned commits into #704's branch, a new branch was created at main through the API, the same signed commits were pushed onto it, and #757 replaced #704. | #757; applied in #760 |
| rr-704-7 | 2026-10-25 | Operator: a finding's label in doubt only because of the review cap is treated as a MAJOR; the Firecracker check-then-kill window is filed as owed t11/01. [§](#rr-704-7--a-label-in-doubt-only-because-of-the-review-cap-is-treated-as-major) | #757 |
| rr-704-5 | 2026-10-25 | Operator: W3's second signing re-issues the standing grants and the YubiKey allowances under the new root if they are needed then, and the re-root may overwrite the YubiKeys. [§](#rr-704-5--w3s-second-signing-re-issues-the-standing-allowances-if-needed) | #757 |
| rr-704-2 | 2026-10-25 | Operator: the new ADR supersedes ADR 0005 in part, the precedent way, and 0005 stays Accepted with an amending note; the tracker grammar is unchanged. [§](#rr-704-2--adr-0005-is-superseded-in-part-the-precedent-way) | #757 |
| rr-704-1 | 2026-10-25 | Operator: the rulings on ADRs 0014 and 0030 do not gate W3, and a re-root before a public release is not framed as a heavy cost. [§](#rr-704-1--the-root-of-trust-adrs-do-not-gate-w3) | #757 |
| rr-beta-refresh-1 | 2026-10-25 | Spent. Arbiter: greenlit refreshing the beta branch by a replacement PR (a signed merge of main, superseding #587); the text states the code's 90-day member-cert default with a dated note that the last ceremony minted 30-day certs, and a comment that becomes true only after the merge is classified in the sweep. | beta-2 ca338fe1 (reaches main with #759) |
| rr-emudhra-s2-1 | 2026-10-25 | Spent. Operator: the arm64-under-qemu guest build on odin, run with rootless podman behind a docker shim, counts as the result with the engine deviation recorded; Docker parity stays unmeasured until the next main dispatch or release. | #718 |
| rr-emudhra-s3-1 | 2026-10-25 | Spent. Operator: the HCS leg's in-guest checks (the node version and the trust-check re-run) come from an uncommitted scratch probe test on mjolnir's copy only, disclosed in the leg, beside the unmodified stock HCS live tests. | #718 |
| rr-emudhra-s4-1 | 2026-10-25 | Spent. Operator: the AVF leg re-runs on mac-dev against the emulated arm64 guest image built on odin, with no CI dispatch; the record names both runs and both image hashes. | #718 |
| rr-t11-01-5 | 2026-10-25 | Operator: approved #762's twelve-part wording batch for the Firecracker pidfd destroy as recommended. [§](#rr-t11-01-5--the-wording-batch-for-the-firecracker-pidfd-destroy) | #762 |
| rr-t11-01-3 | 2026-10-25 | Arbiter: Firecracker destroy peeks at the VMM without reaping it, and pidfd support becomes a probed tier prerequisite; the operator did not veto. [§](#rr-t11-01-3--the-destroy-peeks-without-reaping-and-pidfd-support-is-probed) | #762 |
| rr-t13-04-10 | 2026-10-25 | Operator: future/0073's accepted-risk text now says an egress tunnel open at a session's close is cut when the cascade revokes its grants. [§](#rr-t13-04-10--the-accepted-risk-text-says-an-open-egress-tunnel-is-cut-at-close) | #761 |
| rr-t13-04-9 | 2026-10-25 | Operator: `CapabilityCheckPass` carries the capability's expiry, so the egress proxy needs no separate expiry read. [§](#rr-t13-04-9--a-tunnel-reads-its-expiry-from-its-own-capability-check) | #761 |
| rr-t13-04-7 | 2026-10-25 | Spent. Arbiter: the host ssh door's same gap (a live seat relay survives a revoke from another session) is filed as owed t13/14 rather than fixed in #761, the egress-only scope is stated, the adversarial round's fixes are accepted, and a pre-existing stop at the first error in the session revoke is filed as owed t13/15. | #761 |
| rr-t13-04-6 | 2026-10-25 | Spent. Arbiter: #761 may set owed t13/04's Status to Fixed with its close-text line, since the work item's brief asked for the close; the operator could veto in review. | #761 |
| rr-t13-04-5 | 2026-10-25 | Spent. Arbiter: a cut tunnel's closing record carries zero byte counts, a gap already present on two other paths; it is filed as owed t13/13 rather than folded into #761, and the close text says the cut is audited without counts. | #761 |
| rr-t13-04-4 | 2026-10-25 | Arbiter: every revocation re-runs the capability check on every live tunnel, one audit row each; a pre-filter waits for a measured need. [§](#rr-t13-04-4--every-revocation-re-checks-every-live-tunnel) | #761 |
| rr-t13-04-2 | 2026-10-25 | Operator: the public `CapabilityEngine` trait gains a `revocations()` method with no default implementation, which the egress proxy subscribes to. [§](#rr-t13-04-2--the-capability-engine-exposes-a-revocation-generation) | #761 |
| rr-t7-05-1 | 2026-10-25 | Spent. Operator: owed t7/05 (per-exec wall time), already fixed in #690, gets its Fixed fate in a small docs-only PR, and the planned rebuild is retired as already shipped. | #758 |
| gortyn-8.5-16 | 2026-10-22 | Arbiter: a closed close text and its record are amended by a dated note, never rewritten; the closed gortyn/8.3 headline stays as it closed. [§](#gortyn-85-16--closed-close-texts-change-by-dated-note-only) | #733 (reached main with #619); applied in #762 |
| odingc-5 | 2026-10-21 | Spent. Arbiter: owed t7/17's severity is medium; t7/04's Kind stays, its reclassification left to the operator's close triage. | #703 |
| odingc-2 | 2026-10-21 | Spent. Arbiter: owed t7/04 is amended with the fleet gate's measured false reds, and a new owed t7/17 records the test fixture's stale-image fallback; docs only. | #703 |
| rr-prepush-lock-5 | 2026-10-21 | Spent. Arbiter: the fleet-lock wrapper's remaining minors (a targeted kill releases the lock while the wrapped command's descendants run) were filed as one owed item, t9/06, with the fix named and not built. | #702 |
| rr-prepush-lock-3 | 2026-10-21 | Arbiter: on macOS the full or fast gate with PROXENOS_LIVE_AVF_TESTS set takes the mac-dev lock, as the avf tier does. [§](#rr-prepush-lock-3--the-full-gate-with-avf-on-takes-the-mac-dev-lock) | #702 |
| r2-2 | 2026-10-20 | Operator: AVF sync-mode results are labelled VM-kill only, and a host-crash durability test runs on fulla before release (owed t4/09, Gate RELEASE). [§](#r2-2--the-avf-sync-mode-host-crash-test-runs-on-fulla-before-release) | #701 |
| rr-exec-lifecycle-18 | 2026-10-20 | Spent. Arbiter: the T13c record commit corrects t13/03's close text and t7/08's owed line with the second sweep's data (at 0 ms one stop lost its SIGTERM and the SIGKILL caught it one grace later); t7/08 stays owed at low severity. | #699 |
| rr-exec-lifecycle-14 | 2026-10-20 | Spent. Operator: the four frozen-registry notes stay as approved, and owed t13/03 gains one dated, paraphrased line recording the ruling they cite, so the citation resolves. | #699 |
| rr-exec-lifecycle-11 | 2026-10-20 | Operator: the four frozen-registry sentences gain a dated note for the new sibling method. Arbiter, not vetoed: a client that half-closes its write side mid-exec is treated as gone, disclosed. [§](#rr-exec-lifecycle-11--frozen-registry-notes-and-the-half-close-disclosure) | #699 |
| rr-exec-lifecycle-8 | 2026-10-20 | Spent. Arbiter: t13/03's evidence adds one daemon end-to-end test per platform that kills the real CLI during a long exec and checks the session closes well before the wall, on the Linux container tier, macOS AVF and Windows HCS. | #699 |
| rr-exec-lifecycle-2 | 2026-10-20 | Operator: a client that dies during a sync exec stops that exec through a sibling registry method, with a new audit reason, a new close reason for a mid-exec request, and the same stop at daemon shutdown. [§](#rr-exec-lifecycle-2--a-dead-client-stops-its-sync-exec) | #699 |
| rr-hib-29 | 2026-10-20 | Spent. Arbiter: before #701's evidence record landed, a fresh non-author verifier ran the cheap discriminations (all but the HCS one), and every line still unproved stayed honest. | #701 |
| rr-hib-28 | 2026-10-20 | Spent. Operator: confirmed the arbiter's ruling that t4/10 stays unfiled because AVF has a reset signal, and that the reset-hung VM finding is filed in the AVF PR (later owed t4/14). | #804 |
| rr-hib-27 | 2026-10-20 | Spent. Arbiter: a VM-tier launch refused at create leaves an empty recipe directory, filed as owed t4/12 with the doc comment corrected; approved the fix commit's message. | #701 |
| rr-hib-25 | 2026-10-20 | Spent. Arbiter: #701's fix batch pushes on green gates after the test rig's HOME moved beside the state dir and a DEBUG downgrade was reverted to the WARN; one narrow pre-check allowed, no further round. | #701 (cited in #804) |
| rr-hib-24 | 2026-10-20 | Spent. Arbiter: after the mjolnir HCS live legs, the helper's errors keep their full context, HCS's missing spontaneous-exit observation became owed t7/16, and the measured flush time settled the HCS half of P1′. | #701 |
| rr-hib-23 | 2026-10-20 | Arbiter: the dead pmem attach code stays because pmem remains a possible option, and the writeback sysctls stay guest-wide as ruled, with owed t4/11 measuring their extra writeback. [§](#rr-hib-23--the-dead-pmem-attach-and-the-guest-wide-writeback-sysctls-stay-as-ruled) | #701 |
| rr-hib-21 | 2026-10-20 | Spent. Arbiter: approved the commit closing owed t7/09, with its boot-window residual filed as owed t7/15 in the same commit. | #701 |
| rr-hib-19 | 2026-10-20 | Operator: invariants.md's harness-image Format clause gains one sentence: HCS deletes a created-never-started image best-effort, while Firecracker and AVF keep it and format it as new. [§](#rr-hib-19--n8s-format-clause-says-what-happens-to-a-never-started-image) | #701 |
| rr-hib-18 | 2026-10-20 | Arbiter: when both the graceful and the forced HCS stop fail, the helper reports the VM stopped with a WARN instead of an error that strands the hold; owed t6/04 classifies HCS's not-running results. [§](#rr-hib-18--a-failed-forced-stop-is-reported-as-stopped-with-a-warn) | #701 |
| rr-hib-16 | 2026-10-20 | Arbiter: a failed graceful HCS stop is followed by a forced terminate, the device-key check's case-insensitive repeat test is kept, and two gaps outside that check are owed t6/02 and t6/03. [§](#rr-hib-16--a-failed-graceful-hcs-stop-is-followed-by-a-forced-terminate) | #701 |
| rr-hib-13 | 2026-10-20 | Operator: HCS deletes, best-effort, a VHDX its launch created when the launch fails before the VM starts, and the helper allow-lists the device keys proxd emits, refusing any other, case variants and duplicates. [§](#rr-hib-13--hcs-deletes-a-never-started-image-it-created-and-the-helper-allow-lists-device-keys) | #701 |
| rr-t7f-5 | 2026-10-20 | Operator: a container-tier recipe on a Linux daemon without the opt-in is refused before any capability is minted, fixed in #698. [§](#rr-t7f-5--a-container-tier-recipe-is-refused-before-any-mint) | #698 |
| rr-t7f-4 | 2026-10-20 | Operator: the VM-floor defaults stay on every platform, and the Windows cost (a scratch harness and a login each launch until harness images land) is documented. [§](#rr-t7f-4--the-vm-floor-defaults-stay-on-every-platform-and-the-windows-cost-is-documented) | #698 |
| rr-t7f-1 | 2026-10-20 | Operator: the invariants' VM-floor history keeps its aside that the earlier refusal was a normative choice, not a capability limit. [§](#rr-t7f-1--the-vm-floor-history-keeps-the-normative-choice-aside) | #698 |
| rr-avf-harness-image-3 | — | Source not recovered. | #804 |

## Rulings

<!-- Sections, newest first (the fold inserts them; a new one goes in a fragment, without its Lands in line, rule 7):

### <id> — <short title>

- **Date:** YYYY-MM-DD
- **Decided by:** operator | arbiter
- **Status:** in force
- **Question:** <what was asked, self-contained>
- **Decision:** <what was decided, paraphrased>
- **Why:** <the deciding reason>
- **Lands in:** #NNN
- **Supersedes:** none | <id>
-->

### rr-owed-t13-81-2 — owed t13/81 blocks Gate BETA for outside distribution

- **Date:** 2026-11-10
- **Decided by:** operator
- **Status:** in force
- **Question:** File owed t13/81 (on Unix, an ssh to a `.mesh` host that dies without signalling its ProxyCommand leaves its `proxenos-ssh dial` running, holding the mesh stream and the target's session until the target next sends a byte or closes), and which gate does it block: none, Gate BETA for outside distribution, or Gate RELEASE?
- **Decision:** File it as a defect at severity low. It blocks Gate BETA for outside distribution (DIST-12): it is fixed before a macOS or Linux proxd bundle, the artifacts that ship `proxenos-ssh` for Unix, goes outside the PBC. It does not gate the AppImage, the DMG, LLM Root or the Windows bundle.
- **Why:** The operator picked this option and gave no reasons of their own; the builder and the arbiter had recommended no gate. The reason on record is the one the option was posed with: a beta tester whose ssh crashes would keep a hidden process holding a mesh stream, and nothing tells them.
- **Lands in:** #840
- **Supersedes:** none

### rr-fc-version-floor-1 — Firecracker's accepted floor is v1.16.2, and the invariants say so

- **Date:** 2026-11-10
- **Decided by:** operator (raise the floor now; the invariants sentence states it); arbiter (a pre-release at the floor is refused; 1.17.x stays refused)
- **Status:** in force
- **Question:** Firecracker v0.23.0 through v1.16.1 carry CVE-2026-122192 / GHSA-48ww-rqpp-2mgm, a guest access to the Firecracker process's memory, reported as an escape, fixed in v1.16.2. It needs a VM restored from a snapshot with the File memory backend and a balloon or virtio-mem device. Our VMs meet none of those conditions, so any change here is hardening. Bundles already ship v1.16.2, but the daemon's startup probe and `proxenos-doctor` accepted any `v1.16.` release, so a host-supplied v1.16.0 or v1.16.1 passed. Two things were asked. First, should the accepted floor be raised to v1.16.2 now, filed as an owed item, or left alone? Second, should the normative Firecracker paragraph in `docs/architecture/invariants.md`, which says only that the VMM is version-pinned to `v1.16.x`, state the floor?
- **Decision:** The floor is raised now in both the probe and the doctor, which run one shared check (rr-fc-version-floor-6; lockstep copies when this was ruled). The invariants sentence reads version-pinned to `v1.16.x` with floor `v1.16.2`, naming GHSA-48ww-rqpp-2mgm; nothing else in the paragraph changes. The arbiter ruled the two details while greenlighting the plan: a pre-release at the floor such as `v1.16.2-dev` is refused, while one above it (`v1.16.4-dev`) still passes, and a 1.17.x release stays refused.
- **Why:** The operator picked the options and gave no reasons of their own. On the first point the arbiter had recommended an owed item; the operator chose to fix it now. The reasons on record for the two details are the arbiter's: SemVer puts a 1.16.2 pre-release before 1.16.2, so it may lack the fix, and a new release line is its own flagged decision. The reason for the sentence is the builder's: the normative text should say what the probe now refuses.
- **Lands in:** #842
- **Supersedes:** none

### rr-licence-texts-36 — LLM Root's build refuses without its licence texts

- **Date:** 2026-11-09
- **Decided by:** operator (refuse by default); arbiter (the order: remove, generate, then build)
- **Status:** in force
- **Question:** #836's review (finding F3) found that `ios/mesh-cert-ffi/build-ios.sh` only warned when cargo-about or node was missing, so a Root build could be archived without `THIRD-PARTY-LICENSES.txt`, unlike the DMG, the AppImage and the proxd bundles, which refuse by construction (rr-licence-texts-11, -12). The script is also run by CI's ios lane and `ios/tools/simulator-tests.sh`, neither of which has cargo-about. Should it refuse now, or keep warning until the beta-branch Settings-page PR refuses an archive without the texts?
- **Decision:** It refuses now, before building anything, when cargo-about or node is missing. `PROXENOS_ALLOW_NO_LICENCES=1` opts out for a build that stays inside the PBC, as CI's ios lane and the simulator tests set, and `PROXENOS_REQUIRE_LICENCES=1` overrides that opt-out. The builder's addition, approved by the arbiter as a reversible internal for the operator's veto: every run first removes the XCFramework at the script's own output path, `target/ProxenosMeshCertFFI.xcframework`, and the texts an earlier run left, then generates the texts before building. So a run that cannot produce them (missing tools, or a failed generation) refuses with nothing in `target/` for Xcode to link. Under the opt-out the texts are still generated when the tools are present, and a failure only warns.
- **Why:** The operator picked the builder's recommendation without further reasons of their own. The reason on record is the builder's, as corrected before merge: the XCFramework Root links comes out of this script, so the refusal stops a build without the tools. It is not a guard by construction: Xcode links whatever XCFramework sits in `target/`, so one built by an opt-out run (the simulator tests, a CI-style build) can still be archived without its texts. The real guard is the archive-time check on the beta branch's Settings-page PR, and until it lands the first external TestFlight cut checks the archive for `THIRD-PARTY-LICENSES.txt` by hand (both carried by proxenos-cf).
- **Lands in:** #836
- **Supersedes:** none

### rr-process-11 — checks on what third parties publish about their packages gate only a deal breaker

- **Date:** 2026-11-09
- **Decided by:** operator
- **Status:** in force
- **Question:** After the retrospective on the third-party licence checker (#833), what process text records its lesson, and how far does that text reach?
- **Decision:** Two texts, each approved word for word, as were the corrections listed later in this Decision and one line in the review-round pre-check prompt; the approved wording is the text at 506698a9. The first is a new paragraph in `docs/plan-template.md`'s Warrant block, after the cheapest-alternative paragraph: a check on what third parties publish about their packages (a dependency's metadata, packaging, licence and notice files, and an upstream tool's report on them) answers three more lines before any design (the worst case if it is taken as published, a named comparable project, the cost to keep it), and gates only a deal breaker; anything else is taken as published, reported without blocking anyone, and fixed on report. The second is a new paragraph in `docs/build/review-process.md`, after the severity floor: a finding in that area that nothing we ship reaches is fixed if the fix is small or filed as an owed item, is not a MAJOR, and never extends a cap, unless it would be a deal breaker if it fired. Both leave a security or privacy matter at its own severity (the first adds that its fix takes priority), and leave out how our code handles untrusted input at run time. Before approval the scope was narrowed twice at the operator's direction: first from every new gate or checker to input we do not control, then to what third parties publish about their packages, so that it never masks a security or privacy matter. The first text's Why sentence was corrected before it landed: the review rounds counted on the PR, and the crates cargo-deny's licence gate covers; its self-reference was changed so the safeguard covers the whole block; and its lead sentence gained a clause so it also reaches a check the repo could later remove (rr-process-11-3). A second pick adds one pointer line to the two texts in the builder and arbiter agent instructions, which the coordinator makes after this PR merges.
- **Why:** The operator wanted the lesson of the licence work written down, limited to what we cannot control, without letting it mask security or privacy issues. The reasons on record for the wording are the arbiter's: other people's packaging and metadata vary without limit and change on their own schedule, so a check over them never converges the way a gate on our own code does.
- **Lands in:** #835
- **Supersedes:** none

### rr-owed-t13-80-2 — a deletion request before owed t13/80's fix uses its by-hand procedure

- **Date:** 2026-11-09
- **Decided by:** operator
- **Status:** in force
- **Question:** The beta entitlement hosts run builds from `release-readiness/beta-2`, which have no `root delete`: their only delete removes comp rows. Website PR #4's privacy page says beta subscription records are kept until the person asks for deletion. Add a by-hand step to the beta runbook, reword that row, or backport `root delete` to beta-2 before PR #4 merges?
- **Decision:** None of them: the row keeps its wording. Until owed t13/80 is fixed, a deletion request on any entitlement host is done by hand with the SQL procedure written once in that item's text ("Until the fix"), which also reaches a moved subscriber's older rows. On a beta host every request uses it. No runbook step, no backport, no change to PR #4 and no separate owed item for the beta hosts.
- **Why:** The operator picked the recommended option and gave no reasons of their own. The reasons on record are the arbiter's: the page's rights section lets a person ask for deletion whatever the beta row says, so a by-hand delete is needed either way and rewording the row would not reduce the work.
- **Lands in:** #834
- **Supersedes:** none

### rr-owed-t13-80-1 — owed t13/80 blocks Gate RELEASE

- **Date:** 2026-11-09
- **Decided by:** operator
- **Status:** in force
- **Question:** File owed t13/80 (`root delete` deletes only the requested root's rows, so a subscriber who moved their purchase from an earlier mesh root keeps an older row holding the Apple purchase id), at what severity, and which gate does it block: website PR #4's merge, whose privacy page promises deletion on request, or the first paid public release?
- **Decision:** File it as a defect at severity medium; the fix is not built. It blocks Gate RELEASE: it is fixed before the first paid public App Store release, whose privacy text promises deletion on request for production records. Website PR #4 is not held for it; until the fix a deletion request is done by hand (rr-owed-t13-80-2).
- **Why:** The operator picked the recommended options and gave no reasons of their own. The reasons on record are the builder's and the arbiter's: production has no paying subscribers before that release, the gap matters once a public text promises deletion for production records, and a beta request is cured by hand in minutes.
- **Lands in:** #834
- **Supersedes:** none

### rr-licence-texts-34 — the licence texts come from plain cargo-about with clarifications, and the checker goes

- **Date:** 2026-11-09
- **Decided by:** operator (items 1, 4, 5 and 6, and item 2's form); arbiter (items 2 and 3)
- **Status:** in force
- **Question:** #833's licence tooling had grown to about 2,650 lines (a checker of 986 lines, 63 table tests, an exceptions file of 65 entries, 13 checked-in texts, 13 COPYRIGHT hashes, two splice suites), and its review rounds kept finding gaps in the checker itself. The operator asked for a warrant on the approach: the simplest thing that meets what open-source projects are expected to do with licences in good faith, without a process that makes keeping dependencies current harder. Measured against a comparable project's setup of about 150 lines (cargo-about with `--fail`, an accepted list and a few clarifications), what should replace it, what is given up, and how does it land?
- **Decision:**
  1. The replace (the operator's pick, 21:39). The third-party licence texts come from cargo-about 0.9.3, run with `--fail` over each artifact's manifests under `about.toml`'s accepted list, with sha256-pinned `clarify` entries naming a crate's own licence file where cargo-about would otherwise ship a generic text. The npm side ships each bundled package's root licence files, and the generic Apache-2.0 text for a package that offers Apache-2.0 and carries none. The checker, `exceptions.json`, the checked-in texts, the COPYRIGHT handling, the table tests and the two splice suites go. A build fails only when cargo-about cannot determine a crate's licence or finds none accepted; cargo-deny separately gates every PR's Rust licences.
  2. The arbiter's addition, told to the operator, in the form the operator then picked (22:24): a bundled npm package whose `license` string names a licence that is not one of `about.toml`'s accepted ids fails the build, naming the package. Every licence the string names must be accepted, however it joins or brackets them; an exact-string list was set aside because a harmless respelling in an update would have failed a dependency PR.
  3. The arbiter's: `tools/licences/README.md` says plainly what ships and what does not, and a gap someone reports is fixed on report. What does not ship: COPYRIGHT and notice files beside the licence; SPDX's generic text, its copyright line unfilled, for the 13 crates that publish no licence file of their own; ring 0.17.14's `third_party/fiat/LICENSE` and once_cell's `LICENSE-MIT` (a clarification would drop the notices cargo-about extracts from ring's source headers, so ring has none, a difference from what the operator was shown); and the Go Authors section of curve25519-dalek 4.1.3's LICENSE (a clarification applies to every version of a crate, so it pins the part 5.0.0-rc.0's LICENSE also holds, the other difference). The procfs and gtk-rs COPYRIGHT files do not join counsel's list (owed t13/71), since they no longer ship.
  4. The operator's pick, 21:50: a clarification whose pinned file has changed is skipped by cargo-about, and that crate ships what cargo-about finds unaided. It never fails a build. CI annotates a warning and lists the crate in the job summary, and the release procedure reads that list at every tag (`docs/build/release.md`).
  5. The operator's pick, 21:41: it lands as a fresh PR from main in a few signed commits, and #833 is closed unmerged as the archive of the old tool and its review rounds. Nothing is force-pushed.
  6. The operator's pick, 22:34: `check` fails when a runtime dependency in `app/package.json` is missing from the bundled list of the full build (`VITE_PROXENOS_CRITIC=1`, the one CI checks), since a font- or CSS-only package the Vite hook misses would otherwise ship without its texts. This keeps rr-licence-texts-18's guard without its exemption list.
- **Why:** The operator asked, in substance, for the simplest thing that meets what open-source projects are expected to do in good faith, without onerous process around dependency updates, and picked the arbiter's recommendations without further reasons of their own. The reasons on record are the arbiter's warrant: the checker's only consumer was the project itself; it would have turned 2 dependency PRs red in the last 60 days by construction; the closest comparable project does this in about 150 lines; and cargo-deny already refuses unacceptable licences on every PR.
- **Lands in:** #836
- **Supersedes:** rr-licence-texts-1 (in part: the strict wrapper), rr-licence-texts-6 (in part: the generic-text and NOTICE rules), rr-licence-texts-7 (in part: its checks), rr-licence-texts-8, rr-licence-texts-14, rr-licence-texts-15, rr-licence-texts-17, rr-licence-texts-18 (in part: its exemption list, `npm_not_bundled`), rr-licence-texts-19, rr-licence-texts-22 (in part: items 1 and 2), rr-licence-texts-23, rr-licence-texts-24, rr-licence-texts-26, rr-licence-texts-29, rr-licence-texts-31, rr-licence-texts-32

### rr-licence-texts-25 — DIST-11 scopes t13/78 to a tagged release whose DMG or AppImage goes outside

- **Date:** 2026-11-09
- **Decided by:** operator
- **Status:** in force
- **Question:** Owed t13/78 (the release jobs package the same frontend build the licence texts list) was ruled Gate BETA, outside distribution, under rr-licence-texts-22. The PRD's outside-distribution list holds a line for each such item (DIST-1 for t13/59, DIST-10 for t13/72). Does t13/78 get one, and with what scope?
- **Decision:** Yes, DIST-11, scoped to tagged releases: t13/78 is fixed before the first tagged release whose DMG or AppImage goes outside the PBC, and it gates neither a hand-built beta DMG or AppImage nor an external TestFlight build of LLM Root, which the tag workflow does not build, nor the tag's proxd bundle, which carries no frontend build. The first line the operator approved said the tag workflow builds none of those, including a proxd bundle. That clause was false: `release.yml`'s `appimage-linux` job packages and publishes a proxd bundle. It was the arbiter's error, found by the builder's check against the workflow before commit. The operator approved the corrected line the same day; the PRD carries it word for word, and t13/78's Blocking line follows its scope.
- **Why:** The operator chose the recommended option both times without adding reasons. The reasons on record are the arbiter's: the mismatch t13/78 closes can only arise where the tag workflow builds a frontend, so the gate follows those artifacts; the arbiter also used this line to correct its earlier, overstated reason for the gate (rr-licence-texts-22).
- **Lands in:** #836 (decided on #833)
- **Supersedes:** rr-licence-texts-22 (in part: item 3's scope)

### rr-licence-texts-22 — every AND conjunct needs a text, and no shipped text keeps a template placeholder

- **Date:** 2026-11-09
- **Decided by:** arbiter (items 1 and 2); operator (item 3)
- **Status:** partly superseded by rr-licence-texts-25; rr-licence-texts-34
- **Question:** #833's review (`/review high opus`) found that on the npm side an id kept from an AND conjunct that matches no file, and is not Apache-2.0, drops out with no finding, so "MIT AND Zlib" with only a MIT file passes check and generate without the Zlib text. The builder rated it MAJOR, since it is the property rr-licence-texts-14 set out to secure, though no bundled package has such an expression today. The review also found that brotli-decompressor's entry ships its BSD-3-Clause file but leaves cargo-about's generic MIT text, with its template copyright line, in the artifacts. And it proposed that the signing jobs ship the same frontend build the licence texts list, which the builder filed as owed t13/78 with a proposed gate. The operator was away.
- **Decision:** Provisional until the delta round and the operator's confirmation on return; these are not the operator's words.
  1. The check raises `no-text` for every AND conjunct, on any expression shape, that gets no text: none of its OR group's ids ships, and no reviewed file replaces one. New table rows pin it, proved by a cited splice run. The fix rides the round's single fix commit, and a MAJOR in the delta holds for the operator.
  2. brotli-decompressor's reviewed BSD-3-Clause file replaces the generic MIT text, within rr-licence-texts-8's maintainers' rule; the arbiter checked both locked versions. The arbiter's addition: the check refuses any shipped text that still holds a template placeholder, in a form the builder chooses, pinned by a table row.
  3. t13/78's gate is not the arbiter's to rule, because a gate is the operator's call. The operator ruled it later the same day, remotely, while still away: Gate BETA, outside distribution, fixed before the first tagged release that ships an artifact outside the PBC; severity low.
- **Why:** Items 1 and 2: the operator was away, and the decision and its reasons are the arbiter's: a silent pass is fixed before the round closes, as under rr-licence-texts-18, and an entry that ships a file the package carries is a maintainer's call under -8. The arbiter listed them for the operator's veto on return. Item 3: the operator chose the recommended option without adding reasons. The gate was the coordinator's proposal, which the arbiter recommended; the arbiter's one-line reason overstated the risk, and it corrected that to the operator under rr-licence-texts-25, which scopes the gate to a tagged release whose DMG or AppImage goes outside.
- **Lands in:** #836 (decided on #833)
- **Supersedes:** none

### rr-licence-texts-18 — a runtime npm dependency the build does not bundle must be named, or the check fails

- **Date:** 2026-11-09
- **Decided by:** operator
- **Status:** partly superseded by rr-licence-texts-34
- **Question:** The builder's local review round left four gaps it meant to state in the PR as residuals. One was a silent pass: the Vite build hook does not list a package that adds only CSS or font assets, so that package's licence text would not ship and the check would still pass (no such package today). The other three fail loudly or closed: the feature guard also sees build and dev edges (a false positive); release.yml compares the npm lists only after notarization; and `ci-app-exec.sh` cannot see a licence file outside the mounted workspace. Should the silent one be fixed before the push, with the other three stated as residuals?
- **Decision:** Yes. Before the push, the check refuses a runtime dependency in `app/package.json` that the build's bundled-package list does not hold, unless the exceptions file's `npm_not_bundled` list names it with a reason. So a CSS- or font-only package fails loudly. The other three go in the PR body as stated residuals, each with what makes it loud or fail closed. The arbiter's reading: the refusal's exact form is the builder's design, provisional until the PR's review round, and a table row or a splice proves the loud failure. The builder's addition, also provisional for that round: a name under `npm_not_bundled` that `app/package.json` no longer depends on fails as a stale exception.
- **Why:** The operator chose the recommended option without adding reasons. The reasons on record are the arbiter's: a refusal keyed to `app/package.json` does not depend on how the bundler reports assets, and the other three findings fail loudly or closed on the builder's descriptions. The arbiter had first told the builder, on its own reading, that all four could be stated residuals, and withdrew that before any push.
- **Lands in:** #836 (decided on #833)
- **Supersedes:** none

### rr-licence-texts-16 — the producer half is tested before it is needed

- **Date:** 2026-11-09
- **Decided by:** operator
- **Status:** in force
- **Question:** On a pull request, CI runs only the new `licence-texts` job. The steps that consume its output are also new in this PR, and they run elsewhere: in ci.yml's proxd-artifact jobs, on a dispatch from main, and in release.yml's signed DMG and AppImage jobs, on a version tag only. A mistake there would first show after merge. The options: dispatch `branch-bundles.yml` on the PR branch once CI is green, since it carries copies of the bundle producer jobs; dispatch ci.yml's producers from main after merge; or state that the first rc tag's run tests release.yml's path. The builder recommended the first and the third together. The arbiter added a local build of the DMG and the AppImage with licence texts required.
- **Decision:** The builder dispatches `branch-bundles.yml` once on the PR branch at its green head and cites the run. It also runs the DMG and AppImage scripts once locally (unsigned) with licence texts required, and cites the results. The PR body and the release checklist say that the first rc tag's run tests release.yml's wiring. A further condition, from a standing direction (2026-10-14) that the arbiter applied, not from this pick: the dispatch waits until the PR's review is CLEAR (the round and its delta complete, no code change pending) and the head is green. Under the same direction the arbiter also decided, as its own call, that the two local builds already run are kept. They are re-run only if the review changes something on their path.
- **Why:** The operator chose the recommended option without adding reasons. The reasons on record are the builder's and the arbiter's. The dispatch and the rc line together cover both halves. The DMG and the AppImage are the artifacts outside users get, so running them locally leaves only release.yml's job wiring to the rc tag, and that wiring fails closed when licence texts are required. The arbiter's reason for the wait: a bundle built before the review's fixes is stale.
- **Lands in:** #836 (decided on #833)
- **Supersedes:** none

### rr-licence-texts-13 — the licence-texts CI job runs on every pull request for now

- **Date:** 2026-11-09
- **Decided by:** operator
- **Status:** in force
- **Question:** Posed in the builder's own tab, not through the arbiter. CI's new required `licence-texts` job runs on every pull request, queue entry and push to main, at an estimated six to eight hosted minutes a run (not measured). Keep it on every pull request, or run it only when the Cargo or bun locks, `app/`, `about.toml` or `tools/licences` change?
- **Decision:** It runs on every pull request, queue entry and push to main for now; nothing changes in the PR. The operator also asked whether it could run on a self-hosted runner. The builder answered that its pull-request runs could, through the linux lane's pull-request-only runner variable. Queue and main runs would stay hosted, because main's run feeds the bundle producers. None of this is applied unless the operator asks.
- **Why:** The operator kept the builder's lean without giving reasons. The builder had leaned to keeping the job on every pull request and gave the month's Actions use; no other reason is on record. The answer on the self-hosted runner is the builder's.
- **Lands in:** #836 (decided on #833)
- **Supersedes:** none

### rr-licence-texts-12 — a proxd bundle refuses to package without its licence texts unless opted out

- **Date:** 2026-11-09
- **Decided by:** operator
- **Status:** in force
- **Question:** A hand-packaged proxd bundle had the same gap as rr-licence-texts-11's apps. `scripts/package-proxd-bundle.sh` generates the licence texts only when cargo-about and node are present. Otherwise it warns and ships, unless `PROXENOS_REQUIRE_LICENCES=1` is set. A bundle carries no marker of where it goes. Refuse unless opted out, or keep the warning and add a checklist line?
- **Decision:** Without licence texts the script refuses, unless `PROXENOS_ALLOW_NO_LICENCES=1` marks the bundle for one of the house's own seats. No CI job sets it.
- **Why:** The operator chose the recommended option without adding reasons. The reasons on record are the builder's: no CI lane needs the opt-out, since all three producers already pass the texts, and the rule matches the AppImage script's. The question rested on the builder's description of the script; the arbiter said it had not read the script.
- **Lands in:** #836 (decided on #833)
- **Supersedes:** none

### rr-licence-texts-11 — a notarized DMG and every AppImage refuse to build without their licence texts

- **Date:** 2026-11-09
- **Decided by:** operator
- **Status:** in force
- **Question:** Beta DMGs and AppImages are built by hand with the local scripts. As built, those scripts added the licence file only when cargo-about and node were on the PATH; otherwise they warned and finished. Only `PROXENOS_REQUIRE_LICENCES=1`, which CI and release jobs set, made a missing file a refusal, and cargo-about was not on the operator's PATH. Refuse by construction, add a release-checklist step, or both?
- **Decision:** The DMG script refuses to build a notarized DMG without the licence texts. The AppImage script refuses by default, and only CI's two internal AppImage builds opt out, with `PROXENOS_ALLOW_NO_LICENCES=1`. `docs/build/release.md` gives the pinned cargo-about 0.9.3 install.
- **Why:** The operator chose the recommended option without adding reasons. The reasons on record are the builder's: a notarized DMG is the one that reaches testers, and a checklist step relies on someone remembering it. The question rested on the builder's description of the scripts.
- **Lands in:** #836 (decided on #833)
- **Supersedes:** none

### rr-licence-texts-9 — each artifact's licence file names where its MPL-2.0 packages' source is

- **Date:** 2026-11-09
- **Decided by:** operator
- **Status:** in force
- **Question:** Seven MPL-2.0 crates ship in the artifacts: attohttpc, pathrs (with its MPL-2.0 alternative chosen), selectors, cssparser, cssparser-macros, dtoa-short and option-ext. All are unmodified crates.io releases, and no owed item named where their source is. The options: the generated licence file names each crate's source location now; their source joins t13/72's later archive; a new owed item; or leave it to counsel under t13/71.
- **Decision:** The first two together. Each artifact's licence file names, for each MPL-2.0 package it carries, its crates.io page at the exact version, derived by the tool; the line states the location only. Later, t13/72's session adds those packages' source to the archive beside each bundle. The arbiter's reading: t13/72 names the MPL-2.0 packages as derived from the graphs, not a fixed list of seven.
- **Why:** The operator chose the recommended option without adding reasons. The reasons on record are the builder's: about ten lines of tool code derive the lines automatically, and the archive is left to t13/72's session.
- **Lands in:** #836 (decided on #833)
- **Supersedes:** none

### rr-licence-texts-7 — the app's npm licence texts come from what the Vite build bundles

- **Date:** 2026-11-09
- **Decided by:** operator
- **Status:** partly superseded by rr-licence-texts-34
- **Question:** How are the app's npm licence texts collected? A probe build of `app/` showed the bundle carrying exactly eight npm packages. Svelte was among them: a devDependency that a `node_modules` scan would miss. Two listed dependencies were not in the bundle. The options: an inline Vite build hook that lists the bundled packages, checked by the same wrapper and rules as the Rust crates; an off-the-shelf collector (a new dependency, its Rolldown support unverified, with no consistency check); or a `node_modules` scan.
- **Decision:** An inline hook of about 25 lines in `app/vite.config.ts` lists what the bundle contains, and the same wrapper applies the Rust side's rules to it. No new dependency. The builder later found that the two unlisted dependencies do ship in CI's dev build, where `VITE_PROXENOS_CRITIC` is set; the check runs under both builds.
- **Why:** The operator chose the recommended option without adding reasons. The reasons on record are the builder's: only the build knows what it bundles, so a scan both misses a shipped package and lists unshipped ones; and an outside collector adds a dependency without the wrapper's checks.
- **Lands in:** #836 (decided on #833)
- **Supersedes:** none

### rr-licence-texts-6 — cargo-about's generic Apache-2.0 text is accepted, and a NOTICE file must be carried

- **Date:** 2026-11-09
- **Decided by:** operator
- **Status:** partly superseded by rr-licence-texts-34
- **Question:** The first real cargo-about runs showed that the wrapper's first rule, as ruled under rr-licence-texts-1, would fail about 76 crates on cargo-about's own match misses. About 70 of them ship a standard LICENSE-APACHE that cargo-about fails to match at any threshold; a few ship MIT or BSD files it misses. The options:
  - accept the canonical Apache-2.0 text, with a new rule for NOTICE files;
  - keep the rule, with about 76 pinned exceptions renewed at each bump;
  - go back to an in-repo script;
  - put MIT first in cargo-about's order, which moves the misses onto dual-licensed crates that ship no file.
- **Decision:** cargo-about stays, with Apache-2.0 first in its order. The generic-text rule holds for every licence except Apache-2.0, whose canonical text is accepted when the crate ships no licence file or an Apache-named one. iroh and iroh-relay still fail under the filename rule. A crate that ships a NOTICE file fails until its NOTICE is carried (none today). The remaining MIT and BSD misses, and the MIT and BSD crates with no file, get checked-in exceptions.
- **Why:** The operator chose the recommended option without adding reasons. The reasons on record are the builder's. The Apache-2.0 text names no copyright holder, so the canonical text is complete; a canonical MIT or BSD text would lack the copyright line. MIT first would give about 19 dual-licensed crates with no file a canonical MIT text with no copyright line. The arbiter noted that this weakens the reason it had given the operator for cargo-about: that the maintained tool does the text matching.
- **Lands in:** #836 (decided on #833)
- **Supersedes:** rr-licence-texts-1 (in part: canonical text standing in for a crate's own licence file no longer fails when the licence is Apache-2.0 and the file is Apache-named)

### rr-licence-texts-5 — t13/72 gates the bundles, the AppImage and the DMG, cleared by texts and published source

- **Date:** 2026-11-09
- **Decided by:** operator
- **Status:** in force
- **Question:** rr-licence-texts-4's new owed item, t13/72, needed a line in the PRD's list of what must be done before outside distribution. As drafted, it gated every outside distribution, an external TestFlight build of LLM Root included, though that app carries no guest image. The question was re-posed with a scoped line: which artifacts does it gate, and how is it cleared?
- **Decision:** t13/72 gates only the proxd bundles, the AppImage and the DMG, not an external TestFlight build of LLM Root. It must be cleared before any of them goes outside the PBC: the guest images and the AppImage's bundled host libraries ship their licence texts, and each bundle's source for them is published beside it. Counsel reviews the result under t13/71. DIST-10 says so. The later session:
  - measures first: the AppImage's bundled libraries, whether the build can fetch the exact source versions, and the archive size;
  - records a manifest per artifact;
  - carries full source beside each outside bundle, reusing it when the manifest is identical.

  Pinning package versions is not part of that session. The arbiter's addition, not objected to by the operator: the manifest also lists the Node and Bun binaries copied into the guests, with their image digest and version, and the plan measures what they bundle and where that source comes from. Under this id, the first pick had the source offered in writing; the operator replaced that with source published beside each bundle, and DIST-10's text changed with it.
- **Why:** The operator chose the scoped line as recommended. Replacing the written offer was the operator's own call. The session direction followed the operator's concern about the storage cost of a source archive per release, and a weighing of cost, regret and reversibility that they asked for. They picked the recommended route without adding reasons. The reasons on record are the arbiter's: the route is reversible.
- **Lands in:** #836 (decided on #833)
- **Supersedes:** rr-licence-texts-4 (in part: the gate's scope, now only the proxd bundles, the AppImage and the DMG; and its route, now an engineering fix that counsel reviews rather than counsel's position first)

### rr-licence-texts-4 — the guest images and the AppImage's host libraries become their own owed item

- **Date:** 2026-11-09
- **Decided by:** operator
- **Status:** partly superseded by rr-licence-texts-5
- **Question:** The builder found a gap outside t13/59's scope: the guest images in the Linux proxd bundles, the AppImage and the DMG hold a GPL-2.0 kernel and a Debian rootfs with node and bun. The arbiter found it wider: the macOS guest installs Debian's kernel, the native base image deletes the Debian copyright files, and the AppImage bundles the build host's webkit2gtk and GTK libraries. The options: a new owed item gating outside distribution, with only a pointer here; widen this PR; or accept it for the beta and decide at release.
- **Decision:** The guest images (both kernels, the Debian rootfs and its deleted copyright files) and the AppImage's bundled host libraries become their own owed item, t13/72 (numbered by the coordinator), gating outside distribution. The position goes to counsel as facts plus options. t13/59's change makes no claim about these components.
- **Why:** The operator accepted the arbiter's recommendations, as posed, without adding reasons on this point. The reasons on record are the builder's and the arbiter's: designing the source route is outside t13/59's scope, and public text about it stays neutral, with the position left to counsel.
- **Lands in:** #836 (decided on #833)
- **Supersedes:** none

### rr-licence-texts-3 — LLM Root's licence texts go on a Settings page, wired on the beta branch

- **Date:** 2026-11-09
- **Decided by:** operator
- **Status:** in force
- **Question:** Where does LLM Root show its third-party licence texts: in an in-app Acknowledgments screen with a UI test (the builder's recommendation), or on a Settings.bundle page? Root has no third-party Swift dependencies; `ios/mesh-cert-ffi/build-ios.sh` generates its text over the FFI shim's lock.
- **Decision:** A Settings.bundle page, not an in-app screen. This PR's `build-ios.sh` generates the text. The page is wired in its own PR on the beta branch, where the app as built lives.
- **Why:** The operator accepted the arbiter's recommendations, as posed, without adding reasons on this point. The reason on record is the arbiter's: Root has no Settings or About screen to hang an in-app page on.
- **Lands in:** #836 (decided on #833); the page lands with the beta-branch PR
- **Supersedes:** none

### rr-licence-texts-2 — DIST-1 names each outside-distributed artifact, and no Appendix B line is added

- **Date:** 2026-11-09
- **Decided by:** operator
- **Status:** in force
- **Question:** How does the PRD record t13/59? The question had two parts: whether to add a line to Appendix B's Gate BETA list, and how DIST-1's text should name each outside-distributed artifact. The operator had directed earlier that DIST-1 widen to the macOS DMG and LLM Root, with the wording theirs to approve.
- **Decision:** No Appendix B line. DIST-1 says t13/59 is Fixed when every outside-distributed artifact (the proxd bundles, the Linux AppImage, the macOS DMG and LLM Root) ships the licence texts of its Rust crates and npm packages, and `NOTICE` (rr-licence-1).
- **Why:** The operator accepted the arbiter's recommendations without adding reasons on this point. DIST-1's wording is the arbiter's draft, which the operator approved. The reasons on record are the arbiter's. None of the other new outside-distribution items sits in Appendix B's Gate BETA line, so t13/59 would stand alone there, and the internal gate could read as waiting on it. The builder's draft named an acknowledgments screen, which would have decided rr-licence-texts-3 in advance. It also claimed the third-party texts, while rr-licence-texts-4's components carry none.
- **Lands in:** #836 (decided on #833)
- **Supersedes:** none

### rr-t1-07-1 — owed t1/07's fixes: the pre-R4b measurements apart, and §3.6 refuses aloud

- **Date:** 2026-11-09
- **Decided by:** operator
- **Status:** in force
- **Question:** Owed t1/07 holds ten minors from #820's last review rounds in the re-root runbook, the PRD's W3 paragraph, the loopback rehearsal and its T1-03 record, gated before W3. After the arbiter's check found seven defects in the builder's first mock-ups, the builder redrafted them. Is the four-commit plan approved; are the redrafted texts approved, several of them in passages approved on 2026-11-06; does the T1-03 record keep its claim that the run was inside the coordinator's lock window; and does a hand harness with saved outputs prove the rehearsal-rig fixes, since no test suite covers the re-root tools?
- **Decision:** Operator, on every point as the arbiter recommended:
  1. The plan goes ahead, with a low-effort review on the PR.
  2. The PRD's W3 paragraph and runbook §8 step 3 state the pre-R4b measurements apart, in R4's rehearsal and with no run count: with the service unreachable, a seat restarted on the new root with the old voucher was admitted in the old root's slot (8a); with the new root comp'd and the service reachable, it was admitted in the new root's slot because the boot refresh minted the new voucher first, an outcome of a race, not a rule (8b); in R4b's repro, a new-root voucher installed directly did not move an admitted seat within 20 s. Whether a slower refresh leaves a seat in the old slot is stated as not measured; after the pre-push check found the two passages scoped differently, the operator had the PRD say "not re-measured on this branch", as the runbook does.
  3. §3.6 renames an earlier paths record first, reads into a separate file, gives the record its name only after a two-line count, and otherwise prints a refusal and fails; §10's EXPECT names a cause for each empty value; §10's checked note gives the E2 stand-in rounds their own dated sentence, with the zsh control result and the dev-software verify substitution; §15 step 8 names 8b's cache check. The §10 checked note and §15 step 8 were approved on 2026-11-06 (rr-w3-ceremony-fixes-11 and -1); this entry edits those passages without replacing what those entries decide.
  4. The T1-03 record keeps its lock-window claim, citing the coordinator's session ledger, which is outside the repository.
  5. The saved-output hand harness is this PR's proof for the rig fixes, with no owed item for a test suite.
- **Why:** Not stated by the operator. The arbiter's recommendation rested on: these are texts the operator reads and runs at the W3 ceremony, so the wording returns for approval; the redrafted §3.6 chain was measured under bash and zsh with stand-ins: every malformed or failed read is refused and leaves no record under the record's name, where the earlier text printed nothing and could leave a stale, empty or wrong-length record; and the harness runs the rig's own lines and turns red with each old line restored.
- **Lands in:** #830 (reaches main with #759)
- **Supersedes:** rr-w3-ceremony-fixes-8 (in part: the pre-R4b sticky-slot sentence, e2)

### rr-licence-texts-1 — cargo-about under a strict wrapper produces the third-party licence texts

- **Date:** 2026-11-09
- **Decided by:** operator
- **Status:** partly superseded by rr-licence-texts-6; rr-licence-texts-34
- **Question:** Owed t13/59's plan ships one generated third-party licence file plus `NOTICE` in the proxd bundles, the AppImage, the DMG and LLM Root, with a CI check. Which tool produces the texts? The candidates were:
  - cargo-about, which emits canonical text, with no signal, where iroh declares MIT or Apache-2.0 but ships only a BSD-3 file;
  - cargo-bundle-licenses, which writes a not-found marker and matches by filename;
  - the builder's recommended in-repo script, which classifies content.

  Measured while the question was open: cargo-about names each text's source, so a wrapper can catch its canonical fallback. A filename rule over the shipped graphs flagged exactly iroh and iroh-relay, and `NOTICE` named only iroh's part. crossbeam-channel's third-party file would still be dropped with no signal unless a third rule caught it.
- **Decision:** cargo-about, pinned by version and installed in a separate producer job, never the signing job. An in-repo wrapper fails the build in three cases:
  - canonical text standing in for a crate that ships a licence file;
  - a file named for a licence outside the crate's metadata expression;
  - a licence file left unshipped that is not the unchosen half of a dual licence.

  Extra text inside a generically named file the tool ships is an accepted residual. iroh-relay's attribution joins iroh's in `NOTICE` in the same PR, as a fix of #816. With the plan greenlit, the Windows bundle carries the file too (not a gate item), and the work splits: the Rust and npm half lands on main, and LLM Root's surface lands in its own PR on the beta branch.
- **Why:** The operator gave a reason of their own: cargo-about is the usual tool for this job. Before picking, they asked what its drawback costs and whether it would confuse crates dual-licensed under MIT and Apache-2.0. The arbiter answered, then corrected that answer to the operator before the pick: two iroh crates and crossbeam-channel's file were exposed, not one crate. The operator then chose the recommended cargo-about-plus-wrapper option; the reasons on record for the wrapper's rules are the builder's measurements above. The split and the Windows file were the arbiter's recommendations, accepted without reasons. The coordinator had recommended the split because LLM Root as built lives on the beta branch.
- **Lands in:** #836 (decided on #833)
- **Supersedes:** none

### rr-rust-privacy-18 — owed t13/76 blocks Gate RELEASE

- **Date:** 2026-11-09
- **Decided by:** operator
- **Status:** in force
- **Question:** Which gate does owed t13/76 block (a renewal-status notice that overtakes a lapsed subscriber's purchase notice leaves the row inactive): outside distribution, the first paid public release, or none?
- **Decision:** Gate RELEASE: it is fixed before the first paid public App Store release. It is not a line before outside distribution.
- **Why:** The operator picked the recommended option and gave no reasons of their own. The reasons on record are the builder's: no paying customer exists before the release, and a beta tester who hits it taps Restore.
- **Lands in:** #832
- **Supersedes:** none

### rr-rust-privacy-16 — a renewal-status notification folds the later period it names

- **Date:** 2026-11-09
- **Decided by:** operator
- **Status:** in force
- **Question:** The local pre-check found that rr-rust-privacy-14's hold compares Apple's stamp with the row's stored period end, and the stored period can lag: a renewal-status notification was folded as a touch, storing its stamp without the later period it carried. A renewed, paid subscription whose renewal notice was not folded yet could then be deleted. Change the fold, weaken the stated promise, or leave such an event unstamped?
- **Decision:** Change the fold: a fresher renewal-status notification carrying a later period is folded as a renewal, on an active row only. The fold change was one commit before the first push; the active-row limit came from this PR's review and was approved under rr-rust-privacy-17. An inactive row is only touched, as before: this type never revives a row Apple ended. The README's wording of the hold was approved with it: the promise is stated for a subscription the service knows to be running, and two cases it cannot protect are named (a resume no Apple event has reported, and a row judged by a stale stored period).
- **Why:** The operator approved the commit without adding reasons. The reasons on record are the builder's: it removes the cause (a stamp stored without its period), and a lost renewal notice then heals at the next renewal-status change too, not only at the next renewal or when the phone presents the purchase.
- **Lands in:** #832
- **Supersedes:** rr-rust-privacy-14 (in part: the fold is changed)

### rr-rust-privacy-14 — the sweep holds a row only when Apple signed nothing after its period end

- **Date:** 2026-11-09
- **Decided by:** operator
- **Status:** partly superseded by rr-rust-privacy-16
- **Question:** rr-rust-privacy-9's hold read the active mark alone. The subscribe route marks an ended row active again when the same root presents a strictly newer, unrevoked copy of the same purchase, so such a row would be held indefinitely, and a root's holder could cause it on purpose. Keep the hold as ruled, narrow it, or change the bind path?
- **Decision:** Narrow the hold: marked active AND the newest Apple-signed artifact dated before the period end. A row with no stamp stays held. The bind path and the fold are not changed. Accepted residual: under a host clock 180 or more days fast, a row in Apple's billing retry can be deleted once the service has stored anything Apple signed about it at or after its period end (the phone presenting again, or a renewal-status change, for example), and returns by Restore.
- **Why:** The operator picked the recommended option and gave no reasons of their own. The reasons on record are the builder's argument, its code claims confirmed by the arbiter's fact check: Apple does not sign in the future, so a period that has not really ended has only in-period stamps and its row is held under any host clock; an artifact dated at or after the period end shows, by Apple's clock, that the period ended unrenewed.
- **Lands in:** #832
- **Supersedes:** rr-rust-privacy-9 (in part: which rows are held)

### rr-rust-privacy-13 — production gets a backup and a restore drill before the first paid release

- **Date:** 2026-11-09
- **Decided by:** operator
- **Status:** in force
- **Question:** With no backup on either ring, how is a lost or wrongly deleted production row recovered once subscriptions are paid?
- **Decision:** Before the first paid public release, production's entitlement database gets a short-retention encrypted backup, kept at most a stated number of days, and a restore drill that proves a backup restores (owed t13/73). The beta ring stays without a backup. The app presenting its purchase by itself at launch was considered and dropped.
- **Why:** The operator gave no reasons of their own. The facts and reasons on record are the coordinator's, offered with the options: the phone presents a purchase again only on Restore or at a renewal seen with its subscription screen open, and the service cannot rebuild a row without the transaction id the lost database held. The launch-time presentation was dropped because a bind needs the root's signature: a Face ID prompt and a service contact at every launch.
- **Lands in:** #832
- **Supersedes:** rr-rust-privacy-6 (in part: production before the first paid release)

### rr-rust-privacy-11 — a discriminate-ee suite for proofs in the ee workspace

- **Date:** 2026-11-09
- **Decided by:** arbiter
- **Status:** in force
- **Question:** No panoptest suite reached the `ee/` workspace, so owed t13/67's splices could not be proved in the required form. Add a suite, or close on hand-run reds?
- **Decision:** Add `discriminate-ee`, the twin of `discriminate-spike`, and one line for it in the testing skill; prove the suite on first use (a control, a splice, an empty selection). Provisional until this PR's review round.
- **Why:** A discrimination proof must be a cited panoptest run, and the per-workspace twin already had a precedent.
- **Lands in:** #832
- **Supersedes:** none

### rr-rust-privacy-9 — the retention sweep never deletes a row still marked active

- **Date:** 2026-11-09
- **Decided by:** operator
- **Status:** partly superseded by rr-rust-privacy-14
- **Question:** The retention sweep judges rows by the host clock and deletes with `secure_delete`. A clock 180 days or more ahead would make every dated row look long-ended, with no backup to restore from and no way for a subscriber's row to return but the subscriber's own Restore. Should the sweep guard against that, and how?
- **Decision:** The sweep never deletes an `app_store` row still marked active. A row past its deadline in that state is counted in the sweep's log line at WARN, and the operator removes it with `root delete`. Dated comp grants get no such guard. No owed item for having the sweep ask Apple about such a row.
- **Why:** A row turns inactive only on an Apple-signed expiry or refund or on a rebind, so no clock error can delete a row that nothing ended. The cost is one stated exception to rr-rust-privacy-4's ceiling: a row whose expiry notice never arrived stays until the operator deletes it.
- **Lands in:** #832
- **Supersedes:** rr-rust-privacy-4 (in part: the ceiling holds for every row except an `app_store` row still marked active)

### rr-rust-privacy-8 — the outside-distribution list counts an item done only when it is deployed

- **Date:** 2026-11-09
- **Decided by:** operator
- **Status:** in force
- **Question:** Merging a fix does not make a published statement true on a host still running an older build. Where does the deploy condition live in the outside-distribution list?
- **Decision:** One sentence at the head of the list: an item counts as done only when every artifact or host an outside user reaches runs a build that holds it. No deploy clause on each line; DIST-4 and DIST-5 take factual corrections only.
- **Why:** The operator gave no reasons of their own. The reason on record is the arbiter's, offered with the option: the same gap applies to every line of the list, so one sentence covers them all.
- **Lands in:** #832
- **Supersedes:** none

### rr-rust-privacy-6 — no backup of the entitlement database on either ring

- **Date:** 2026-11-09
- **Decided by:** operator
- **Status:** partly superseded by rr-rust-privacy-13
- **Question:** What backup does the entitlement database get, and how often is it replaced?
- **Decision:** None, on either ring, and the host provider's backups and snapshots stay off. The README says so and says how a lost host is recovered. This replaces an earlier decision, never recorded here, to keep one rolling copy.
- **Why:** The operator's own consideration was that paid subscriptions can be rebuilt without a backup if needed. The builder and the arbiter added that a backup would keep rows the service has already deleted.
- **Lands in:** #832
- **Supersedes:** none

### rr-rust-privacy-5 — root delete refuses a live row without a second flag

- **Date:** 2026-11-09
- **Decided by:** operator
- **Status:** in force
- **Question:** Should the operator's delete-by-root command delete a row that still entitles once the confirming flag is given, with a warning, or refuse it without a second flag?
- **Decision:** Refuse without a second flag. Run without it, the command says why it refused and which flag is required.
- **Why:** not recorded.
- **Lands in:** #832
- **Supersedes:** none

### rr-rust-privacy-4 — a row is deleted 180 days after its period end

- **Date:** 2026-11-09
- **Decided by:** operator
- **Status:** partly superseded by rr-rust-privacy-9
- **Question:** The retention rule was first stated as 180 days after the later of the period end and the day the row went inactive. The store has no column for that day; its last-write stamp moves on later Apple events about an ended subscription. Which clock does the rule read?
- **Decision:** The period end alone: a row is deleted 180 days after its period end, for every row that has one. No migration. A row that expired after Apple's billing retry is deleted up to about 60 days sooner than under the earlier rule.
- **Why:** It is the one option without a migration where the published 180 days is a ceiling.
- **Lands in:** #832
- **Supersedes:** none

### rr-rust-privacy-3 — the mesh endpoint resolves names through the system nameservers only

- **Date:** 2026-11-09
- **Decided by:** operator
- **Status:** in force
- **Question:** Owed t13/66 turns off iroh's public DNS resolver fallback in the mesh endpoint. Should that rule also be normative text (a headline in the mesh rules and a bullet in the invariants), or code and its pinning test only?
- **Decision:** Normative text, with the proposed sentence taken as worded: the endpoint resolves names through the system's nameservers only, the public resolver fallback is off, and a system resolver failure is a resolution failure. Any other word added to either file goes back to the operator.
- **Why:** The reason given with the option: an iroh version move could turn the default back on. The pin would catch that, and the text says why the fallback must stay off.
- **Lands in:** #832
- **Supersedes:** none

### rr-android-s0-5 — the Android sessions build on main, and one session's test files cross from the beta branch once

- **Date:** 2026-11-09
- **Decided by:** operator
- **Status:** in force
- **Question:** The Android session plan put one session (the render fixture grown and the Swift-emitted ceremony vectors, which edits the iOS app's approval-screen code) on `release-readiness/beta-2`, where the iOS app as built lives, and the sessions after it on main, which need that session's vector files. The plan said the coordinator would carry them across with the integration branch's syncs, but syncs go from main to that branch only, and the branch's own merge into main has no date. Should the Android sessions build on the integration branch instead of main?
- **Decision:** No. The Android sessions build on main. The session that edits the iOS app runs on `release-readiness/beta-2` and ends with one small PR into main that carries only its fixture and vector files and the Rust tests that read them; its Swift edit reaches main with the branch. The shim's move lands on main, and the one script that exists only on the integration branch and names the shim's path is corrected there with the next sync or right after it. The earlier ruling that the shared crate's first session builds on main at once is unchanged.
- **Why:** The operator chose the recommended option without adding reasons. The reasons on record are the builder's: one file set crosses once, and main, where the gate and the queue run, holds the Android code as it is written; building everything on the integration branch would put a new crate, the shim's move and an Android project on the branch the iOS release is cut from, and keep them off main until a merge with no date.
- **Lands in:** #831
- **Supersedes:** none

### rr-android-s0-2 — a root made on a sideloaded Android build is throwaway

- **Date:** 2026-11-09
- **Decided by:** operator
- **Status:** in force
- **Question:** Android replaces an installed app only with a build signed by the same app signing key; otherwise the old app is uninstalled first, which the plan treats as destroying the root key, pending a device test. Debug, sideloaded and Google Play builds often differ in that key, so a root made on a sideloaded build may not carry over to the Play build. The plan and kickoffs did not cover this. Does it change the plan?
- **Decision:** No. A root made on a sideloaded build is the user's own risk and may be lost in a move to the Play build. The builder places the app signing key question, including whether Google Play holds it, in the Play release session, before any root meant to be kept; that decision is still the operator's to make.
- **Why:** The operator's reason: sideloading is something a person does on their own. The placement of the signing-key decision is the builder's, accepted by the arbiter.
- **Lands in:** #831
- **Supersedes:** none

### rr-android-s0-1 — the Android root app: a shared Rust ceremony crate, a time-window key for now, no network in the first build

- **Date:** 2026-11-09
- **Decided by:** operator
- **Status:** in force
- **Question:** The Android root app's design plan (`docs/prds/android/README.md`) put four questions. (1) The iOS app as built holds its ceremony logic in Swift (the request decoder, the epoch and replay rules, the diffs, the baseline guard), not in the Rust core, so Android needs that logic again: a Kotlin port, or a shared Rust crate? (2) One approval makes many signatures: a per-use key with one system prompt per signature, or a key that stays usable for a few seconds after one prompt? (3) Does the first build carry the relay subscription, and so a network permission? (4) What does the app say when the key is created, in its standing text, and when the key cannot be created or has been destroyed?
- **Decision:**
  1. A shared Rust crate in the main workspace, covered by the gate, holds the ceremony logic; Android uses it from its first build, and the iOS app is not moved onto it by this plan. The crate's first session may build at once, and its PR merges after the release-readiness W3 ceremony.
  2. The first build's key is a time-window key: one prompt opens a window of a few seconds in which the batch signs, and a lapse mid-batch prompts again. The window's length is derived from signing times measured on the test device. The question returns to the operator once two device tests have results: whether a plain screen unlock opens the window, and whether the hardware enforces it. Nothing is frozen before the public release.
  3. The first build is the ceremony tool only, with no subscription and no network permission. The subscription is a later session.
  4. The five drafted texts (the creation dialog, the standing text, the no-StrongBox refusal, the no-screen-lock refusal, the destroyed-key state) are approved as drafted; the PRD carries them, and any change returns to the operator. The claim that uninstalling the app or clearing its storage destroys the key is tested on a device before the text ships.
  5. With those answers the plan's session order is greenlit.
- **Why:** The operator chose the recommended option on each question without adding reasons. The reasons on record are the builder's and the arbiter's: a shared crate keeps the rules that decide what may be signed under the gate and in one place, where a port would be a second hand-kept copy; a window opened by one prompt is the closest match to the iOS app's single evaluation per batch, and a run of prompts trains a person to stop reading, while the screen-unlock question decides how strong the window is; leaving the subscription out keeps billing and entitlement changes out of the first build.
- **Lands in:** #831
- **Supersedes:** none

### rr-android-build-1 — the Android root app: StrongBox only at first, JNI glue in a shared shim, a destroyed key means a new root

- **Date:** 2026-11-09
- **Decided by:** operator
- **Status:** in force
- **Question:** The Android research note (`docs/prds/android/research-2026-11.md`) left three decisions for the Android root app's build. Does the app hold the root key in StrongBox only, or in the TEE too, which needs a new permanent custody token? Which binding joins Kotlin to the Rust core, and where does its `unsafe` live? What happens when Android destroys the key?
- **Decision:**
  1. The first build is StrongBox only: no TEE custody token, and a phone without StrongBox is refused with the reason. On API 30 the app requests StrongBox and refuses when the request is refused. Adding the TEE token, with its verifier arm and every seat updated first, gates the public Google Play release (`owed/release-readiness/t10/01`).
  2. The binding is hand-written JNI glue through the `jni` crate, a new dependency of the FFI shim's own workspace. The shim moves from `ios/mesh-cert-ffi` to a platform-neutral folder shared by both apps, after the release-readiness W3 ceremony. The wording of the two project rules that name the shim's path stays the operator's.
  3. A destroyed key means a new root and re-pairing, with a warning when the key is created and in the app's standing text. A recovery mechanism is left for later.
  4. Whether removing an iPhone's passcode destroys the iOS root is checked on the test mesh's iPad, outside W3.
- **Why:** The operator's reasons: TEE support can be added later rather than at the start, and the test phone has StrongBox; once shown that most phones lack StrongBox, the operator made the TEE token a gate on the public release rather than part of the first build. Logic shared by the two apps, critical code above all, should live in a common folder. On the binding the operator accepted the recommendation as given. A key that a screen lock protects breaking when the lock is removed is expected behaviour, so a warning is a reasonable answer for now.
- **Lands in:** #831
- **Supersedes:** rr-t10-android-3 (in part: the API 30 arm that stamps a key from `isInsideSecureHardware()` when the StrongBox request is refused; until a TEE token exists that arm refuses)

### rr-owed-filing-8 — no issuer-key overlap at the US move

- **Date:** 2026-11-09
- **Decided by:** operator
- **Status:** in force
- **Question:** When the entitlement hosts move to the US with new issuer keys (owed/release-readiness/t13/64), do the relays trust the old and the new key together for a window, which they support, so seats see no gap in new relay connections?
- **Decision:** No overlap, on either ring. Each relay switches to the new key alone, and the gap in new relay connections, until each seat's forced refresh and rebind, is accepted.
- **Why:** The operator did not want relays to trust the old and the new key at once, and accepted a drop in new relay connections for a while instead.
- **Lands in:** #827
- **Supersedes:** none

### rr-owed-filing-5 — REL-2's re-number and scrub gate the repository going public

- **Date:** 2026-11-09
- **Decided by:** operator
- **Status:** in force
- **Question:** REL-2 says the home re-number and the repository scrub gate any public or external release. Is the first external TestFlight build such a release, so that the re-number and the scrub must land before it?
- **Decision:** No. The release REL-2 means is the repository going public: the home re-number need only happen before the repository goes public. An external TestFlight build is not gated by the re-number or the scrub, and REL-2's order (re-number, then the scrub, then the public flip, with minimal daylight between its steps) stands unchanged.
- **Why:** Not stated beyond the decision: the operator said the two senses of "release" had been confused.
- **Lands in:** #827
- **Supersedes:** none

### rr-owed-filing-4 — a long-lived integration branch takes main at least weekly

- **Date:** 2026-11-09
- **Decided by:** operator
- **Status:** in force
- **Question:** How often does a long-lived integration branch, such as release-readiness/beta-2, take main? The assigned wording said "at most weekly, and sooner when main merges build, release or lockfile inputs", which contradicts itself.
- **Decision:** At least once a week, and sooner when main merges a change to build, release or lockfile inputs, by merge commit. The rule is written in `docs/parallel-batch-protocol.md`; no reminder workflow.
- **Why:** The operator's earlier decision (2026-11-06) set a week as the longest delay; the assigned "at most weekly" misphrased it.
- **Lands in:** #827
- **Supersedes:** none

### rr-t10-android-3 — the Android minimum is API 30, with two-path custody stamping

- **Date:** 2026-11-09
- **Decided by:** operator
- **Status:** partly superseded by rr-android-build-1
- **Question:** The Android research note's draft (`docs/prds/android/research-2026-11.md`) set an Android 12 (API 31) minimum for the Android root app, because `KeyInfo.getSecurityLevel()`, which tells a StrongBox key from a TEE key, arrived in API 31. Should the minimum instead be Android 11 (API 30), with a second stamping path for API 30?
- **Decision:** The minimum is API 30. From API 31 the custody token is stamped from `getSecurityLevel()`. On API 30 it is stamped from the StrongBox request's outcome (a key that generates with StrongBox requested is StrongBox) and, when that request is refused, from `isInsideSecureHardware()` on a key generated without it; a key outside secure hardware is refused.
- **Why:** The builder's reasons, which the operator accepted: the floor admits roughly ten more points of active devices for one extra code branch; the API 30 path's one inference can fail only as an under-claim, never an over-claim; and below API 30 a per-use key loses the PIN fallback.
- **Lands in:** #825
- **Supersedes:** none

### rr-team-id-swap-2 — the archive script refuses every team but the PBC team

- **Date:** 2026-11-08
- **Decided by:** operator
- **Status:** in force
- **Question:** After the PBC team's id was recorded in the iOS project (#823), the archive script's team check still accepted any well-formed team id, the personal team's included, although App IDs never move between Apple teams, automatic signing registers one on whatever team a device build names, and the iOS README says every configuration names the PBC team, never the personal one. The arbiter's review of #823's prose commit raised it: should the script pin the PBC team's id, as a small third commit in that PR (a behaviour change beyond the swap's mechanical scope), or keep the shape check plus review as the guard?
- **Decision:** Pin it, as a third commit in #823: a project team other than the PBC team's id is refused by an archive and reported by `--print`.
- **Why:** The arbiter's reason, which the operator accepted: an App ID registered on the wrong team never moves, and a one-line pin closes that one-way hazard now that the PBC team's id is known.
- **Lands in:** #823 (reaches main with #759)
- **Supersedes:** none

### rr-rulings-ledger-35 — a later partial supersession appends its id to the Status

- **Date:** 2026-11-08
- **Decided by:** arbiter
- **Status:** in force
- **Question:** #821's delta review found that rule 3 lets a later partial supersession append its id to an entry's Status (`partly superseded by <id>[; <id>…]`), and rr-ledger-1's Status already uses that list, but no ruling decided it. The arbiter's triage of #821's first review (rr-rulings-ledger-27, a spent row) made the change, while rr-rulings-ledger-3 still describes a single id reached by the one allowed edit. Should the list form stand, and how is it recorded?
- **Decision:**
  1. The list form stands. A later partial supersession appends its id to the Status value, in date order (`partly superseded by <id>[; <id>…]`), by the same one allowed edit.
  2. rr-rulings-ledger-3's Status says that this entry replaces part of it.

  Ratified by the operator.
- **Why:** An entry can be partly replaced more than once (rr-ledger-1 is, by rr-rulings-ledger-3 and rr-rulings-ledger-6), and a single id would lose one of them. Left unmarked, rr-rulings-ledger-3 would give its reader no sign that its single id no longer stands, the kind of unmarked partial supersession rr-rulings-ledger-29 was made to fix.
- **Lands in:** #821
- **Supersedes:** rr-rulings-ledger-3 (in part: item 1's single id)

### rr-beta2-sync-13 — severities, gates and fixes for owed t1/03 to t1/06

- **Date:** 2026-11-06
- **Decided by:** operator
- **Status:** in force
- **Question:** Four re-root ceremony items on beta-2 needed a severity, a gate and a fix shape: t1/03 (the loopback rehearsal's step 8a predates R4b), t1/04 (the saga placeholder check), t1/05 (#817's finding that §14's certs-only re-mint passes members as `--existing` with no revoked check) and t1/06 (#817's finding that §3.6 and §10 assume fsn1's relay paths). How severe is each, what does it block, and how is it fixed?
- **Decision:** The operator accepted the arbiter's recommendations as written:
  1. t1/03: medium, blocks W3. Step 8a changes to R4b's outcome (no old-slot admission, the WARN line, a `missing voucher` deny); steps 8b to 11 are re-run and recorded; runbook §8 and §15 are rewritten from the new measurement; the rig's cleanup removes its socket directory.
  2. t1/04: low; it gates W2's saga step, not W3. The check guards the path with `Test-Path -LiteralPath`, prints MISSING when it is absent, and otherwise prints the count.
  3. t1/05: low, not W3-blocking by itself. §14 gains a stop line: if §3.2 recorded any revoked device uuids, stop. A refusal in compose-request itself is deferred to the first phone-driven revocation ceremony, the trigger already recorded for the phone's side.
  4. t1/06: medium, blocks W3. §3.6 reads the relay's `--config` path from its systemd unit, then the root key and boot snapshot paths from that file; §10 installs to the recorded paths and checks them before the restart.
  5. Each runbook wording goes to the operator before commit, and all four ride one fixes PR into beta-2.
- **Why:** Not recorded for each severity. The single PR was timed so t1/04 lands before W2 and the other three before W3.
- **Lands in:** #820 (reaches main with #759)
- **Supersedes:** none

### rr-ledger-1 — a public rulings ledger so cited ruling ids resolve in-tree

- **Date:** 2026-11-06
- **Decided by:** operator
- **Status:** partly superseded by rr-rulings-ledger-3; rr-rulings-ledger-6
- **Question:** About 250 distinct ruling ids are cited in main's commit messages, and each resolves only in a private record. How should a cited id become something a reader of the public repo can look up: a tracked ledger, self-contained commit text, or GitHub comments?
- **Decision:**
  1. A tracked ledger in one file, docs/decisions/rulings.md, covering every track: a header of rules, a summary table, and one section per ruling that still matters.
  2. Entries go newest first. Entries are immutable once merged; the only allowed edit is the Status line, to superseded by a later id.
  3. An entry rides the PR that carries the ruling's change. A commit that rests on a ruling names it in a `Ruling:` trailer.
  4. A one-time backfill gives every id already cited on main a row, and a section only where the decision still matters. The backfill list comes from a script and is reconciled by measurement. The plan decides whether ids cited only on the beta-2 branch are backfilled now or when that branch merges.
  5. Entries are paraphrases only, and nothing is invented: a missing record reads source not recovered. Sensitive subjects get a neutral row with no reasons. The four older free-text `Ruling:` lines stay as history.
  6. This replaces the earlier practice of keeping record ids out of public text. A lint that a cited id exists in the ledger is optional, left to the operator at plan time.
- **Why:** A commit that cites a record nobody can produce, because it lives only in a private record, confuses the reader.
- **Lands in:** #821
- **Supersedes:** none

### rr-release-env-27 — the release list reads up to 1000 entries, and a re-run repeats §1's checks

- **Date:** 2026-11-06
- **Decided by:** operator
- **Status:** in force
- **Question:** rr-release-env-25 had h9, a finding in the release runbook's recovery text (docs/build/release.md §3, operator-approved wording), fixed now with its exact text shown to the operator first. Is the drafted text approved?
- **Decision:** Operator: approved as shown:
  1. the `gh release list` command in §2's draft check and in §3's delete loop gains `--limit 1000`;
  2. §3 gains a sentence: the re-run waits for the `desktop-release` approval again, so §1's checks are repeated before approving it.
- **Why:** Not recorded.
- **Lands in:** #819
- **Supersedes:** none

### rr-release-env-20 — #819's at-cap fixes, the §3 recovery section and one more scoped review

- **Date:** 2026-11-06
- **Decided by:** arbiter
- **Status:** in force
- **Question:** #819's delta review, at its cap of one pass plus one delta, found ten items, nine of them in round 1's own fixes to the release-path hook. Which are MAJOR, how is each handled, and does another review run?
- **Decision:**
  1. Arbiter (severity delegated in rr-release-env-16): no MAJOR; each corrects or completes a round-1 fix, and the small ones are fixed now with no further round:
     - d1: the release rules' version marker is compared numerically, and a project copy of the hook silences the user-scope copy only when its version is at least the user-scope copy's;
     - d2: any `$` after `tag` in `git push <remote> tag <name>` is refused;
     - d3: a `$` in a `git/refs/tags/` API path counts as a tag ref;
     - d5: the version gate-table row also checks that `--app-version` and latest.json's version argument use `$VERSION`;
     - d6: the GitHub API host match is case-insensitive and allows a port;
     - d7: the HTTP clients' guarded paths are anchored to the repo path (and the org path), as gh api's are;
     - d9: the curl GraphQL `createRef` refusal applies only to tag refs, with a hint to use `gh api`.
     d4 (the GHES GraphQL and uploads paths) is a known miss stated in the hook's header, since no GHES is in use. d10 (the hook reads the whole file per call) is not changed: the cost is negligible and d1 needs the version read anyway.
  2. Operator: approved d8's live-step text: release.md gains §3, for a tag's run that failed partway or a failed check, which deletes the tag's drafts until the release list shows none and then re-runs the jobs; §2's failure line points to §3.
  3. Operator: one more scoped review of #819, over the at-cap fix commit only. A MAJOR goes to the operator; its minors are not fixed in #819 but filed as one owed item for the hook.
- **Why:** None of the findings opens a new way to a publish without the operator: tag-policy, the environment review and the planned tag ruleset stand behind each. The extra review was asked because each fix round's own code had drawn the next findings, on the one agent-side guard of the publish step.
- **Lands in:** #819
- **Supersedes:** rr-release-env-16 (in part: f6's delete-the-drafts line in §2's failure note, which now points to §3)

### rr-release-env-16 — #819 round 1: every finding fixed, other HTTP clients refused, severity delegated

- **Date:** 2026-11-06
- **Decided by:** operator
- **Status:** partly superseded by rr-release-env-20
- **Question:** #819's first review returned ten findings on the release-path hook, the release workflow and the release docs. The arbiter and the builder disagreed on the severity of f2 and f3 (the builder proposed fix options for f3). Which are fixed, how is f3 fixed, is f6's new runbook line approved, and who sets the severities?
- **Decision:**
  1. Operator: every finding is fixed except f4, a false positive of the review workflow.
  2. Operator: f3 takes fix A: curl, wget, http and xh are refused when a token names a GitHub API host (api.github.com, uploads.github.com, or an `/api/v3/` path) together with a guarded path (releases, git refs, rulesets, environments, Actions secrets or variables), whatever the method.
  3. Operator: approved f6's line in release.md §2's failure note: delete every draft for the tag before re-running the jobs.
  4. Operator: severity for #819's review rounds is delegated to the arbiter. The arbiter ruled:
     - f2 MAJOR: the user-scope copy of the hook deferred to any project copy, even an older one without the release rules, so an ordinary command in any worktree based on beta-2 could publish a draft. It is fixed so that the user-scope copy defers only to a project copy that carries the release rules.
     - f3 MAJOR, raised from minor: until agents have their own identity the hook is the only agent-side guard on the publish step, and an agent falling back to curl with gh's token is a likely mistake, not only an attack.
     - f1 minor: a `$` is refused in a `git tag` name, in a push side starting `v$`, `tags/$` or `refs/tags/$`, and in a gh api tag `ref=`; a push side that is only a quoted variable stays a stated residual, since refusing it would deny ordinary branch pushes.
     - f5 to f10 minor: dated notes on closed texts, the GHES REST prefix stripped (f8), a gate-table row that every version read uses the same expression (f9), and docs fixes.
  5. One fix commit, then one delta review.
- **Why:** f2 broke the hook's both-scopes property for the most consequential step, and f3 has the same consequence. f1 is bounded: a stray tag still waits at tag-policy and the operator's environment review.
- **Lands in:** #819
- **Supersedes:** none

### rr-release-env-10 — the §0 secret-scope check, and agents may not change the release's own settings

- **Date:** 2026-11-06
- **Decided by:** operator
- **Status:** in force
- **Question:** After #819's local pre-check, two items went to the operator: the new release.md §0 text checking where the signing secrets live, and whether the release-path hook should also refuse agent changes to the repo's rulesets and environments (the operator's own question). Are both approved, and in what scope?
- **Decision:** Operator: both approved.
  1. release.md §0 gains the check that none of the nine signing secrets is a repository secret or an organization secret shared with the repo (read through the organization-secrets API), with its widened lead and Why lines.
  2. The hook's guard is extended in one small commit with its own splices. From agents, in both hook scopes, it refuses:
     - a non-GET `gh api` call on the repo's rulesets, its environments (their secrets, variables and deployment-branch policies included), its Actions secrets and variables, and the organization's Actions secrets and variables;
     - every `gh secret` and `gh variable` subcommand except `list`.
     `gh ruleset` view, list and check stay allowed. The builder widened the CLI rule to an allow-list; the arbiter added the API forms, so the allow-list cannot be bypassed through `gh api`.
- **Why:** A non-GET call on the rulesets lets an agent switch off the planned `v*` tag lock, and one on the environments lets it drop `desktop-release`'s required reviewer or its tag-only policy, which the release design rests on; `gh secret set --env desktop-release` could swap the updater signing key for an agent's own. Under the both-scopes rule the refusal also applies in other repos' agents; the operator keeps direct shell commands and the web UI.
- **Lands in:** #819
- **Supersedes:** none

### rr-release-env-4 — the release text bundle, and every tag matches the Cargo.toml version

- **Date:** 2026-11-06
- **Decided by:** operator
- **Status:** in force
- **Question:** The release-env PR's text bundle (the new release page, owed t13/60 and t13/61, the changelog, the followups, the PRD annotations and the release workflow's header) is the operator's wording to approve. Is it approved, and should the tag-policy job also check the tag against the version?
- **Decision:**
  1. Operator: the bundle is approved as corrected. The arbiter's factual corrections, applied before approval: release.md §1 says a tag without the release-env merge fails (its jobs name no environment, get no signing secrets and stop before any upload) instead of saying it publishes an unbound signature; §2.1 lists nine assets, not ten; the t13/60 rehearsal table's mismatch row is backed by the logged runs with the switch on and off; the tag-policy job's comment says every job needs it; and §0's probe deletes a release that does not exist instead of creating one.
  2. Operator: one followups sentence takes the operator's wording.
  3. Operator: the tag-policy job also refuses a tag that is not exactly `v` followed by the tagged tree's root Cargo.toml version, with gate-table rows for a matching and a mismatched tag. So a pre-release rehearsal tag needs a matching pre-release version committed on its tree; that versioning call is the operator's when the rehearsal is scheduled.
- **Why:** The corrections made the texts true to the tree. A probe must be harmless if the hook is missing: an unrefused create would publish a release, and its tag would become permanent under the ruleset. The reason for the version check is not recorded.
- **Lands in:** #819
- **Supersedes:** none

### rr-release-env-1 — tag classes, both hook scopes, verifier B in tree and no manual dispatch

- **Date:** 2026-11-06
- **Decided by:** operator
- **Status:** in force
- **Question:** The release-env plan left five questions for the operator: how much of a release can be tested before beta-2 merges to main (and what the prior art is); whether the hook's release rules apply in the user-scope copy too; whether verifier B is checked in; whether the workflow's manual dispatch is dropped; and the kind and severity of owed t13/60 and t13/61.
- **Decision:**
  1. Operator, Q1: the deployment-approval check accepts a tag whose commit is on main or on the beta-2 branch, and a beta-2 tag must carry a SemVer pre-release suffix (`vX.Y.Z-rc.N`). The publish check requires main, so beta-2 runs stay drafts and are never published, and the first public release waits for beta-2 to merge to main (#759). A later split into testing and production releases (a second environment and update feed) is additive. The operator also approved a new CI step: a tag without a pre-release suffix fails unless its commit is on main.
  2. The arbiter's shape for that step: a secret-less first job, `tag-policy`, that the signing jobs depend on, so a violation stops the run before the environment review is requested and before any secret is exposed. `vX.Y.Z` is a production tag; `vX.Y.Z-<suffix>` is a pre-release, checked by CI for shape only (its branch is the operator's check); any other shape fails.
  3. Operator, Q2: the release rules apply in both hook scopes, the repo's and the user-scope copy.
  4. Operator, Q3: verifier B is checked in at tools/release/updater-verify, outside the workspace with its own lock, on dependencies already at the same versions in the root lock.
  5. Operator, Q4: the manual workflow dispatch is dropped.
  6. Operator, Q5: t13/60 is a defect of medium severity; t13/61 is hardening with no severity, blocking before 1.0/GA.
  7. Arbiter, plan shape: the Linux AppImage job keeps its attestation permissions and loses only its write access to the repo contents; verifier B's header names the updater plugin version it mirrors, and release.md says a plugin bump re-checks it.
- **Why:** The operator prefers main-only as the end state and kept a later testing/production split open. The secret-less first job makes a refused tag fail before the review and before any secret.
- **Lands in:** #819
- **Supersedes:** rr-w1-3 (in part: the approval check's main-only rule, which now also admits a pre-release tag on beta-2)

### rr-rulings-ledger-30 — the citation lint does not read the ledger

- **Date:** 2026-11-06
- **Decided by:** operator
- **Status:** in force
- **Question:** #821's first review found that the citation lint's scope, every doc under docs/decisions, takes in the rulings ledger. An entry that cites a test or a constant would turn lint red once that name is renamed, and the entry can never be edited. Should the ledger leave the lint's scope?
- **Decision:** Yes. `tracker.mjs cite` skips docs/decisions/rulings.md. The tracker README and the full invariant text say so, and the docs-tracker rules file's scope headline names the ledger as excepted because its entries are immutable.
- **Why:** The citation lint catches drift in a doc that is re-read before a change and can be fixed. The ledger is a dated record that is never rewritten, like the PRDs the scope already leaves out.
- **Lands in:** #821
- **Supersedes:** none

### rr-rulings-ledger-29 — the strict grammar and the status markers are ratified, and marked

- **Date:** 2026-11-06
- **Decided by:** operator
- **Status:** in force
- **Question:** #821's first review found that rulings in this PR changed part of earlier rulings without saying so. rr-rulings-ledger-9 (arbiter) dropped rr-rulings-ledger-1's skip of a `Ruling:` value that is not one id. rr-rulings-ledger-3 (arbiter) and rr-rulings-ledger-6 (operator) each widened rr-ledger-1's one allowed edit. Are the arbiter's changes ratified, and how is each marked?
- **Decision:**
  1. Operator: both arbiter rulings are ratified.
  2. rr-rulings-ledger-9 supersedes rr-rulings-ledger-1 in part (the skip). rr-rulings-ledger-3 and rr-rulings-ledger-6 each supersede rr-ledger-1 in part (the only-allowed-edit rule). The older entries' Status lines say so.
  3. Arbiter: rr-rulings-ledger-3's and rr-rulings-ledger-6's sentences calling their change an extension now say that it replaces that one sentence of rr-ledger-1. This is a paraphrase fix, not a new decision.
- **Why:** Not recorded for the ratification. The marks follow rule 3, so a reader of the older entry learns which part no longer stands.
- **Lands in:** #821
- **Supersedes:** none

### rr-rulings-ledger-28 — a Ruling line outside the trailer block is refused

- **Date:** 2026-11-06
- **Decided by:** operator
- **Status:** in force
- **Question:** #821's first review found that git reads a last paragraph as trailers only when it is all trailers or holds a trailer git writes itself, while the commit-msg hook accepts any `Key: ` line there. A `Ruling:` line followed by a prose line, or one in its own paragraph above the trailers, therefore passed the check unseen and could land with no row. Should it be fixed, and how?
- **Decision:** Fix it.
  1. The reader also reads each commit's full message. A line that starts with `Ruling:`, in any case (spaces or tabs allowed before the colon, rr-rulings-ledger-34), and is not one of git's parsed trailers is a finding naming the commit, as a line outside the trailer block. An indented line is prose and is not read.
  2. A fixture covers both shapes, plus real trailers that git trims, folds or matches lowercase. A new splice drops the refusal and is predicted to fail.
  3. No grandfather set: history's few body-prose lines lie outside every PR's range. Measured: no such line in the beta-2 branch's range, this PR's or #819's, nor in either sync range between main at d0a2417e and beta-2 at d04b9e0f (beta-2 to main: 18 commits, 5 trailers, none outside; main to beta-2: 132 commits, 8 trailers, none outside), and every id those trailers name has a row.
- **Why:** It was a fail-open path against rule 8, the same class as rr-rulings-ledger-14's bare trailer.
- **Lands in:** #821
- **Supersedes:** none

### rr-rulings-ledger-21 — the privacy scan does not scan times

- **Date:** 2026-11-06
- **Decided by:** operator
- **Status:** in force
- **Question:** A local pre-check found that the privacy scan's time-of-day class (rr-rulings-ledger-10) missed common forms, such as a time followed by am or pm and a time range. Widen the class, or drop it?
- **Decision:** Drop the time-of-day, time-zone and ISO-timestamp classes from the scan. The scan keeps seven classes: an email, a long hex run, a Team-ID-shaped token, a home path, a private agent-directory path, a tmp path, and a chat or session link.
- **Why:** Every commit already publishes its author and commit times with their zone offset, so a time in a ledger entry adds almost nothing, and entries are dated by day.
- **Lands in:** #821
- **Supersedes:** rr-rulings-ledger-10 (in part: the time-of-day and timestamp classes)

### rr-rulings-ledger-16 — the privacy-read wording for new entries

- **Date:** 2026-11-06
- **Decided by:** operator
- **Status:** in force
- **Question:** rr-rulings-ledger-10 adds a review rule beside the scan. What exactly do the ledger header and the review process say?
- **Decision:** Both lines as drafted. Rule 4 gains: a PR that adds or corrects an entry gets a privacy read of each such entry in its review round, and the lint catches value-shaped leaks only, never paraphrase. The review process's local-round section gains: for a PR touching the ledger, the pre-check's lens includes a privacy read of each added or corrected entry.
- **Why:** Not recorded.
- **Lands in:** #821
- **Supersedes:** none

### rr-rulings-ledger-14 — a bare Ruling trailer is refused, not dropped

- **Date:** 2026-11-06
- **Decided by:** operator
- **Status:** in force
- **Question:** A local pre-check found that the trailer check passed a commit whose trailer block held a bare `Ruling:` with the id forgotten. Read with `valueonly`, git prints such a trailer and no trailer at all as the same empty string, so the reader dropped it, against the rule that a value which is not one id fails. It also found that the check read the ledger even for a range with no trailers, and crashed when the ledger was absent at the head. Fix it as shaped, or another way?
- **Decision:** As shaped.
  1. The reader keeps each trailer's key (no `valueonly`), strips it case-insensitively as git matches it, and passes every value, empty ones included; the check refuses an empty value as not one ruling id.
  2. The ledger is read only when the range carries trailers. If it is missing at the head, the check reports one finding naming the path and the head.
  3. A table case for the empty value, and fixture cases for a bare trailer, a lowercase key and a missing ledger. A new frozen splice batch is run by a fresh non-author verifier.
- **Why:** The bare trailer was a fail-open path against the check's own stated contract, and a missing ledger should read as a finding, not a crash.
- **Lands in:** #821
- **Supersedes:** none

### rr-rulings-ledger-10 — an in-repo privacy scan plus a review read

- **Date:** 2026-11-06
- **Decided by:** operator
- **Status:** partly superseded by rr-rulings-ledger-21
- **Question:** After the backfill, nothing would check a new entry's text for private details: the trailer check reads only ids, and the backfill's privacy held through an uncommitted pre-sweep and the arbiter's batch sweeps. Off-the-shelf secret scanners look for credentials, not for what rule 4 forbids. Add an in-repo scan plus a review rule, a review rule only, commit the full pre-sweep, or accept the risk?
- **Decision:** An in-repo scan plus a review rule.
  1. `tracker lint` scans the ledger for value-shaped private details: an email, a 16+ character hex run, a Team-ID-shaped token, a home or tmp path, a path into the private part of the repo's agent directory (its tracked hooks, rules, skills and settings are allowed), a chat or session link, a time of day or a timestamp. There is no exemption list.
  2. Each added or corrected entry gets a privacy read in its PR's review round, worded in rr-rulings-ledger-16.
- **Why:** The scan catches the value-shaped leaks with no false hits on the backfilled ledger, and only a reader catches paraphrase. The full pre-sweep's quote and process-word checks would hit ordinary doc text.
- **Lands in:** #821
- **Supersedes:** none

### rr-rulings-ledger-9 — the trailer check is strict and reads the ledger at head

- **Date:** 2026-11-06
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The range-scoped trailer check (rr-rulings-ledger-1) was designed to skip a `Ruling:` value that is not exactly one id, to spare history's free-text lines, and to read the ledger from the working tree. Is either needed?
- **Decision:**
  1. A missing row fails the PR.
  2. No skip path and no grandfather set: a trailer value that is not exactly one id is itself a finding.
  3. The ledger is read as the range's head has it, never from the working tree.
  4. The check's proof is three splices (the lookup, the id-shape test, the trailer-only reader) and one control, with their predictions frozen before any run.

  Ratified by the operator (rr-rulings-ledger-29).
- **Why:** Measured on main and the beta-2 branch: neither holds a single `Ruling:` trailer, because the older lines are body prose. A skip path would protect no history and would only let a new malformed trailer pass. The row must ride the commits under check, which a working-tree read cannot show.
- **Lands in:** #821
- **Supersedes:** rr-rulings-ledger-1 (in part: a `Ruling:` value that is not one id is skipped as history)

### rr-rulings-ledger-6 — a dated correction note for a misstated summary

- **Date:** 2026-11-06
- **Decided by:** operator
- **Status:** in force
- **Question:** Most entries were backfilled in bulk, paraphrased from private records, so a few summaries may misstate their source. Under rr-ledger-1 a merged entry is immutable apart from its Status, so the only fix would be a new entry that supersedes it, though a correction is not a ruling. Add a correction path, accept the risk, or allow corrections for backfilled entries only?
- **Decision:** A correction path for every entry. When an entry misstates its own source record, an appended line `- **Correction (YYYY-MM-DD):** <what the record actually says>` goes at the end of its section, or a dated sentence at the end of a row-only entry's Decision cell. The original text stays. A correction never records a changed decision, which is still a new entry. It replaces only that sentence of rr-ledger-1, the one allowed edit, and changes nothing else in it.
- **Why:** It follows the repo's rule for closed close texts, which are amended by dated notes and never rewritten (gortyn-8.5-16).
- **Lands in:** #821
- **Supersedes:** rr-ledger-1 (in part: the only-allowed-edit rule)

### rr-rulings-ledger-3 — a status for partial supersession

- **Date:** 2026-11-06
- **Decided by:** arbiter
- **Status:** partly superseded by rr-rulings-ledger-35
- **Question:** Several backfilled rulings replace only part of an earlier ruling, and the rest of the earlier one still stands. The ledger's only supersede status, `superseded by <id>`, would mark the whole earlier entry retired. How is a partial replacement recorded?
- **Decision:**
  1. The Status vocabulary gains `partly superseded by <id>`, reached by the same one allowed edit, and the newer entry's Supersedes reads `<id> (in part: <what>)`. It is applied to grant-plane-12/14, grant-plane-14/15, grant-plane-23/25 and advlane-14/15.
  2. A row-only entry has no Status field, so it carries its status as the Decision cell's first words (`Spent.`, `Superseded by <id>.`, `Partly superseded by <id>.`, `Source not recovered.`), and that marker is the one allowed edit to the row.
  3. Every ruling id an entry names, such as a supersede target, has its own entry, even when no commit cites it, so every reference in the ledger resolves inside it.

  Items 1 and 2 replace only rr-ledger-1's only-allowed-edit sentence, and item 3 adds a rule; the rest of that ruling is unchanged. Ratified by the operator (rr-rulings-ledger-29).
- **Why:** Retiring a whole entry when part of it stands would mislead a reader, and stating the relation only in prose gives a reader of the older entry no signal. Without a marker, a row-only entry could not be superseded without editing an immutable cell.
- **Lands in:** #821
- **Supersedes:** rr-ledger-1 (in part: the only-allowed-edit rule)

### rr-rulings-ledger-1 — the ledger's plan: backfill scope, trailer docs and a trailer check

- **Date:** 2026-11-06
- **Decided by:** operator
- **Status:** partly superseded by rr-rulings-ledger-9
- **Question:** The ledger's plan left five questions to the operator: whether ids cited only on the beta-2 branch are backfilled now or when that branch merges; where the `Ruling:` trailer is documented; whether a CI check backs the ledger, and how much of the history it reads; whether CLAUDE.md gains a workflow line; and which model drafts the backfill.
- **Decision:**
  1. The beta-2-only ids are backfilled now. Their Lands in names the beta-2 PR and says it reaches main with #759.
  2. The trailer is documented in one bullet in CONTRIBUTING.md's commit conventions and in this file's header. The commit-msg hook is unchanged.
  3. A range-scoped check in CI's docs-tracker lane: every `Ruling: <id>` trailer in a PR's commit range must have a row here, and a `Ruling:` line that is not a single id is skipped as history. It never reads older history.
  4. CLAUDE.md's workflow conventions gain the one-line rule, as drafted.
  5. The backfill is drafted on Opus 5.5 at high effort.
- **Why:** The ledger is complete when the beta-2 branch reaches main. A check that reads only a PR's own commits protects the convention going forward without depending on older history's free-text spellings.
- **Lands in:** #821
- **Supersedes:** none

### rr-w1-9 — the updater signature binds the app version before the first release

- **Date:** 2026-11-06
- **Decided by:** operator
- **Status:** in force
- **Question:** Owed t13/60 found that the updater signatures carry no app version, so the updater plugin's signed-version check never runs and an older validly signed artifact could be served under a newer version. Is it fixed now, in which PR, and what of freeze attacks? Separately, the release-env PR targets main while the first `v*` tag was to be cut from beta-2: which base does it take?
- **Decision:**
  1. Operator: t13/60 is fixed now, before the first `v*` tag, in the release-env PR. The arbiter's shape: both signing sites pass `--app-version` with `$VERSION`, from the same source as latest.json's version; the app config sets `requireSignedVersion` to true (the operator's pick) and leaves `allowDowngrades` unset; a throwaway-key rehearsal shows the signature's trusted comment carries the version and a mismatched announced version fails; a static check covers every `signer sign` call and the config flag; and at the first draft, verifier B runs with the mismatch negative on the draft's signatures before publishing.
  2. Arbiter: the fix must not be split out of the PR that adds the release environment.
  3. Operator: the release-env PR stays on main, and a small main-to-beta-2 sync PR follows right after it merges, before the first `v*` tag. The pre-publish check gains a line that the tagged commit contains the release-env merge, its wording shown to the operator first.
  4. Operator: freeze-attack protection is a separate owed item (t13/61), gated before 1.0/GA, not part of this PR. As explained to the operator, it would mean a signed, expiring manifest with a separate timestamp key, a scheduled re-sign, and a staleness warning in the app, never a block.
  Another part of the same record concerns distribution and is not summarized here.
- **Why:** No release exists yet, so binding the version now breaks no installed app; the plugin asks that every release users can still update from be re-signed before the flag is enabled, and there are none. The secrets live only in the tag-only environment and the workflow named no environment yet, so a `v*` tag cut before the fix gets no secrets and fails before any upload; that fail-closed state holds only while the version fix rides in the same PR as the environment keys.
- **Lands in:** #819
- **Supersedes:** none

### rr-w1-8 — agents may only read releases

- **Date:** 2026-11-06
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The planned hook refused tagging, `gh release create` and the deployment-approval call from agents, but not publishing an existing draft or changing its assets. Should it refuse those too, and how?
- **Decision:** Arbiter: from agents the hook refuses every `gh release` subcommand except the read-only `view`, `list` and `download`, and every non-GET `gh api` call on a repo's releases or below (releases, assets, and a release's PATCH to `draft:false`). The method of a `gh api` call is taken from `-X`/`--method`, else POST when any field or input flag is given, else GET, with a refused row for the implicit POST and a plain GET as a near-miss. The same parsing and the same stops-mistakes-not-attacks comment apply. The operator noted that a later release-readiness step moves agents to their own identity; that stays the real fix, on the go-public list.
- **Why:** The first draft exists while agents still act as the operator's GitHub login, so the hook is the only guard in that window. Checking a draft and then publishing it also needs its assets unchanged between the operator's signature check and the publish, which an agent's `gh release upload --clobber` or `delete-asset` would break. Allowing reads is simpler and safer than listing writes one by one.
- **Lands in:** #819
- **Supersedes:** none

### rr-w1-7 — the updater signature is rehearsed by hand, and the first release is a draft

- **Date:** 2026-11-06
- **Decided by:** operator
- **Status:** in force
- **Question:** Neither platform's updater signature had been rehearsed, the updater key had never signed a CI release, branch runs cannot read the tag-only environment, and the release workflow published non-draft releases. How is the signature checked before the first live release?
- **Decision:** Operator: both of the arbiter's options.
  1. An attended sign-and-verify at the notarization retry, on thor: both updater tarballs are made exactly as the release workflow and the AppImage script make them, the operator signs them in their own terminal with the key's password entered there (it never passes through an agent), and each signature is verified against the app config's pubkey. The operator then picked verifier B, a scratch program on the minisign-verify crate already in the lock, which mirrors the plugin's signature and signed-version checks and takes the announced version as an argument; only exit 0 with the OK lines passes, and any other exit, a panic included, fails.
  2. The first `v*` release publishes as a draft: the operator publishes it by hand after checking the CI-made signatures against the pubkey, so no client sees latest.json before then. Its mechanism is the release-env PR's plan, and the runbook text it changes is the operator's wording.
  Part 1 has run: the key signs, and both platforms' real artifacts verify against the pinned pubkey, while one-byte-flipped copies fail. It also confirmed owed t13/60: the signer wrote no version into the signature.
- **Why:** The attended run proves that the key file, its password and the pubkey match; it does not test the GitHub secret copies, which the draft-first release covers.
- **Lands in:** #819
- **Supersedes:** none

### rr-w3-ceremony-fixes-14 — the approved E2 lines: recorded once, checked above the genesis epoch

- **Date:** 2026-11-06
- **Decided by:** operator
- **Status:** in force
- **Question:** rr-w3-ceremony-fixes-13 had §10 check the snapshot's epoch before fsn1 changes, with the exact lines shown first. Are the drafted lines approved, and is the owed item for #820's late minors filed?
- **Decision:**
  1. Operator: approved the lines with one wording fix, so §10's lead-in says E2 comes from §7's record and none is typed at §10. The approved lines: §7 step 5 records E2 once; §10 reads and prints it; a new first link, before any ssh, runs §7's snapshot verifier on the E2 snapshot under the new root and requires a verified result, an epoch equal to E2, and E2 above the genesis epoch from §6's record; the refusal prose, the re-check note and owed t1/06's note name the check.
  2. Arbiter: approved filing owed t1/07 with ten minors from #820's late rounds, severity low, gated before W3.
- **Why:** Stand-ins showed that without the check a wrong epoch partly overwrites fsn1's files and restarts, while with it an old-root epoch and the genesis epoch are refused and the right one passes with one restart.
- **Lands in:** #820 (reaches main with #759)
- **Supersedes:** none

### rr-w3-ceremony-fixes-13 — the relay step verifies the snapshot's epoch before fsn1 changes

- **Date:** 2026-11-06
- **Decided by:** operator
- **Status:** in force
- **Question:** #820's small delta round found (k1, with k2 and k3) that a wrong but all-digit E2 naming a snapshot already on hand from the old root passes every §10 check, and agora refuses that boot snapshot only after the install and restart. The arbiter ruled it a MAJOR. Is it fixed now, and how?
- **Decision:** Operator: fix it now in #820. Before anything on fsn1 changes, §10 verifies the snapshot under the new root with §7's verifier and matches its epoch to E2; E2 is set once at §7 step 5 and shown on screen at §10. The exact lines go to the operator before commit (approved in rr-w3-ceremony-fixes-14), and no further review round runs.
- **Why:** Measured: agora given an old-root snapshot under the new root key exits at boot, so the only refusal came after the one-way step, a relay outage past the point of no return with recovery only by re-running §10.
- **Lands in:** #820 (reaches main with #759)
- **Supersedes:** none

### rr-w3-ceremony-fixes-10 — E2 is digits only before any ssh, and t1/07 gates W3

- **Date:** 2026-11-06
- **Decided by:** operator
- **Status:** in force
- **Question:** #820's narrow review found (g9) that §10 splices the operator-set E2 into the snapshot's name with no guard. The arbiter sent it to the operator as a MAJOR candidate, together with the gate for owed t1/07, which holds that round's minors. How is each handled?
- **Decision:** Operator:
  1. g9 is fixed in #820 with a small delta round: §10's first links refuse an E2 that is not all digits, before any ssh, and the snapshot's name is quoted for fsn1's shell; the EXPECT lines, the prose and the re-check note name E2.
  2. Owed t1/07 is gated before W3. The arbiter set its severity low and filed it in #820 after the round's triage.
  The builder also checked that §7 and §8 use E2 only on the Mac, so §10 is its one use on fsn1.
- **Why:** In zsh, the Mac's shell, a quoted E2 holding a space installed the new root, failed the snapshot install and did not restart: a partial overwrite on the one-way step (bash stopped at the copy). Stand-ins with an unguarded control showed empty, space-holding, command-bearing and non-numeric values refused by the guard.
- **Lands in:** #820 (reaches main with #759)
- **Supersedes:** none

### rr-w3-ceremony-fixes-8 — the config path is derived and guarded at both steps, and C is quoted

- **Date:** 2026-11-06
- **Decided by:** arbiter
- **Status:** partly superseded by rr-t1-07-1
- **Question:** #820's delta review, at its cap, found eight more items, among them: the PRD's pre-R4b sentence omitted its condition (e2), §10 spliced the unit's config path C unquoted into fsn1's root shell without requiring it absolute (e4), §3.6 had the operator type the config path that §10 derives (e5), and 8b never checked that the re-planted voucher left the cache (e6). How is each handled?
- **Decision:**
  1. Arbiter: no MAJOR, and the small ones are fixed now with no further round. e2 states the condition (admitted on the old voucher with the service unreachable, then kept there). e4 requires an absolute C and quotes it in the remote command. e5 has §3.6 derive the path the same way §10 does. e6 adds a rehearsal assert and a re-run. e7 and e8 are wording fixes, e8 a dated note pointing at the T1-03 transcript. e1 is a false positive of the review workflow, and e3 is no defect if the committed texts equal the approved ones, checked by diff.
  2. Operator: approved all of the wording, including the revised e5, where §3.6 carries §10's guard (an absolute path of letters, digits and `._/-` only, on one line), and one more narrow delta over the new fix commits only, its minors becoming one owed item.
- **Why:** e5's first draft only required C to be non-empty, and a stand-in showed that a command substitution in the unit's start line then ran in fsn1's root shell. The arbiter judged it not a MAJOR, since editing that root-owned unit already takes root on fsn1, but a real correctness fault on the root ceremony.
- **Lands in:** #820 (reaches main with #759)
- **Supersedes:** rr-w3-ceremony-fixes-1 (in part: §3.6's typed config path, e5); rr-w3-ceremony-fixes-7 (in part: the pre-R4b sticky-slot sentence, e2)

### rr-w3-ceremony-fixes-7 — round 1's fixes: 8b keeps the old voucher, C is derived, the revoked check fails on a missing field

- **Date:** 2026-11-06
- **Decided by:** operator
- **Status:** partly superseded by rr-w3-ceremony-fixes-8
- **Question:** #820's first review found ten minor items (rr-w3-ceremony-fixes-6). Is the proposed fix set approved?
- **Decision:** Operator: approved the set as proposed:
  1. the rehearsal puts the old voucher back before 8b, and 8b's wording says so;
  2. §8.3's and the PRD's sticky-slot sentences are corrected;
  3. §10 derives the config path C from the relay's unit, as it does R and S, refuses at its first link before fsn1 changes, and diffs the unit;
  4. §14's revoked check uses `jq -e` over an array, so a missing field fails instead of printing 0;
  5. §3.6's heading is corrected;
  6. future/0215 gains a dated note;
  7. the rehearsal after R4b is committed as the T1-03 transcript, cited by tree.
  The arbiter accepted the builder's reasoning that no extra read of fsn1's unit is needed: a start line of another form yields an empty C, which the first link refuses.
- **Why:** The cited rehearsal ran 8b with no voucher, so it did not measure the claim the approved texts made. A typed C, or a duplicate key giving a multi-line path, could install wrongly on the one-way step given a second fault; an empty C made the remote search hang; and the earlier check printed 0 for an empty object or null.
- **Lands in:** #820 (reaches main with #759)
- **Supersedes:** rr-w3-ceremony-fixes-1 (in part: the 8b wording and §14's revoked check)

### rr-w3-ceremony-fixes-3 — R and S are read from the path record, and a failed read-back is reinstalled before any restart

- **Date:** 2026-11-06
- **Decided by:** operator
- **Status:** in force
- **Question:** Two gaps in the re-root runbook's §10: R and S, the root key and boot snapshot install paths, were typed by hand with nothing tying them to §3.6's record; and a failed read-back stopped the chain with no restart but gave no recovery step, though the files at those paths were already overwritten. How is each closed?
- **Decision:** Operator:
  1. §10 derives R and S from §3.6's path record (the absolute, double-quoted form only), prints them, and its first link refuses an empty R or S.
  2. §10 gains a recovery line: if the read-back fails, do not restart or reload; re-run the two installs from the staged copies and the read-back, and restart only once it passes. Agora keeps serving the old root from memory meanwhile, but an unplanned restart would boot on the bad files.
- **Why:** A typo in a hand-typed R installs elsewhere, the read-back passes at the typo, and agora restarts on the old root, which is t1/06's own failure. Without the recovery step, a crash or host reboot before the files were fixed would leave the relay down until they were.
- **Lands in:** #820 (reaches main with #759)
- **Supersedes:** none

### rr-w3-ceremony-fixes-2 — the pre-R4b old-slot admission needed the entitlement service unreachable

- **Date:** 2026-11-06
- **Decided by:** operator
- **Status:** in force
- **Question:** Two wording items: should §10's checked note gain a dated re-check sentence, and should the texts approved in rr-w3-ceremony-fixes-1 regain a condition they had dropped?
- **Decision:** Operator: yes to both.
  1. §10's checked note gains a 2026-11-06 re-check sentence: a moved config stops at the diff, a corrupted staged file stops before any overwrite, and wrong bytes at the installed paths stop at the read-back with no restart, though those files were already overwritten.
  2. A fix-forward commit restores the condition that the entitlement service was unreachable to §8 step 3, the PRD README's W3 paragraph and the rehearsal's step-8 comment.
- **Why:** Before R4b, step 8a admitted the seat in the old slot only while the entitlement service was unreachable; the approved texts stated the admission without that condition.
- **Lands in:** #820 (reaches main with #759)
- **Supersedes:** rr-w3-ceremony-fixes-1 (in part: the voucher texts that dropped the pre-R4b condition)

### rr-w3-ceremony-fixes-1 — the W3 ceremony texts for owed t1/03 to t1/06

- **Date:** 2026-11-06
- **Decided by:** operator
- **Status:** partly superseded by rr-w3-ceremony-fixes-2; rr-w3-ceremony-fixes-7; rr-w3-ceremony-fixes-8
- **Question:** rr-beta2-sync-13 sent the exact wording of the W3 fixes to the operator first. Are the seven texts approved? Does §10 keep an added first step that goes beyond the ruled pre-restart check? May t1/04's guard outputs be measured on mjolnir?
- **Decision:** Operator:
  1. All seven texts are approved as written: runbook §8 step 3, §15 step 8 and the PRD README's W3 voucher sentences, rewritten from the R4b loopback measurement (8a: the WARN line, a `missing voucher` deny, no admission, the voucher removed; 8b: admitted in slot B), dropping two unmeasured sentences; the saga line's path guard; a §14 stop paragraph that expects zero revoked device uuids; §3.6 reading the config path from the relay's unit and then the root key and boot snapshot paths from that file into its path record; and §10 installing to the recorded paths with a pre-restart sha256 read-back.
  2. §10 keeps its added first step: re-read the live config and diff it against §3.6's record before anything on fsn1 changes.
  3. t1/04's two guard outputs may be measured on mjolnir.
- **Why:** Not recorded.
- **Lands in:** #820 (reaches main with #759)
- **Supersedes:** none

### grant-plane-ci-9 — a union merge may add bare separator lines

- **Date:** 2026-11-05
- **Decided by:** arbiter
- **Status:** in force
- **Question:** #808's union merge of main produced two lines found in neither parent: one blank line in a README index and one JSON member delimiter in the release-readiness evidence registry. Does the zero-new-lines bar for index-collision merges (rr-process-8) allow them?
- **Decision:** Accepted as the union's own form and named in the merge message. Standing reading for later index-collision merges: the bar is about content. A blank paragraph separator or a structural delimiter that the union itself requires carries none. Any other added line stays zero-tolerance. The merge is pushed only if every check the message names is true on the merge commit.
- **Why:** Those two lines carry no content. The arbiter's own line-multiset check of both files against `git merge-tree` in both parent orders found these two lines and nothing missing.
- **Lands in:** #808
- **Supersedes:** none

### rr-iroh-bump-2 — the iroh interop matrix is a panoptest suite with exact counts

- **Date:** 2026-11-05
- **Decided by:** arbiter
- **Status:** in force
- **Question:** Record T13n carries a cross-version iroh interop matrix: a harness built twice, once against main's lock and once against the branch's, runs 16 cells across relay, acceptor and dialer, plus 4 negative controls. One plain run on mac-dev passed, with no run id. In what form does the record cite it?
- **Decision:** A panoptest suite wraps the harness's run script, and the record cites a run of it by run id and counts. Because the generic parser reads only the exit code:
  1. The script exits non-zero unless exactly 16 cells ran and passed and exactly 4 controls ran and failed. A build failure or zero cells is non-zero, so it reads as an instrument error, never a pass.
  2. Each peer and relay process reports the iroh and noq versions it was built with, and the script checks that each cell's three roles carry the versions the cell names.
  3. Both builds use `--locked` against their committed lock.
  4. The earlier plain run is cited as informational, not as the proof.
  5. The committed harness is not a workspace member and carries SPDX headers. If its old lock makes the advisories lane or the dependency graph report the old crates, the PR says so.
- **Why:** The exit code is all the parser reads, so the script must make a wrong count fail. Without version attribution, a cross-version claim could rest on a same-version run.
- **Lands in:** #816
- **Supersedes:** none

### rr-w1-4 — agents may not approve a waiting release deployment

- **Date:** 2026-11-05
- **Decided by:** operator
- **Status:** partly superseded by rr-go-public-set-2
- **Question:** An agent acting as the operator's GitHub login can also approve a waiting release build, since GitHub sees one reviewer. Should the planned hook refuse that call too?
- **Decision:** Operator: yes, in the same PR. The release-env PR's hook commit also refuses, from agents, the call that approves a waiting deployment (the REST `pending_deployments` POST, through `gh api` or any other form visible in the command), with self-test rows. It stops mistakes, not a deliberate bypass; a separate agent identity remains the go-public fix.
- **Why:** Not recorded beyond the question: the approval click is the release's real guard, and an agent holding the operator's login could make it.
- **Lands in:** #819
- **Supersedes:** none

### rr-w1-3 — three guards against a stray release tag

- **Date:** 2026-11-05
- **Decided by:** operator
- **Status:** partly superseded by rr-release-env-1; rr-go-public-set-2
- **Question:** Anyone able to push a `v*` tag can point it at any commit, whose own workflow file then runs, and agents act as the operator's GitHub login, so a tag rule's bypass for the operator also covers every agent. No tag ruleset and no `v*` tag existed yet. Which guards are added?
- **Decision:** Operator: all three.
  1. The release runbook's deployment-approval step checks that the tagged commit is on main; the runbook wording is the operator's to approve.
  2. A tag ruleset on `refs/tags/v*` restricts updates and deletions, with no bypass; the operator creates it at the console or runs a prepared call in their own terminal.
  3. The git guard hook refuses `git tag v*`, pushing a `v*` tag, and `gh release create` from agents, with self-test rows.
  The operator also asked whether a separate agent identity was tracked for going public; it was not, so it was added to the go-public list in docs/release-engineering-followups.md, together with approval of outside contributors' fork PRs.
- **Why:** The deployment approval is the real guard, and the tag ruleset and hook narrow what reaches it, given that a tag-creation bypass cannot tell the operator from an agent.
- **Lands in:** #819
- **Supersedes:** none

### rr-w1-2 — the signing secrets live only in a tag-only desktop-release environment

- **Date:** 2026-11-05
- **Decided by:** operator
- **Status:** in force
- **Question:** Where do the release workflow's nine signing secrets live, so that only a release build can read them?
- **Decision:** Operator: in a GitHub environment that only `v*` tags may deploy to, with the operator as required reviewer; all nine are environment secrets and none is a repository secret.
  1. The operator named the environment `desktop-release`, since the nine secrets sign the desktop app only (the Developer ID DMG, notarization and the updater key); a later iOS upload or a beta desktop ring gets its own environment.
  2. Admins cannot bypass it, so the approval binds the operator's own account too; self-review is allowed, and there is no wait timer.
  3. The release workflow's jobs that read the secrets name the environment, in a small CI PR to main. Creating the environment and its rules is a repo-settings action the operator takes at the console.
  4. Since a branch run cannot read the environment, W1's rehearsal used the local build scripts, not a branch dispatch.
- **Why:** Not recorded beyond the naming reason above.
- **Lands in:** #819
- **Supersedes:** none

### advlane-15 — 0325's check refuses any crypto-bigint older than 0.7.10

- **Date:** 2026-11-04
- **Decided by:** operator
- **Status:** in force
- **Question:** After advlane-14, future/0325's strings check on the entitlementd binary excluded only crypto-bigint 0.5.x, a presence test. A binary that also linked another pre-0.7 crypto-bigint would pass. Should the exclusion widen, or stay as ruled?
- **Decision:** In the Blocking line and step 1, the exclusion reads: no crypto-bigint older than 0.7.10. This replaces advlane-14's 0.5.x clause; its version floors stand. The arbiter approved the delta round's six other fixes, which state what the code does for managed relays and live connections. The review closed at the docs-procedure cap with no further round.
- **Why:** It closes the gap where an older crate is linked alongside, and it stays a single strings check.
- **Lands in:** #809
- **Supersedes:** advlane-14 (in part: the 0.5.x-only exclusion)

### advlane-14 — 0325's version check accepts a later build

- **Date:** 2026-11-04
- **Decided by:** operator
- **Status:** partly superseded by advlane-15
- **Question:** future/0325 (entitlementd redeployed with new issuer keys before any release) allows a build from #807's merge or later, but its strings check named exact versions of crypto-bigint and tokio. Any later lock bump would fail that check as written. State floors, keep the exact versions, or check only for the vulnerable crate?
- **Decision:** The Blocking line and step 1 state floors: crypto-bigint 0.7.10 or later and tokio 1.53.3 or later, plus an exclusion of the vulnerable older crypto-bigint, which advlane-15 widened. No 0.7.6 floor is added. The arbiter approved the same round's six other fixes.
- **Why:** The item already allows a later build, so the check must accept one. The reviewer's 0.7.6 floor was unverified and not needed, given #807.
- **Lands in:** #809
- **Supersedes:** none

### advlane-7 — the Linux folder picker is checked on KDE and GNOME before release

- **Date:** 2026-11-04
- **Decided by:** operator
- **Status:** in force
- **Question:** The tauri-plugin-dialog 2.8.4 bump moves the Linux app's folder picker to rfd 0.17, which talks to the desktop portal through its own loaded libdbus and falls back to zenity. No CI lane opens the picker on KDE or GNOME. Two surfaces depend on the picker: the Recipes workspace picker and the ceremony composer's save dialog. Check before merge, check as a release gate, or drop the bump?
- **Decision:** A release-checklist gate, not a merge gate. The bump merges. Before any Linux release, a person opens the Recipes workspace picker in the Linux app on KDE and on GNOME and confirms that the portal dialog appears with no zenity-fallback warning. The PR states this check as unmeasured. It is tracked as future/0326. A later correction to the record: zenity runs only when the portal call itself fails, and a cancelled dialog returns empty with no fallback. So the check reads as: the portal call did not fail.
- **Why:** Not recorded.
- **Lands in:** #807; applied in #809
- **Supersedes:** none

### advlane-3 — the advisories lane's gaps: alarms, coverage, targets and standing reds

- **Date:** 2026-11-04
- **Decided by:** operator
- **Status:** in force
- **Question:** A plan for the advisories lane's gaps raised nine questions: an alarm for when the lane stops running; which lockfiles it scans; whether to add a second advisory feed; response targets; how accepted risks are published; what to do about standing red advisories; whether a red must mean a new finding; and the order of the follow-up work.
- **Decision:** The operator took every recommendation. The arbiter ruled the plan's shape.
  1. A watchdog job in the tracker workflow goes red when the advisories workflow is not active or has no completed run in 48 hours. A reciprocal step in the lane watches the tracker. A deliberate disable shows red daily, with no snooze.
  2. The lane also scans the two out-of-workspace FFI lockfiles (ios/mesh-cert-ffi, macos/proxenos-factor-ffi), and a per-lock policy is written beside the lockfile lists. future/0240 is narrowed to match.
  3. No OSV-Scanner feed. Instead, cargo-deny reports every unsound advisory in the root and ee configs, and every Dependabot dismissal has a deny.toml entry or a stated reason. A manual OSV cross-check runs at each release.
  4. Response targets as proposed. Critical: triage in 1 day, fix within 3 days of a fixed release. High: 2 and 7 days. Medium: 3 and 14 days. Low and Notice: 7 and 30 days, or a ruled ignore. An unscored RustSec advisory counts as Medium. Unmaintained, unsound and yanked count as Notice. The 1-day Critical triage relies on the arbiter acting as the operator's delegate while the operator is away. The wording is posture text, drafted at the build PR.
  5. The accepted-risk table stays internal. OpenVEX goes on the go-public checklist.
  6. Standing reds:
     - The zvariant family (RUSTSEC-2026-0370, -0371, -0372) ends with a lock-only bump of tauri-plugin-dialog to 2.8.4 (rfd 0.17.2, no zbus), not with ignores.
     - deepmerge (GHSA-gcqx-w48m-w2h4) gets a ruled ignore. Its trigger is a vite-plugin-svelte release without deepmerge, or a patched deepmerge.
     - RUSTSEC-2026-0387 gets a ruled ignore. Its trigger is ssh-key 0.7 going stable. No hand-written ECDSA decoder is built (owed t9/30).
  7. A red must mean new. Every finding leaves the red set within its target, by a fix or a ruled ignore. The watchdog also goes red after 7 consecutive red runs.
  8. The adversarial drill against the autofix artifact is its own later piece of work, after the artifact-action bump.
  9. The artifact actions' Node 20 target is filed as owed t9/31. The repo-wide pin bump is its own later PR.
- **Why:**
  - The 48-hour limit comes from the lane's measured run history.
  - On every lockfile, OSV-Scanner found nothing beyond cargo-deny with unsound advisories on, and it raised false positives on entries that are never built.
  - 51 of 70 lane runs were red, so a red carried no signal.
  - The dialog bump was measured to remove every zvariant crate.
  - No dependency change removes deepmerge.
  - Dropping ssh-key's curve features would break ECDSA host-key verification. Keeping it working would take new signature-parsing code in a security verify path.
- **Lands in:** #806; applied in #807
- **Supersedes:** rr-crypto-bigint-1 (in part: leaving the ssh-key residual reported)

### grant-plane-27 — the spike crate declares every binary

- **Date:** 2026-11-04
- **Decided by:** operator
- **Status:** in force
- **Question:** The gate-scope pin read only src/bin/*.rs. A future src/bin/<dir>/main.rs or src/main.rs would be picked up by cargo's automatic discovery, ungated and unseen by the pin. No such file existed. File an owed item, record a residual, or fix it in this PR past the review cap?
- **Decision:** Fix it in #808, with the review cap reset for this one fix. The spike's Cargo.toml turns automatic binary discovery off, and the pin checks that setting and then each declared binary, instead of walking src/bin. A fresh splice batch proves the pin, including that an undeclared binary file does not build.
- **Why:** Not recorded. The builder and the arbiter had both recommended an owed item.
- **Lands in:** #808
- **Supersedes:** none

### grant-plane-25 — the historical harness binaries build only behind a feature

- **Date:** 2026-11-04
- **Decided by:** operator
- **Status:** in force
- **Question:** An integration test builds every binary of its package, so the spike-pins step compiled all 14 spike binaries. A shared-crate change that broke one of the 12 historical harness binaries would red every PR's linux lane and the gate. grant-plane-23 corrected only the comments. Keep that cost, gate the harness binaries behind a feature, or keep it and file an owed item?
- **Decision:** Gate them. The 12 non-pin binaries declare a required `harness` feature, so the step builds only the library, mesh-root and coord-publish, and a historical harness builds with `--features harness`. The step's splice is re-run, the comments are corrected to match, and owed t13/51 gains a dated line. This replaces grant-plane-23's acceptance of the cost.
- **Why:** The step exists to guard the pins, not dead harnesses, and t13/51 already records those harnesses as predating coord-publish's stated baseline.
- **Lands in:** #808
- **Supersedes:** grant-plane-23 (in part: its acceptance of the harness binaries' build cost)

### grant-plane-24 — the attended fsn1 voucher check is a release gate

- **Date:** 2026-11-04
- **Decided by:** operator
- **Status:** in force
- **Question:** #808 files future/0327. Its texts add to the release gate, so the operator approves them as exact text: the Gate RELEASE line in the release-readiness PRD's Appendix B, the future's title, and its Blocking summary.
- **Decision:** All three accepted as drafted. coord-publish's `--voucher` is unproven against the real fsn1. Before coord-publish is relied on for an fsn1 revocation, one attended operator window runs `coord-publish fetch` with the operator's voucher and records the result line. Until then, the ceremony runbook's fsn1 step falls back to the boot-file copy and records the failure. Gate RELEASE, under REL-9.
- **Why:** Not recorded.
- **Lands in:** #808
- **Supersedes:** none

### grant-plane-23 — an exit-0 publish still refreshes fsn1's boot file

- **Date:** 2026-11-04
- **Decided by:** operator
- **Status:** partly superseded by grant-plane-25
- **Question:** #808's xhigh review found two problems. F1: the runbook told the operator to skip step 2's boot-file refresh on exit 0, so fsn1 would restart onto a file missing the new epoch and strand an added member. F2: the spike-pins step's comments claimed a dead experiment binary could not red it, but an integration test builds every binary of its package.
- **Decision:**
  1. F1, the operator: on exit 0 with no revocation line, nothing was taken away, but step 2 still runs, because fsn1 restarts onto its boot file and that file must hold every epoch. Step 3 follows.
  2. F2, the arbiter: the comments are corrected, and a rotting harness binary reds the step. grant-plane-25 later removed that cost.
  3. The arbiter's other rulings:
     - The not-older refusal exits 2, as the runbook says.
     - Each created file is recorded right after it is created.
     - `--adopt` back-fills missing public files again.
     - `fetch` refuses `--target`.
     - #808 files future/0327 itself.
- **Why:** For F1, skipping the refresh strands an added member, and the runbook's own checklist contradicted the bullet. For F2, the claim was false.
- **Lands in:** #808
- **Supersedes:** none

### grant-plane-21 — the ceremony runbook runs coord-publish for fsn1

- **Date:** 2026-11-04
- **Decided by:** operator
- **Status:** in force
- **Question:** The REL-9 line says future/0056 item 5 (the revocation warning) is resolved. But the warning fires only when someone runs coord-publish, and nothing on the ceremony path runs it. A real ceremony could still revoke a device and skip the boot-file refresh with no warning. Add a runbook step, reword the line, or both?
- **Decision:** Add a runbook step in this PR, and the REL-9 line stands. The operator then accepted the runbook text. In docs/prds/gortyn/phase-1-grant-ceremony-runbook.md, §6's fsn1 paragraph becomes:
  1. Run `coord-publish publish` with `--previous` set to the snapshot fsn1's boot file holds, plus `--target hosted`, `--voucher` and `--policy production`, and read its exit code.
  2. Install the boot file, with no reload and no restart.
  3. Re-run with `--durable-confirmed`.

  A fallback line covers the case until future/0327 is proven. §7's checklist confirms that the boot file holds the new epoch and that the confirming re-run exited 0.
- **Why:** The old step's reload clears every tenant's epoch floors on fsn1, and once a publish has installed the epoch the reload is never needed.
- **Lands in:** #808
- **Supersedes:** none

### grant-plane-19 — the voucher path is proven against a local gated relay

- **Date:** 2026-11-04
- **Decided by:** arbiter
- **Status:** in force
- **Question:** coord-publish's `--voucher` (in scope by grant-plane-3) had never crossed a relay that checks vouchers, because the hermetic tests reached the coordinator directly. Prove it with a hermetic test through a real entitlement-gated relay, prove it in an attended fsn1 window, or owe it?
- **Decision:** The hermetic test now, as its own commit. A local entitlement-gated relay is built from agora's public APIs. With a voucher the publish installs; without one the relay denies it for a missing voucher. A splice proves the test, and it runs in the spike-pins step. The attended fsn1 check becomes a release-checklist item, later filed as future/0327 (grant-plane-24). If the local rig could not be rebuilt within the stated scope, the builder was to stop and report rather than widen the scope.
- **Why:** Until then, the boot-file copy was the only proven durable step for fsn1, and a hermetic test runs in the gate.
- **Lands in:** #808
- **Supersedes:** none

### grant-plane-18 — the restart window is an accepted release risk; 0056 stays open

- **Date:** 2026-11-04
- **Decided by:** operator
- **Status:** in force
- **Question:** Two texts. (1) The exact REL-9 accepted-risk line for owed t13/48 in the release-readiness PRD's Appendix B. (2) Whether future/0056 should be marked Resolved, given that only its items 1 and 5 gate REL-9 and items 2–4 and 6 are not built.
- **Decision:**
  1. The drafted line is approved as the operator's wording, with the record name T13l substituted. It states that a revoked device can be admitted again after an agora restart, until a member of both its old and the current epoch reconnects, and it gives the measured and derived figures.
  2. future/0056 stays Open, with a dated note: items 1 and 5 are resolved by T13l (PR #808); items 2–4 and 6 stay open and do not gate the release.
- **Why:** Not recorded.
- **Lands in:** #808
- **Supersedes:** none

### grant-plane-17 — the ceremony tools' pins run in the gate and CI

- **Date:** 2026-11-04
- **Decided by:** operator
- **Status:** in force
- **Question:** None of #808's spike pins ran in the gate or CI. Both only run `cargo check` on the spike. The pins cover the `--mint`/`--adopt` refusals, the revocation exit 4, the `--target` and `--no-previous` refusals and the no-reload texts, so a later edit could undo one with every lane green. Add a scoped step, owe it, or move the code into a workspace crate?
- **Decision:** One scoped step, in both scripts/gate.sh and ci.yml, runs exactly the spike's library tests and its two ceremony-tool test targets. The commit states the warm cost, and the PR reports CI's cold cost from its first run. The step is itself proven by a splice: a pin made red must red the step. grant-plane-23 and grant-plane-25 later corrected its scoping.
- **Why:** A pin that no gate runs proves nothing in CI. Moving the code into a workspace crate would fight the spike's quarantine, which keeps iroh's unstable feature out of the root lock.
- **Lands in:** #808
- **Supersedes:** none

### grant-plane-15 — no network-derived stale verdict

- **Date:** 2026-11-04
- **Decided by:** operator
- **Status:** in force
- **Question:** The STALE tightening added under grant-plane-14 (exit 4 when the coordinator answers below `--previous`) is computed from network state, and the run's own install erases that state. A plain retry after the exit 4 lands on exit 0 with no durable step, while the boot file still holds the old epoch.
- **Decision:** Delete the STALE tightening, along with its output-contract line, its docs and its pin. `--previous` stays the operator's statement, which the tool cannot check. What remains is either derived from the two snapshot files (the revocation verdict) or repeats on every re-run (the `--target` refusal, and the `--no-previous` refusal against a newer served epoch).
- **Why:** A verdict that a retry erases does not repeat. Revocation computed from the files repeats on every run.
- **Lands in:** #808
- **Supersedes:** grant-plane-14 (in part: the STALE verdict)

### grant-plane-14 — the previous snapshot is the boot file's

- **Date:** 2026-11-04
- **Decided by:** operator
- **Status:** partly superseded by grant-plane-15
- **Question:** The refusal ruled in grant-plane-12 (refuse when the served epoch lies between `--previous` and the candidate) discarded the one baseline that matters. Take a self-hosted agora booted on epoch 1. Epoch 2 revokes a member, and nobody refreshes the boot file. A publish of epoch 3 with epoch 1 as `--previous` should then warn. Instead the refusal pushed the operator to epoch 2 as the baseline, the diff showed no drop, and the publish exited 0 while the boot file still named the revoked member.
- **Decision:**
  1. `--previous` is defined as the snapshot the boot file holds now (self-hosted), or the last snapshot published (hosted, where the restart window is t13/48's accepted risk).
  2. The served-epoch refusal is removed.
  3. The `--no-previous` refusal against a newer served epoch (grant-plane-13) stays.
  4. Its one added tightening, the STALE verdict, was later deleted by grant-plane-15.
- **Why:** The tool cannot see the boot file, and heuristics on the served epoch only guessed at it. The only correct durability baseline is the snapshot agora restarts onto, and the remaining rule can be checked by hand.
- **Lands in:** #808
- **Supersedes:** grant-plane-12 (in part: the served-epoch refusal)

### grant-plane-13 — a false first-publish claim refuses

- **Date:** 2026-11-04
- **Decided by:** arbiter
- **Status:** in force
- **Question:** Round 1 held that `--no-previous` skips the revocation check by design, because refusing on a newer served epoch would break a genuine first publish to a self-hosted agora. Is that correct, and should it be fixed now, owed, or left?
- **Decision:** Fix now. The claim was wrong. `publish --no-previous` against a coordinator that already serves an epoch refuses with exit 2 before publishing, and tells the operator to pass that snapshot as `--previous`. The refusal has its own pin and splice. The round's kept fixes also count a member re-keyed on its capability key alone as losing its old key.
- **Why:** A self-hosted agora cannot start without a boot snapshot, so a publish to it is never a first publish. `--no-previous` is honest only when the coordinator holds nothing. Otherwise a revoking publish could exit 0 with no durable step. A small minor at the cap is fixed rather than filed.
- **Lands in:** #808
- **Supersedes:** none

### grant-plane-12 — no reload advice after a publish; failed mints clean up

- **Date:** 2026-11-04
- **Decided by:** operator
- **Status:** partly superseded by grant-plane-14
- **Question:** A pre-check found that coord-publish's hosted durable-step text told the relay operator to refresh the boot snapshot and then reload. After an installed publish, the reload does nothing. Worse, a hosted reload clears every tenant's epoch floors, which reopens the replay t13/48 describes. Two minors were found as well: a failed multi-seat mint could leave partial files that a later `--adopt` accepted, and a `--previous` older than the served epoch could hide a dropped member.
- **Decision:** A second fix round with all three fixes:
  1. Both targets' durable-step texts name only the boot-snapshot refresh and say that no reload is needed. The pin asserts that neither target's text advises a reload.
  2. The composer records each file a mint creates and, on a later error, removes exactly those plus the `--out` file. A killed process's partial state is reworded, not fixed.
  3. A refusal when the served epoch lies between `--previous` and the candidate. grant-plane-14 replaced this part; parts 1 and 2 stand.
- **Why:** The reload advice weakened revocation, against the function's own documentation.
- **Lands in:** #808
- **Supersedes:** none

### grant-plane-9 — the agora crate as the spike's dev-dependency

- **Date:** 2026-11-04
- **Decided by:** arbiter
- **Status:** in force
- **Question:** coord-publish has to fetch first, because the hosted relay refuses a publish on an unbound session. Proving that, and the exit-4 path, end to end needs a hosted coordinator in the spike's tests. Options: a path dev-dependency on proxenos-agora, a test-only third install sink, or no end-to-end pin.
- **Decision:** proxenos-agora becomes a path dev-dependency of the spike, and the real coord-publish binary is tested against agora's hosted coordinator. The spike lock's edge-level diff goes in the commit message.
- **Why:** An in-repo path crate adds no external name, and this ruling meets the flag-new-deps rule. A third install sink contradicts ADR 0020's two-implementation seam. Without an end-to-end pin, the fetch-first requirement would stay unpinned in CI.
- **Lands in:** #808
- **Supersedes:** none

### grant-plane-8 — the restarted-relay readmission window: owed item and accepted risk

- **Date:** 2026-11-04
- **Decided by:** operator
- **Status:** in force
- **Question:** A hermetic measurement showed the following. After a hosted relay restart, a device revoked at a later epoch can publish its retained earlier snapshot into the empty slot. It is then admitted again, and a newly added member is stranded, until a member of both epochs re-feeds the current one. A self-hosted agora restarted on a stale boot file does the same. Accept the risk, fix it at ADR level, or file an owed item?
- **Decision:** Both an owed item and an accepted-risk line; nothing is fixed in flight.
  - Owed t13/48 carries the ADR-level fix candidates for the close triage: persist only per-root epoch floors (a number per root hash, no membership), or hold a restarted slot for a period before it accepts a fill.
  - The REL-9 exit carries an accepted-risk line. It states the measured re-feed leg (about 3.4 ms) and the derived window: up to about 105 s per online member of both epochs, and unbounded when no such member is online. The line is posture text in the operator's words.
- **Why:** The exposure needs a relay restart, the revoked device's retained snapshot and its endpoint key. A fix touches agora's RAM-only retention posture, so it is ADR-level.
- **Lands in:** #808
- **Supersedes:** none

### grant-plane-7 — each new seat states mint or adopt

- **Date:** 2026-11-04
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The shape first adopted inside grant-plane-2 used a composer-written provenance marker. That marker fails open for every existing artifacts directory, whose keys were minted before any marker existed.
- **Decision:** Intent is stated per seat. `--new <p>` requires exactly one of two flags:
  - `--mint <p>`: every secret is absent; otherwise the run refuses, naming the file.
  - `--adopt <p>`: every secret is present; otherwise the run refuses, naming the missing one.

  A mixed state refuses loudly on the next run. The no-half-pair claim and the temp-directory rename are dropped. The arbiter ruled this as a shape within the operator's grant-plane-2 ruling, to be asked again if the operator objected.
- **Why:** A marker that is absent from every directory created before it cannot tell an old directory from a fresh one.
- **Lands in:** #808
- **Supersedes:** none

### grant-plane-6 — a panoptest suite for the spike's pins

- **Date:** 2026-11-04
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The discriminate panoptest suite runs over the workspace, but the iroh-mesh spike is its own workspace. A spike pin's splice therefore had no suite to give it a verdict. Register a suite, or cite the command and its run with no verdict?
- **Decision:** One discriminate-spike suite in panoptest.toml runs nextest on the spike's manifest, with the same contract: the splice is expected to fail, and zero tests selected is an instrument error.
- **Why:** The proof standard stays uniform.
- **Lands in:** #808
- **Supersedes:** none

### grant-plane-4 — the composer's key-source logic lives in a new spike module

- **Date:** 2026-11-04
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The composer change for future/0056 item 1 overlaps the beta-2 branch's reviewed rewrite of the spike's mesh_root.rs and ceremony.rs. beta-2 merges main rather than rebasing, and it does not reach main before release. Refactor on main into ceremony.rs, add a new module, or build on beta-2?
- **Decision:** A new spike library module holds the decision logic, and ceremony.rs is untouched. mesh_root.rs is edited only where beta-2 does not touch it, plus three one-line additions that conflict trivially. The commit message names those three as keep-both lines.
- **Why:** A refactor into ceremony.rs would force a hand-resolved conflict inside reviewed code at beta-2's next merge. Building on beta-2 would miss main before release.
- **Lands in:** #808
- **Supersedes:** none

### grant-plane-3 — a revoking publish is loud

- **Date:** 2026-11-04
- **Decided by:** operator
- **Status:** in force
- **Question:** future/0056 item 5. A revoking publish to an agora coordinator is not durable until its boot file is refreshed, and nothing warned the operator. The options were:
  - agora persists accepted snapshots, or a boot-file intake protocol is added (both ADR-level, and both redraw the retention posture);
  - the publish tool itself becomes loud;
  - atomic tooling.

  A second question: is `--voucher` in scope?
- **Decision:** The loud tool, narrowed, with `--voucher <file>` in scope. When the candidate snapshot drops a member, `coord-publish publish` exits with a distinct non-zero code that names the durable step, unless `--durable-confirmed` is passed. The arbiter set the shape within that choice: the diff runs against a required `--previous <snapshot>` or an explicit `--no-previous`, not against the served membership, and the durable-step text depends on the target. Later rulings refined this: grant-plane-12 removed the reload advice, and grant-plane-14 defined `--previous`.
- **Why:**
  - Persistence and an intake protocol are ADR-level.
  - Without `--voucher`, the publisher cannot reach fsn1 at all.
  - A diff against the served membership would be defeated: seats re-feed the new epoch within one poll, so the publish reports already-current and exits 0.
- **Lands in:** #808
- **Supersedes:** none

### grant-plane-2 — the composer never mints a seat key silently

- **Date:** 2026-11-04
- **Decided by:** operator
- **Status:** in force
- **Question:** future/0056 item 1. The ceremony composer's `compose-request --new` silently generated a seat's keys whenever its key files were absent. The options were: take only the seat's public keys; refuse unless minting is asked for; or keep read-or-generate and refuse names that collide with retired directories.
- **Decision:** Refuse unless minting is asked for. Every `--new` seat is validated, including the grants-manifest parse, before any key is written, so a refused or failed run leaves no minted secret. The logic lives in a new spike library module (grant-plane-4), so its pins run as library tests. grant-plane-7 set the per-seat flag shape.
- **Why:** Not recorded beyond the options. Taking public keys only would need a seat-side capability-key read that does not exist, since proxd never mints a capability key. The name guard would need a naming convention the artifacts directory lacks.
- **Lands in:** #808
- **Supersedes:** none

### rr-b20-record-11 — the local home always counts

- **Date:** 2026-11-04
- **Decided by:** operator
- **Status:** in force
- **Question:** #805's review found that passing `--home` dropped the local home directory from both the shortening and the leftover refusal. On a host whose home is not home-shaped (such as `/root`), a local run's path would then be written unrefused, and `--home` had made that the standard route. The review also found the README's "followed by `/` or `\`" broader than the code, which treats a backslash as a separator only on Windows.
- **Decision:**
  1. Operator: the local home is always shortened and always checked, and `--home` adds further homes beside it. The README's `--home` sentence is revised to say so.
  2. Operator: the README's parenthesis now reads: the value itself, or followed by `/`, or by `\` when the path is a drive or UNC path.
  3. Arbiter: the round's other patches land as one fix commit: a fresh non-author splice batch at the fix head, a self-test case for a verbatim Windows home, and dated notes under the closed t9/04 and P3-17 texts. One finding is not changed. The following pre-check added a self-test case that proves the "checked" half.
- **Why:** The `--home` route failed open on a host whose home the home-shaped pattern does not match.
- **Lands in:** #805
- **Supersedes:** rr-b20-record-5 (in part: the local home as a default that `--home` replaces); rr-b20-record-10 (in part: the parenthesis on what may follow the path)

### rr-b20-record-10 — the shortening sentence for decoded values

- **Date:** 2026-11-04
- **Decided by:** operator
- **Status:** partly superseded by rr-b20-record-11
- **Question:** rr-b20-record-9's structural fix changes how the verdicts tool shortens paths, so the evidence README's operator-approved shortening sentence no longer describes it. What replaces it, and are its two behaviour changes accepted?
- **Decision:** The replacement sentence is accepted as proposed. The bytes are panoptest's, minified, except the strings that are shortened. Each string is read as its decoded value. The run's worktree root becomes `<worktree>` and the home directory `~` only where it is the value's whole leading path (the value itself, or followed by a separator), at the value's start, after `panoptest:`, or after one `--flag=`. A shortened string is re-encoded, and every other byte is left as panoptest wrote it. Any other occurrence (a path inside a longer one, a sibling, or a path after a space or other text) is refused, not rewritten, and so is a line that still holds the root, the home or any other home directory afterwards. Such a run is re-run from a differently named tree. Two behaviour changes are accepted with it:
  1. A path after a space, which used to be shortened, is now refused.
  2. A root or home spelled with JSON's escaped slash, which used to be refused, is now shortened, since it decodes to the same value.
- **Why:** A space in a directory name cannot be told apart from prose, and the escaped spelling is the same decoded value.
- **Lands in:** #805
- **Supersedes:** rr-cited-run-verdicts-15

### rr-b20-record-9 — shorten decoded values not the JSON text

- **Date:** 2026-11-04
- **Decided by:** operator
- **Status:** in force
- **Question:** The pre-check found the third text-level boundary in #805 still bypassable. A drive letter after `;`, `,`, `(` or a newline still shortened, as did a home after a `:` inside a Unix directory name. The class was already on main, which had no boundary at all. Revert to the plain `--home` tool and owe the whole class, adopt the narrowest text rule, or build the structural fix now?
- **Decision:** The structural fix now: shorten decoded string values with a path-aware prefix check, not the JSON text. Conditions:
  - It is one commit on top, and the four earlier fix commits stay in history, superseded.
  - Self-test cases cover every measured shape, and the fail-closed ones assert a refusal.
  - The T13k record is re-collected byte-identical, and the commit says so.
  - A fresh verifier's splice proves it.
  - The README replacement is drafted for the operator's exact words before the commit (rr-b20-record-10).
  - Owed t13/50 stays filed at low as the class record, with a dated note that the commit implements this fix.
- **Why:** Every boundary character a text rule admits (`:`, whitespace, `=`) is legal inside a Unix path, so a text-level boundary can always be bypassed.
- **Lands in:** #805
- **Supersedes:** rr-b20-record-8; rr-cited-run-verdicts-8 (in part: the boundary-aware text shortening)

### rr-b20-record-5 — verdicts takes a repeatable home flag

- **Date:** 2026-11-04
- **Decided by:** arbiter
- **Status:** partly superseded by rr-b20-record-11
- **Question:** The T13k record cites runs from two hosts. `evidence.mjs verdicts` shortened one home directory and refused any other home-shaped string, so no single run of the tool could write the record's verdicts file. Fix the tool in this PR, fix it in a separate PR first, or cite one host only?
- **Decision:**
  1. Arbiter: in this PR, before the record commit, `verdicts` gains `--home <path>`, repeatable, defaulting to the local home. It comes with a two-host self-test case, and a non-author splice proves that case.
  2. Operator: the README sentence is accepted as proposed. It says each `--home` names a home directory to shorten, for a record whose runs come from more than one host, and every other home-shaped string is still refused.
  3. Arbiter: owed t13/47 stays open, narrowed. `--home` replaces the earlier environment-variable stopgap as the disclosed workaround, and the item's substance is unchanged.
- **Why:** A separate tool PR would need its own merge first. Writing one host's verdicts is impossible, because the tool writes nothing when an id is missing. Citing one host contradicts the record-form ruling (rr-b20-record-2).
- **Lands in:** #805
- **Supersedes:** none

### rr-crypto-bigint-5 — a bans guard pins the 0387 route to ssh-key

- **Date:** 2026-11-04
- **Decided by:** operator
- **Status:** in force
- **Question:** A deny.toml advisory ignore is keyed by id only, so the ruled RUSTSEC-2026-0387 ignore silences every route to crypto-bigint 0.5.5. A later change that pulled 0.5.5 back onto a secret-key path would stay quiet, because cargo-deny warns when an ignore stops matching, never when it starts matching somewhere new. Add a config guard, add a reviewer rule, or leave it?
- **Decision:** Add the guard as its own commit:
  - deny.toml's `[bans]` allows the 0.13 curve stack only along the accepted route: p256, p384 and p521 0.13 only under ssh-key, ecdsa and primeorder only under those curves, elliptic-curve 0.13 only under them, and crypto-bigint 0.5 only under elliptic-curve.
  - CI's cargo-deny step also checks bans.
  - A PR adding a new 0.13 route then fails CI and must move to 0.14 or widen the guard in a reviewed deny.toml change.
  - The commit states the measured control (a changed wrapper fails bans) and the assumption that the CI's cargo-deny version parses the same syntax.
  - Owed t9/30 and the posture row say that the guard and the ignore go together and are removed together at ssh-key 0.7.
- **Why:** Without the guard, the ignore would hide a new route onto a secret-key path. Not caught: new secret-key use of ssh-key's own ECDSA signing.
- **Lands in:** #807
- **Supersedes:** none

### rr-crypto-bigint-4 — the 0387 ignore's reason line

- **Date:** 2026-11-04
- **Decided by:** operator
- **Status:** in force
- **Question:** #807's commit that rules the RUSTSEC-2026-0387 ignore carries a deny.toml reason line in the operator's words and an advisory-table row. What does the line say, and where does the row go?
- **Decision:**
  1. The reason line is accepted as drafted, with a session label removed. It records an accepted risk: crypto-bigint 0.5.5's timing issue reaches the tree only through ssh-key 0.6.7's 0.13 curves under the SSH agent broker, which only parses and verifies host keys (public data); every secret-key path is on the 0.14 curves; revisit at ssh-key 0.7 stable (owed t9/30); the full row is in the release-engineering follow-ups' advisory table.
  2. The builder places the advisory-table row in the same commit, and the PR number goes into the row's ruling cell once the PR exists.
  3. The arbiter approved the PR's other seven commit messages.
- **Why:** Not recorded.
- **Lands in:** #807
- **Supersedes:** none

### rr-crypto-bigint-3 — entitlementd on x509-cert 0.3 and the AsyncFd migration

- **Date:** 2026-11-04
- **Decided by:** operator
- **Status:** in force
- **Question:** Two build findings under the 0.14 curve bump. (1) Moving the ee workspace's p384 to 0.14 broke entitlementd's test helper, which builds a fake P-384 certificate chain with x509-cert 0.2. Move ee to x509-cert 0.3, keep ee's p384 at 0.13 (verify-only), or add a test-only trait adapter? (2) tokio 1.53.3 deprecates `AsyncFd::new` and `with_interest`, which six sites call, and clippy's deny-warnings fails the gate on them.
- **Decision:**
  1. Operator: ee moves to x509-cert 0.3 in one more commit in the crypto family. The JWS chain verifier's existing tests are the guard, and the commit message names them. ee then loses crypto-bigint 0.5.5 entirely.
  2. Arbiter: the tokio commit moves the sites to the `unsafe` `register` calls, each with a `// SAFETY:` comment on fd ownership. Behaviour is identical, since the safe constructor is that same call. The Firecracker site is the exception: the VM-backends rules allow no `unsafe` there beyond the one `pre_exec`, so it keeps the safe `with_interest` under an allow-deprecated attribute, with a comment on why the register contract holds.
  3. Arbiter: a measurement is ordered: drop ssh-key's explicit curve features, with a broker-side SEC1 parse, to see whether 0.5.5 leaves the root and the broker's fuzz lock.
- **Why:** For (1), x509-cert 0.3 is already the root's version, and it removes the advisory from ee instead of leaving a verify-only route. For (2), the safe constructor is the same call underneath, and the Firecracker exception follows that backend's unsafe rule.
- **Lands in:** #807
- **Supersedes:** none

### rr-crypto-bigint-1 — the p256 family moves to 0.14

- **Date:** 2026-11-04
- **Decided by:** operator
- **Status:** partly superseded by advlane-3
- **Question:** RUSTSEC-2026-0387 (crypto-bigint 0.5.5) reached all nine tracked lockfiles through the 0.13 p256, p384 and p521 crates. The only shipped secret-key work was entitlementd's two signing keys, and every seat-side path only verifies or parses. The routes:
  - R2: move the curves to 0.14 wherever declared, with ssh-key staying 0.6.7;
  - R1: R2 plus a pre-release ssh-key;
  - R3: a forked crypto-bigint with the fix backported;
  - R4: an accepted-risk ignore and no code.

  A second question: what happens to the remaining 0.5.5 route through ssh-key?
- **Decision:**
  1. R2. p256, p384 and p521 move to 0.14 everywhere they are declared, and ssh-key stays 0.6.7. The RFC 6979 vectors prove that no signed byte changes; a changed vector is a stop. Lock diffs are reviewed edge by edge.
  2. The residual route through ssh-key (verify-only host keys in the SSH agent broker) stays reported, not ignored, until ssh-key 0.7 is stable, and owed t9/30 tracks it. advlane-3 later replaced this part with a ruled ignore.
  3. The other new Rust advisories (tokio, the zstd family, ctutils) fold into the same PR as separate commits per crate family.
- **Why:** R2 moves both secret keys onto the fixed arithmetic with a small migration, and it clears RUSTSEC-2026-0385 as a side effect. R1 brings pre-release crypto and many new crates into proxd. R3 is a crypto fork the project would have to maintain and review.
- **Lands in:** #807
- **Supersedes:** none

### rr-main-findings-9 — a proof whose verdicts cannot be saved is the operator's call

- **Date:** 2026-11-04
- **Decided by:** operator
- **Status:** in force
- **Question:** #801's F2 restored a closed record's discrimination evidence: G1's three splices, re-run by a fresh verifier. The evidence tool could not write the runs' verdicts. gortyn/phase-3 has no registered record, T13g's cited runs are frozen at its rev, and the tool refused odin's runs over their home-path spelling. Should the PR land a dated note only, or build a new record?
- **Decision:**
  1. The arbiter first ruled a dated note under P3-17 that cites the verifier's run ids and states both reasons the verdicts are not committed, as a disclosed gap, not an exemption. Owed t13/47 records the tool's odin refusal and its stopgap, and the runs were archived until the operator ruled. A new close-text block for unnumbered findings was rejected while the operator was away.
  2. After #801 merged, the operator reversed that reading. The results land in a small follow-up PR with a registered record (T13k), and the verdicts are written, odin's under the stopgap.
  3. The arbiter took the reversal as a standing reading: whether a proof whose verdicts cannot be saved may stand is the operator's call, whether or not a registry entry exists to exempt.
- **Why:** Not recorded for the reversal.
- **Lands in:** #801; applied in #805
- **Supersedes:** none

### rr-process-8 — a record PR dropped for an index collision returns without a new ruling

- **Date:** 2026-11-04
- **Decided by:** arbiter
- **Status:** in force
- **Question:** Record-bearing PRs share an index: `results/evidence-registry.json` and the README's close-text region. When one is dropped from the merge queue because another landed first, each case cost a signed merge of main, a ruling and a new final head. On the operator's pick in rr-process-7, what does such a PR need in order to return to the queue?
- **Decision:** A standing ruling. The PR returns without a fresh arbiter ruling when all six conditions hold:
  1. A signed merge of origin/main into the dropped head, whose only hand resolution is the union of the colliding index lines, with the landed entry first.
  2. Its diff against `git merge-tree --write-tree <main> <head>` touches only the colliding files.
  3. No new review: no code changes, and the review cap is untouched.
  4. `evidence.mjs validate`, `evidence.mjs touched origin/main <merge head>` and `tracker.mjs lint` exit 0 on the merge head.
  5. The merge commit's message names the files and the union order, and it reaches the arbiter before the push.
  6. The builder's new final-head report shows the resolution's diffs against both parents and the three check results.

  The record stays at its pinned rev, with no rebuild and no `Re-verified` trailer, and merge words the operator already gave carry over. If any condition fails, a normal ruling applies. Pair enqueues are still proposed when two record PRs are green together.
- **Why:** Not recorded beyond the precedents it generalizes, the same merges on #787 and #804.
- **Lands in:** #808
- **Supersedes:** none

### rr-process-7 — index collisions between record PRs get a standing ruling and a tool change

- **Date:** 2026-11-04
- **Decided by:** operator
- **Status:** in force
- **Question:** Every record-bearing PR appends to the same evidence registry file and the same close-text region of the results README, so record PRs collide in the merge queue. Each collision so far (#787, #804) cost a signed merge of main, a ruling, the pre-push lanes, CI and a new final head, and several more record PRs were coming. Change the tool so appends never share a line, pre-approve the known merge shape, or both?
- **Decision:** Both.
  1. A standing ruling pre-approves the union-only merge of main under stated conditions, so a collision costs the lanes and CI but no fresh ruling. That ruling is rr-process-8.
  2. The evidence tool is to read a per-record registry directory, one file per record, so registry appends never collide. It is its own later PR, and the registry grammar's README wording goes to the operator at its plan.
- **Why:** The shared file guarantees collisions between record PRs. The tool change removes the registry collision but not the README one, which the standing ruling covers.
- **Lands in:** #808 (the standing ruling's first use); the tool change has not landed
- **Supersedes:** none

### rr-refusal-legibility-17 — a record re-proves every splice whose site changed before its rev

- **Date:** 2026-11-04
- **Decided by:** arbiter
- **Status:** in force
- **Question:** B16 brought two plans: #812's evidence record (T13m) and the cold takes that test whether agents act on the refusal reasons. Must the takes land before #812 merges? While the record was drafted, a review-round refactor turned out to have changed code inside several splice sites after their batches ran.
- **Decision:**
  1. The record plan proceeds. A dry run comes first, and a refusal over mixed home spellings stops the work for a ruling.
  2. The cold-take design and its rubric are accepted and frozen as written. The task prompt's and the rubric's hashes are reported before any take.
  3. The operator chose to merge #812 after T13m. The cold takes follow as their own later record, and a failed take opens Layer 2 as a separate PR.
  4. A splice run proves the code at its own head. Before a record is built, every splice site is diffed between its batch head and the record's pinned head. A splice whose site changed is re-proved at the pinned head by a fresh verifier against frozen predictions, and its old runs are cited as superseded, never dropped. The unit is the site, meaning the functions the patch touches. A change elsewhere in the file is the trigger to look; an inert one is disclosed, not re-proved.

  Other parts of the same record concern distribution and company records and are not summarized here.
- **Why:** A splice proof is about the code at the pinned head. The takes decide only Layer 2, a separate PR, and #812's clauses stand on their own; release stays gated by future/0214 and REL-9 either way.
- **Lands in:** #812
- **Supersedes:** none

### rr-refusal-legibility-16 — the network denial glosses and the egress normative lines are the operator's words

- **Date:** 2026-11-04
- **Decided by:** operator
- **Status:** in force
- **Question:** #812's normative wording had been held back until the operator ruled the text: the 16 network denial glosses, a CLAUDE.md bullet on the egress refusal, and the invariants.md lines on the refusal, the notice and its tag.
- **Decision:** The operator accepted a technical writer's rewrite of the 16 glosses, fact-checked by the builder with one row corrected, and the normative lines as proposed. They land in one commit: the glosses in proxenos-audit, with a test that holds them verbatim; a three-line CLAUDE.md bullet beside the unchanged egress bullet; and the invariants.md blocks. Operator-approved wording lands without a review round of its own. The arbiter approved the commit with one edit: the message paraphrases the operator instead of quoting.
- **Why:** Not recorded for the text. The message edit follows the standing rule that public text paraphrases the operator.
- **Lands in:** #812
- **Supersedes:** none

### rr-refusal-legibility-12 — HCS gets no egress refusal file yet, so its refusals carry no pointer

- **Date:** 2026-11-04
- **Decided by:** operator
- **Status:** in force
- **Question:** rr-refusal-legibility-1 wired the egress notice to HCS by a backend edit. A local review then found that the HCS guest cannot hold the file: its root disk is read-only with no /run/proxenos, and its kernel command line carries no run-dir tmpfs. Every HCS refusal would point at a file that does not exist. Give HCS a run dir in this PR, or leave HCS without the file for now?
- **Decision:**
  1. No file on HCS in this PR. HCS registers no notice slot, and its refusals carry the reason with no `why:` pointer. The proxy reads, per sandbox, whether the notice can be delivered.
  2. Giving HCS a run dir is owed t13/52: bake the dir into the Windows root, add the tmpfs token to the command line, rebuild the guest image, and prove it live.
  3. A live HCS run on mjolnir proves that the reason is present and the pointer absent.
  4. The arbiter accepted a related minor with a residual line in the record: each listed SSH key's comment is longer, so the identities answer fits fewer keys under its frame ceiling.
- **Why:** The HCS image is mjolnir-only, and its rebuild would widen the PR.
- **Lands in:** #812
- **Supersedes:** rr-refusal-legibility-1 (in part: the notice on HCS)

### rr-refusal-legibility-1 — egress and SSH refusals name their reason in band

- **Date:** 2026-11-04
- **Decided by:** operator
- **Status:** partly superseded by rr-refusal-legibility-12
- **Question:** B16's plan for future/0214 Layer 1 makes egress and SSH refusals legible inside a sandbox. Its open questions: one PR or several; the form of an egress refusal's status line; how `.mesh` refusals read; which reasons are exposed; how the notice reaches the VM tiers; where the SSH pointer appears; and two named gaps.
- **Decision:** The arbiter greenlit the plan's shape, and the operator ruled each question as recommended:
  1. One PR.
  2. An egress refusal reads `403 Forbidden (proxenos: <reason>; why: /run/proxenos/egress-refusal)`, with no body, and every reason has a gloss. `--egress-connect` is unchanged.
  3. A `.mesh` refusal carries a bare token such as `mesh_target_refused`, from a closed vocabulary, with no audit field and no new reason string.
  4. All 12 reasons are exposed, as registered.
  5. The egress notice file has a fixed grammar and reaches VM guests on a new control-frame tag 21. A live HCS run on mjolnir was added to the plan.
  6. The SSH pointer rides every listed key at every posture, at the local door only. The tenant and forwarding doors stay byte-identical.
  7. One named gap is accepted with a residual line. For the other, the guarantee is reworded now, and an owed item carries the real fix: a non-root workload or in-guest landlock on AVF and HCS, with /run/proxenos out of the writable set.
  8. The normative lines and the glosses come later as exact wording, and the operator's words land before any of them do.
- **Why:** Not recorded.
- **Lands in:** #812
- **Supersedes:** none

### rr-avf-harness-image-21 — the post-start check claims a held file

- **Date:** 2026-11-03
- **Decided by:** operator
- **Status:** in force
- **Question:** The AVF carve-out text approved under rr-avf-harness-image-16 said proxd confirms after the start that the framework holds the judged file. The check only sees that some process holds the judged file's lock. Should the invariant and the VM-backends headline say less?
- **Decision:** In both the invariants.md AVF sentence and the VM-backends headline, the clause now says proxd confirms after the start that the judged file is held: by the framework, unless a same-uid process holds its descriptor, which is #804's recorded residual. This replaces one clause of the text approved under rr-avf-harness-image-16. The code doc had already been narrowed the same way.
- **Why:** A lock conflict proves that something holds the file. It does not prove which process.
- **Lands in:** #804
- **Supersedes:** rr-avf-harness-image-16 (in part: the claim that the framework holds the judged file)

### rr-avf-harness-image-18 — the never-release bullet points at the AVF carve-out

- **Date:** 2026-11-03
- **Decided by:** operator
- **Status:** in force
- **Question:** After AVF's carve-outs landed, a separate normative bullet still said a host never releases the image's lock or the VM's ACE before an observed VM stop. Should it point at the AVF exception?
- **Decision:** The bullet gains one clause: on AVF, proxd's pre-check lock is released before the attach and the framework's own lock covers the run, per the carve-out above (owed t4/16). It landed in a follow-up docs commit before the PR's final head.
- **Why:** As written, the bullet contradicted AVF's as-built release-before-attach.
- **Lands in:** #804
- **Supersedes:** none

### rr-avf-harness-image-16 — the AVF carve-outs in the harness image invariant

- **Date:** 2026-11-03
- **Decided by:** operator
- **Status:** partly superseded by rr-avf-harness-image-21
- **Question:** The harness image invariant said the image's lock is never released before an observed stop and named HCS as the only container-parse exception, and the VM-backends rules had no AVF headline. Should AVF's carve-outs be written now or at the switch flip? Separately, should the replaced-image refusal get a new registered discriminant now?
- **Decision:**
  1. Write them now, as drafted. The "one VM writes it at a time" text says that on AVF the pre-check's lock is released before the attach, the framework takes its own lock for the VM's life, and proxd checks the lock after the start (owed t4/16). The "who touches it" text says that on AVF the framework picks the container format from the image's bytes (owed t4/15). The VM-backends rules gain an AVF headline under their maintenance sentence. CLAUDE.md is untouched.
  2. While the switch is off, the replaced-image refusal keeps the existing `avf_start` discriminant. Choosing its own discriminant goes on the flip list.
  3. In the same round the arbiter approved three code fixes: a free lock after start is classed as a backend fault and the refusal message names both possible readings; the root disk's read-only flag gets its own test; and create passes the path it judged to the VM build.
- **Why:** The code is already in the tree, so a reader of the old lock sentence would be misled. The rule file's maintenance sentence says a subtree headline belongs there. And a registered discriminant set should not be appended to while its surface is off.
- **Lands in:** #804
- **Supersedes:** none

### rr-avf-harness-image-10 — the macOS guest rootfs carries e2fsprogs

- **Date:** 2026-11-03
- **Decided by:** operator
- **Status:** in force
- **Question:** The invariant described e2fsprogs in the macOS guest image as a build-time tool that never reaches the packaged image. The harness-image work installs it in the shipped rootfs, so it reaches every macOS guest while the switch is off. Should the invariant be amended, or the install reverted while the switch is off?
- **Decision:** Amend the invariant as drafted. The rootfs stage gains e2fsprogs, because the guest entrypoint formats and checks the recipe's harness image (the Firecracker and Windows guests carry it the same way). The builder stage is described as the rootfs used as the build-time tool image. The edit landed in its own docs commit.
- **Why:** The amendment states the as-built honestly and keeps the live tests as evidence for the security review. Reverting would need a new test-only guest build or leave those tests dark, all to save a small in-guest package. The tools run inside the sandbox VM only and add no host surface.
- **Lands in:** #804
- **Supersedes:** none

### rr-avf-harness-image-5 — content probing keeps the AVF switch off

- **Date:** 2026-11-03
- **Decided by:** operator
- **Status:** in force
- **Question:** The harness image is attached by path. A probe that wrote a complete ASIF container at the image's head showed that Virtualization.framework reads container metadata from the content, so a guest can choose how the host parses its image on the next launch. Should the PR land with the switch off and the finding recorded, or wait for a route that is raw by construction? And should the failing probe test stay?
- **Decision:**
  1. Land with the switch off and the finding recorded. The finding goes to the security review and to an owed item (t4/15). A warrant for an NBD route served by proxd comes to the operator separately, with this evidence.
  2. Keep both probe tests as an opt-in measurement behind `PROXENOS_AVF_FORMAT_PROBE`, outside the AVF gate, with the observed results documented in the record.
  3. No magic-byte denylist was proposed.
- **Why:** Landing off keeps every reviewed piece on main behind the switch with no exposure, and it makes the NBD warrant a decision with the evidence in hand. The probe fails by design, so inside the gate it would block every AVF pre-push run. A denylist is a heuristic that any future format defeats.
- **Lands in:** #804
- **Supersedes:** none

### rr-avf-harness-image-1 — the AVF harness image attach shape

- **Date:** 2026-11-03
- **Decided by:** operator
- **Status:** in force
- **Question:** The plan to attach a recipe's harness image on AVF left four things open: which synchronization and caching modes to use, which route to take on the disk-format question, whether the switch ships on or off, and how proxd confirms that the file it judged is the file attached.
- **Decision:**
  1. Operator: the image attaches with full synchronization and automatic caching, named explicitly. The product's mode enums have only those variants and no default. A test-only fsync row stays test-only, and adding a product variant needs the operator's words.
  2. Operator: attach by path, plus a measurement that writes other container formats' headers into the image. If the framework turns out to choose the format by content, the switch stays off and the question returns to the operator.
  3. Operator: the switch ships off in this PR. A follow-up flips it after the security review.
  4. Arbiter: build the verify-after-start check now. The pre-check keeps its descriptor open but unlocked, and after the VM starts a lock attempt must fail. If the attempt succeeds, the file was swapped, so the create stops and refuses.
- **Why:** The initializer without modes reads back the same values, so a readback test alone cannot catch a dropped mode. Naming the modes explicitly makes them correct by construction against owed t4/09's gate. The verify-after-start check reuses existing mechanism and closes the one gap the security review would otherwise have to raise.
- **Lands in:** #804
- **Supersedes:** none

### rr-cited-run-verdicts-8 — four fail-closed checks on the verdicts files

- **Date:** 2026-11-03
- **Decided by:** operator
- **Status:** partly superseded by rr-b20-record-9
- **Question:** #799's first review raised four design findings against the new verdicts step. Each could be answered with a new check plus a one-clause edit to operator-approved README text, or by rewording only.
- **Decision:**
  1. Operator: all four checks, with their one-clause README edits as drafted:
     - After shortening, any remaining home-shaped path (macOS, Linux, `/var/home`, or a Windows user directory) is refused.
     - `--out` never overwrites an existing file.
     - A verdicts file carried by a closed record is checked line by line, never against its close texts.
     - validate refuses a record name that two scopes both register.
  2. Arbiter: the round's patches. Root and home shortening respects path-component boundaries (later replaced by rr-b20-record-9). The collector reports each line's source. An order check runs when the id sets match. One finding is not changed. The fix commit, its splices and a docs-only re-cite go up in one push, never citing a dirty tree.
- **Why:** Each check is small, fails closed naming the path, file or name, has no hits on main, and makes a README sentence true by construction rather than by convention.
- **Lands in:** #799
- **Supersedes:** rr-cited-run-verdicts-3 (in part: four clauses of the approved texts)

### rr-cited-run-verdicts-3 — the verdicts wording is operator-approved

- **Date:** 2026-11-03
- **Decided by:** operator
- **Status:** partly superseded by rr-cited-run-verdicts-8
- **Question:** #799's code landed with its record-grammar changes flagged as wording pending the operator. Five texts were involved: the evidence README's record grammar, the plan template's Evidence section, and the testing skill's paragraph. Are they approved?
- **Decision:** The five texts stand as drafted. The next commit removes the two flags and cites them as operator-approved wording of 2026-11-03. The arbiter approved the two commit messages before the first push and set the local review to a read-only pre-check.
- **Why:** Not recorded.
- **Lands in:** #799
- **Supersedes:** none

### rr-cited-run-verdicts-1 — cited runs' verdicts travel with their record

- **Date:** 2026-11-03
- **Decided by:** arbiter
- **Status:** in force
- **Question:** Owed t9/04: a record's cited run ids stop resolving once the local verdict store evicts them. A plan proposed copying each cited run's stored verdict into its record. Is the design approved? Separately: should older runs that survive only as raw directories be salvaged, should ids cited only in Re-verified trailers be included, and what is t9/04's fate?
- **Decision:**
  1. Arbiter: `evidence.mjs verdicts --record <name>` writes the record's `verdicts.jsonl` from the live store, or from a raw run directory's metadata, and writes nothing if any id is found nowhere. validate refuses a missing, extra or malformed line for every record outside a frozen set of earlier records, and CI checks presence and shape. Conditions:
     - The self-test covers both sources and every refusal path.
     - After shortening, the collector refuses, not just substitutes, a line that still holds the home directory or the worktree root.
     - One control per splice batch.
     - The new record's own verdicts file is the working proof.
  2. Arbiter: ids cited only in Re-verified trailers are out of scope and filed as owed t9/29.
  3. Operator: t9/04 is Fixed in this PR, with the deviation stated (ids cited before it are grandfathered). The new record is T9v.
  4. Operator: the surviving raw-directory ids are salvaged in one commit: new verdicts files for T13e, T13f, T13h and T8.4, and a separate salvaged file beside T13i's, each with a dated note in its evidence README.
- **Why:** Measured at the plan: of 594 ids cited by 21 records, none was still in a live store and 378 were gone.
- **Lands in:** #799
- **Supersedes:** none

### rr-discriminate-doc-5 — a doctest filter is one non-empty token

- **Date:** 2026-11-03
- **Decided by:** arbiter
- **Status:** in force
- **Question:** libtest splits a doctest filter that contains whitespace into words and selects any match. A two-word filter can therefore select a doctest that was not targeted, and a MET can come from it with a normal-looking counts line. The suite's description of the matched name was also wrong. Refuse such filters, or fix the wording and owe the gap?
- **Decision:** Refuse, in one more commit inside #800's second round. The script prints an INSTRUMENT line and kills itself before cargo runs, both for a filter containing whitespace and for an empty filter. Each case gets a table row, and one splice covers both arms of the guard. The description states the contract: one non-empty token without whitespace, matched as a substring of `<path> - <item> (line N)`, without the compile-fail suffix. The commit carries `Introduced-in: #789`.
- **Why:** A filter that selects an untargeted doctest, or an empty one that runs every doctest, cannot discriminate a targeted splice, and the counts line would hide that.
- **Lands in:** #800
- **Supersedes:** none

### rr-discriminate-doc-3 — every libtest result line counts

- **Date:** 2026-11-03
- **Decided by:** operator
- **Status:** in force
- **Question:** #800's pre-check found two MAJORs. (1) Under edition 2024, rustdoc runs merged and standalone doctests as two libtest passes, which print two result lines, and the script read only the last. A splice that broke only the merged doctest would read VIOLATED even though a test failed. (2) In the table suite, a SIGKILL death and a plain exit with code 137 looked the same, so a rewrite to an exit code would pass every row while panoptest recorded VIOLATED. Fix both here, fix only (2) and owe (1), or something else?
- **Decision:** Fix both in #800 as one round-1 commit. The script sums the passed and failed counts over every result line, and an unparsable line is an instrument fault. The table suite runs the script in a subprocess where a signal death is distinguishable, and its instrument rows assert death by signal 9. A fresh verifier re-runs the live proof at the final head, with a splice for each new pin.
- **Why:** The instrument this PR rewrites would otherwise ship with a known-wrong counts line, and both fixes are small with a splice each. No cited run was affected, since each had one result line.
- **Lands in:** #800
- **Supersedes:** none

### rr-discriminate-doc-1 — a doctest instrument fault kills itself

- **Date:** 2026-11-03
- **Decided by:** arbiter
- **Status:** partly superseded by rr-pii-c3-declared-1
- **Question:** The discriminate-doc panoptest suite marked an instrument fault with an exit code of 3 and an INSTRUMENT line, which panoptest's generic parser recorded as VIOLATED, the same verdict as a real control. Fix it in the repo by restructuring the command, add an exit-code option to panoptest, or switch parsers?
- **Decision:** The in-repo restructure. The suite's inline shell moves to scripts/discriminate-doc.sh. On a fault it prints the INSTRUMENT line, then kills itself with SIGKILL, so panoptest's weak-parse arm with no exit code records an instrument error. Conditions:
  - The consequences are stated in the suite description, the testing skill and the PR's residuals: the reason recorded is a tool error rather than zero-selected, and the fix is Unix-only.
  - The panoptest option is named as the proper upstream form, for the operator to take or leave. No proxenos owed item is filed for a panoptest limitation.
  - The proof shows the instrument firing. The committed table suite shows the pre-fix rows reading exit 3 and the post-fix rows dying by signal. Four live runs show the INSTRUMENT line in the stored output, and one control is VIOLATED.
  - One commit carries the fix, with `Introduced-in:` naming the PR that added the exit-3 shape.
- **Why:** It is the kickoff's own command-restructure candidate: reversible and in-repo. A panoptest change would need the operator's words.
- **Lands in:** #800
- **Supersedes:** none

### rr-main-findings-3 — the egress-bounds checklist bullet splits into time and count

- **Date:** 2026-11-03
- **Decided by:** operator
- **Status:** in force
- **Question:** The CLAUDE.md text approved for F6 ("Egress is bounded three times") could not land as approved. It wraps to five lines, over the lint's four-line cap for a checklist bullet, and its unchanged tail made the `.mesh` limit a fourth bound. Trim it to one bullet, split it into two, or keep "bounded twice"?
- **Decision:** Split it into two three-line bullets, using the texts the builder drafted, verbatim: one for the time bounds before the decision, one for the count bounds. Every clause is kept. The invariants.md texts had already landed verbatim.
- **Why:** Splitting is the lint's own remedy, and it is the only option that keeps the permit property (rr-main-findings-2) in the headline. Trimming would drop the measurement and the backend count. Keeping "twice" would leave the headline false against the code.
- **Lands in:** #801
- **Supersedes:** rr-main-findings-1 (in part: its approved CLAUDE.md bullet text)

### rr-main-findings-2 — the resolution deadline keeps the permit through the lookup

- **Date:** 2026-11-03
- **Decided by:** operator
- **Status:** in force
- **Question:** F6's deadline value came back after measurement. On odin's production resolver path, a silent upstream blocks a lookup for about 120 s. tokio runs the lookup on its blocking pool, and today the egress permits also cap concurrent lookups at 256. A 30 s deadline that frees the permit would let a flooding sandbox reach about 1024 lookups, filling the 512-thread pool that the VM backends, the approval sheet and signing share. Options: (A) free the permit at the deadline; (B) hold it through the lookup; (C) a 125 s backstop; (D) no code change.
- **Decision:** (B). The connection is answered at 30 s, but the permit moves into the lookup and is freed only when the OS resolver returns, so concurrent lookups never exceed the cap, by construction. One approved invariants.md sentence changes to say so. The macOS measurement was still pending, but it cannot lower the bound below the 30 s decision, so the value stands.
- **Why:** (B) is the only option that both bounds the decision and keeps today's bound on lookup threads. Its cost, a permit held for as long as the OS resolver takes, is stated honestly. (A) trades a bounded permit for an unbounded thread pool, which is worse than main. (C) picks a number that never fires. (D) leaves the headline resting on OS budgets.
- **Lands in:** #801
- **Supersedes:** rr-main-findings-1 (in part: the approved shape that freed the permit at the deadline)

### rr-main-findings-1 — the routes for #786's main-code findings and their normative texts

- **Date:** 2026-11-03
- **Decided by:** operator
- **Status:** partly superseded by rr-main-findings-2; rr-main-findings-3
- **Question:** #786's review found eight problems in main's code. The plan proposed a route for each, a 30 s deadline on egress name resolution for F6, four normative texts, and which fixes carry an `Introduced-in` trailer.
- **Decision:**
  1. The operator took the recommended routes. F6, F9, F10, F7 and F5 are fixed. F2's splices are re-authored as patches and re-run, with a dated note. F3 gets a dated note. F8 is not changed.
     - F6: a deadline around the whole resolution. On expiry, the registered `dns_resolution_failed` reason and a 502, with no new reason, kind or tag.
     - F9: the test rig's echo servers and sshd serve only this host's own dial.
     - F10: a recipe update's attenuation judges the destinations its child adds or changes beside its parent.
     - F7: one private admission iterator, with no behaviour change.
  2. The operator approved the four normative texts as drafted, to land with the code: the CLAUDE.md egress bullet, the invariants.md resolution sentence, the §6f clause, and the attenuation sentence. The value is re-posed if a measurement exceeds 30 s.
  3. The arbiter ruled the trailers. F6, F9 and F10 carry `Introduced-in: #787`. F2 and F3 are record corrections, not escapes. The rest are not bugs.
  4. The 30 s value waits on two measurements: odin's systemd-resolved, ruled by the arbiter, and mac-dev's resolver, run by the operator. Windows stays stated as unmeasured.
- **Why:** An unmeasured fact on the production path becomes a measurement, and this one was cheap and reversible.
- **Lands in:** #801
- **Supersedes:** none

### rr-nextest-only-5 — the descriptor-exhaustion decliners are stated exceptions

- **Date:** 2026-11-03
- **Decided by:** operator
- **Status:** in force
- **Question:** #798's delta found that the decliner inventory's opener, which called the decliners courtesy skips unless marked, missed proxenos-sandbox's eleven `NEXTEST`-gated descriptor-exhaustion pins. Each lowers `RLIMIT_NOFILE`, and their claim is the kernel's real EMFILE. Should these and proxenos-ipc's pin, twelve decliners, carry the stated-exception mark that the AVF pair carries?
- **Decision:**
  1. The arbiter approved the simplest fixes, which classify nothing new. The opener goes back to "The decliners:", a clause names the sandbox eleven, the AVF mark stays, and the accept-resilience comment drops its courtesy claim. The contributor wording is reworded, and closed records are not changed. No further review round follows.
  2. The operator ruled that the twelve carry the same stated-exception mark as the AVF pair. The daemon decliners stay unmarked. No owed item is filed. rr-process-4's nextest.toml and testing-skill texts are untouched.
- **Why:** Their claim is a process-wide effect itself, the boundary rr-process-4 drew.
- **Lands in:** #798
- **Supersedes:** none

### rr-nextest-only-3 — the nextest refusal comes before any work, and the contributor docs follow

- **Date:** 2026-11-03
- **Decided by:** arbiter
- **Status:** in force
- **Question:** #798's first review round had nine findings. Three needed a ruling. gate.sh's nextest refusal ran after the lock re-exec. The PR template and CONTRIBUTING still named `cargo test --workspace` as the gate's test step. And the operator's nextest.toml clause saying no CI carve-out carries a hazard pin was false, because `ee/` has a tracing pin that installs a global subscriber.
- **Decision:**
  1. The refusal moves, its words unchanged, to just after the tier selection, before the lock re-exec and any work. This is the avf tier's shape.
  2. The decliner inventory paragraph gets a label, and the exception gets its mark.
  3. The PR template and CONTRIBUTING are fixed in this PR.
  4. The operator reworded the clause: none of the carve-outs carries a `NEXTEST`-gated decliner, and `ee/`'s one tracing pin installs a global subscriber for that reason.
  5. Three findings are not changed: no `GATE:` line on the refusal, the closed records, and a resolved future's record.
- **Why:** The clause as first written was false against the tree. The refusal belongs before any work, in the avf tier's shape.
- **Lands in:** #798
- **Supersedes:** rr-process-4 (in part: the last clause of its nextest.toml text)

### rr-seccomp-20 — the container clone rule keeps its shape after the operand-swap finding

- **Date:** 2026-11-03
- **Decided by:** operator
- **Status:** in force
- **Question:** The plan assumed that writing the container rule's two operands in the wrong order would deny every clone and break fork, so the mistake would fail loudly. The splice runs measured the opposite: with the operands swapped (the order Docker's and runc's JSON profiles use) the loaded rule lets every clone through, namespace flags included, so future/0159 would reopen silently. Keep the rule shape ruled in rr-seccomp-2, or move to an encoding immune to operand order (seven per-bit rules), which needs new code, a new splice batch and a later merge?
- **Decision:** rr-seccomp-2's shape stands. The silent failure mode is named in the code comment and in the close text. The guard is the three Linux-only checks that run on CI's required Linux lane: the shape test, the test that loads the real profile through libcontainer, and the live container probe.
- **Why:** Not recorded.
- **Lands in:** #803
- **Supersedes:** none

### rr-seccomp-16 — the clone3 fallback wording and cosmetic nits on a pinned test

- **Date:** 2026-11-03
- **Decided by:** arbiter
- **Status:** in force
- **Question:** #803's first review raised six findings. Two needed rulings. Byzantion/phase-8's close cites an in-guest run as the proof that glibc's thread creation falls back to `clone`, and this change re-ran no Firecracker guest. And an invariants.md sentence said the guest's `clone3` fallback reaches the allow-listed `clone`, while the text nine lines later forbids moving `clone` back to the flat list.
- **Decision:**
  1. The arbiter: a new entrypoint test loads the production in-guest allow-list in a re-executed child, then starts a thread and a child process, so the fallback is measured rather than assumed. A third splice batch runs at the new head with a fresh verifier and frozen predictions. The closed foundation/phase-4 summary's stale line saying `clone` is allowed gets a one-line dated note. The other findings are answered or patched in one fix commit, followed by one delta.
  2. The operator approved the corrected sentence: the guest tries `clone3` first and falls back to `clone`, which is allowed without a `CLONE_NEW*` flag, only on `ENOSYS`.
  3. A standing arbiter default from this round: a cosmetic nit on a pinned test (a rename, an inlined one-use helper, a redundant import, wrapping) is answered "not changed" at the review cap when the splice batch is otherwise final. It rides only when a behaviour or evidence fix already reopens the batch. The operator may override this default.
- **Why:** The fallback claim rested on a guest run this change did not repeat, and the old sentence contradicted the new rule. Accepting a nit on a pinned test voids the splice batch, which costs a new batch and a gate run.
- **Lands in:** #803
- **Supersedes:** none

### rr-seccomp-12 — the invariants wording for the clone rule

- **Date:** 2026-11-03
- **Decided by:** operator
- **Status:** in force
- **Question:** After odin verified the behaviour (the targeted runs, the full gate and the first splice batch), what does invariants.md say about the new `clone` rule in the container profile and in the in-guest filter?
- **Decision:**
  1. The container profile bullet: only the allow-listed syscalls are permitted, plus `clone` under one argument rule. `clone` is allowed only without a `CLONE_NEW*` flag, through one allow rule on argument 0, a masked-equal test against the namespace flags written in libcontainer 0.6.0's operand order. A fork or a thread passes, and a namespace request falls to the default `EPERM`, as `unshare` does. The in-guest filter carries the same rule. `clone` must not move back to the flat list, and the rule must not be written as a deny rule, because libcontainer drops a rule whose action equals the default. The bullet names its three CI guards.
  2. The in-guest bullet: Filter A allows `clone` only without a `CLONE_NEW*` flag (a 32-bit masked-equal rule against `CLONE_NAMESPACE_FLAGS`), and anything else gets `EPERM`, as on the container tier. That matters most in the guest, because an exec there keeps every capability.
  3. CLAUDE.md is unchanged.
- **Why:** The arbiter's note: the operand order is the fact a later editor is most likely to simplify wrongly, so the invariant names it.
- **Lands in:** #803
- **Supersedes:** none

### rr-seccomp-9 — the non-author verifier fixes the splices and the author runs them

- **Date:** 2026-11-03
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The plan required #803's splices to come from a fresh verifier who did not write the fix. The builder proposed a split. A fresh non-author verifier chooses and writes the splice patches and their predictions first. The author's session then runs them unmodified on odin, because long remote waits stay with the author's session. Is that split allowed?
- **Decision:** Proceed as split, on these conditions:
  1. The predictions and the patches are frozen before the first run, with their sha256 hashes and modification times in the batch header. Any change means a new batch.
  2. Each row of the batch table carries the patch's hash, the verifier's prediction, the run id, the verdict and the selected and failed counts.
  3. Each batch has one control run.
  4. A hash check on the box proves that the spliced tree is the patch's; a mismatch aborts that row.
  5. The close text and the PR body state the split in one sentence.
- **Why:** The independence a splice proof needs lies in what is spliced and what should go red, and the non-author fixes both in files before any run. Running them is mechanical, and each verdict is panoptest's, read from its record.
- **Lands in:** #803
- **Supersedes:** none

### rr-seccomp-5 — a refused namespace clone returns EPERM

- **Date:** 2026-11-03
- **Decided by:** operator
- **Status:** in force
- **Question:** Which errno does a `clone` that carries a namespace flag get from the two seccomp filters?
- **Decision:** `EPERM`.
- **Why:** The option's stated grounds: it is moby's choice, what `unshare` and `setns` already return, and the profile's default action.
- **Lands in:** #803
- **Supersedes:** none

### rr-seccomp-4 — clone leaves both flat lists and one constant holds the namespace mask

- **Date:** 2026-11-03
- **Decided by:** operator
- **Status:** in force
- **Question:** The container profile and the in-guest filter each listed `clone` by name. How do the two filters stay in step on the new namespace restriction?
- **Decision:** As proposed. `clone` is removed from both flat syscall name lists. A public `CLONE_NAMESPACE_FLAGS` constant lives in proxenos-agent-entrypoint, with a Linux test that it equals the OR of libc's seven `CLONE_NEW*` flags. The container profile's literal is bound to that constant through the existing dev-dependency. The `SECCOMP_ALLOWLIST` comment that called the list append-only now says a name leaves the list only by a recorded tightening.
- **Why:** Not recorded.
- **Lands in:** #803
- **Supersedes:** none

### rr-seccomp-3 — the in-guest filter checks clone on its existing entry

- **Date:** 2026-11-03
- **Decided by:** operator
- **Status:** in force
- **Question:** How does the in-guest seccomp filter restrict `clone`: one argument rule on Filter A's existing `clone` entry, or a fourth stacked filter?
- **Decision:** One rule on Filter A's `clone` entry: argument 0, compared as a 32-bit value, is allowed only when no namespace flag is set in it.
- **Why:** Not recorded.
- **Lands in:** #803
- **Supersedes:** none

### rr-seccomp-2 — the container profile allows clone only without a namespace flag

- **Date:** 2026-11-03
- **Decided by:** operator
- **Status:** in force
- **Question:** future/0159: both Linux seccomp filters allowed `clone(2)` with any flags, so a sandboxed process could create namespaces through `clone` even though `unshare` and `setns` were denied. Which rule shape fixes the container profile: moby's (one allow rule on the flags, with everything else falling to the default), a flat allow plus a conditional deny with a non-default errno (which rests on unverified libseccomp behaviour), or seven per-bit rules?
- **Decision:** Moby's shape. `clone` leaves the flat allow rule and gets one allow rule on argument 0 that passes only when no `CLONE_NEW*` flag is set. Anything else falls to the profile's default `EPERM`. No syscall is added, and `clone3` is unchanged.
- **Why:** Not recorded.
- **Lands in:** #803
- **Supersedes:** none

### rr-avf-port-s3-18 — AVF loads the VM backends rules

- **Date:** 2026-11-02
- **Decided by:** operator
- **Status:** in force
- **Question:** #796's final review flagged two things: the VM-backends rule file covers the AVF crate's path but has no AVF headline, and owed t4/09's note read as contradicting itself. Do the fixes ride #796 or a later docs PR?
- **Decision:** The operator first sent the rule-file wording to a later docs PR, then folded both edits into #796 as one more docs commit, with no further review round.
  1. The VM-backends rule file gains a paragraph: macOS AVF loads the file for the shared VM-backend rules, its existing headlines live in CLAUDE.md's checklist, and a new AVF headline goes in the rule file.
  2. t4/09's Gate gains a dated sentence: main attaches no AVF harness image, the full-sync mode it names belongs to the unmerged AVF harness-image branch, and the gate applies when that branch lands.

  The arbiter ruled the round's other findings (replayed record rows, a merged note, a stale Related line).
- **Why:** The rule-file paragraph was worded to agree with the file's own maintenance sentence, which says a new subtree headline goes there.
- **Lands in:** #796
- **Supersedes:** none

### rr-avf-port-s3-15 — cited run verdicts are copied into the record

- **Date:** 2026-11-02
- **Decided by:** operator
- **Status:** in force
- **Question:** The local verdict store keeps only its most recent runs, so run ids cited in records stop resolving, in merged records too. The port's record also left a list of questions that needed live runs and were never answered. How are the record's evidence and these open questions kept?
- **Decision:**
  1. Arbiter: the unanswered live questions become one owed item (t13/44), cited from the record's residuals.
  2. Arbiter: the record lands as two commits, the close texts first and the record built at that commit, because the validator needs the record's revision to contain the close text.
  3. Arbiter: before eviction, every cited run's stored verdict is snapshotted into the record's own evidence directory, and the rows already evicted are re-run at the head with a fresh control.
  4. Operator: the lasting fix is an in-repo step that copies each cited run's verdict into the record's evidence directory, which keeps panoptest generic. That step is owed t9/04's fix. The store's retention limit is not raised as a stopgap.
- **Why:** A deferral found during a phase is an owed item, and residual text alone leaves no ticket. A record's reader should not need a live store on the machine that ran the tests.
- **Lands in:** #796
- **Supersedes:** none

### rr-avf-port-s3-12 — the listener refusal budget is per reason

- **Date:** 2026-11-02
- **Decided by:** operator
- **Status:** in force
- **Question:** The pre-check on commit 5 found that some approved wording did not match the code. The refusal rule said WARN once per listener and then debug, but the code budgets per reason, logs a failed dup at ERROR every time, and logs a receiver dropped at teardown at debug. Two other phrases in the approved pin bullet were read as ambiguous.
- **Decision:**
  1. Operator: the refusal rule becomes per reason. Each reason warns once per listener and then logs at debug, except a failed dup, which logs at ERROR every time, and a receiver already dropped at teardown, which always logs at debug. The pin clause names the per-reason budget tests.
  2. Operator: the pin bullet's "three local fixes" and its "two-syscall gap" stay as approved.
  3. Arbiter: two evidence parentheticals in the pin list are corrected to what the tests actually show: the leak test's destroys run off the VM's queue, and the unsettled-stop test keeps the row active until the poll observes the stop.
- **Why:** A failed dup is the host's own fault, and no budget may quiet it. The rule has to describe the code as built.
- **Lands in:** #796
- **Supersedes:** rr-avf-port-s2-5 (in part: the single WARN-then-debug budget)

### rr-avf-port-s3-10 — the iroh bullet drops arcbox-vz

- **Date:** 2026-11-02
- **Decided by:** operator
- **Status:** in force
- **Question:** The classified sweep for commit 5 found one normative sentence outside the approved wordings. The iroh bullet ends with a parenthetical saying arcbox-vz and p9 share a blind spot, but arcbox-vz is no longer vendored. Should the parenthetical change, or stay as a dated measurement?
- **Decision:** The parenthetical now says only that p9 shares the blind spot. The dated measurement before it is unchanged. The arbiter let seven non-normative edits from the same sweep (comments, future-item headers, NOTICE, the README crate tree) proceed in commit 5.
- **Why:** A rule that names a removed crate is the kind of text rr-avf-port-s2-5 rejected. The dated measurement stays true as written.
- **Lands in:** #796
- **Supersedes:** none

### rr-avf-port-s3-9 — the pin bullet splits at the backlog text

- **Date:** 2026-11-02
- **Decided by:** operator
- **Status:** in force
- **Question:** One approved wording replaced the arcbox-vz pin bullet wholesale. But the per-port backlog text that a second approved wording amended sat inside the same bullet, so applying the first would delete text the second keeps. Should the bullet be split, replaced wholesale, or split with the old text untouched?
- **Decision:** Split the bullet where the backlog text begins, adding two sentences as drafted: a bold lead stating that the AVF listener backlog is bounded per port, with its gortyn/3.3 reason, and a sentence saying `proxenos-avf` bounds the backlog per port at the depth the consumer passes to listen. The arbiter ruled the split as the shape; the two sentences needed the operator's words.
- **Why:** Every approved word of both wordings survives, and the numbers the tracker checks stay in the invariants. Wholesale replacement would silently drop normative content, and leaving the old text would keep a rule that names the removed vendor.
- **Lands in:** #796
- **Supersedes:** none

### rr-avf-port-s2-14 — paused outranks the destroy stop on every arm

- **Date:** 2026-11-01
- **Decided by:** operator
- **Status:** in force
- **Question:** On the observed-stop arm, a Paused VM that destroy's late stop then stopped records the Paused reason, not Killed 9. Keep the ruled order and test it on that arm, or let destroy's hint outrank Paused, which would reorder all three arms?
- **Decision:** Keep the order Error, Paused, WallClockExceeded (sent), Killed 9, Graceful on all three arms. A fourth rig row tests it on the observed-stop arm, and the module doc states it. In the same round the arbiter ruled the other findings, including an owed item for the orphan terminal event that follows a failed created append (t13/42).
- **Why:** The existing precedence already ranks Paused above the supervisor's own sent stop. Destroy's sent stop is the same kind of daemon stop, so keeping the order is the consistent extension, and the alternative would reorder a ruled table.
- **Lands in:** #796
- **Supersedes:** none

### rr-avf-port-s2-11 — late stop stores wait for the cleanup mutex

- **Date:** 2026-11-01
- **Decided by:** operator
- **Status:** in force
- **Question:** The invariants.md `destroy_signalled` bullet says the flag is stored under the mutex, and only after a kill call returned Ok. On AVF, a dispatch that returns late stored its flags from its own task, outside the mutex. Should the code be fixed and the wording amended, or only the stores described as they are?
- **Decision:**
  1. The late upgrade takes the cleanup mutex before storing either flag (the supervisor's late-sent flag and destroy's destroy-signalled flag), with a test that the late store waits for the mutex.
  2. The bullet gains a parenthetical: on AVF, a kill call returning Ok means the stop was dispatched (`AvfError::sent`), whether or not its handler answered, and a late-returning dispatch stores from its own task under the same mutex.

  The arbiter ruled the round's other findings. They included replacing a two-meaning boolean close result with a three-way result, which retired a test seam.
- **Why:** The code half makes the stores match the sentence's "under the mutex" at the cost of one test row. The wording half says what "returned Ok" means on this tier.
- **Lands in:** #796
- **Supersedes:** none

### rr-avf-port-s2-9 — a destroy that finds the VM stopped claims nothing

- **Date:** 2026-11-01
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The fix drafted under rr-avf-port-s2-8 had destroy claim a VM it found already stopped, recording Killed 9 and `sandbox.destroyed`, on the ground that native Linux does the same. But the Firecracker rule for this exact race is the opposite, and the drafted shape made the audit label depend on whether destroy or the 100 ms poll saw the stop first.
- **Decision:**
  1. On an observed stop, destroy claims nothing: it closes no row, writes no `sandbox.destroyed`, and does not abort the supervisor. It returns that it closed nothing, logs at INFO, and its doc gains Firecracker's clause about a VM that already stopped on its own.
  2. The supervisor closes the row as already built: Graceful with `sandbox.unexpected_termination` when nothing went out, and Killed 9 with the same kind when destroy's earlier sent stop left the hint.
  3. The destroy-stop decision becomes a pure three-way function with a table. A live test checks that the no-claim arm writes only `sandbox.unexpected_termination`.

  The rest of the fix commit stood as drafted.
- **Why:** An audit attribution that depends on a race does not belong in the audit log. The Firecracker invariant states the same rule for its tier and says why: destroy would otherwise record its own kill over the real exit.
- **Lands in:** #796
- **Supersedes:** rr-avf-port-s2-8 (in part: the shape for a destroy that finds the VM already stopped)

### rr-avf-port-s2-8 — a sent destroy stop labels the later stop killed

- **Date:** 2026-11-01
- **Decided by:** operator
- **Status:** partly superseded by rr-avf-port-s2-9
- **Question:** A delta review found two problems with what an AVF destroy records. First, when a destroy's dispatch hangs and then succeeds, the supervisor recorded Graceful and called the stop the daemon's own. Second, a destroy that ran in the poll gap after a guest poweroff returned a typed unconfirmed error. Fix them now, or keep the documented choice and file the first as an owed item?
- **Decision:** Fix both now, in one fix commit.
  1. When destroy's stop is known sent (a late Ok, or a handler timeout), it sets a per-sandbox flag that the supervisor reads, so a later Stopped closes as Killed 9. The close's precedence gains that step above Graceful. Destroy's doc, the late-upgrade WARN and t13/40 are updated, the tests are hermetic, and no owed item is filed.
  2. A stop refused because the VM is already Stopped is treated as an observation, not an error. The shape that landed is rr-avf-port-s2-9's.
- **Why:** Both fixes change the same arm of the close decision, so one fix commit gives destroy's outcome one rule and one precedence table.
- **Lands in:** #796
- **Supersedes:** none

### rr-avf-port-s2-5 — the listener refusal is diagnosed under no lock

- **Date:** 2026-11-01
- **Decided by:** operator
- **Status:** partly superseded by rr-avf-port-s3-12
- **Question:** The port retired the two tests that the invariants.md listener-backlog bullet named, and it removed the registry lock that the bullet's rule sentence refers to. Should only the pin clause be replaced, or the rule sentence rewritten too?
- **Decision:** Rewrite both. The rule sentence says a refusal is diagnosed under no lock, because the delegate decides per listener on a lock-free sink, and it keeps the WARN-then-debug budget and its reason. The pin clause names the crate's admit and refusal-level tests and says the vendor's registry lock is gone by construction, so no test probes one. rr-avf-port-s3-12 later made the budget clause per reason.
- **Why:** If only the pin clause changed, one bullet would hold a rule naming a lock that no longer exists next to a pin clause saying the lock is gone.
- **Lands in:** #796
- **Supersedes:** none

### rr-avf-port-s3-2 — the close precedence sentence and its scope

- **Date:** 2026-11-01
- **Decided by:** operator
- **Status:** in force
- **Question:** Under rr-avf-port-s3-1, the invariants.md sentence on AVF close precedence became false, and it had no Killed 9 step. Which commit replaces it? And how literally should "any Paused read" be taken: do the two reads inside the stop count?
- **Decision:**
  1. Adopt the builder's replacement sentence and land it in the same commit as the code. It says one pure function (`exit_reason`) decides the order: Error; Paused if any read of the supervisor's loop saw Paused; WallClockExceeded if a supervisor attempt sent the stop or its handler answered; Killed 9 if destroy's stop was sent; otherwise Graceful.
  2. The rule covers the reads of the supervisor's loop: the poll, the enforcing poll and the re-read under the gate. The two reads inside the stop are a named residual, with a window of at most 100 ms and the unmeasured question of whether a Paused VM can be stopped. No code changes for them.
- **Why:** A review of code against a rule known to be false draws the same finding again, and the sentence describes that commit's own function. The stop-internal reads are a short window that the next poll closes, on a state nothing live reaches, so changing the crate's error type for them is not worth it.
- **Lands in:** #796
- **Supersedes:** none

### rr-avf-port-s3-1 — one pure function decides every AVF close

- **Date:** 2026-11-01
- **Decided by:** operator
- **Status:** in force
- **Question:** The ruled AVF close precedence left three groups of cases open: a poll that saw Paused followed by a re-read that saw Stopped; a failed wall-clock attempt followed by a Paused read; and unreachable combinations the function must still answer.
- **Decision:**
  1. Any read that says Paused counts and stays counted.
  2. One pure function (`exit_reason`) decides every close, in this order: error, Paused seen, a wall-clock stop sent or answered, destroy's stop sent, Graceful. The arm is not an input, except that a handler's answer means this attempt's stop was sent. The three arms keep no precedence logic of their own.
  3. The poll notes a Paused read while enforcing. Paused stays non-terminal while enforcing.
  4. An exhaustive table test checks every combination. The assumption that the framework lets a Paused VM stop is carried as assumed, not measured.
- **Why:** This option matches the earlier structural ruling (one function, with the arm not an input) and the order's intent that Paused outranks a daemon stop. The alternative of passing the arm in would only move the per-arm logic, not remove it.
- **Lands in:** #796
- **Supersedes:** none

### rr-avf-binding-spike-10 — the option D port plan and its wording

- **Date:** 2026-10-31
- **Decided by:** operator
- **Status:** in force
- **Question:** Should the plan go ahead that replaces the vendored arcbox-vz 0.1.6 and its patch with objc2-virtualization 0.3.2 plus a wrapper crate of ours (future/0324, closing future/0323)? And is its normative wording for invariants.md and CLAUDE.md approved?
- **Decision:**
  1. Proceed on the plan as amended. `proxenos-avf` is a normal workspace member on every platform, as `proxenos-hcs` is: every module is gated to macOS, the framework dependencies sit under the macOS target table, and `proxenos-sandbox` depends on it under its own macOS target table.
  2. The crate carries the framework discipline: every framework call on the VM's queue, `state()` included; per-VM completion handling with nothing process-global; a bounded listener that owns each duplicated descriptor; console pipe ends closed with the VM; and a stop classification that reports a stop as sent only when it was dispatched.
  3. The arbiter's drafted wording is approved verbatim. The invariants.md arcbox-vz pin bullet is replaced wholesale by an objc2-virtualization pin bullet that treats each bump as a security review. Two cross-references are updated. The CLAUDE.md pin line names the new pin, and the `unsafe` list gains `proxenos-avf` after `proxenos-hcs`.
- **Why:** The plan's warrant is that it adds no permanent mechanism and fixes two defects by construction: future/0323's descriptor and thread leak, and the process-wide completion slot that forced serialized starts. Its cheapest alternative was the vendored-patch fix, which had been tabled.
- **Lands in:** #796
- **Supersedes:** none

### rr-avf-binding-spike-8 — the AVF binding lives in its own crate

- **Date:** 2026-10-31
- **Decided by:** operator
- **Status:** in force
- **Question:** Where does the option-D wrapper's FFI `unsafe` code live? It could be a module in `proxenos-sandbox`, which is already on CLAUDE.md's `unsafe` list, or a new crate, which changes that list.
- **Decision:** A new crate named `proxenos-avf`. CLAUDE.md's `unsafe` list gains it, its hermetic tests live in the crate, it has a README and SPDX headers, and the objc2-virtualization pin comment sits in its Cargo.toml beside the workspace entry.
- **Why:** The port replaces one `unsafe` surface with another, so the list change costs little. A crate makes the `unsafe` boundary checkable per crate and gives the review and the advisory scope a crate's size; the cost is one more macOS test binary. The name follows the repo's existing AVF naming rather than Apple's class prefix.
- **Lands in:** #796
- **Supersedes:** none

### rr-avf-port-s1-13 — the stop handle owns its VM

- **Date:** 2026-10-31
- **Decided by:** operator
- **Status:** in force
- **Question:** A finding in #796's delta review: should `StopHandle::settled` keep borrowing the VM, as the arbiter had accepted under rr-avf-port-s1-8, or should the handle own its VM?
- **Decision:** The handle owns its VM. It keeps a retained clone and its queue; `settled(self)` takes no argument; its state read goes through the asynchronous queue call, with the VM reference moving onto the queue; and Drop releases the VM without blocking.
- **Why:** Not recorded.
- **Lands in:** #796
- **Supersedes:** rr-avf-port-s1-8 (in part: the acceptance of settled borrowing the VM)

### rr-avf-port-s1-9 — the unsafe crate list after a fifth crate

- **Date:** 2026-10-31
- **Decided by:** operator
- **Status:** in force
- **Question:** After the port, several texts outside the approved wording named the `unsafe` crate list: a README sentence listing four crates, an invariants.md Windows-tier bullet and the VM-backends rule file calling `proxenos-hcs` the sole new allowed-`unsafe` crate, and ADR 0013, which authorized the fourth crate.
- **Decision:**
  1. Arbiter: the README sentence is rewritten to the current list, matching CLAUDE.md.
  2. Operator: the invariants.md bullet and the rule file now say `proxenos-hcs` is the tier's sole new allowed-`unsafe` crate. Nothing else in either sentence changes.
  3. Operator: ADR 0013 gets one dated note after its Status line, and the record is otherwise untouched. The note says the list later gained `proxenos-avf` by the operator's ruling of 2026-10-31, recorded in future/0324's close, and that the ADR's count is the one at ratification.
- **Why:** In context both sentences describe what the Windows tier added, which is still true, and one narrowing word keeps them true beside a fifth crate. The README sentence was already stale against CLAUDE.md.
- **Lands in:** #796
- **Supersedes:** none

### rr-avf-port-s1-7 — sent means known dispatched

- **Date:** 2026-10-31
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The pre-check on the stop split found two docs that overclaimed. A caller whose dispatch timed out cannot know that nothing was dispatched, because the block stays queued and may still run. And `sent()` being true implies the stop was dispatched, but the converse does not hold. rr-avf-port-s1-5 had claimed both directions.
- **Decision:** A docs-only change. `sent()` true means the stop is known to have been dispatched. False means the dispatch is not known: the stop was refused, or threw, before a dispatch completed, or a dispatch timeout cannot tell. Only the blocking task's later Ok upgrades it. The docs for request_stop, the dispatch timeout and the handler timeout follow that wording. The t13/40 residual adds that a Stopped observed between a dispatch timeout and the block's late return can be labelled the guest's. rr-avf-port-s1-5's two-way claim is withdrawn; its construction stands.
- **Why:** The approved sentence (sent only for a stop that was dispatched) is the one-direction claim, and it holds. Only the strength stated under rr-avf-port-s1-5 was wrong, so no operator question arose.
- **Lands in:** #796
- **Supersedes:** rr-avf-port-s1-5 (in part: its two-way claim for sent)

### rr-avf-port-s1-6 — the exit path handle owns the accept tasks

- **Date:** 2026-10-31
- **Decided by:** arbiter
- **Status:** in force
- **Question:** In `proxenos-avf`, a `Listener` holds a strong VM reference, and accept never errors while the Listener lives. So an accept task left running on any sandbox exit path keeps the VM unreleased and the console short of EOF, which brings future/0323's leak back by a new route. The earlier note recorded this only as a rule for the next commits to follow.
- **Decision:** Make it a construction. The per-VM handle that every exit path already drops owns the accept tasks, so dropping it aborts them; that drops the listeners, which releases the VM, which closes the console. Two kinds of tests check it. A hermetic test checks that dropping the owner aborts the tasks and that a dropped Listener releases its VM reference. Live leak checks cover each exit path: normal destroy over twenty cycles, guest exit or VM death, a failed start, and a stop that times out. Each must end with descriptors and console threads back to baseline. If a weak VM reference could replace the strong one, the implementing commit says why it was kept or dropped.
- **Why:** A rule that must be remembered on every exit path can be forgotten on one. Ownership makes the release happen on all of them.
- **Lands in:** #796
- **Supersedes:** none

### rr-avf-port-s1-5 — the stop splits into a dispatch and a wait

- **Date:** 2026-10-31
- **Decided by:** arbiter
- **Status:** partly superseded by rr-avf-port-s1-7
- **Question:** Under rr-avf-port-s1-1, the 12 s stop timeout wraps a join handle while the dispatch runs on a blocking thread. On a hung queue, the timeout can fire with nothing dispatched while the stop is still reported as sent, which bends the approved wording that sent means dispatched.
- **Decision:**
  1. The crate splits the stop into `request_stop()` and `StopHandle::settled()`. `request_stop()` is the one queue block: the canStop guard and the stop call. `settled()` awaits the completion.
  2. The supervisor runs request_stop on a blocking thread under the 12 s timeout. A timeout there means not dispatched. The blocking task is not cancelled: if it later returns Ok, a detached task sets the sticky sent flag at that moment.
  3. The handler half has its own timeout, and a timeout there is a dispatched stop.
  4. Refused: bending the wording, reporting every timeout as not sent, and dropping the dispatch timeout.
- **Why:** The construction keeps the approved sentence true without reopening its wording. The alternatives either bend operator-approved text, are wrong in the common slow-handler case, or let a hung queue hang destroy forever. rr-avf-port-s1-7 later corrected the strength this ruling claimed for the result.
- **Lands in:** #796
- **Supersedes:** none

### rr-avf-port-s1-4 — the pre-push AVF trigger covers the crate

- **Date:** 2026-10-31
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The pre-push hook's list of paths that trigger the live AVF suite lacked the new crate. It also lacked the root Cargo.toml and Cargo.lock, so a pin bump or a lock update would skip the live suite. Add the crate path only, or the root manifest and lock too?
- **Decision:** Add `crates/proxenos-avf/` only. A pin or lock bump relies on the pin comment's review discipline, as the arcbox-vz pin did. In the same ruling the arbiter approved the first two port commits, with the hermetic half of the third commit moved to land with its call sites. Ending every accept task on every exit path was recorded as an obligation for the next commits (see rr-avf-port-s1-6).
- **Why:** The root manifest changes often, and every run of the live suite holds the mac-dev lock, so triggering on it would cost that lock on every root-manifest push.
- **Lands in:** #796
- **Supersedes:** none

### rr-avf-port-s1-2 — stop parity and the console pipe gap

- **Date:** 2026-10-31
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The pre-push security pass over `proxenos-avf` found that the new stop differed from the vendor's in two ways: it did not catch an Objective-C exception from the stop call, and a stop that lost a race to a guest poweroff reported an error. It also found a low-severity panic route in the listener's logging, and a conflict with the approved console wording: macOS has no pipe2, so a child spawned between pipe() and FD_CLOEXEC can inherit a console end.
- **Decision:**
  1. Catch the exception on the one stop call, as a `Threw` error that counts as not sent. The catch stays marked as assumed until a live throw is seen.
  2. After a stop handler error, read the state once and return Ok if the VM is Stopped, as the vendor did.
  3. The panic route becomes an owed item, with `catch_unwind` around the delegate body and the completion block as the candidate fix. No code now.
  4. Operator: amend the approved console sentence with one stated limit. A child that proxd spawns in the gap between pipe() and FD_CLOEXEC may inherit a console end and keep the drainer from EOF until that child exits. The vendor had the same gap, and the listener's dup is atomic.
- **Why:** The port may not introduce a process abort reachable from a stop race, and the catch costs one feature flag already in the lock. Parity keeps the changelog's no-behaviour-change claim true. The logging panic is not a regression and is Low.
- **Lands in:** #796
- **Supersedes:** none

### rr-avf-port-s1-1 — VM queue reads run on blocking threads

- **Date:** 2026-10-31
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The crate's queue-synchronous calls block the calling thread until the VM's queue answers. The supervisor would call them from tokio workers, polling state every 100 ms per sandbox, so a hung queue would park a worker and the 12 s stop timeout could never fire. Keep the shape and state a residual, move the calls onto blocking threads, or make the crate's reads asynchronous?
- **Decision:** The supervisor's state poll and its stop dispatch run on `spawn_blocking`, one at a time per sandbox: each poll awaits the previous read before the next tick, so a hung VM parks at most one blocking thread. The crate API stays as ruled. The remaining hazard is a hung queue parking one blocking thread per affected VM until the process exits, with no detection. It is an owed item (t13/40), with the slowest `state()` measured over the live leak cycles attached. Asynchronous reads in the crate were refused.
- **Why:** A synchronous dispatch on a tokio worker is the blocking-call class that tokio's own contract names. Moving it is a matter of placement, not new mechanism, and it keeps the timeouts able to fire. Asynchronous reads would change the ruled API and the stop-classification claim to address a hazard the blocking-thread form already contains.
- **Lands in:** #796
- **Supersedes:** none

### rr-process-5 — owed and future numbers come from the coordinator, with a placeholder until then

- **Date:** 2026-10-31
- **Decided by:** operator
- **Status:** in force
- **Question:** The builder agent's instructions said to take the next unused owed number in a directory and renumber on a collision. Every kickoff since 2026-10-29 said to claim the number from the coordinator instead, but the agent file overrides a kickoff. On 2026-10-29 a session wrote a guessed t13/32 while #787 took 32.
- **Decision:** The bullet's first sentence is replaced. A builder claims the number from the coordinator, which assigns owed and future numbers after checking main and every branch. Until it replies, the builder writes the placeholder `<track>/NN` (for example `t13/NN`) in code, docs and commit text, never the number it expects. The arbiter wrote it into the operator's builder agent file at the operator's word, and launch prompts stop repeating the rule.
- **Why:** Concurrent sessions collide on "the next unused number".
- **Lands in:** #796
- **Supersedes:** none

### rr-process-4 — pins test the decision, and nextest is the only workspace runner

- **Date:** 2026-10-31
- **Decided by:** operator
- **Status:** partly superseded by rr-nextest-only-3
- **Question:** Two of #796's pre-check loops each found a MAJOR in one class: pins that are correct under nextest but break under plain `cargo test`. The causes were a lowered `RLIMIT_NOFILE`, process descriptor counts, and tracing's process-wide callsite cache. nextest.toml promised that plain `cargo test` stays correct, but no gate tier or CI job ever checked it. Is there a structural answer?
- **Decision:**
  1. A design rule. A pin that would need a process-wide effect (an rlimit, the process's descriptor table, a process-global cache) tests the decision instead: the choice is lifted into a pure function and table-tested, and descriptor ownership is modelled through owned-handle moves. The one real dup, close or emit line goes unobserved by that pin, and the pin says so.
  2. For #796, this rule replaces the decline fix in a later session, which names the pins to rewrite.
  3. After a warrant, the plain-`cargo test` contract is retired. nextest is the workspace runner, and gate.sh's fallback becomes a refusal. Plain `cargo test` stays only where CI uses it: doctests, `proxenos-app --lib`, the two C-interface shims, and `ee/`. Existing decliners stay as courtesy skips for an IDE's run. The nextest.toml header, the testing skill paragraph and the gate.sh refusal were approved as drafted, and the rule was added to the builder agent's instructions.
  4. The arbiter's boundary: the rule applies where the claim under test is a decision. A pin whose claim IS a process-wide effect, such as the two AVF console pins that observe an Objective-C release through the descriptor table, keeps observing it under nextest's one process per test. nextest.toml lists it as the stated exception.
- **Why:**
  - The contract was a promise no tooling checked, kept only by reviewers one loop at a time, and a decliner kept it in name only, since under plain `cargo test` the test just skips.
  - Enforcing it with a plain-`cargo test` CI run would cost a full extra run per job forever and catch the cache race about one run in seven.
  - The design rule removes the class going forward.
- **Lands in:** #798; applied in #796, #804
- **Supersedes:** none

### rr-audit-attribution-40 — the serve consumer visibility is the guarantee

- **Date:** 2026-10-30
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The compile-fail doctest on importing `ServeConsumer` from the endpoint crate's root fails for two reasons at once: the type is crate-private, and its module is private. A later public module plus a public type would make the type nameable while that doctest stays green. How should the pins and the close text state the guarantee?
- **Decision:** Add a second compile-fail doctest on the module path, beside the first, with its own proof splice. The close text names the type's crate-private visibility as the guarantee. It describes the two doctests as tripwires for a root re-export and for a public module, and it states their limit: stable rustdoc does not check a compile-fail error code, so any compile error keeps them green, and a renamed re-export gets past both.
- **Why:** The doctests only pin particular spellings, and the guarantee is the visibility itself, so the record states it in that order. Testing showed that the error code in the doctest is not checked, and the limit was added on that evidence.
- **Lands in:** #790
- **Supersedes:** none

### rr-audit-attribution-36 — no seam: the serve door becomes crate-private

- **Date:** 2026-10-30
- **Decided by:** operator
- **Status:** in force
- **Question:** #790's scoped delta found a MAJOR with one cause. A public hidden door on the endpoint's serve function, and the source scan guarding it, were the wrong level of fix, and the scan commits had added defects of their own. The same fix round had also edited closed gortyn/phase-5 and gortyn/phase-6 texts in place.
- **Decision:**
  1. No seam: `ServeConsumer` and `serve_resolved` become `pub(crate)`, and the tests move onto the real HTTP path.
  2. The source scan is deleted and the earlier walker restored. This replaces rr-audit-attribution-33 and -34, and the hidden-door half of rr-audit-attribution-31.
  3. The closed phase texts are restored byte for byte, with separate dated notes.
  4. One more scoped delta review follows.
- **Why:** Making the function crate-private is the construction itself; a scan only chases spellings of it. Closed records are amended by dated note, never edited in place.
- **Lands in:** #790
- **Supersedes:** rr-audit-attribution-33; rr-audit-attribution-34; rr-audit-attribution-31 (in part: the hidden serve door)

### rr-audit-attribution-31 — the mesh door fixes its consumer and the limiter memory wording

- **Date:** 2026-10-30
- **Decided by:** operator
- **Status:** partly superseded by rr-audit-attribution-36
- **Question:** First, a delta review showed that the residual accepted under rr-audit-attribution-30 rested on a false premise: the daemon's mesh door could put a sandbox on a row and relabel the append-only `credential.resolved` consumer. Second, the bound stated under rr-audit-attribution-25 was exact for rows but not for the limiter's memory.
- **Decision:**
  1. Arbiter: the rr-audit-attribution-30 residual is withdrawn. The serve door hard-codes the mesh consumer, with a hidden door kept for the endpoint-variant tests, and a splice of the hard-coded variant proves it. rr-audit-attribution-36 later replaced that door with a crate-private type.
  2. Operator: correct the wording, with no code change. The limiter's keys persist until that class's next stale denial in a later window, or until a restart, so at most one window's worth per class. The rate rule is unchanged.
- **Why:** For (1), the survivor's own patch showed the literal could reach a row. For (2), clearing the keys when a new set installs would change the rate rule, which nobody proposed. The wording only needed to be exact.
- **Lands in:** #790
- **Supersedes:** rr-audit-attribution-30

### rr-audit-attribution-25 — the stale denial limiter keys on class and sandbox

- **Date:** 2026-10-30
- **Decided by:** operator
- **Status:** in force
- **Question:** A `grant_set_stale` denial was audited once per class per window. After future/0150 that single row names whichever sandbox was refused first, so a per-sandbox read shows the others as never refused. Signing has behaved the same way since gortyn/5.3 P5-4. Accept this, drop the sandbox from the row, or key the limiter per sandbox?
- **Decision:**
  1. The limiter keys on class and requesting sandbox at egress and at signing; ssh admission passes no sandbox. Each sandbox's first stale refusal in a window gets its own row naming it.
  2. The limiter holds the current window's set of keys and clears it when the window changes. Its bound is every distinct sandbox refused during the window, destroyed ones included. That bound is stated as a residual in future/0150's as-built, with no cap.
  3. The stale-denial bullet in invariants.md, ADR 0029 and the gortyn/phase-1 grant-arming runbook take the drafted rewordings.
  4. The claim that a restart cannot reset the rate is corrected: the set lives in memory, so a restart adds at most one row per key.
  5. Signing's rows since P5-4 change knowingly: more rows, never fewer.
- **Why:** Per-sandbox keys keep the rate rule's rationale, because rows stay bounded, and they keep the requestor invariant that no path collapses attribution. Dropping the sandbox would break that invariant, and accepting the first-sandbox row would be an honest downgrade that needs its own ticket.
- **Lands in:** #790
- **Supersedes:** none

### rr-audit-attribution-24 — a dated clause on the audit kind ledger

- **Date:** 2026-10-30
- **Decided by:** operator
- **Status:** in force
- **Question:** The audit-kind count ledger in invariants.md says the grant plane's verdict kinds carry all-None actors. That is false for egress after future/0150, and false for signing since gortyn/5.3 P5-4. Leave it as a dated registration entry, or append a dated clause?
- **Decision:** Append one dated clause to the ledger entry. It says that since P5-4 and future/0150, a verdict drawn by a local sandbox's request carries that sandbox in `actor_sandbox`, and it points at the grant-plane section. The other hits from the sweep, which are in dated PRD and results records, stay as they are.
- **Why:** A measured correction classifies every prose hit, and a dated note on a ledger entry is the form for notes that never rewrite. Leaving the entry would leave a flat all-None claim in a normative file for any reader who never reaches the grant-plane section.
- **Lands in:** #790
- **Supersedes:** none

### rr-t8-b3-13 — the mesh-cert fuzz targets join the repo's fuzz lane

- **Date:** 2026-10-30
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The repo's fuzz lane (the fuzz script, its table test and CI's fuzz job) knew only the credentials broker's targets. The T8.4 plan added three mesh-cert fuzz targets with two-hour runs, longer than the script's time cap. Integrate the new targets into the lane, add only the package and leave CI replay as an owed item, or add an uncapped soak command to the script?
- **Decision:** Integrate. The fuzz script maps each target name to its package directory, and its command-line shape is unchanged. The three new targets join its target list and its table rows. CI's fuzz job replays them and lints the new package. The two-hour runs are direct cargo-fuzz invocations at the same pinned toolchain, recorded verbatim in the record and run outside the script's time cap. The cap and the panoptest suites are unchanged.
- **Why:** A fuzz package that nothing in CI builds would rot silently. An uncapped subcommand would change the script's pinned contract for one use.
- **Lands in:** #789
- **Supersedes:** none

### rr-t8-b3-12 — the relay connect token is capped at 4096 characters

- **Date:** 2026-10-30
- **Decided by:** operator
- **Status:** in force
- **Question:** A relay connect token is an unsigned container of a voucher and the seat's device certificate. Every connect attempt is attacker-supplied, so the token's length is capped before any decode, and the cap sets how much room the certificate's three free-length fields get. The derivation was measured by a test. Cap at 4096 characters, 2048, or another number?
- **Decision:** 4096 characters. The constant `CONNECT_TOKEN_MAX_LEN` and its freeze test are frozen as built.
- **Why:** 4096 is about 6.8 times today's token, which leaves room for multi-seat user ids and route lists without revisiting the format, and checking it costs trivial work per attempt. A larger cap can be adopted only after relays update, and a smaller one is safe only before larger certificates exist, so the generous first value is the reversible choice.
- **Lands in:** #789
- **Supersedes:** none

### rr-zip-advisory-82-2 — a floor dependency for zip and no OS proxy on the updater

- **Date:** 2026-10-30
- **Decided by:** operator
- **Status:** in force
- **Question:** #791's review found three things. A later precise lock update could still move zip back into the vulnerable range. Updater 2.14 turns on a default system-proxy feature, so the desktop app's HTTP clients, the update download included, would start reading the OS proxy settings. And 15 lock edges had moved between versions already in the lock, which a name-and-version comparison of the lock could not see.
- **Decision:**
  1. The operator: a direct, Windows-only, optional `zip` dependency at 9.0.5 or later under the `desktop` feature holds the floor, with a comment saying why. It can be removed once the updater itself requires 9.0.5.
  2. The operator: the updater dependency turns off its default features and keeps only `rustls-tls` and `zip`, so the update path's proxy behaviour stays as it was on main. OS proxy support for updates is a separate, later decision.
  3. The arbiter: all 15 flipped lock edges are rebound by hand, as the release-engineering follow-ups require, and the one forced move of the Windows crate family is stated with its cause. Pre-existing plugin version mismatches are not changed inside a security fix, and the docs and comments the review flagged are corrected.
- **Why:** A floor in the manifest makes a precise downgrade fail, while the alternatives either needed CI wiring switched on or left only the daily advisory lane to notice. A security fix should not change the network behaviour of the update path.
- **Lands in:** #791
- **Supersedes:** none

### rr-zip-advisory-82-1 — the upgraded updater is tested end to end before in-app updates ship

- **Date:** 2026-10-30
- **Decided by:** operator
- **Status:** in force
- **Question:** Nobody had run the upgraded app or a real update on updater 2.14.1. The earlier reach analysis had measured the version being replaced. Run the in-app updater acceptance test (acceptance #7 in docs/build/clean-machine-acceptance.md) before #791 merges, or file it as an owed item?
- **Decision:** File it as owed t9/26: acceptance #7 is re-run on the 2.14.1 updater (download, install, relaunch, and a first launch on the new Tauri runtime) before the first release that turns in-app updates on. The advisory fix merges now.
- **Why:** A bug in the new updater would break the next update, not the one that delivers it. With no releases yet and beta updates done by hand, nothing exercises that path before a public release, and the test needs a signed pair of builds and a person at a test VM.
- **Lands in:** #791
- **Supersedes:** none

### rr-audit-attribution-13 — the egress requester rides on EgressOp

- **Date:** 2026-10-29
- **Decided by:** operator
- **Status:** in force
- **Question:** For future/0150, how does the requesting sandbox cross the `EgressAuthorizer` seam: as a new trait parameter, as a field on `EgressOp`, or through a new context struct?
- **Decision:** As a field: `EgressOp` gains `requester: Option<SandboxId>`, and the trait signature does not change. The field's doc says the requester rides along for the audit row only and is never matched against a binding.
- **Why:** This is the smallest change. The normative docs name the trait but not its signature, so a field leaves the normative surface untouched. A context struct would be an abstraction ahead of a second user.
- **Lands in:** #790
- **Supersedes:** none

### rr-audit-attribution-8 — attribution wordings W1 and W2

- **Date:** 2026-10-29
- **Decided by:** operator
- **Status:** in force
- **Question:** The plan for futures 0150, 0155 and 0156 and owed t13/15 needed two normative wording changes in invariants.md. W1 concerns the grant-plane verdict bullet, which said verdicts carry all-None actors. W2 concerns the failed create's revocation rows, which were described as unattributed. The plan also had to say whether a session-close cascade keeps appending after one failed append.
- **Decision:**
  1. Arbiter: greenlit the plan. The cascade keeps appending the remaining rows after a failed append.
  2. Operator: approved W1 as drafted. User, session and task actors stay None, with attribution in the payload. A local sandbox's verdict carries that sandbox in `actor_sandbox` (signing since gortyn/5.3 P5-4, inference egress since future/0150). A host-loopback request carries no actor, because the host listener has no caller auth by design.
  3. Operator: approved W2 as drafted, in invariants.md and harness-recipes.md. Each revocation row from a failed create names the capability's owner and the launching session. A revocation goes unrecorded only under an audit-store fault, which the ERROR log names.
  4. The proposed trait signature change went to the operator and was settled by rr-audit-attribution-13.
- **Why:** Appending the remaining rows records strictly more than stopping at the first failure and changes nothing about the mark. W1's old first sentence was already false for signing since P5-4.
- **Lands in:** #788; applied in #790
- **Supersedes:** none

### rr-audit-attribution-7 — revoke wins when the audit append fails

- **Date:** 2026-10-29
- **Decided by:** operator
- **Status:** in force
- **Question:** future/0156 asked whether a revocation and its `capability.revoked` row should be atomic. The earlier pick, one transaction, turns out to leave the capability live when the append fails. Under an audit-store fault no shape gives both, so the real choice is binary: the revocation takes effect with its row missing, or nothing is revoked.
- **Decision:** Revoke wins. Today's order stays: mark the capability revoked, then append. The generation bump fires on the committed mark, and a failed append logs at ERROR and returns an error. The existing test that a failed append still moves the generation stays. future/0156's atomicity half closes as an accepted residual: a revocation is unrecorded only under an audit-store fault, and the ERROR log names it. No repair path is added. The arbiter ruled this provisionally, and the operator confirmed it the same day.
- **Why:** Revoke-wins is fail-closed for the capability keystone, because a revoke always takes effect. It changes no code and no wire format, and it keeps an earlier deliberate choice. Log-wins would leave a failed launch's pre-issued capabilities, and a closed session's capabilities, still passing checks. The earlier pick assumed that neither half could exist without the other, which was false for the half that matters.
- **Lands in:** #788
- **Supersedes:** rr-audit-attribution-4

### rr-audit-attribution-3 — a revocation row names the capability owner

- **Date:** 2026-10-29
- **Decided by:** operator
- **Status:** in force
- **Question:** `CapabilityEngineImpl::revoke` ignored its session argument and wrote `capability.revoked` with no actor. Should it fetch the owner, or should the `CapabilityEngine` trait signature change to take the owner?
- **Decision:** Fetch the owner. Revoke keeps the row its existing pre-check already loads: `actor_user` comes from that row's owner and `actor_session` from the trait argument, and the public signature does not change. The arbiter added a condition: the plan cites the door that makes the revoking session belong to the row's owner (an IPC revoke acts for the session's user, and the session-close cascade acts for that session), so the owner is the requestor.
- **Why:** It needs no extra query and changes no public signature that the normative docs name.
- **Lands in:** #788
- **Supersedes:** none

### rr-audit-attribution-2 — a failed created append rolls the VM tiers back

- **Date:** 2026-10-29
- **Decided by:** operator
- **Status:** in force
- **Question:** future/0155 covers a failed `sandbox.created` audit append after a VM-tier sandbox is already running. On AVF, the error was returned while the sandbox kept running with live egress. HCS already had an append-error arm from #701, but neither tier forfeited its pending handshake. How do the two tiers roll back?
- **Decision:**
  1. AVF: the gated close is extracted from destroy and called from the append-error arm. The order is: unregister egress, forfeit the pending handshake, close. The original error is returned and nothing is appended.
  2. HCS: #701's arm stays, the handshake forfeit is added before the VM close, and a Windows-only test refuses the created append.
  3. future/0155's as-built states the HCS residual: when the HCS shutdown is not confirmed, the row stays active until destroy or the startup reconcile.
- **Why:** The shape follows the observation-based termination and exit-gate invariants: a row closes only on an observation. It changes no audit kind, payload or hash input. No reason was found to rework HCS's existing arm.
- **Lands in:** #788
- **Supersedes:** none

### rr-egress-hardening-18 — LAN literals are judged at dial, not at the write door

- **Date:** 2026-10-29
- **Decided by:** operator
- **Status:** in force
- **Question:** Under rr-egress-hardening-16, the write doors were to refuse a private IP literal in a destination that lacks the private-address opt-in. The fix round's pre-check found that this blocked the only route to an HTTPS or base-URL LAN destination, since the opt-in can only be set on a stored row, and that the stated rationale (such a row could never connect) was not true. Keep the refusal or revert it?
- **Decision:** Revert it. The write doors return to the scope ruled in rr-egress-hardening-8 (forbidden literals and `localhost` labels). LAN literals are judged at dial with `destination_address_private`, so registering a row and then setting its opt-in works for every row type. The rest of -16 and the 502 ruling (rr-egress-hardening-17) stand.
- **Why:** The refusal closed one spelling of a state this PR itself creates, while legacy rows, names and other spellings still produce it, and the dial-time refusal already covers it.
- **Lands in:** #787
- **Supersedes:** rr-egress-hardening-16 (in part: F1, refusing un-opted private literals at the write doors)

### rr-egress-hardening-17 — a DNS resolution failure answers 502

- **Date:** 2026-10-29
- **Decided by:** operator
- **Status:** in force
- **Question:** #787 audits a CONNECT whose name fails to resolve as `denied` with `dns_resolution_failed`, before any `allowed` row, and first answered it with a 403. That maps transient resolver errors (a timeout, a server failure) to a status a client may treat as final. Which HTTP status should the sandbox's client see?
- **Decision:** 502, as before this PR, for `dns_resolution_failed` only. The audit row and its placement are unchanged, and the address floor's own refusals stay 403. The changelog's 403 sentence is dropped.
- **Why:** A client that retries on 5xx but stops on 4xx would otherwise stop retrying a passing DNS failure.
- **Lands in:** #787
- **Supersedes:** rr-egress-hardening-7 (in part: the HTTP status for a resolution failure)

### rr-egress-hardening-16 — an update judges only what it adds or changes

- **Date:** 2026-10-29
- **Decided by:** arbiter
- **Status:** partly superseded by rr-egress-hardening-18
- **Question:** #787's first review raised two design findings. F1: a private literal in a destination without the opt-in passes the write door, yet the address floor refuses every CONNECT to it. F2: updating a recipe that holds a legacy `localhost` row refuses every edit, even of an unrelated field, because the write-door rule judges the whole policy. Closed gortyn/phase-3 close texts also describe a test rig and a repro that this PR changes.
- **Decision:** The arbiter ruled provisionally; the operator later confirmed F2 and F8.
  1. F2: the update door judges only the destinations an update adds or changes. A stored row it leaves unchanged is kept, still lists, and is refused at dial. The write-door rule in invariants.md gains that clause.
  2. F8: dated as-built notes go under gortyn/phase-3's P3-17 and P3-26 close texts, never a rewrite, and the results record stays byte-unchanged.
  3. F1: refuse an un-opted private literal at the write doors. The operator later reverted this (rr-egress-hardening-18): LAN literals are judged at dial.
  4. The other findings were patched or not changed as stated, and the cap reset for one delta review.
- **Why:** Judging the whole policy let a stored legacy row block unrelated edits, against the ruled rule that a stored row still decodes, lists and is refused at dial. Judging only what a write introduces keeps the rule true for every row a write adds and widens no reach.
- **Lands in:** #787
- **Supersedes:** none

### rr-egress-hardening-13 — the egress hardening plan, NAT64 and wording

- **Date:** 2026-10-29
- **Decided by:** operator
- **Status:** in force
- **Question:** The plan for future/0112 (the host grammar) and future/0158 (the resolved-address floor) went beyond the ruled words in three places:
  - (i) a NAT64 address whose embedded IPv4 is private;
  - (ii) an edit path that sets the private opt-in on a stored recipe;
  - (iii) a revoke or expiry that lands while a name is resolving.

  It also carried eight items of normative wording.
- **Decision:**
  1. Arbiter: the plan is greenlit provisionally. It folds in a read-only review's fixes, including a fifth member in the recipe-update diff so an opt-in flip is not invisible.
  2. Arbiter: (ii) `recipe allow-private <recipe> <host> [--off]` edits the row through the existing UpdateRecipe path, keeping the recipe's id.
  3. Arbiter: (iii) a revoke or expiry landed during resolution is re-checked before `allowed` and refused there.
  4. Operator: (i) a NAT64 address whose embedded IPv4 is private is classed private, so the opt-in admits it.
  5. Operator: the eight wording items (the CLAUDE.md egress line, invariants.md's egress and network-audit text, the opt-in's lattice rule, the write-door rule, network-policy.md with its residuals, the v1.0/phase-3 PRD's as-built note, and the proto comments) land as drafted. The CLAUDE.md line returns for the operator's look at the docs commit.
- **Why:** (ii) reuses an existing RPC through the same write doors and keeps the row's id. (iii) narrows reach and adds no state. (i) tightens the operator's own address set, so it was the operator's call.
- **Lands in:** #787
- **Supersedes:** none

### rr-egress-hardening-8 — the write doors refuse loopback literals and localhost

- **Date:** 2026-10-29
- **Decided by:** operator
- **Status:** in force
- **Question:** future/0158 asks that a bare IP literal in the always-deny set be refused when a grant or recipe is written. Refusing it inside the destination parser would stop stored rows from decoding. Refuse at the write doors, inside the parser, warn only, or rely on the dial floor alone?
- **Decision:** Refuse at the write doors only: recipe register, recipe update and grant issue, the doors that already carry the `.mesh` shape rule. A literal always-deny IP and `localhost` or `*.localhost` are refused there with a typed error, never at decode. Stored rows still decode, and the dial floor refuses them.
- **Why:** It matches the existing write-door pattern and leaves decoding untouched. The dial floor stays the enforcement either way.
- **Lands in:** #787
- **Supersedes:** none

### rr-egress-hardening-7 — resolve once before allowed, two new reasons

- **Date:** 2026-10-29
- **Decided by:** operator
- **Status:** partly superseded by rr-egress-hardening-17
- **Question:** Where does the egress proxy resolve a name and judge its addresses, and with which audit shape and reason strings? Resolve after the policy and capability checks but before the `allowed` row, or at the dial after `allowed`? One new reason string, or two?
- **Decision:**
  1. The proxy resolves after the policy and capability checks, so a name they refuse never triggers DNS, and before the `allowed` row.
  2. A denied address is a 403 with a `denied` row, never `allowed`.
  3. A resolution failure is audited as `denied` with `dns_resolution_failed`. Its HTTP status was later set by rr-egress-hardening-17.
  4. The connect uses only the judged addresses, and a connect failure stays a 502 `upstream_failed`. The pre-200 re-judge from #761 stays.
  5. Two new append-only reason strings: `destination_address_forbidden` for the always-deny set and `destination_address_private` for a private address without the opt-in.
- **Why:** An `allowed` row keeps meaning that a connect was attempted to an admitted address. Two strings let a refusal tell the user to add the opt-in, rather than that the address is never allowed.
- **Lands in:** #787
- **Supersedes:** none

### rr-egress-hardening-6 — a per-destination private-address opt-in

- **Date:** 2026-10-29
- **Decided by:** operator
- **Status:** in force
- **Question:** future/0158 refuses private ranges (10/8, 172.16/12, 192.168/16, 100.64/10, the IPv6 unique-local range) unless the destination opts in, because homelab LAN hosts must keep working. Where does the opt-in live, and what does an absent value mean for rows already stored?
- **Decision:**
  1. A per-destination field, `allow_private_addresses`, on the allowed-destination message (proto tag 5, explicit presence). An absent value means deny.
  2. In the attenuation lattice the opt-in is the wider value: a child may drop it, never add it.
  3. No recipe-editor control ships in this PR (an owed item). The opt-in is CLI and TOML only.
  4. Before merge, the operator runs a census of fleet recipe and grant rows that reach LAN hosts, and the affected rows are edited to carry the opt-in.
- **Why:** An absent value meaning deny keeps the floor on for every stored row, and the census handles the rows that break.
- **Lands in:** #787
- **Supersedes:** none

### rr-egress-hardening-4 — the always-deny address set

- **Date:** 2026-10-29
- **Decided by:** operator
- **Status:** in force
- **Question:** Which addresses does the egress floor always refuse, with no override? And what happens when a name resolves to several addresses and only some are denied?
- **Decision:** The always-deny set is:
  - loopback (127/8, ::1);
  - link-local (169.254/16, IPv6 link-local);
  - unspecified (0.0.0.0, ::);
  - multicast (224/4, ff00::/8);
  - broadcast 255.255.255.255;
  - the IPv4-mapped and IPv4-compatible forms of these;
  - NAT64 64:ff9b::/96 when the embedded IPv4 is in the set (an embedded-address check only).

  A name whose answer holds any denied address refuses the whole CONNECT.
- **Why:** For an admitted name, a mixed answer is itself the rebinding signal, and refusing the whole CONNECT is simpler to state and to pin. 169.254/16 is the cloud-metadata range. TCP cannot connect to multicast or broadcast, so listing them costs nothing and makes the rule clearer.
- **Lands in:** #787
- **Supersedes:** none

### rr-egress-hardening-1 — the matcher applies the host grammar

- **Date:** 2026-10-29
- **Decided by:** operator
- **Status:** in force
- **Question:** future/0112: a CONNECT host such as `x..github.com` passes a `*.github.com` policy, because the subdomain check only needs a non-empty prefix ending in a dot. Which side refuses it: the CONNECT parser (an unaudited 400), the policy matcher (an audited 403), or both?
- **Decision:** The matcher. `matches` applies the host grammar: after the shared lowercase and one-trailing-dot normalization, every label must be non-empty and use only `[a-z0-9-]`. The CONNECT parser stays loose, and such a CONNECT gets an audited 403 `destination_not_in_policy`. `is_mesh_host` and its normalization are unchanged, so it still claims the whole `.mesh` suffix. A table twin covers the parser, the matcher and `is_mesh_host` on the edge spellings of `.mesh`. The close text states the deviation from the future's wording, which named both the parser and the matcher.
- **Why:** Every refused name stays audited, only one function changes, and no `.mesh` spelling can fall out of the mesh claim. Refusing in the parser would have turned an IPv6-literal CONNECT, today an audited 403, into an unaudited 400.
- **Lands in:** #787
- **Supersedes:** none

### rr-endpoint-503-5 — a refused credential also answers 503

- **Date:** 2026-10-29
- **Decided by:** arbiter
- **Status:** in force
- **Question:** A keyed local backend (vLLM, llama.cpp or oMLX) whose credential is missing, revoked or refused reads Unreachable after its single retry, just like a down engine. Its model would then answer the backend-down 503 until the credential is fixed, where before it answered 404. The cross-node view carries only reachability, so the mesh behaves the same way. Accept this, exclude keyed backends, or record the failure's cause?
- **Decision:**
  1. Arbiter, provisionally: accepted, in the same class as a backend that is stopped but never removed. The as-built says so plainly, and reconcile's credential WARN names it on every pass.
  2. Arbiter: the hosted exclusion stays, with its reason restated: a hosted backend is never a restart case.
  3. Operator: the 503 message, local and mesh, is widened. It says the backend is not answering its probe right now, because it is restarting, stopped or refusing its credential, and to retry shortly.
  4. Operator: recording the probe failure's cause in the registry and the cross-node view is filed as owed t13/31.
  5. Arbiter: a pool-id collision across peers is a stated residual, and the code comment narrows to view refusals.
- **Why:** Unlike a deliberately emptied backend, the model is still served and will answer once the credential is fixed, so retry-later is the right class. Excluding keyed backends would drop the keyed restart case the item exists for. Recording the cause changes the mesh contract.
- **Lands in:** #786
- **Supersedes:** none

### rr-endpoint-503-4 — the empty-catalog fix is dropped; hosted never counts

- **Date:** 2026-10-29
- **Decided by:** arbiter
- **Status:** in force
- **Question:** #786's first review found that the empty-catalog change (LM Studio and oMLX erring on an empty model list), combined with the new 503, made a user who deleted every model see 503 "restarting or stopped" with Retry-After indefinitely, instead of 404. Accept that, drop the change from this PR, or record the probe's fault kind in the registry?
- **Decision:**
  1. The empty-catalog change leaves #786. The destructive-empty gap becomes owed t13/29 and a stated residual in future/0194's as-built. The planned correction of invariants.md's claim about LM Studio moves to that item. On return, the operator confirmed this and asked for a probe first: does either engine answer an empty 200 while restarting?
  2. Two tightenings from the same round stand:
     - A hosted backend never counts as down, even through an alias that allows hosted backends. The plan's "passes the hosted gate" becomes "hosted never counts".
     - A peer's down entry counts only if that peer's view survives this snapshot's merge, so a merge-refused view stays 404.
- **Why:** The change's warrant was a reading, not a measurement. With the 503, it would tell a user who removed every model on purpose that the backend is restarting. Dropping it returns to the existing behaviour.
- **Lands in:** #786
- **Supersedes:** rr-endpoint-503-2 (in part: fixing the empty catalog in this PR)

### rr-endpoint-503-2 — a known-but-down backend answers 503

- **Date:** 2026-10-29
- **Decided by:** operator
- **Status:** partly superseded by rr-endpoint-503-4
- **Question:** future/0194: a model whose backend is briefly down answers 404, which a retrying client treats as permanent. The plan answers 503 with Retry-After instead. It raised three scope questions:
  - Q-A: an alias whose target is an exact model on a down backend;
  - Q-B: whether to add Retry-After to the existing peer-unreachable 503;
  - Q-C: whether LM Studio and oMLX must err on an empty catalog.

  The plan also needed the invariants.md wording.
- **Decision:**
  1. Arbiter, provisionally: the plan is greenlit.
     - Q-A: such an alias runs the same down checks, and class-target aliases stay 404 as a residual.
     - Q-B: no; the peer-unreachable 503 is unchanged.
     - Q-C: fixed in this PR (later dropped by rr-endpoint-503-4).
     - Retry-After stays at 60 seconds. This rests on a reading of the pinned Hermes retry code, stated as a reading.
  2. Operator: invariants.md §Inference endpoint says the Content-Type-only response rule governs forwarded upstream responses, and the endpoint's own refusals set their own headers, today only Retry-After on the backend-down 503. endpoint.md gains the matching sentence.
  3. Operator: a new invariant bullet, in the builder's corrected text:
     - A model whose servable pool is on a known-but-down backend answers 503 with Retry-After (60 seconds), never 404, while that backend stays known-down.
     - Known-but-down means an enabled local pool on an Unreachable backend, or a pool a peer last advertised whose backend view now reads Unreachable.
     - Servable means the pool is on a Local backend (hosted never counts) and passes the flavor gate and the fleet-use scope it would face when up.
     - A removed backend, a locally disabled pool, or a model that a reachable backend no longer serves stays 404. A peer pool disabled during the outage answers 503 until the backend returns.
     - A down backend on an unreachable peer keeps the peer-unreachable 503, and only a local down backend replaces it.
     - The peer half is RAM-only requester memory, never a routing candidate, and `route.decided` is unchanged.
- **Why:** The alias case would otherwise reach the same run-ending 404 by another door. At 60 seconds, the reading of Hermes's retry code gives at least six minutes of retries, so 60 seconds stands with margin.
- **Lands in:** #786
- **Supersedes:** none

### rr-panoptest-process-19 — a box tree is restaged with its mtimes bumped before each run

- **Date:** 2026-10-29
- **Decided by:** arbiter
- **Status:** in force
- **Question:** A pre-check of rr-panoptest-process-17's fix found another silent hazard in the box procedure. rsync and tar restore source mtimes, so after a splice is reversed and the tree re-synced, cargo can reuse the spliced build while the file's hash reads unspliced. tools/fleet/remote-gate already touches every source file after its sync for this reason.
- **Decision:** The odin step uses remote-gate's rsync flags and its mtime bump: every source file is touched after every sync. On mjolnir, the tree is touched after every tar extract. A stopping point was adopted with it: if the next pre-check finds anything else in the box procedure, no further clause is added. Instead, the odin and mjolnir step-by-step is cut to a pointer to remote-gate's staging, the reversal and hash rules stay, and the remaining detail becomes an owed item for the operator.
- **Why:** The clause states a measured rule the repo already enforces, and a touch can only cause a rebuild. A further defect would show that the prose is re-deriving remote-gate. Then a pointer to the one staged procedure is the simplest correct form.
- **Lands in:** #783
- **Supersedes:** none

### rr-panoptest-process-17 — the box reverses each splice before the next

- **Date:** 2026-10-29
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The operator's extra review round on #783 found a MAJOR. The box-side steps applied a splice on odin or mjolnir but reversed it only in the local worktree. In a batch, a later splice's run or the control could run with an earlier splice still applied, and the earlier splice's red would be recorded as the later one's proof.
- **Decision:** On the box too, the splice is reversed with `git apply -R` before the next splice or the control, and the file's sha256 is checked to be the unspliced one again. Two wording lines on the trailer grammar are corrected in the same commit. The round's three other findings go to the operator at merge words, and no further review round follows.
- **Why:** The hazard produces silently wrong evidence, the worst class. The earlier ruling had sent any MAJOR from that round back into scope.
- **Lands in:** #783
- **Supersedes:** none

### rr-panoptest-process-15 — a box run checks the spliced file's sha256

- **Date:** 2026-10-29
- **Decided by:** arbiter
- **Status:** in force
- **Question:** #783's delta fix added a mechanical offset check after applying a splice: `git diff -- <path> | cmp -s - <patch>`. A pre-check found it cannot run on odin or mjolnir, whose trees have no `.git`, so the check would refuse every correct apply there.
- **Decision:** A two-step check:
  1. In the local worktree, at the head under proof, the splice is applied and compared against its patch with `cmp`, and the spliced file's sha256 is noted.
  2. On the box, after `git apply`, the file's sha256 must equal the local one, else the run stops.
- **Why:** It adds no mechanism beyond a hash compare already exercised, it fails closed, and it binds the run to the exact spliced bytes.
- **Lands in:** #783
- **Supersedes:** rr-panoptest-process-13 (in part: the offset check's form)

### rr-panoptest-process-13 — a splice trailer needs a run id and a sha, and the dated scope names its deviations

- **Date:** 2026-10-29
- **Decided by:** operator
- **Status:** partly superseded by rr-panoptest-process-15
- **Question:** #783's delta found eight problems, all in round 1's fixes. Round 1's one-token label grammar for splice trailers refused the form history uses, a run id followed by a note. The dated-scope sentence said earlier closes stand as recorded, but some closed splices were a ruled deviation (W46, M8.x-pins), not accepted proofs.
- **Decision:**
  1. The operator approved loosening the grammar. A splice trailer must contain a panoptest run id and end with `at <sha>`. Pure prose, a missing sha and an uppercase sha are still refused, so a run id is still required.
  2. The operator chose to amend the skill sentence so that earlier close texts stand with their recorded deviations (W46, M8.x-pins). CLAUDE.md stays byte-identical.
  3. The operator granted one more review round beyond the cap. Its findings go to merge words unless one is a MAJOR.
  4. The arbiter ruled one fix commit: the loosening, a mechanical offset check after each apply, the removal of an absolute claim about bare test filters, and the amendment. Two findings are not changed.
- **Why:** Round 1's grammar refused the run-id-with-a-note form that the trailers in history use. A relaxed gate is the operator's call, not the arbiter's.
- **Lands in:** #783
- **Supersedes:** rr-panoptest-process-11 (in part: round 1's one-token label grammar and the scope sentence's wording)

### rr-panoptest-process-11 — the prose-red rule applies to proofs from 2026-10-29 on

- **Date:** 2026-10-29
- **Decided by:** operator
- **Status:** partly superseded by rr-panoptest-process-13
- **Question:** #783's first review round raised a design finding. The new rule that a prose red proves nothing contradicted closed phases whose closes rest on prose reds, because the rule had no dated scope. Options: a dated scope sentence in the testing skill; that plus an owed item to re-prove the closed phases' prose-only splices; or no change.
- **Decision:**
  1. The testing skill states that the rule applies to proofs made from 2026-10-29 on. Earlier close texts stand as recorded, and a later diff that touches one of their pins re-proves it under the rule, as `evidence.mjs touched` already requires. CLAUDE.md stays byte-identical.
  2. The round's seven patches were approved. One is a measured correction: `git apply` does apply a patch at an offset, so an offset means the patch is remade.
  3. The arbiter ruled this, and the operator confirmed it. The re-proving owed item was not ordered.
- **Why:** The sentence states what `touched` already enforces and changes no record. Re-opening two closed phases' proofs with no defect behind them was the operator's to order.
- **Lands in:** #783
- **Supersedes:** none

### rr-panoptest-process-3 — a discrimination proof is a cited panoptest run

- **Date:** 2026-10-29
- **Decided by:** operator
- **Status:** partly superseded by rr-claude-md-hygiene-1
- **Question:** Plan B for a docs PR on discrimination proofs: a CLAUDE.md workflow bullet to replace the mutant-shaped one, the testing skill's text, one plan-template §Evidence sentence, and a matching line for the builder agent. Approve as drafted, with edits, or hold?
- **Decision:**
  1. Approved as drafted, as one docs PR with one review and one delta.
  2. A discrimination proof is a panoptest run, cited by run id and counts. A hand splice is a patch applied with `git apply`, then a `discriminate` run, with Linux-only pins run on odin. A generator's mutant runs through `mutants-one-workspace`. Zero tests selected reads as an instrument error.
  3. The builder agent's line was drafted for the operator to apply.
  4. The arbiter added a retention rule, to hold until panoptest can fetch remote runs. A cited run resolves only in the store where it ran, and stores prune old runs. So each cited run's directory is copied into the session archive at close, and the box tree is kept until the PR merges.
- **Why:** The text encodes what the session measured. It drops CLAUDE.md's `integrity-file` claim, because a whole-file sweep times out and was never usable as a proof.
- **Lands in:** #783
- **Supersedes:** none

### rr-panoptest-process-2 — mac-dev, odin and mjolnir may run mutation sweeps

- **Date:** 2026-10-29
- **Decided by:** operator
- **Status:** in force
- **Question:** Which box, if any, may run a diff-scoped mutation sweep? A standing rule barred sweeps on shared boxes, and the measured yield was low: the generator reproduced few of a PR's hand splices and none of its review findings.
- **Decision:**
  1. mac-dev, odin and mjolnir may each run mutation sweeps as needed, like any other fleet job. A sweep runs when the box is available under its usual access rules (fleet-lock on odin) and when it is relevant to the work. It is deferred when it would complicate or block something that matters.
  2. The rule against sweeps on shared boxes is read as boxes shared with CI, frigg's guests, not odin.
  3. The cheap `cargo mutants --in-diff --list` step in the PR body stays as the first step.
  4. panoptest was tried on mjolnir as a fast follow, built from the same source in the session's one folder. If it worked, a user-area install was approved on the same terms as odin's.
- **Why:** odin is not a CI runner, so a sweep there conflicts with no CI.
- **Lands in:** #783
- **Supersedes:** none

### rr-reroot-runbook-2-9 — the rollback kits are deleted at W3's close

- **Date:** 2026-10-29
- **Decided by:** operator
- **Status:** in force
- **Question:** Under the re-root's forward-only plan, each seat's rollback kit is useful only until the relay swap in §10. A kit holds the seat's config and its cached old-root voucher, and no private keys. The data inventory kept everything through W4. Delete the kits at W3's close, or keep everything through W4?
- **Decision:** §12 step 3 deletes the old app and each seat's kit at W3's close. The identity map and notes are kept through W4 and then deleted, and the redacted ceremony record is retained. The data-inventory row says so.
- **Why:** Nothing is retained without a purpose: after the swap, a kit holds nothing a rollback could still use.
- **Lands in:** #774 (reaches main with #759)
- **Supersedes:** none

### rr-reroot-runbook-2-7 — fsn1's swap checks the staged digests before the first install

- **Date:** 2026-10-29
- **Decided by:** operator
- **Status:** in force
- **Question:** #774's review found that fsn1's swap in §10 has no recovery copy. It installs the new root public key, then the snapshot, then restarts, overwriting the old files. A failed second install, or a hard restart failure, would leave the fleet's only relay down with no rehearsed exit. Options: keep it forward-only; keep a plain copy of the old files; or check the staged files' digests before the first install.
- **Decision:** §10 checks the staged files against the Mac's digests before the first install, so a wrong or partial file stops the chain before anything is overwritten. The step has never run on fsn1, so it runs first in the W2 rehearsal of the beta relay's swap, or else it is filed as a rehearsal item. The forward-only boundary at the first install is unchanged.
- **Why:** The check catches a wrong or partial file before anything is overwritten. A copy of the old files would add custody with no recovery use.
- **Lands in:** #774 (reaches main with #759)
- **Supersedes:** none

### rr-reroot-runbook-2-2 — the mjolnir stop is seat-only, and a regenerated PIV key keeps its policies

- **Date:** 2026-10-29
- **Decided by:** operator
- **Status:** in force
- **Question:** Three wording points in the re-root PR:
  1. The release-readiness README's W3 paragraph described the mjolnir stop as a kill of any surviving runner or proxd, which is a host-wide kill by name.
  2. The PRD's T1+T2 track row did not cite the re-root's owed items.
  3. The operator's YubiKey line said the touch policy is never touched, but regenerating the PIV key sets its PIN and touch policies.
- **Decision:** All three are approved as proposed:
  1. The W3 paragraph reads: the task stop, then a kill of the seat's own proxd.exe, never a host-wide kill by name, per the runbook's §3.
  2. The track row cites owed t1/01 and t1/02.
  3. The YubiKey line gains a clarifier: a regenerated key keeps its PIN and touch policies at ALWAYS, which enrollment requires.
- **Why:** Not recorded.
- **Lands in:** #774 (reaches main with #759)
- **Supersedes:** none

### rr-t1-02-4 — the runner note claims only what the three lock-free kills show

- **Date:** 2026-10-29
- **Decided by:** arbiter
- **Status:** in force
- **Question:** #785 (owed t1/02: the Windows seat runner that survives a task stop) drew ten findings in its delta review, all valid: the text claimed more than the evidence supports. Fix them in one commit at the review cap?
- **Decision:** All ten in one commit, with no further round. Each claim narrows to what the transcripts show. In the three kills on record where the state lock was free, the orphaned runner's one relaunch started no proxd and the seat stayed down. The mechanism is unverified and the other path was never sampled, so the procedure has a stop also end the runner (re-root runbook §3). The note says noted rather than confirmed. The dates give both the local and the UTC day. Attributions inferred from timing are marked as inferred. An instrument that failed is recorded as a failure, not as zero lines.
- **Why:** Every fix narrows a claim to what the transcripts show.
- **Lands in:** #785 (reaches main with #759)
- **Supersedes:** rr-t1-02-2 (in part: the dated note's wording, which now claims only what the three lock-free kills show)

### rr-t1-02-2 — the M8.5 statement stands and the runner stop stays

- **Date:** 2026-10-29
- **Decided by:** operator
- **Status:** partly superseded by rr-t1-02-4
- **Question:** During #785's review, a read of the seat's start log and proxd's log showed one shape in all seven task-stop and kill events: after its proxd is killed, the surviving runner logs one relaunch 10 seconds later and starts no proxd. A correction to gortyn/8.5's record, approved earlier and not yet merged, said the runner brings proxd back, a premise the logs contradict. Withdraw that correction?
- **Decision:** The arbiter ruled provisionally, and the operator later confirmed the withdrawal:
  1. The unmerged correction is withdrawn. M8.5's original statement, that the seat stays down until the rollback script runs, stands with a dated note.
  2. The re-root runbook, the PRD's W3 line and future/0255 keep the explicit runner stop (the task, then the runner, then proxd, then a check that none remain), and after a start they check for exactly one runner. The rationale is rewritten as measured, and the claim that the runner relaunches on the old root is dropped.
  3. Owed t1/02 stays Fixed.
  4. The review's other findings are patched.
- **Why:** The approved correction rested on a premise the logs measured false. Restoring the record's original text is the conservative direction, and the explicit runner stop is fail-safe whether or not the relaunch could ever succeed.
- **Lands in:** #785 (reaches main with #759)
- **Supersedes:** none

### rr-t11-07-8 — a failed create forfeits its handshake before the stop in its own rollback

- **Date:** 2026-10-29
- **Decided by:** arbiter
- **Status:** in force
- **Question:** #773's delta found that the round-1 forfeit ran after the stop's observation window of up to 5 seconds, so a hello arriving inside that window could still complete the handshake. It also found that rollback-only policy had spread into the shared close and into destroy. Options: move the forfeit into create's own rollback, move it to create's arm with the pins reverted, or revert it and file an owed item.
- **Decision:** A new `roll_back_failed_append` method owns create's future/0155 append-failure rollback. In order, it unregisters egress, forfeits the pending nonce and credentials before the stop, closes through `close_with_stop` with `CloseFor::CreateRollback`, logs a WARN on an error, and adds the caller-text suffix. `close_with_stop` goes back to its earlier body plus the caller parameter, and destroy stays byte-identical to main. Hermetic pins go through the method with an injected stop. The window finding is treated as a MAJOR under rr-704-7's cap-doubt direction, so one more narrow delta runs on the commit.
- **Why:** The forfeit belongs at the one site that knows nobody is being served, before any window opens. Reverting would regress main, and moving it without its pins would leave the new behaviour unpinned.
- **Lands in:** #773
- **Supersedes:** rr-t11-07-6 (in part: where and when the forfeit runs)

### rr-t11-07-3 — the failed-create error names what still reaches the sandbox

- **Date:** 2026-10-29
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The suffix ruled in rr-t11-07-1 told create's caller that destroy can reach a kept sandbox. In the unaddressable case, though, a destroy issues no kill, closes the row Orphaned and returns success while the container may still run, and reconcile then stops looking for it. Which wording?
- **Decision:** The suffix says the sandbox may still be running and that its row stays active for its supervisor and wall clock. It is appended only while the sandbox's entry is still present after the error; rr-t11-07-1's gating stands. A claimed close whose row write failed keeps the bare error text.
- **Why:** Every clause is true in both the unconfirmed and the unaddressable case, and the text names no action whose success would mislead.
- **Lands in:** #773
- **Supersedes:** rr-t11-07-1 (in part: the suffix's wording)

### rr-t11-07-0 — the shared close knows whether a destroy or a rollback called it

- **Date:** 2026-10-29
- **Decided by:** arbiter
- **Status:** in force
- **Question:** future/0155's create append-failure arm on native Linux closes through the same path as destroy. That path's unaddressable branch closes the row Orphaned and removes the directories, so a rollback could orphan a container that may still be running (owed t11/07). How does the rollback keep the row?
- **Decision:** `close_with_stop` takes a caller parameter, the `CloseFor` enum with `Destroy` and `CreateRollback`, rather than a bool. Destroy passes `Destroy` and keeps its exact behaviour. The rollback passes `CreateRollback`, under which an unaddressable sandbox takes the unconfirmed exit: nothing is claimed, nothing is torn down, the directories stay, the row stays active with its entry, and an error is returned. No audit row is written and no normative text changes. One pin checks that the entry is present after the error.
- **Why:** A non-operator rollback closes a row only on an observed death (rr-t11-03-5). Because this arm runs after the entry, the supervisor and the wall clock exist, they still reach the sandbox, unlike the entry-less case of owed t11/08.
- **Lands in:** #773
- **Supersedes:** none

### rr-t13-11-21 — a gone caller stops a launch before its pre-issues in a follow-up PR

- **Date:** 2026-10-29
- **Decided by:** operator
- **Status:** in force
- **Question:** Two follow-ups to #778's review. A launch whose caller is gone still runs its pre-issues and its create (owed t13/22): fix it in #778, track it, or fix it in a follow-up PR, and is it a release blocker? And the async job's stop label, `client_disconnected`, is inexact when the session ended for another reason: keep it, or add an exact reason string? A new reason string is the operator's normative call, not a forbidden one, as the arbiter had wrongly suggested.
- **Decision:**
  1. #778 goes final untouched. The same builder opens a small follow-up PR from main, not stacked on #778. In it, a launch checks its stop before the first pre-issue and before the create, on both the async door and the sync door. A stopped launch answers through a new internal `RecipeLaunchError` variant mapped to the existing `unavailable` code. Each door gets one wire test, the change gets a splice, and the PR body states the sync door's change.
  2. The job keeps `client_disconnected` with its doc note, and no new reason string is added.
- **Why:** The arbiter's assessment, which the operator took: not a release blocker. The orphaned sandbox is future/0073's accepted mid-create state, no authority outlives the session, and a later owner session can destroy it. Folding the fix into #778 late would reset its review cap and change the sync door.
- **Lands in:** #782
- **Supersedes:** none

### rr-t13-11-16 — the seal ships without a narrower write hold or a launch stop check

- **Date:** 2026-10-29
- **Decided by:** operator
- **Status:** in force
- **Question:** #778's review raised two design items. R1: release the seal lock's write side after the walk and before the revoked rows. R5: have a launch consult its fired stop before its pre-issues and its create, which would also change the sync door.
- **Decision:**
  1. The operator: R5 is not changed in #778 and becomes owed t13/22. It was later fixed in a follow-up PR (rr-t13-11-21).
  2. The arbiter, applying the operator's acceptance of the measured lock (rr-t13-11-15): R1 is not changed. The write side stays held across the rows, and the narrower hold is named as the cheapest candidate in owed t13/21.
  3. The review round's patch to the job's stop cause drops the `request_during_exec` arm, because a frame sent during a different, synchronous exec would mislabel the async job's exec. The job says `client_disconnected` for every close that is not a shutdown.
- **Why:** R1 reopened a design the operator had just accepted, and it would loosen the audit chain's ordering against other sessions' mints. R5 is a product behaviour change on the sync door, which is the operator's call.
- **Lands in:** #778; applied in #782
- **Supersedes:** rr-t13-11-13 (in part: the `request_during_exec` arm)

### rr-t13-11-15 — the daemon-wide seal lock ships as measured

- **Date:** 2026-10-29
- **Decided by:** operator
- **Status:** in force
- **Question:** While a session close runs, the seal lock stalls every new mint daemon-wide, and the close revokes all of the session's grants. The app's long-lived session accumulates grants with every launch. Measured on one Mac, the close grows by about 0.3 ms per grant, about 130 ms at 400 grants; Linux and Windows were not measured. Accept that stall, or build a narrower lock now?
- **Decision:** Accept the general lock as measured. The large-close figures (50, 200 and 400 grants) and their measurement instrument go in the PR body and t13/11's Shipped text. A new owed fix-optimization item, t13/21, holds the narrower seal lock (a per-session lock, or a seal persisted inside the transaction), with these figures as its trigger and a Linux measurement required before it is built. #778 makes no design change.
- **Why:** The arbiter's grounds: a narrower lock would reopen the design the operator chose in rr-t13-11-7 and reset the review again.
- **Lands in:** #778
- **Supersedes:** none

### rr-t13-11-9 — a closed session mints no capability

- **Date:** 2026-10-29
- **Decided by:** operator
- **Status:** in force
- **Question:** The rule approved in rr-t13-11-2, that a closed session mints nothing, holds for capabilities only. The credentials broker can still mint a credential handle after the close from a pass checked before it; the handle is unusable because every use re-validates, so no authority leaks. Narrow the rule, name the exception inline, or fix the broker in this PR?
- **Decision:** Narrow it. The CLAUDE.md line says that a closed session mints no capability: `revoke_session_capabilities` seals the session before its snapshot, and every capability mint path refuses a sealed session under the same lock. invariants.md says the same and adds that a credential handle minted from an earlier pass stays unusable (owed t13/19). The async-jobs wording from rr-t13-11-2 is unchanged.
- **Why:** The rule then states exactly what the code enforces, and the gap has an owed item. A broker fix would either leave a race or couple the broker to the engine's lock.
- **Lands in:** #778
- **Supersedes:** rr-t13-11-2 (in part: "mints nothing" and "every mint path")

### rr-t13-11-7 — both revoke paths hold the seal lock across their walk

- **Date:** 2026-10-29
- **Decided by:** operator
- **Status:** partly superseded by rr-review-tiers-1
- **Question:** A read-only adversarial pass found that while a session's cascade runs, another live session of the same owner could attenuate a parent bound to the closing session and land a live child under a revoked parent. The same race already existed against a plain revoke by id. Fix only the session case inside attenuate, or have both revoke paths hold the seal lock's write side across their walk? The pass also found that an unusable credential handle could be minted after the close, and that a failed snapshot leaves every grant live.
- **Decision:**
  1. The operator overrode the arbiter's narrower fix and chose the general one. `revoke` and `revoke_session_capabilities` hold the write side across their subtree walk and their rows, so an attenuation lands wholly before the walk or is refused. No owed item is filed for the race. The lock's figures are re-measured, and the PR body states the new consequence: every revoke pauses all mints for the length of its walk.
  2. The credential-handle finding becomes owed t13/19. The failed-snapshot finding becomes a Bounds line in owed t13/15 and a residual in t13/11.
  3. The operator: a new fix taken into a PR during a round resets the review cap, so the added work gets a fresh review round and one delta. Deltas on the PR's own earlier fixes stay capped.
- **Why:** The general fix closes both the session-close case and the race against a revoke by id, by construction.
- **Lands in:** #778
- **Supersedes:** none

### rr-t13-11-2 — the async-jobs wording and a closed-session rule

- **Date:** 2026-10-29
- **Decided by:** operator
- **Status:** partly superseded by rr-t13-11-9
- **Question:** invariants.md's async-jobs bullet said that at session close running tasks detach and a launch's products cascade with the session, which t13/11's fix changes. Replace that parenthetical, and also add a new invariant bullet and a CLAUDE.md checklist line for the seal?
- **Decision:** Both. The async-jobs parenthetical now says that a running launch is signalled like the sync door's exec stop and runs its create to its end, and that the engine seals the session before its revoke, so no grant is minted for or by a closed session after the cascade's snapshot. A new §Capabilities bullet in invariants.md and one CLAUDE.md line state that a closed session mints nothing, with the seal-before-snapshot and same-lock clauses. rr-t13-11-9 later narrowed that rule to capabilities.
- **Why:** Not recorded.
- **Lands in:** #778
- **Supersedes:** none

### rr-t13-11-1 — a closing session is sealed before its snapshot

- **Date:** 2026-10-29
- **Decided by:** arbiter
- **Status:** in force
- **Question:** owed t13/11: an async recipe launch could mint live grants after its session had closed. How is that closed, and with which refusal, memory bound and scope?
- **Decision:**
  1. At the engine: a set of sealed sessions behind one lock. `revoke_session_capabilities` seals the session before it takes its snapshot. Every mint path (issue, issue from a template, attenuate, session instantiation) holds the lock's read side across the seal check, the store insert and the `capability.issued` row, and refuses a sealed session. A mint either committed before the seal, so the snapshot sees it and the cascade revokes it, or it sees the seal and refuses.
  2. The refusal reuses the existing not-authorized error, so no spec signature changes.
  3. The sealed set is never pruned; pruning is an owed item filed in the same PR.
  4. Session close fires each running launch job's exec stop, as the sync door's does.
  5. No new audit kind, denial reason, wire tag or error code. The time a close waits is measured, not assumed.

  rr-t13-11-7 later widened the write side to both revoke walks, and the job's stop cause was refined in rr-t13-11-16.
- **Why:** Every mint is either seen by the cascade or refused, with no re-sweep and no abort. Aborting a job mid-create is not cleanup-safe, and awaiting it would keep grants live.
- **Lands in:** #778
- **Supersedes:** none

### rr-t13-12-16 — the post-sleep retirement covers the cached agent connection too

- **Date:** 2026-10-29
- **Decided by:** operator
- **Status:** in force
- **Question:** #779's review asked two things. Should the post-sleep retirement also count several short sleeps that together pass the peer's idle timer? And should it also retire the cached outbound agent-forwarding connection, which wedges the same way after a long sleep (owed t13/23)?
- **Decision:**
  1. The operator: the retirement also covers the outbound agent connection, with its own stale close. Owed t13/23 narrows to the awake case. Inbound and inference connections are untouched.
  2. The arbiter: the single-gap rule stays. The fragmented-sleep shape becomes an owed item that cites three measured runs of exactly that shape, none of which wedged, with per-connection accumulated sleep as its candidate design.
- **Why:** The agent connection is dead after such a sleep by the same construction, and the mechanism and proof are identical. The fragmented case is unobserved against three measured non-wedges, so it is a measurement item, not a design change.
- **Lands in:** #779
- **Supersedes:** none

### rr-t13-12-12 — a host sleep past 30 seconds retires the cached ssh connections at wake

- **Date:** 2026-10-29
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The short design for rr-t13-12-11: the threshold, how proxd's resume signal reaches the mesh supervisor, and when the cached connections are cut.
- **Decision:**
  1. The threshold is a sleep longer than 30 seconds, the QUIC maximum idle timeout, held in one mesh constant that cites iroh's transport builder as the operative source.
  2. proxd's single host-resume detector sends a `HostResumed` event to the mesh supervisor through a client handle. Seats without a mesh pass none.
  3. On that event the supervisor terminates every cached ssh connection it dialed, through the existing stale path, so the next dial is cold. Cutting at wake rather than lazily at the next dial is a deviation, accepted provisionally for the operator's veto.
  4. The hermetic tests include a row at exactly 30 seconds that must not retire anything.
- **Why:** The eager cut keeps the ruling's substance with less mechanism and the same consequence, and it also frees long-lived callers that would otherwise wait on a dead connection.
- **Lands in:** #779
- **Supersedes:** none

### rr-t13-12-11 — never reuse a cached ssh connection after a long host sleep

- **Date:** 2026-10-29
- **Decided by:** operator
- **Status:** in force
- **Question:** A live lid-sleep run on mac-dev showed that the silence-bound fix handled a dark wake but not a full wake: datagrams kept arriving on a connection whose data path was dead, so a per-connection count cannot tell dead from slow after a host sleep. Decide on received ACK frames instead, stop reusing cached connections after a long sleep, or ship as is and file the rest? And should mac-dev roll back?
- **Decision:** After a host sleep longer than the QUIC idle timeout (30 seconds), a cached ssh connection is never reused. The first dial after such a wake dials fresh through the existing stale-replacement path, using proxd's host-resume signal wired into the mesh supervisor. The silence check stays as the second line for moves while awake. The PR body states the consequence: that first dial cuts any session riding the cached connection, which is already wedged. The ACK option is not built because it is unmeasured, and the run ruled out a per-peer test. mac-dev keeps its current build. The review cap resets for the new work, whose proof is the same lid-sleep run with its prediction written first, plus a hermetic pin.
- **Why:** After such a sleep the peer has dropped the connection by construction; both observed wedges followed long sleeps. The ACK option rests on an unmeasured hypothesis.
- **Lands in:** #779
- **Supersedes:** none

### rr-t13-12-4 — the cached-connection silence bound is 10 seconds

- **Date:** 2026-10-29
- **Decided by:** operator
- **Status:** in force
- **Question:** A rig with a local rate-limited relay disproved one premise of the liveness check: with bulk traffic on another connection to the same peer, a live cached connection can stay silent for several seconds, so a 5-second bound cuts live, queued connections. Move to 10 seconds, or require silence across every connection to the peer?
- **Decision:** The silence bound is 10 seconds. The fix build logs the peer-wide received count beside the per-connection count at each decision, so the next live run shows whether a peer-wide test would also catch the wedge; if it would, that option returns to the operator. The rig's other finding, that interactive ssh through a busy rate-limited relay fails whatever this item does, is filed as an owed item for the relay work. The commit body drops the refuted premise.
- **Why:** The option's grounds: a wedge still recovers well inside the client's 30-second give-up, and the bound covers the silence measured at the higher rig rate.
- **Lands in:** #779
- **Supersedes:** rr-t13-12-2 (in part: the 5-second bound)

### rr-t13-12-2 — a cached connection is replaced only when it has gone silent

- **Date:** 2026-10-29
- **Decided by:** operator
- **Status:** partly superseded by rr-t13-12-4
- **Question:** owed t13/12: after a network move, the ssh dial leg reuses a dead cached mesh connection and wedges. At what bound does a cached exchange fall through to a fresh dial, and does the fall-through cut the old connection, given that on a busy, rate-limited relay a slow but live connection looks the same as a dead one to a fixed timeout?
- **Decision:** A liveness check rather than a fixed timeout. At the silence bound (5 seconds as first ruled) the leg falls through only if the cached connection has received nothing from its peer since the open frame went out; otherwise it keeps waiting, up to the 30-second bound. The old connection is closed and replaced only on that silent branch. Two assumptions, that relay-delivered packets count as received and that a dead connection receives nothing, are confirmed by measurement before the code is trusted. A rate-limited relay rig measurement lands before the item closes.
- **Why:** The re-analysis showed that a fixed bound gains nothing on a busy relay, where the fresh dial waits in the same queue, and that closing the old connection would kill the very transfer that filled the queue. A dead path is silent, while a slow live one is still receiving.
- **Lands in:** #779
- **Supersedes:** rr-t13-12-1 (in part: the fall-through condition)

### rr-t13-12-1 — a cached ssh exchange is bounded and falls through to a fresh dial

- **Date:** 2026-10-29
- **Decided by:** arbiter
- **Status:** partly superseded by rr-t13-12-2
- **Question:** owed t13/12: the ssh dial leg opens a stream on the peer's one cached mesh connection with no bound, waits up to 30 seconds for a decision that never comes on a dead path, and never falls through to a fresh connection. Greenlight the fix's shape?
- **Decision:**
  1. A named constant bounds the whole cached exchange: the stream open, the open-frame write and the decision read. If the exchange ends before a decision decodes, the leg resets that stream and dials fresh in the same request, carrying the old connection as stale. A decoded decision, refusals included, is final. The fresh path keeps its 30-second bounds. The bound's value and whether to cut the old connection were left to the operator (rr-t13-12-2).
  2. The stream open on a freshly registered candidate is bounded too, as the agent leg's already is, in one small commit.
- **Why:** Without a fall-through, every dial wedges until QUIC's idle timeout closes the dead connection.
- **Lands in:** #779
- **Supersedes:** none

### rr-t9-23-18 — the bounded-egress invariant states its own-copy limit

- **Date:** 2026-10-29
- **Decided by:** operator
- **Status:** in force
- **Question:** #775's delta found that the invariant's enforcement sentence overstated the guard, because CI runs the PR's own copy of the script. A later line also said the third rule keeps the framework diff empty, while listed transitions now pass. Add two word-only clarifications, or leave both open?
- **Decision:** The enforcement sentence gains a parenthetical: CI runs the PR's own copy of the script, so an edit to the script itself is guarded by review, and a GitHub-side guard is owed t9/24. The later line says the third rule keeps that diff empty unless an exact transition is approved. gortyn/phase-6's close texts stay untouched as history.
- **Why:** The invariant should not overstate its guard, and closed records are not edited.
- **Lands in:** #775 (reaches main with #759)
- **Supersedes:** none

### rr-t9-23-17 — the bounded-egress tripwire runs as the job's last step

- **Date:** 2026-10-29
- **Decided by:** arbiter
- **Status:** in force
- **Question:** As the first step of CI's agent-hooks job, a failing bounded-egress tripwire skipped every later self-test in the job. Move it to the end with a not-cancelled condition, give it its own job, or leave it first?
- **Decision:** The tripwire is the agent-hooks job's last step and runs unless the run is cancelled. The script header and the step comment say so. The delta's four small fixes ride the same commit, with no further review.
- **Why:** It still runs on every PR, and its failure hides no other self-test. A job of its own would spend gate machinery for the same visibility.
- **Lands in:** #775 (reaches main with #759)
- **Supersedes:** none

### rr-t9-23-15 — deferrals found in a round stay owed items

- **Date:** 2026-10-29
- **Decided by:** operator
- **Status:** in force
- **Question:** The operator had chosen to record a declined optimization (a blobless partial clone for the agent-hooks checkout) as a docs/future note, but CLAUDE.md says a deferral found during a phase is an owed item, never a docs/future entry. Which form, and does the choice make a rule?
- **Decision:** The record stays docs/future entry 0321, as rr-t9-23-14 ruled, and no owed item is filed. The arbiter had first ruled for an owed item, and then read the operator's override as a rule that, during release readiness, a minor not planned for the release goes to docs/future. The operator vetoed that reading: there is no new general rule, deferrals found during a round stay owed items, and 0321 is a one-off the operator pre-triaged as minor.
- **Why:** The operator chose docs/future because the item was minor, and wanted the existing process kept.
- **Lands in:** #775 (reaches main with #759)
- **Supersedes:** none

### rr-t9-23-13 — the signing paths stay byte-unchanged apart from listed transitions

- **Date:** 2026-10-29
- **Decided by:** operator
- **Status:** partly superseded by rr-invariants-4580-1
- **Question:** invariants.md said the ceremony and signing paths stay byte-unchanged, proven by diff, while the approved sentence just below it lets a listed transition pass. The mesh rules said the nine files stay byte-unchanged as well. Reconcile them?
- **Decision:** Approved verbatim as proposed. invariants.md says the ceremony and signing paths stay byte-unchanged, proven by diff rather than asserted, apart from an exact, commit-cited transition listed in the script's `APPROVED_CHANGES`. The mesh rules say the nine ceremony and signing files stay byte-unchanged apart from listed, exact transitions, as the bounded-egress script asserts on the real tree in CI.
- **Why:** The two lines say exactly what rr-t9-23-4 ruled and what the script enforces.
- **Lands in:** #775 (reaches main with #759)
- **Supersedes:** none

### rr-t9-23-12 — the bounded-egress script is judged by its own copy and review guards it

- **Date:** 2026-10-29
- **Decided by:** operator
- **Status:** in force
- **Question:** CI runs the PR's own copy of the bounded-egress script, so a PR that edits a signing file can also add its own approval entry or drop the path from the list, and check 3 passes. State the limit, add an ancestry check, read the lists from the base's copy, or require code-owner review?
- **Decision:** One honest-limit sentence in the script: CI runs the PR's own copy, so a PR that edits the script is judged by its own edit, and review of ios/tools/ is the guard. Code-owner review on the script and the nine files becomes question 5 of owed t9/24, decided with its ruleset measurement. No ancestry check and no read of the base's copy.
- **Why:** This is the trust model rr-t9-23-2 ruled. Reading the base's copy would break the same-PR procedure of rr-t9-23-4 and the beta-2 merge's path, and only a settings change adds real protection.
- **Lands in:** #775 (reaches main with #759)
- **Supersedes:** none

### rr-t9-23-4 — a ruled signing-file edit lands with an approval entry in a second commit

- **Date:** 2026-10-29
- **Decided by:** operator
- **Status:** in force
- **Question:** rr-t9-23-2's allow-list changes how every future ruled edit to one of the nine signing files lands, not only the beta-2 merge. Such an edit turns the CI check red until the script lists its exact blob transition, and the entry must cite a commit that holds the new blob. Confirm that workflow? The operator also asked whether GitHub restrictions on these files could solve the sequencing by construction.
- **Decision:** The edit commit lands first and its approval entry lands in a second commit of the same PR, with one entry per base the edit is later compared against. The script header and future/0130 document the procedure. Owed measurement item t9/24 records whether a ruleset path restriction on the nine files admits the merge queue's merge commits and the beta-2 sub-PR flow, and whether it could carry the authorization in place of the commit cite.
- **Why:** The two-commit shape follows from an entry citing the commit that holds the blob. The ruleset rule's interaction with the queue and with sub-PRs is unmeasured, so it is a measurement item.
- **Lands in:** #775 (reaches main with #759)
- **Supersedes:** none

### rr-t9-23-3 — the bounded-egress check is enforced in CI

- **Date:** 2026-10-29
- **Decided by:** operator
- **Status:** in force
- **Question:** invariants.md said the bounded-egress script is invoked from a runbook and not covered by CI, which the new CI step makes false. Replace that parenthetical?
- **Decision:** Approved verbatim, with both clauses. The rule is enforced by the bounded-egress script, run on the real tree in CI's agent-hooks job against the change's own base (a pull request's base tip, a queue entry's base, a push's before-sha). A change to a signing path passes only as an exact, commit-cited transition listed in the script's `APPROVED_CHANGES`. rr-t9-23-18 later added the own-copy parenthetical.
- **Why:** Not recorded.
- **Lands in:** #775 (reaches main with #759)
- **Supersedes:** none

### rr-t9-23-2 — check 3 passes a signing-file change only as a listed exact transition

- **Date:** 2026-10-29
- **Decided by:** operator
- **Status:** in force
- **Question:** Check 3 of the bounded-egress script fails by design on the beta-2 merge (#759), which carries one approved change to a signing file (the member-cert validity). Pass it with a committed allow-list of exact transitions, a waiver keyed on the branch name, or a label?
- **Decision:** A committed allow-list in the script, beside the signing-file list. Each entry names the path, the blob at the base, the blob after, and the approving commit. Check 3 passes a changed signing file only when its exact pair is listed and the cited commit holds that blob, and it prints a distinct PASS line for each transition. The per-event base (a PR's base tip, a queue entry's base, a push's before-sha) is confirmed.
- **Why:** It is the only option that keeps "proven by diff rather than asserted" true. The waivers would skip all of check 3 for every signing file.
- **Lands in:** #775 (reaches main with #759)
- **Supersedes:** none

### rr-t9-23-1 — the iOS bounded-egress check runs on the real tree in CI

- **Date:** 2026-10-29
- **Decided by:** arbiter
- **Status:** in force
- **Question:** owed t9/23: CI ran the iOS bounded-egress script only on its fixture harness, never on the real tree. Where and how does it run on the real tree?
- **Decision:** A sub-PR into beta-2, which reaches main with #759, adds one step to CI's existing agent-hooks job, which the CI gate already requires. The step has no trigger paths, so it runs on every PR, queue entry and main push, and a missing base fails the step rather than skipping it. The base is chosen per event, which the operator confirmed in rr-t9-23-2. A throwaway draft PR carrying a splice proves the FAIL twin. The close-text line is written and the item's Status stays Owed for the operator's close triage.
- **Why:** Not recorded.
- **Lands in:** #775 (reaches main with #759)
- **Supersedes:** none

### rr-zip-advisory-1 — the zip advisory is fixed by an updater bump

- **Date:** 2026-10-29
- **Decided by:** operator
- **Status:** in force
- **Question:** The critical zip advisory (GHSA-m665-v7pm-7grj) reaches the desktop app only through tauri-plugin-updater. The updater parses zip only on Windows, which no shipped build targets, and only after its signature check. The fix is to bump the updater to its first release on zip 9 and pin zip 9.0.5, which pulls in a desktop-runtime bump and two new crates. Approve it, in the same PR or a separate one, and push when?
- **Decision:**
  1. tauri-plugin-updater goes to 2.14.1 and zip to 9.0.5, and the app manifest's floor for the updater rises to 2.14.1.
  2. The two new crates (static_vcruntime and typed-path) are admitted, and the workspace-wide nix and libc moves are accepted.
  3. The Tauri runtime bump, which includes the signature verifier minisign-verify, stays in the same PR.
  4. The PR is pushed only after the three-day package-age rule clears.
- **Why:** The option's grounds: the other routes broke Linux updates, could not satisfy the updater's version range, or meant owning a fork.
- **Lands in:** #791
- **Supersedes:** none

### cf-764-final-1 — the docs-procedure review cap and the re-root's YubiKey scope

- **Date:** 2026-10-26
- **Decided by:** operator
- **Status:** in force
- **Question:** #764, a re-root runbook into beta-2, drew nine findings in its final narrow delta, after the last allowed round; its four rounds had drawn about 31 findings in all. Merge with a follow-up docs PR, or authorize another round? A reviewer also wanted to forbid overwriting the YubiKeys' credentials until a later work item.
- **Decision:**
  1. #764 merges into beta-2. A follow-up docs PR carries the substantive fixes, the YubiKey scope line, and a live-seat measurement before W2 of whether mjolnir's seat runner survives a task stop.
  2. The re-root may overwrite the mesh-associated YubiKey PIV credentials. It never touches the YubiKeys' FIDO application, PIN or touch.
  3. Two process rules, proposed by the arbiter and adopted by the operator. A docs-procedure PR gets one review and one delta, then stops. A finding that turns on an unmeasured fact becomes a measurement item, never a wording fix.
- **Why:** Each round re-derived procedures from disagreeing sources. Each fix round added text that the next delta then reviewed. The reviewer went back and forth on the one unmeasured fact. The YubiKeys' FIDO application serves purposes outside the mesh.
- **Lands in:** #774 (reaches main with #759)
- **Supersedes:** rr-704-5 (in part: overwriting the YubiKeys without limit)

### cf-egress-check3-1 — phone builds run the bounded-egress check against beta-2

- **Date:** 2026-10-26
- **Decided by:** operator
- **Status:** in force
- **Question:** Check 3 of ios/tools/assert-bounded-egress.sh requires the ceremony and signing files to be byte-unchanged against a base ref, and that ref defaults to main. On the beta-2 branch the check is red by default, because beta-2 carries a ceremony change that main lacks: the member-cert validity goes from 30 to 90 days (future/0130). CI never runs the check itself. Confirm the change and set the base, accept red until beta-2 merges, or owe a CI run?
- **Decision:**
  1. The member-cert validity change is confirmed as an approved ceremony change. The W1–W3 phone-build steps run the check with the beta-2 branch as the explicit base.
  2. An owed item runs check 3 in CI with a ruled base (owed t9/23).
- **Why:** A tripwire that is red by default gets ignored through W1–W3, and the same defect recurs at every later ceremony change on beta-2.
- **Lands in:** #775 (reaches main with #759)
- **Supersedes:** none

### rr-ph8-04-5 — any end of input ends the Windows dial relay

- **Date:** 2026-10-26
- **Decided by:** arbiter
- **Status:** in force
- **Question:** #767's round 1 made a Windows stdin read fault end the relay with exit 255 and a stderr line, separate from EOF. The delta found that Rust std on Windows maps only some pipe errors to EOF on a read. Other codes from a dying ssh.exe would come out as failures on the fix's own main path, and which code Win32-OpenSSH's pipe yields was unmeasured.
- **Decision:** Revert round 1's fault split. The reader again treats EOF and any read error alike. On Windows, any end of the driver's input ends the relay with exit 0, silently, and Unix is unchanged from before the PR. The README and the module docs each say so in one line. Two alternatives were rejected: mapping the pipe-gone codes to EOF, and keeping the split. One narrow delta followed, then no further round.
- **Why:** The std facts made round 1's split a guess that failed on the fix's own main path. Mapping codes would add mechanism on an unmeasured code, and keeping the split risked noise on every Windows session.
- **Lands in:** #767
- **Supersedes:** rr-ph8-04-3 (in part: the Windows stdin read-fault split to exit 255)

### rr-ph8-04-2 — on Windows the dial ends its relay at stdin EOF

- **Date:** 2026-10-26
- **Decided by:** arbiter
- **Status:** in force
- **Question:** owed/gortyn/phase-8/04: Windows ssh.exe through the dial bridge never exits. On the dial side it was measured that after ssh.exe stopped, the dial kept relaying and held the mesh stream and the remote session. By design (future/0146, "not a netcat"), the dial keeps relaying after stdin EOF and expects OpenSSH to end it by a signal, which Windows never sends. Fix shape: (B) on Windows only, stdin EOF ends the relay; (A) EOF ends it everywhere; or (C) the dial watches ssh.exe's process handle. A second question: should one live full session be measured?
- **Decision:**
  1. The arbiter chose (B). On Windows, stdin EOF ends the relay with exit 0, and Unix keeps future/0146's contract. The module docs, the crate README and future/0146 each get a dated per-platform note. A windows-lane test against a stub daemon pipe is proved by a splice.
  2. The operator approved one live measured session on odin-dev.
- **Why:** On Windows the only shipped driver is Win32-OpenSSH's ProxyCommand, whose pipes close only when ssh.exe is exiting or dead, so EOF there never discards bytes the driver still wants. (A) changes a stated design. (C) adds mechanism and a new `unsafe` site.
- **Lands in:** #767
- **Supersedes:** none

### rr-reroot-runbook-7 — the re-root runbook's churned topics are cut to facts

- **Date:** 2026-10-26
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The narrow delta on #764 found six problems, all in the previous round's own fixes. The worst was a ban on PIV regeneration during the sitting, which the arbiter had approved (rr-reroot-runbook-5). It contradicted the operator's earlier ruling that the re-root may overwrite the YubiKeys' PIV contents.
- **Decision:** Mostly reverts, each topic cut to its narrowest form:
  1. The YubiKey text becomes one fact-only line with no added constraint. Overwriting a PIV key is permitted. If one is overwritten, every seat that enrolled the token re-enrolls in the recorded sequence, and again after a rollback.
  2. The mjolnir stop row is exactly the measured seat-only stop. The runner's process chain is stated as a fact, and only proxd.exe is measured as outliving the task stop.
  3. The new grants file is written to a temporary file and then moved, so an unset retire list cannot truncate it.
  4. The config precondition becomes a check, not an edit inside the sitting.
  5. One log read confirms that mjolnir's serve line names mac-dev's new uuid.
  6. The PRD track row is unchanged.

  One final narrow delta covers items 1 and 2, then no further round.
- **Why:** The finding is a MAJOR because it contradicts an operator ruling. A provisional ruling may narrow a procedure, but it never overrides recorded operator words.
- **Lands in:** #764 (reaches main with #759)
- **Supersedes:** rr-reroot-runbook-5 (in part: its PIV-regeneration ban and the runner match in the stop row)

### rr-reroot-runbook-3 — W3 carries no record that lets mjolnir dial or request

- **Date:** 2026-10-26
- **Decided by:** operator
- **Status:** in force
- **Question:** #764's review found that the re-root's second signing leaves out two admissions that lapse before W3. They are the only records that name mjolnir as a dialer and as a requester. So the runbook's check of ssh from mjolnir would be refused at odin-dev, and its optional re-arming of the host-door pair would have no grant behind it. Drop both checks, or hand-build replacement records into the signing?
- **Decision:** Drop the two mjolnir checks. §9 states that W3 carries no record letting mjolnir dial or request. §8 step 6 states that the host-door pair is not re-armed, and that a later dedicated signing can add records if wanted. No new record is made, and the manifest is unchanged.
- **Why:** The arbiter's reasons, which the operator adopted: dropping the checks follows from the standing ruling that mac-dev served its agent for one leg only, it adds no grant, and W3 still validates mjolnir as a target and a key-holding signer from mac-dev. Building the records would be a new grant plus a reversal of that agent-service ruling.
- **Lands in:** #764 (reaches main with #759)
- **Supersedes:** none

### rr-t11-01-11 — the destroy-retry residual loses the payload not the actor

- **Date:** 2026-10-26
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The residual sentence ruled in rr-t11-01-10 said a destroy whose kill is confirmed only after its bound is not attributed to its requestor. In fact both audit events name the sandbox owner as actor. What the retry loses is the destroy's authorizing capability id and its reason. Correct the sentence?
- **Decision:** Corrected. The late exit audits `sandbox.unexpected_termination`, not `sandbox.destroyed`, so the destroy's capability and reason are not recorded (owed t11/06). Before #762 the reaped case was the same. Owed t11/06's severity stays medium pending the operator, argued from the missing payload rather than from the requestor rule.
- **Why:** A measured correction of a fact, checked at the code sites. It describes a residual and changes no rule.
- **Lands in:** #762
- **Supersedes:** rr-t11-01-10 (in part: the residual sentence's wording)

### rr-t11-01-10 — the destroy-signalled hint never decides ownership

- **Date:** 2026-10-26
- **Decided by:** operator
- **Status:** partly superseded by rr-t11-01-11
- **Question:** A pre-check found that the guard ruled in rr-t11-01-9 (the destroy's peek claims an exited VMM when an earlier destroy already signalled it) made the destroy-signalled hint decide who closes the row, which the invariant and the gate's own documentation forbid. It also claimed a kill for any exited zombie, whatever its exit status, and did not fix the common retry. Drop the guard or refine it?
- **Decision:** Drop the guard, its test and its splice, and revert the three lines it drove. That means no code change, so no further delta. The residual is named in the close path's documentation, the reap-split text and the Fixed residuals, and owed t11/06 (medium) records it. The note under byzantion/phase-8's ledger 7 says the wall-clock arm, reconcile and create's pre-registration rollback keep the group kill, while create's post-registration rollback shares destroy's pidfd close.
- **Why:** The `ExitGate` destroy-signalled hint changes only the reason the supervisor records, never who records it. The attribution gap already existed in the reaped case.
- **Lands in:** #762
- **Supersedes:** rr-t11-01-9 (in part: the D2 guard and the three lines it drove)

### rr-t11-01-9 — the last delta's wording fixes for the Firecracker destroy

- **Date:** 2026-10-26
- **Decided by:** operator
- **Status:** partly superseded by rr-t11-01-10
- **Question:** #762's last delta raised eight findings on the Firecracker destroy fix: one MAJOR (D2: a retry after an unconfirmed destroy loses its requestor) plus wording, test-helper and owed-item findings.
- **Decision:**
  1. The operator approved the wording items: the Fixed line's pin wording (D1), the reap-split sentence on signalling again (D3), restoring the clause that a restart forfeits the nonce as its own line in CLAUDE.md (D6), and a dated note under the closed byzantion/phase-8 ledger 7 (D7).
  2. The arbiter: owed t11/04 widens to epoll readability (D5), proxenos-doctor's missing pidfd check becomes owed t11/05 (D8), and a shared `waitid` helper is declined (D4).
  3. The arbiter's D2 guard, with the three lines it drove, was later dropped by rr-t11-01-10.
- **Why:** On D4: a helper is allowed at its second user, not required.
- **Lands in:** #762
- **Supersedes:** rr-t11-01-5 (in part: W5's shortened nonce clause)

### rr-t11-01-6 — corrections to the Firecracker destroy wording before it landed

- **Date:** 2026-10-26
- **Decided by:** operator
- **Status:** in force
- **Question:** A pre-check of #762's docs commit found six wording slips in ruled or filed text and one claim to downgrade. Fix all seven in one batch before the commit?
- **Decision:** All seven as proposed:
  1. Owed t11/03's bounds say that a failed `pidfd_open` on native Linux leaves the confined container up and its active row untracked until the next reconcile; its candidate fix is to roll back as the insert arm does; its severity is medium.
  2. The rollback sentence no longer says create's rollbacks kill the group, since future/0155's rollback closes through the pidfd.
  3. invariants.md no longer says a failed signal still proceeds to the death observation.
  4. The reap-split sentence is scoped to either loser shape.
  5. The T11 PRD's Ruling line cites the ruling ids instead of an undefined option letter.
  6. future/0088's resolved note gets a dated note.
  7. The probe's gap (it does not exercise `pidfd_send_signal`) becomes owed t11/04, low.
- **Why:** Each statement was checked against the code and found contradicted by it.
- **Lands in:** #762
- **Supersedes:** rr-t11-01-5 (in part: the W2, W7 and W9 wordings)

### rr-t11-03-5 — a create rollback closes a row only on an observed death

- **Date:** 2026-10-26
- **Decided by:** arbiter
- **Status:** in force
- **Question:** #766's review found two MAJORs in the rollback's row close. A zero pid fabricated an observation of death. An unaddressable container was closed Orphaned, with its directories deleted, on a path where no kill was issued, leaving a possibly running container that reconcile cannot find.
- **Decision:** The rollback closes a row only on an observed death, as Killed with signal 9. Unconfirmed, unaddressable and a non-positive pid all leave the row active with its directories for reconcile, with a WARN. future/0155's append-failure arm, which also orphaned on unaddressable, becomes owed t11/07, unchanged here. The closed gortyn/phase-6 close text about which dev-dependencies enable the test seam gets a dated parenthetical: proxenos-sandbox's own dev-dependencies now enable it too, and still no release build carries it.
- **Why:** Orphaned is the operator's destroy verdict, never a rollback's. The observation invariant applies on a non-operator path.
- **Lands in:** #766; applied in #773
- **Supersedes:** rr-t11-03-1 (in part: an unaddressable container closing Orphaned)

### rr-t11-03-1 — the native Linux create rollback after a failed pidfd open

- **Date:** 2026-10-26
- **Decided by:** arbiter
- **Status:** partly superseded by rr-t11-03-5
- **Question:** owed t11/03: when `pidfd_open` fails after native Linux create has inserted the sandbox's row, the row stays active and the container keeps running. Keep the order and stop the container through the production stop, open the pidfd before the insert, or delete the row?
- **Decision:**
  1. Keep the order and close through the production stop and its classification. No audit row, matching future/0155's rollback, which the operator ruled leaves no audit trace. (Its mapping of an unaddressable container to Orphaned was replaced by rr-t11-03-5.)
  2. The rollback covers the two returns after the insert; the insert arm stays unchanged in this PR.
  3. The test seam is enabled for the crate's own integration tests by a dev-dependency of the crate on itself under its `test-seams` feature, because the live suite is an integration binary.
  4. The item's Status stays Owed, with its probe and posture half still to do.
- **Why:** The other two options can reach a container with no row, which reconcile cannot find.
- **Lands in:** #766
- **Supersedes:** none

### owed-t11-01-1 — Firecracker destroy uses a pidfd

- **Date:** 2026-10-25
- **Decided by:** operator
- **Status:** in force
- **Question:** Owed t11/01: Firecracker destroy checks, then kills by bare PID, and waits for death by bare PID. Fix it with (A) a pidfd only, or (B) a cgroup.kill on the per-VM scope with a pidfd fallback?
- **Decision:** (A), a pidfd only:
  - The pidfd is opened at spawn and kept in the handle.
  - destroy signals through it and observes death by polling it.
  - Group-kill semantics are noted as the jailer trigger.
  - Reconcile's window stays its own item.
  - The normative kill-line wording in invariants.md and CLAUDE.md is ruled at the fix PR.
- **Why:** (A) is the simplest correct-by-construction fix; it closes both residuals, and its tests run in the plain linux CI lane. A cgroup kill could never be the only path, because scope placement degrades in hermetic CI. Per-VM cgroup kills were rejected earlier as heavier, to be revisited at density together with the jailer.
- **Lands in:** #762
- **Supersedes:** none

### rr-704-7 — a label in doubt only because of the review cap is treated as major

- **Date:** 2026-10-25
- **Decided by:** operator
- **Status:** partly superseded by rr-review-tiers-1
- **Question:** #704's delta round found seven slips that came from citing files present only on main, and one real code finding: Firecracker's destroy checks the VMM's identity and then sends a bare group kill, while the supervisor's ungated reap means the PID could be recycled between the two. How is the branch brought up to date, and is the PRD's correction a MAJOR, with one more delta, or a minor fixed at the cap?
- **Decision:**
  1. Merge main into the branch as a signed merge commit, fix forward, then fix the text. This was carried out on a replacement branch (rr-704-9).
  2. The PRD's correction is treated as a MAJOR, so one more narrow delta runs. The window is filed as owed t11/01 (defect, low), with a pidfd taken at spawn as the candidate fix.
  3. Standing direction: when a finding's label is in doubt only because of the review cap, choose the review, which means treating it as a MAJOR.
- **Why:** A false safety claim about a kill path is a finding, and the operator did not want the cap to decide a finding's label.
- **Lands in:** #757
- **Supersedes:** none

### rr-704-5 — W3's second signing re-issues the standing allowances if needed

- **Date:** 2026-10-25
- **Decided by:** operator
- **Status:** partly superseded by cf-764-final-1
- **Question:** Does W3's second signing re-issue, under the new root, the standing grants that run to 2026-12-20 and the two gortyn/7.5 YubiKey allowances?
- **Decision:** Yes, if they are needed at that time. Keeping the YubiKeys' existing contents across W3 is not a constraint, and the re-root may overwrite them. The PRD's sentence calling the question open is replaced in the delta round's commit.
- **Why:** Not recorded.
- **Lands in:** #757
- **Supersedes:** none

### rr-704-2 — ADR 0005 is superseded in part the precedent way

- **Date:** 2026-10-25
- **Decided by:** operator
- **Status:** in force
- **Question:** The new ADR planned as Ruling 0 (what 1.0.0 freezes) replaces ADR 0005's sequencing, but some of 0005's commitments still hold, among them no accounts, no telemetry and parts of its distribution plan. The tracker's ADR status set has no partial form. Supersede 0005 whole and restate what still stands, supersede it in part as six earlier ADRs did, or also change the tracker's grammar?
- **Decision:** In part, the precedent way. The new ADR carries a `Supersedes (in part):` header naming the parts of ADR 0005 it replaces. 0005 stays Accepted, with an amending body note naming what was superseded and by which ADR. ADR 0006's clause saying the v1.0/v2.0 split stands gets its own amending text. The tracker is not changed. The T11 PRD lists the question with proposed wording, and the ADR's text stays the operator's to word.
- **Why:** The commitments that still hold keep their original words, and the form matches existing practice with no grammar change.
- **Lands in:** #757
- **Supersedes:** none

### rr-704-1 — the root-of-trust ADRs do not gate W3

- **Date:** 2026-10-25
- **Decided by:** operator
- **Status:** in force
- **Question:** ADR 0014 puts the mesh root of trust on the phone's Secure Enclave key, with no recovery, and ADR 0030 offers only restore or reset after a lost baseline. Both assume re-roots are rare, and the ADR audit marked them for revisit. Must they be ruled before W3, the house fleet's re-root?
- **Decision:** A soft order: ADRs 0014 and 0030 may be ruled before W3 if a window allows, and W3 never waits for them. The PRD must not frame a re-root before a public release as a heavy cost. Until a public release, one more re-root is acceptable; after it, a re-root is a real cost.
- **Why:** The soft order has little downside, and before anything is released a re-root is not a serious event.
- **Lands in:** #757
- **Supersedes:** none

### rr-t11-01-5 — the wording batch for the Firecracker pidfd destroy

- **Date:** 2026-10-25
- **Decided by:** operator
- **Status:** partly superseded by rr-t11-01-6; rr-t11-01-9
- **Question:** #762, which makes Firecracker destroy act through a pidfd taken at spawn, needed one batch of normative and closed-record wording, W1 to W12.
- **Decision:** All twelve as recommended: the stop-observation list; the reap-split rewrite with its kernel-floor sentence (Linux 5.10); the reconcile-versus-destroy text; three test renames; CLAUDE.md's kill line narrowed to native Linux, with W5 keeping the nonce identifier if the line's four-line shape allows; the VM-backends rules annotation; the T11 PRD's Ruling line as a dated paraphrase; t11/01's Fixed line; the never-leaked sentence; a dated note on byzantion/phase-8's 8.1 close text; and owed t11/03 filed.
- **Why:** Not recorded.
- **Lands in:** #762
- **Supersedes:** none

### rr-t11-01-3 — the destroy peeks without reaping and pidfd support is probed

- **Date:** 2026-10-25
- **Decided by:** arbiter
- **Status:** in force
- **Question:** #762's review found that Firecracker destroy claimed a kill for a VMM that had exited on its own and was still a zombie, and that `pidfd_open` was an unprobed prerequisite of the Firecracker tier. Peek without reaping or file an owed item; probe the prerequisite, map its failure to an unsupported-feature error, or change nothing?
- **Decision:** The arbiter ruled provisionally and the operator did not veto.
  1. Destroy peeks at the VMM through the pidfd with a non-reaping `waitid`, so it claims fewer rows and the supervisor classifies the exit from the real status. The window between the peek and the signal is a stated residual.
  2. The pidfd becomes a third check in the tier decision, so a host without it refuses create with a typed error and the posture line names the reason. The tier's kernel floor becomes Linux 5.10, because the pidfd is opened non-blocking.
  3. Native Linux's same unprobed `pidfd_open` becomes owed t11/03.
- **Why:** The peek tightens what destroy claims in about ten lines and can be proven by a splice. A probed prerequisite that refuses create typed and is named in the posture line is the CLAUDE.md rule.
- **Lands in:** #762
- **Supersedes:** none

### rr-t13-04-10 — the accepted-risk text says an open egress tunnel is cut at close

- **Date:** 2026-10-25
- **Decided by:** operator
- **Status:** in force
- **Question:** future/0073's accepted-risk text, attributed to the operator, said a tunnel already open when a session closes runs until it ends, which t13/04's fix makes false for egress. Replace the clause, leave it for the close triage, or other words?
- **Decision:** Replace only the tunnel clause. The sandbox keeps what is not session-bound (its mounts and, for a recipe that targets the broker, its inference channel), and an egress tunnel already open at the close is cut when the cascade revokes its grants. A dated correction note goes on the heading.
- **Why:** Not recorded.
- **Lands in:** #761
- **Supersedes:** none

### rr-t13-04-9 — a tunnel reads its expiry from its own capability check

- **Date:** 2026-10-25
- **Decided by:** operator
- **Status:** in force
- **Question:** The egress proxy read a capability's expiry with a separate store read at admission, after the mesh slot was taken, and that read's failure path had no test. Remove the read by carrying the expiry on the check's pass, or keep it and move it?
- **Decision:** `CapabilityCheckPass` gains an `expires_at` value, set in `check`, with a public getter. The proxy takes the earliest expiry from the passes it already holds. The separate read and its internal refusal path are deleted. Only `check` builds a pass, as before.
- **Why:** Correct by construction: it removes the failure path, the extra read per CONNECT and the ordering problem, at the cost of one additive getter on a public type.
- **Lands in:** #761
- **Supersedes:** none

### rr-t13-04-4 — every revocation re-checks every live tunnel

- **Date:** 2026-10-25
- **Decided by:** arbiter
- **Status:** in force
- **Question:** With t13/04's fix, every bump of the revocation generation re-runs the capability check on every live egress tunnel, writing one checked or denied audit row each. Accept that volume, or add a cheaper pre-filter now?
- **Decision:** Accept it. A pre-filter becomes an owed fix-optimization item only once a measured row count shows it matters.
- **Why:** Numbers need measurements, and a pre-filter would miss anything owed t13/11 later adds to the check beyond the revoked flag.
- **Lands in:** #761
- **Supersedes:** none

### rr-t13-04-2 — the capability engine exposes a revocation generation

- **Date:** 2026-10-25
- **Decided by:** operator
- **Status:** in force
- **Question:** owed t13/04: a revoke did not end an open egress tunnel. The fix gives the daemon a revocation counter that both revoke paths bump, and each live tunnel re-runs its capability check on a bump. How does the proxy subscribe: through a new method on the public `CapabilityEngine` trait, or through a receiver passed to the proxy's constructor?
- **Decision:** One new method on the trait, `revocations()`, which returns a tokio watch receiver of the counter and has no default implementation. The engine and the kernel's test fake implement it, and the proxy subscribes from the engine it checks against. tokio's sync feature becomes a normal dependency of proxenos-capabilities.
- **Why:** Subscription and check come from the same engine by construction, and a never-firing default would fail open.
- **Lands in:** #761
- **Supersedes:** none

### gortyn-8.5-16 — closed close texts change by dated note only

- **Date:** 2026-10-22
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The gortyn/8.5 note added owed/phase-8/04. The closed gortyn/8.3 headline names a single stated deviation, so it now under-states. Rewrite the closed headline, or leave it and amend it by note?
- **Decision:** The closed headline stays, and the 8.5 note opens by naming a second stated deviation beside the first. The standing convention: a closed close text and its results record are amended by dated notes, never rewritten.
- **Why:** A rewrite says nothing the note does not, and it opens drift between the headline and the text the record expects.
- **Lands in:** #733 (reached main with #619); applied in #762
- **Supersedes:** none

### rr-prepush-lock-3 — the full gate with AVF on takes the mac-dev lock

- **Date:** 2026-10-21
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The change locks `scripts/gate.sh avf`. But gate.sh's full and fast tiers with PROXENOS_LIVE_AVF_TESTS set run the same VMs without the lock, so on mac-dev they would contaminate a measurement, as an incident on 2026-10-20 had. Fix it in this PR, file an owed item, or lock only the AVF step?
- **Decision:** Fix it in this PR. On macOS, with PROXENOS_LIVE_AVF_TESTS set and the full or fast tier, gate.sh re-execs through the same mac-dev lock, with the same argv marker and nesting rule. Such a gate holds the lock for its whole run, so a queued measurement waits. The gate's table gains a row, and the PR body states the hold-time cost.
- **Why:** The change's warrant covered manual and builder runs, and it named any AVF suite outside the lock as the failure. Locking only the AVF step narrows nothing, because the full tier runs the AVF tests inside its one nextest step. An AVF-on gate that serializes with every mac-dev measurement is the lock's point.
- **Lands in:** #702
- **Supersedes:** none

### r2-2 — the AVF sync-mode host-crash test runs on fulla before release

- **Date:** 2026-10-20
- **Decided by:** operator
- **Status:** in force
- **Question:** An AVF disk image has three synchronization modes (full, fsync, none). The harness-image bench can kill only the VM, not crash the host. Data already handed to macOS survives a VM kill in every mode, so the bench cannot show what fsync or none give up on a host crash or a power loss. How should the results be framed?
- **Decision:** The bench arm runs as planned.
  - Every survival row is labelled as VM kill only, with host crash and power loss not tested.
  - The host-crash durability of the weaker modes is marked as assumed, never as measured-safe.
  - A host-crash durability test (a forced panic or a power cut after an acknowledged fsync) runs on fulla before release. It is filed as owed t4/09, Gate RELEASE.
- **Why:** The measurement is named rather than assumed. A disposable Mac is needed, and fulla is one; mac-dev is the live seat.
- **Lands in:** #701
- **Supersedes:** none

### rr-exec-lifecycle-11 — frozen-registry notes and the half-close disclosure

- **Date:** 2026-10-20
- **Decided by:** operator
- **Status:** in force
- **Question:** #699 adds `exec_in_until` to the sandbox registry trait, which four normative sentences call frozen: two in invariants.md and two in the VM-backends rule file. Should each carry a dated note, as gortyn/phase-5 did for an earlier change? Separately, the new watcher reads a clean EOF as the client being gone, so a client that half-closes its write side while still reading has its command stopped and gets no reply. Accept that, or build a Unix-only liveness check?
- **Decision:**
  1. Operator: each of the four sentences gains a dated note: on 2026-10-20 the trait gained the sibling `exec_in_until` under owed t13/03, and `exec_in` is unchanged. The notes land in their own docs commit before the push.
  2. Arbiter, not vetoed by the operator: the half-close behaviour is accepted. The changelog and the PR body state that a client that half-closes its write side mid-exec is treated as gone.
- **Why:** Without the note, "frozen" would describe a trait surface that no longer exists, and the gortyn/phase-5 precedent is a dated note. No in-repo client half-closes. A liveness check would be a new platform mechanism inside a review fix, and it would still leave Windows behaving differently.
- **Lands in:** #699
- **Supersedes:** none

### rr-exec-lifecycle-2 — a dead client stops its sync exec

- **Date:** 2026-10-20
- **Decided by:** operator
- **Status:** in force
- **Question:** Owed t13/03: a client that dies while waiting on a sync sandbox exec or a sync recipe-launch setup command left proxd's session open until the command ended, so the session's egress and SSH-dial grants stayed live with no holder. The fix has dispatch watch the connection during a sync exec and stop that exec on EOF. Four questions:
  - Q1: how the stop token reaches the normative `exec_in` signature;
  - Q2: which audit reason the stop records;
  - Q3: what to do with a request frame that arrives mid-exec;
  - Q4: whether daemon shutdown is covered.
- **Decision:** The plan is greenlit as recommended.
  - Q1: a sibling trait method, `exec_in_until`, takes the stop token. `exec_in` is unchanged and delegates with a token that never fires, and the foundation/phase-4 doc gets a dated note.
  - Q2: `client_disconnected` is appended to the `sandbox.exec_failed` reason list in the proto and invariants.md.
  - Q3: a request frame mid-exec is a protocol violation. The exec stops as for EOF, nothing is written, and the session closes with the new reason `request_during_exec`.
  - Q4: the same watcher reacts to daemon shutdown: the exec stops, the close reason is `daemon_shutdown`, and teardown runs inside the drain.

  The HCS live leg runs on mjolnir under the standing authorization, not by code read. The wider shutdown gap, where any in-flight request at the abort skips revocation, is owed t13/10.
- **Why:** The sibling method leaves the normative signature unchanged, following the `attach_in` precedent. A new reason reads honestly, where the internal reason would read as a daemon fault. Writing a refusal mid-exec could stall the exec's own deadline if the client is alive but not reading. Without the shutdown arm, shutdown skips session revocation.
- **Lands in:** #699
- **Supersedes:** none

### rr-hib-23 — the dead pmem attach and the guest-wide writeback sysctls stay as ruled

- **Date:** 2026-10-20
- **Decided by:** arbiter
- **Status:** in force
- **Question:** #701's first review round found, among others, two problems. The Firecracker pmem attach variant is never built, so its attach arm and its DAX branch are dead code. And the B1b writeback sysctls are guest-wide, so they also speed writeback on the workspace share and on tmpfs, where the reviewer read B1b as scoped to the image.
- **Decision:**
  1. The dead pmem code stays, and its dead-code allowance carries the reason and the ruling.
  2. B1b stays guest-wide, as ruled; Linux has no per-device setting for it. Owed t4/11 measures the extra writeback on a workspace-heavy build.
  3. The PRD and byzantion/phase-9 docs gain dated supersession lines that record facts already ruled.
- **Why:** The operator's earlier ruling keeps pmem open as a possible configuration option, and removing the code is a design step in the operator's area. B1b's ruled text already stated that the sysctl is guest-wide and harmless to the workspace mount, so the reviewer's reading is corrected, not the code.
- **Lands in:** #701
- **Supersedes:** none

### rr-hib-19 — N8's Format clause says what happens to a never-started image

- **Date:** 2026-10-20
- **Decided by:** operator
- **Status:** in force
- **Question:** invariants.md §"A harness image is proxd's alone" has a Format clause that still said every tier leaves a created file behind. After rr-hib-13, HCS deletes an image its launch created when the VM never started, while Firecracker and AVF keep such a file and reformat it. Add one sentence now, or defer it to an owed item?
- **Decision:** Add the sentence, as written, to the end of the Format clause. On HCS, a file the launch created whose VM never started is deleted at release once the stop is observed, best-effort; a file another handle still holds stays, with a WARN. Firecracker and AVF keep such a file, and the next launch formats it as new, since it has no allocated blocks. It lands as a one-line docs commit before #701 merges.
- **Why:** It describes as-built behaviour the operator had already ruled and adds no rule. Normative text is the operator's to approve.
- **Lands in:** #701
- **Supersedes:** none

### rr-hib-18 — a failed forced stop is reported as stopped, with a WARN

- **Date:** 2026-10-20
- **Decided by:** arbiter
- **Status:** in force
- **Question:** After rr-hib-16's fix, the HCS helper replied with an error, and kept the handle, whenever both the graceful and the forced stop failed. A VM that already stopped on its own, or was created but never started, may refuse both calls. Then every retry fails the same way, destroy errors forever, and the image hold stays stranded until proxd exits.
- **Decision:**
  1. The forced terminate after a failed graceful stop stays. If it also fails, the helper reports the VM stopped, with a WARN, as it did before the round, and the handle is not put back.
  2. The residual, a VM still running after both calls fail being reported as stopped, is owed t6/04. Its fix classifies HCS's already-stopped and not-running results, measured on mjolnir. Landing that code was left to the operator.
  3. A mount nested under the harness image or a fresh tmpfs needs its mount point to exist. That limitation is owed t7/14.
  4. Three tightenings are accepted. Any non-ASCII document key is refused. Firecracker takes the flock first, then one fstat for every check. A replaced file gets a truthful error.
  5. Three Linux-only compile errors are fixed in the same commit.
- **Why:** A delta that finds the round's own fix means stop and simplify. The simplified reply is strictly better than the pre-round helper, because a forced terminate is now attempted. The arbiter recorded that its own rr-hib-16 ruling had introduced the defect.
- **Lands in:** #701
- **Supersedes:** rr-hib-16 (in part: the error reply when both stops fail)

### rr-hib-16 — a failed graceful HCS stop is followed by a forced terminate

- **Date:** 2026-10-20
- **Decided by:** arbiter
- **Status:** partly superseded by rr-hib-18
- **Question:** A pre-check of #701's first review round found that the HCS helper reported a stop it had not observed. When the graceful shutdown failed or timed out, the helper dropped the handle and still replied Ok, so the backend released the image's lock and the VM's ACE while the VM might still hold the VHDX open. Also, the device-key check had been built with one tightening, and two gaps sat outside its scope.
- **Decision:**
  1. On a failed graceful stop, the helper calls a forced terminate and waits on it, with a bound. It replies Ok only if the terminate completes. Otherwise it puts the handle back and replies with an error: the hold strands, and destroy errors with the row still ACTIVE. rr-hib-18 later changed the reply when both stops fail.
  2. The device-key check compares repeated keys ignoring ASCII case.
  3. Two gaps outside the check are owed. t6/02: document keys outside `Devices` are unchecked. t6/03: the helper does not owner-check Plan9 share host paths. Building a fix for the first was left to the operator.
  4. The guest mounts its shares and tmpfs in guest-path depth order, so a parent always mounts before its child. This was a fix inside the build and needed no ruling.
- **Why:** The helper's Ok on a failed stop broke N8's rule that a host never releases the image's lock or the VM's ACE before an observed stop. It also broke the ruled destroy contract that an unconfirmed stop errors. A forced terminate after a failed graceful stop matches the other backends' kill-after-grace shape.
- **Lands in:** #701
- **Supersedes:** none

### rr-hib-13 — HCS deletes a never-started image it created, and the helper allow-lists device keys

- **Date:** 2026-10-20
- **Decided by:** operator
- **Status:** in force
- **Question:** #701's local review round left two questions:
  1. If a launch creates an HCS VHDX and then fails before the VM starts, the empty file stays. Every later launch adopts it and fails the guest's filesystem check. Delete the file, or disclose the behaviour?
  2. The helper's check of the VM document reads only `Devices.Scsi`, so another path-bearing device, a case-variant key or a duplicate key could bypass it. File an owed item, or build a wider check now?
- **Decision:**
  1. proxd deletes the VHDX its own launch created when the launch fails before the VM starts. As built, it records the file's identity, releases the lock, reopens the path with no sharing, checks it is the same file, and deletes it through that handle. If anything else holds the file, or the file was replaced, it stays, with a WARN. The operator accepted this as best-effort.
  2. The wider check is built now. The helper allow-lists the device keys proxd emits and refuses any other key, any case variant of an allowed key, and any duplicate key, which needs a strict JSON pass. Pure tests run on every lane.
- **Why:** The leftover file came from an ordinary failure, not a crash, and N8 already has proxd create and delete the file. Sharing delete on the lock handle would give up its binding to the name, which N8's ruled lock shape rules out. The wider check was small and could be built alongside the other work.
- **Lands in:** #701
- **Supersedes:** none

### rr-t7f-5 — a container-tier recipe is refused before any mint

- **Date:** 2026-10-20
- **Decided by:** operator
- **Status:** in force
- **Question:** On a Linux daemon without the container opt-in, a stored container-tier recipe ran the whole launch (pre-issuing capabilities and credential handles and reserving the managed harness folder) before the registry refused it, then revoked everything. File an owed item, or fix it in #698?
- **Decision:** Fix it in #698. The kernel carries the daemon's container opt-in, unset meaning unchecked, and on Linux refuses a native or unspecified-tier recipe beside the existing checks that run before any capability is minted, reusing the sandbox crate's refusal text. One kernel test with its splice.
- **Why:** It is a tightening: the same refusal and text, earlier, before any grant exists.
- **Lands in:** #698
- **Supersedes:** none

### rr-t7f-4 — the VM-floor defaults stay on every platform and the Windows cost is documented

- **Date:** 2026-10-20
- **Decided by:** operator
- **Status:** in force
- **Question:** Making new recipes request the virtualized tier by default also changes Windows. There it buys no isolation, since both kinds run the same HCS VM, but it trades the persistent managed harness folder for a scratch one, so a subscription login is lost on each launch. Make the defaults Linux-only, keep them everywhere and document the cost, or have Windows treat both kinds alike?
- **Decision:** Keep the defaults everywhere and document the Windows cost in ADR 0038's cost section, the changelog, harness-recipes.md and the CLI help. On Windows a new interactive or app recipe gets a scratch harness and logs in on each launch until harness images land, and `--tier container` restores the managed folder there. No checklist or invariant line changes.
- **Why:** The arbiter's grounds: the per-recipe harness image, the next planned work, removes that login cost, so per-platform defaults would add conditional code and reword a normative line for a temporary cost.
- **Lands in:** #698
- **Supersedes:** none

### rr-t7f-1 — the VM-floor history keeps the normative-choice aside

- **Date:** 2026-10-20
- **Decided by:** operator
- **Status:** in force
- **Question:** The approved rewrite of the invariants' VM-floor bullet dropped a clause that the draft had hidden behind an ellipsis: that since byzantion/9.3 the refusal of an interactive virtualized recipe had been a normative choice, not a capability limit. Keep it dropped or restore it?
- **Decision:** Restore the clause inside the bullet's History parenthetical with the exact wording proposed, and say in the commit that the aside was restored on the operator's words.
- **Why:** The draft never showed the clause, so its removal was never reviewed, and restoring it changes no rule.
- **Lands in:** #698
- **Supersedes:** none
