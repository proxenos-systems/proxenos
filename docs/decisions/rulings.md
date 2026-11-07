# Rulings ledger

Commit messages and docs cite rulings by id (`rr-process-4`, `grant-plane-19`,
`rr-avf-port-s1-7`). A ruling is a decision on one question that came up during
the work: a design choice, a review finding's fate, a process rule. It is
smaller than an ADR. This file is where every cited id resolves.

## Rules for this file

1. **One entry per ruling id, newest first.** The summary table and the
   sections are both ordered by the ruling's date, newest at the top; within one
   track on one date, the higher number goes first.
2. **Every id gets a table row. A section only where the decision still
   matters**, meaning it still constrains code, docs or process. A spent ruling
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
| rr-rulings-ledger-3 | 2026-11-06 | Arbiter: the ledger gains a `partly superseded by <id>` status for a ruling that replaces only part of an earlier one, with Supersedes naming the replaced part; a row-only entry carries its status as the Decision cell's leading marker. [§](#rr-rulings-ledger-3--a-status-for-partial-supersession) | the ledger's first PR |
| grant-plane-ci-9 | 2026-11-05 | Arbiter: a union merge's added blank separator or structural delimiter, which carries no content, is accepted and named in the merge message; any other new line stays zero-tolerance. [§](#grant-plane-ci-9--a-union-merge-may-add-bare-separator-lines) | #808 |
| grant-plane-ci-6 | 2026-11-05 | Spent. Arbiter: triaged #808's delta review: the shared disk-cleanup lines gain a row in the existing CI gate-table lint, the cleanup step stays as it is with corrected comments, five findings patched and three not changed, and an owed item records the self-hosted runner's disk floor (owed t13/58). | #808 |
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
| gortyn-8.5-16 | 2026-10-22 | Arbiter: a closed close text and its record are amended by a dated note, never rewritten; the closed gortyn/8.3 headline stays as it closed. [§](#gortyn-85-16--closed-close-texts-change-by-dated-note-only) | #733 (reached main with #619); applied in #762 |
| odingc-5 | 2026-10-21 | Spent. Arbiter: owed t7/17's severity is medium; t7/04's Kind stays, its reclassification left to the operator's close triage. | #703 |
| odingc-2 | 2026-10-21 | Spent. Arbiter: owed t7/04 is amended with the fleet gate's measured false reds, and a new owed t7/17 records the test fixture's stale-image fallback; docs only. | #703 |
| r2-2 | 2026-10-20 | Operator: AVF sync-mode results are labelled VM-kill only, and a host-crash durability test runs on fulla before release (owed t4/09, Gate RELEASE). [§](#r2-2--the-avf-sync-mode-host-crash-test-runs-on-fulla-before-release) | #701 |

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

  Both extend rr-ledger-1's rules and leave the rest of that ruling unchanged.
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
- **Supersedes:** none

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
