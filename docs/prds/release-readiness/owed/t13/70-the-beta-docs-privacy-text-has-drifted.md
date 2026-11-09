# owed/release-readiness/t13/70 — the beta docs' privacy text has drifted

> **Status:** Owed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** cost
> **Blocking:** **Gate BETA, outside distribution**: before the first distribution outside the
> PBC (external TestFlight, outside beta bundles). Filed on main; the text is fixed on
> `release-readiness/beta-2`, where the files live.
> **Filed:** 2026-11-09 — the rr-owed-filing builder; found in the release-readiness privacy review (2026-11-08), with the operator's decisions that day on the crash, feedback and tester-note wording; number assigned by proxenos-cf

## The drift (all paths on beta-2)

**1. Crash reports and feedback.** The tester notice says TestFlight's crash reports and feedback
are "Apple's service, not ours" (`docs/beta/README.md:39-40`).
- The new text: Apple passes them on to us; we use them only to fix bugs; they are kept in App
  Store Connect.

**2. Tester notes.** Two places say the name-or-email ↔ root-fingerprint notes last until the
beta ends:
- the PRD's data inventory (`docs/prds/release-readiness/README.md:378`);
- the notice (`docs/beta/README.md:33`).

The runbook's decommission step deletes them with the volume, within 30 days of the beta's end
(`docs/beta/operator-runbook.md:252-255`, A10). The fix: both places say the notes are deleted
within 30 days of the beta's end.

**3. "Root hash per mint."** Three places say the entitlement service's log records each mesh's
root hash on every voucher mint and bind:
- `ee/crates/proxenos-entitlementd/compose.beta.yaml:76-77`;
- the PRD's data inventory (`docs/prds/release-readiness/README.md:379`);
- the notice (`docs/beta/README.md:31`).

The code logs no per-root identifier at info or above:
- `routes.rs:523` logs "voucher minted" with no root field;
- `subscribe.rs:430-438` says so and logs only the bind outcome;
- `future/0189` is Resolved.

All three places are corrected to what the log carries.

## Bounds

- Text only; no code changes.
- The notice is tester-facing, so the fix lands before any outside tester reads it.
