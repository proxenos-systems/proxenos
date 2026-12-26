# owed/release-readiness/t13/70 — the beta docs' privacy text has drifted

> **Status:** Fixed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** cost
> **Blocking:** **Gate BETA, outside distribution**: before the first distribution outside the
> PBC (external TestFlight, outside beta bundles). Filed on main; the text is fixed on
> `release-readiness/beta-2`, where the files live.
> **Filed:** 2026-11-09 — the rr-owed-filing builder; found in the release-readiness privacy review (2026-11-08), with the operator's decisions that day on the crash, feedback and tester-note wording; number assigned by proxenos-cf
> **Fixed:** 5933bb14 (2026-11-27) — the three drift points are corrected in text. The tester notice (paragraph and TestFlight row) and the PRD's TestFlight row say Apple passes crash reports and feedback on to us, that we use them only to fix bugs and that they are kept in App Store Connect; the notice and the PRD row say the name-or-email notes are deleted within 30 days of the beta's end; `compose.beta.yaml`'s log comment says its mint and bind lines name no root. Deviations: the notice's log row and the PRD's log row already said so at 8ad68be7; the runbook's A6b is a fourth place that said a root fingerprint is logged, beyond the three the item names, and is corrected; the TestFlight table rows are beyond the item's `:39-40`; the PRD's §Disclosure is unchanged. Sweep (`scripts/prose-grep.sh` on 8ad68be7's tree for `root hash`, `root fingerprint`, `per voucher mint`, `per mint`, `mesh's root`, `voucher mint and bind` and `hash per`, over `docs/`, `ee/`, `crates/`, `ios/`, `app/` and `changelog.d/`; 143 distinct lines): updated, `compose.beta.yaml:76` and `docs/beta/operator-runbook.md:187`; left as history, `future/0189` (resolved), byzantion/phase-10's findings, PRD and M10.5b record, and this item's own text; left as true or about another thing, the other lines. No pin: text only. *2026-12-25: a fourth drift point was found after this close, by the review of #1088: the notice and the plan's inventory did not say that the relay holds each mesh's newest member list in memory. #1088 corrects both rows. The sweep of 2026-11-27 did not search for the member list. #1094 adds what both rows still left out: the root's public key and its fingerprint, which the relay holds for every mesh that has reached it, and the number of the mesh's newest list, which it keeps beside the fingerprint also when the list itself is gone.*

## The drift (all paths on beta-2)

**1. Crash reports and feedback.** The tester notice says TestFlight's crash reports and feedback
are "Apple's service, not ours" (`docs/beta/README.md:39-40`).
- The new text: Apple passes them on to us; we use them only to fix bugs; they are kept in App
  Store Connect.

**2. Tester notes.** Two places say the name-or-email ↔ root-fingerprint notes last until the
beta ends:
- the PRD's data inventory (`docs/prds/release-readiness/README.md:552`);
- the notice (`docs/beta/README.md:33`).

The runbook's decommission step deletes them with the volume, within 30 days of the beta's end
(`docs/beta/operator-runbook.md:287-288`, A10). The fix: both places say the notes are deleted
within 30 days of the beta's end.

**3. "Root hash per mint."** Three places say the entitlement service's log records each mesh's
root hash on every voucher mint and bind:
- `ee/crates/proxenos-entitlementd/compose.beta.yaml:76-77`;
- the PRD's data inventory (`docs/prds/release-readiness/README.md:553`);
- the notice (`docs/beta/README.md:31`).

The code logs no per-root identifier at info or above:
- `routes.rs:523` logs "voucher minted" with no root field;
- `subscribe.rs:430-438` says so and logs only the bind outcome;
- `future/0189` is Resolved.

All three places are corrected to what the log carries.

## Bounds

- Text only; no code changes.
- The notice is tester-facing, so the fix lands before any outside tester reads it.
