# Rulings ledger

Commit messages and docs cite rulings by id (`rr-process-4`, `grant-plane-19`,
`rr-avf-port-s1-7`). A ruling is a decision on one question that came up during
the work: a design choice, a review finding's fate, a process rule. It is
smaller than an ADR. This file is where every cited id resolves.

## Rules for this file

1. **One entry per ruling id, newest first.** The summary table and the
   sections are both ordered by the ruling's date, newest at the top; within one
   track on one date, the higher number goes first.
2. **Every id gets a table row**: every id cited anywhere, and every id an
   entry names (a supersede target, say), cited or not. **A section only where
   the decision still matters**, meaning it still constrains code, docs or process. A spent ruling
   (a plan greenlight, a commit-message approval, merge words, a one-round
   review triage) is a row only, and the row's Decision cell carries it.
3. **Entries are immutable once merged.** The one allowed edit is the `Status`
   value, from `in force` to `superseded by <id>`, or to `partly superseded by
   <id>` when the new ruling replaces only part of the old one. A changed
   decision is a new entry whose `Supersedes` names the old id (`<id> (in part:
   <what>)` for a partial one), and the same PR flips the old entry's Status. A
   row-only entry carries its status as the Decision cell's first words
   (`Spent.`, `Superseded by <id>.`, `Partly superseded by <id>.`, `Source not
   recovered.`), and that marker is the one allowed edit to the row. Nothing
   else in a merged entry is ever rewritten.
4. **Paraphrase only.** No quoted words from the person who ruled and no text
   copied from a chat. Leave out private values: email addresses, account, key
   or team identifiers, network addresses or hostnames beyond the fleet names
   the repo already uses, key or certificate bytes, vault or keychain names,
   session links. A ruling on a trademark, naming, distribution-region, legal,
   patent or commercial matter gets a neutral row with no reasons.
5. **Never invent a ruling.** An entry comes from the decision's own record. If
   that record is missing, the row says `source not recovered` and gives
   nothing else.
6. **An entry rides the PR that carries the ruling's change.** The PR that
   implements a ruling adds its entry; no later catch-up PR. The 2026-11 backfill
   of every id already cited in history is the one exception.
7. **Two PRs adding entries at once conflict at the top of the table and the
   sections.** Resolve by keeping both, newest above.
8. **A commit that rests on a ruling names it in a trailer**: `Ruling: <id>`,
   exactly one id per line, repeated for several. It goes after
   `Co-Authored-By:` and before `Draft-Provenance:` (which stays the last line,
   `.githooks/commit-msg`). Older commits carry a few free-text `Ruling:` lines
   that are not a single id; they stay as history.

Field meanings:
- **Decided by:** `operator` (the maintainer) or `arbiter` (the delegated
  reviewer: it rules on plan shape, evidence form and commit messages, and on
  operator questions while the operator is away; the operator can overrule it).
- **Status:** `in force`, `spent` (applied once, constrains nothing now),
  `superseded by <id>`, `partly superseded by <id>` (the parts the newer entry
  does not name still stand), or `source not recovered`.
- **Lands in:** the PR(s) that carry the change. For a ruling first applied
  on a release branch: that PR, plus "reaches main with #NNN".

## Summary

| Id | Date | Decision | Lands in |
|---|---|---|---|
| rr-ledger-1 | 2026-11-06 | Operator: every cited ruling id resolves in one public file, docs/decisions/rulings.md, ordered newest first, with immutable entries, a `Ruling:` commit trailer, and a backfill of the ids already cited. [§](#rr-ledger-1--a-public-rulings-ledger-so-cited-ruling-ids-resolve-in-tree) | the ledger's first PR |
| rr-rulings-ledger-3 | 2026-11-06 | Arbiter: the ledger gains a `partly superseded by <id>` status for a ruling that replaces only part of an earlier one, with Supersedes naming the replaced part; a row-only entry carries its status as the Decision cell's leading marker; every id an entry names has its own entry. [§](#rr-rulings-ledger-3--a-status-for-partial-supersession) | the ledger's first PR |
| grant-plane-ci-9 | 2026-11-05 | Arbiter: a union merge's added blank separator or structural delimiter, which carries no content, is accepted and named in the merge message; any other new line stays zero-tolerance. [§](#grant-plane-ci-9--a-union-merge-may-add-bare-separator-lines) | #808 |
| grant-plane-ci-6 | 2026-11-05 | Spent. Arbiter: triaged #808's delta review: the shared disk-cleanup lines gain a row in the existing CI gate-table lint, the cleanup step stays as it is with corrected comments, five findings patched and three not changed, and an owed item records the self-hosted runner's disk floor (owed t13/58). | #808 |
| rr-beta2-sync-8 | 2026-11-05 | Spent. Arbiter: all nine findings of #817's first review concern beta-2's existing content, so none is changed in the sync; a MAJOR suspends the sync's merge words only when it is in what the PR changes; two re-root runbook findings go to the operator, and the rest become owed items or notes. | beta-2 78cfe913 (reaches main with #759) |
| rr-beta2-sync-4 | 2026-11-05 | Spent. Arbiter: the splice proof held. The arbiter's own condition is corrected: a splice run reads dirty by construction, because the patch is the dirt, so what counts is a clean control at the head, the splice at the same head with its patch cited, and the file restored afterwards. | beta-2 78cfe913 (reaches main with #759) |
| rr-beta2-sync-3 | 2026-11-05 | Spent. Arbiter: a Re-verified trailer inherited from main, which `touched` refuses once the sync range carries it, is re-proved by a fresh splice of the pin's own claim and an empty signed trailer commit, with the prediction frozen before any run. | beta-2 78cfe913 (reaches main with #759) |
| rr-beta2-sync-1 | 2026-11-05 | Spent. Arbiter: the operator's relayed words count as merge words for the main-into-beta-2 sync sub-PR only, at its builder-declared final head, under stated conditions (green lanes, review closed under the cap, no MAJOR); the operator then confirmed the pre-approval explicitly. | beta-2 78cfe913 (reaches main with #759) |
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
| rr-avf-binding-spike-1 | 2026-10-30 | Spent. Arbiter: greenlit the AVF binding spike plan; every framework call, state() included, goes on the VM's queue, with no upstream contact and libkrun screened but not prototyped. | #793 |
| rr-avf-binding-spike-1a | 2026-10-30 | Spent. Arbiter: accepted a plan addendum adding a ninth contract point, per-VM completion handling, and a run that starts two VMs concurrently. | #793 |
| rr-egress-hardening-24 | 2026-10-30 | Spent. Arbiter: the operator's merge words for #787 carry over to a new final head that merges main and resolves the two index files as a pure union, on conditions (only those files differ from the clean auto-merge, CI green, validate, touched and lint green, a signed merge naming the resolution). | #787 |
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
| rr-egress-hardening-16 | 2026-10-29 | Arbiter, confirmed by the operator: at the update door only the destinations an update adds or changes are judged, and closed phase-3 close texts get dated as-built notes. [§](#rr-egress-hardening-16--an-update-judges-only-what-it-adds-or-changes) | #787 |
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
| app-id-root-13 | 2026-10-26 | A naming matter, recorded neutrally. | #765 (reaches main with #759) |
| app-id-root-11 | 2026-10-26 | A naming matter, recorded neutrally. | #765 (reaches main with #759) |
| app-id-root-9 | 2026-10-26 | A naming matter, recorded neutrally. | #765 (reaches main with #759) |
| app-id-root-6 | 2026-10-26 | A naming matter, recorded neutrally. | #765 (reaches main with #759) |
| app-id-root-4 | 2026-10-26 | A naming matter, recorded neutrally. | #765 (reaches main with #759) |
| cf-764-final-1 | 2026-10-26 | Operator: a docs-procedure PR gets one review and one delta, then stops; a finding that turns on an unmeasured fact becomes a measurement item; the re-root may overwrite the mesh's YubiKey PIV credentials but never touches FIDO. [§](#cf-764-final-1--the-docs-procedure-review-cap-and-the-re-roots-yubikey-scope) | #774 (reaches main with #759) |
| cf-egress-check3-1 | 2026-10-26 | Operator: beta-2's member-cert validity change is an approved ceremony change; phone builds run the bounded-egress check against beta-2, and an owed item runs it in CI. [§](#cf-egress-check3-1--phone-builds-run-the-bounded-egress-check-against-beta-2) | #775 (reaches main with #759) |
| t13-04s-5 | 2026-10-26 | Spent. Arbiter: the tunnel close-duration gap across a host suspend is filed as owed t13/16 with the code untouched; the operator chose to run the optional mac-dev arm. | #769 |
| t13-04s-1 | 2026-10-26 | Spent. Arbiter: t13/04's suspend measurement uses an uncommitted in-process test rig instead of a scratch proxd, and the record says so. | #769 |
| owed-t11-01-1 | 2026-10-25 | Operator: Firecracker destroy signals and observes the VMM through a pidfd kept from spawn; a cgroup kill stays a follow-on tied to the jailer trigger. [§](#owed-t11-01-1--firecracker-destroy-uses-a-pidfd) | #762 |
| rr-beta-refresh-1 | 2026-10-25 | Spent. Arbiter: greenlit refreshing the beta branch by a replacement PR (a signed merge of main, superseding #587); the text states the code's 90-day member-cert default with a dated note that the last ceremony minted 30-day certs, and a comment that becomes true only after the merge is classified in the sweep. | beta-2 ca338fe1 (reaches main with #759) |
| rr-emudhra-s2-1 | 2026-10-25 | Spent. Operator: the arm64-under-qemu guest build on odin, run with rootless podman behind a docker shim, counts as the result with the engine deviation recorded; Docker parity stays unmeasured until the next main dispatch or release. | #718 |
| rr-emudhra-s3-1 | 2026-10-25 | Spent. Operator: the HCS leg's in-guest checks (the node version and the trust-check re-run) come from an uncommitted scratch probe test on mjolnir's copy only, disclosed in the leg, beside the unmodified stock HCS live tests. | #718 |
| rr-emudhra-s4-1 | 2026-10-25 | Spent. Operator: the AVF leg re-runs on mac-dev against the emulated arm64 guest image built on odin, with no CI dispatch; the record names both runs and both image hashes. | #718 |
| gortyn-8.5-16 | 2026-10-22 | Arbiter: a closed close text and its record are amended by a dated note, never rewritten; the closed gortyn/8.3 headline stays as it closed. [§](#gortyn-85-16--closed-close-texts-change-by-dated-note-only) | #733 (reached main with #619); applied in #762 |
| odingc-5 | 2026-10-21 | Spent. Arbiter: owed t7/17's severity is medium; t7/04's Kind stays, its reclassification left to the operator's close triage. | #703 |
| odingc-2 | 2026-10-21 | Spent. Arbiter: owed t7/04 is amended with the fleet gate's measured false reds, and a new owed t7/17 records the test fixture's stale-image fallback; docs only. | #703 |
| r2-2 | 2026-10-20 | Operator: AVF sync-mode results are labelled VM-kill only, and a host-crash durability test runs on fulla before release (owed t4/09, Gate RELEASE). [§](#r2-2--the-avf-sync-mode-host-crash-test-runs-on-fulla-before-release) | #701 |
| rr-exec-lifecycle-18 | 2026-10-20 | Spent. Arbiter: the T13c record commit corrects t13/03's close text and t7/08's owed line with the second sweep's data (at 0 ms one stop lost its SIGTERM and the SIGKILL caught it one grace later); t7/08 stays owed at low severity. | #699 |
| rr-exec-lifecycle-14 | 2026-10-20 | Spent. Operator: the four frozen-registry notes stay as approved, and owed t13/03 gains one dated, paraphrased line recording the ruling they cite, so the citation resolves. | #699 |
| rr-exec-lifecycle-11 | 2026-10-20 | Operator: the four frozen-registry sentences gain a dated note for the new sibling method. Arbiter, not vetoed: a client that half-closes its write side mid-exec is treated as gone, disclosed. [§](#rr-exec-lifecycle-11--frozen-registry-notes-and-the-half-close-disclosure) | #699 |
| rr-exec-lifecycle-8 | 2026-10-20 | Spent. Arbiter: t13/03's evidence adds one daemon end-to-end test per platform that kills the real CLI during a long exec and checks the session closes well before the wall, on the Linux container tier, macOS AVF and Windows HCS. | #699 |
| rr-exec-lifecycle-2 | 2026-10-20 | Operator: a client that dies during a sync exec stops that exec through a sibling registry method, with a new audit reason, a new close reason for a mid-exec request, and the same stop at daemon shutdown. [§](#rr-exec-lifecycle-2--a-dead-client-stops-its-sync-exec) | #699 |
| rr-avf-harness-image-3 | — | Source not recovered. | #804 |

## Rulings

<!-- New sections go directly below this line, newest first:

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

### rr-ledger-1 — a public rulings ledger so cited ruling ids resolve in-tree

- **Date:** 2026-11-06
- **Decided by:** operator
- **Status:** in force
- **Question:** About 250 distinct ruling ids are cited in main's commit messages, and each resolves only in a private record. How should a cited id become something a reader of the public repo can look up: a tracked ledger, self-contained commit text, or GitHub comments?
- **Decision:**
  1. A tracked ledger in one file, docs/decisions/rulings.md, covering every track: a header of rules, a summary table, and one section per ruling that still matters.
  2. Entries go newest first. Entries are immutable once merged; the only allowed edit is the Status line, to superseded by a later id.
  3. An entry rides the PR that carries the ruling's change. A commit that rests on a ruling names it in a `Ruling:` trailer.
  4. A one-time backfill gives every id already cited on main a row, and a section only where the decision still matters. The backfill list comes from a script and is reconciled by measurement. TODO-Q1
  5. Entries are paraphrases only, and nothing is invented: a missing record reads source not recovered. Sensitive subjects get a neutral row with no reasons. The four older free-text `Ruling:` lines stay as history.
  6. This replaces the earlier practice of keeping record ids out of public text. A lint that a cited id exists in the ledger is optional, left to the operator at plan time.
- **Why:** A commit that cites a record nobody can produce, because it lives only in a private record, confuses the reader.
- **Lands in:** the ledger's first PR
- **Supersedes:** none

### rr-rulings-ledger-3 — a status for partial supersession

- **Date:** 2026-11-06
- **Decided by:** arbiter
- **Status:** in force
- **Question:** Several backfilled rulings replace only part of an earlier ruling, and the rest of the earlier one still stands. The ledger's only supersede status, `superseded by <id>`, would mark the whole earlier entry retired. How is a partial replacement recorded?
- **Decision:**
  1. The Status vocabulary gains `partly superseded by <id>`, reached by the same one allowed edit, and the newer entry's Supersedes reads `<id> (in part: <what>)`. It is applied to grant-plane-12/14, grant-plane-14/15, grant-plane-23/25 and advlane-14/15.
  2. A row-only entry has no Status field, so it carries its status as the Decision cell's first words (`Spent.`, `Superseded by <id>.`, `Partly superseded by <id>.`, `Source not recovered.`), and that marker is the one allowed edit to the row.
  3. Every ruling id an entry names, such as a supersede target, has its own entry, even when no commit cites it, so every reference in the ledger resolves inside it.

  All three extend rr-ledger-1's rules and leave the rest of that ruling unchanged.
- **Why:** Retiring a whole entry when part of it stands would mislead a reader, and stating the relation only in prose gives a reader of the older entry no signal. Without a marker, a row-only entry could not be superseded without editing an immutable cell.
- **Lands in:** the ledger's first PR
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
- **Status:** in force
- **Question:** The discriminate-doc panoptest suite marked an instrument fault with an exit code of 3 and an INSTRUMENT line, which panoptest's generic parser recorded as VIOLATED, the same verdict as a real control. Fix it in the repo by restructuring the command, add an exit-code option to panoptest, or switch parsers?
- **Decision:** The in-repo restructure. The suite's inline shell moves to scripts/discriminate-doc.sh. On a fault it prints the INSTRUMENT line, then kills itself with SIGKILL, so panoptest's weak-parse arm with no exit code records an instrument error. Conditions:
  - The consequences are stated in the suite description, the testing skill and the PR's residuals: the reason recorded is a tool error rather than zero-selected, and the fix is Unix-only.
  - The panoptest option is named as the proper upstream form, for the operator to take or leave. No proxenos owed item is filed for a panoptest limitation.
  - The proof shows the instrument firing. The committed table suite shows the pre-fix rows reading exit 3 and the post-fix rows dying by signal. Four live runs show the INSTRUMENT line in the stored output, and one control is VIOLATED.
  - One commit carries the fix, with `Introduced-in:` naming the PR that added the exit-3 shape.
- **Why:** It is the kickoff's own command-restructure candidate: reversible and in-repo. A panoptest change would need the operator's words.
- **Lands in:** #800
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
- **Question:** #790's scoped delta found a MAJOR with one cause. A public hidden door on the endpoint's serve function, and the source scan guarding it, were the wrong level of fix, and the scan commits had added defects of their own. The same fix round had also edited closed gortyn/phase-5 and phase-6 texts in place.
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
  3. The stale-denial bullet in invariants.md, ADR 0029 and the phase-1 grant-arming runbook take the drafted rewordings.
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
  5. Operator: the eight wording items (the CLAUDE.md egress line, invariants.md's egress and network-audit text, the opt-in's lattice rule, the write-door rule, network-policy.md with its residuals, the phase-3 PRD's as-built note, and the proto comments) land as drafted. The CLAUDE.md line returns for the operator's look at the docs commit.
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
- **Question:** future/0158 refuses private ranges (10/8, 172.16/12, 192.168/16, 100.64/10, fc00::/7) unless the destination opts in, because homelab LAN hosts must keep working. Where does the opt-in live, and what does an absent value mean for rows already stored?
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
  - link-local (169.254/16, fe80::/10);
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
- **Supersedes:** none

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

### gortyn-8.5-16 — closed close texts change by dated note only

- **Date:** 2026-10-22
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The gortyn/8.5 note added owed/phase-8/04. The closed gortyn/8.3 headline names a single stated deviation, so it now under-states. Rewrite the closed headline, or leave it and amend it by note?
- **Decision:** The closed headline stays, and the 8.5 note opens by naming a second stated deviation beside the first. The standing convention: a closed close text and its results record are amended by dated notes, never rewritten.
- **Why:** A rewrite says nothing the note does not, and it opens drift between the headline and the text the record expects.
- **Lands in:** #733 (reached main with #619); applied in #762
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
- **Why:** Without the note, "frozen" would describe a trait surface that no longer exists, and the phase-5 precedent is a dated note. No in-repo client half-closes. A liveness check would be a new platform mechanism inside a review fix, and it would still leave Windows behaving differently.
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
  - Q1: a sibling trait method, `exec_in_until`, takes the stop token. `exec_in` is unchanged and delegates with a token that never fires, and the phase-4 doc gets a dated note.
  - Q2: `client_disconnected` is appended to the `sandbox.exec_failed` reason list in the proto and invariants.md.
  - Q3: a request frame mid-exec is a protocol violation. The exec stops as for EOF, nothing is written, and the session closes with the new reason `request_during_exec`.
  - Q4: the same watcher reacts to daemon shutdown: the exec stops, the close reason is `daemon_shutdown`, and teardown runs inside the drain.

  The HCS live leg runs on mjolnir under the standing authorization, not by code read. The wider shutdown gap, where any in-flight request at the abort skips revocation, is owed t13/10.
- **Why:** The sibling method leaves the normative signature unchanged, following the `attach_in` precedent. A new reason reads honestly, where the internal reason would read as a daemon fault. Writing a refusal mid-exec could stall the exec's own deadline if the client is alive but not reading. Without the shutdown arm, shutdown skips session revocation.
- **Lands in:** #699
- **Supersedes:** none
