# owed/release-readiness/t7/20 — the startup caveat names a profile file that may not exist
> **Status:** Fixed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** second-opinion
> **Blocking:** after 1.0: With `[sandbox] allow_container` set on a host that restricts user
> namespaces, the startup caveat prints an `install` line for `<state_dir>/apparmor/proxd` (an
> unquoted placeholder) even where no such file exists (an external proxd, a custom state dir), so
> the line fails as printed; the create-failure hint names the right file. Text unchanged at
> `crates/proxenos-sandbox/src/backend/host_posture.rs:151-160`. The fix is a wording change for
> the operator (rr-owed-bulk-1117-1).
> **Filed:** 2026-10-21 — release-readiness 0278, review round 1 (the medium fixer; the operator's ruling of 2026-10-21, paraphrased: file it as owed)
> **Fixed:** e05ac1bcb42b19b21cad10c457a4f9bdc2c60142 (2026-12-27) — by removal: the startup line
> and the profile that it named are gone with the Linux container (ADR 0039).

## The gap

The startup and doctor caveat (`Residual::UsernsPresumedRestricted::describe`, host_posture.rs)
tells the user to `sudo install -m 0644 <state_dir>/apparmor/proxd …` whether or not that file
exists. It does not exist for an external proxd (deb, `/usr/bin`), a custom `--state-dir`, or a
stable path the app's fill refuses, so the printed `install` line fails there. The create-failure
hint already checks for the file (`apparmor_likely_cause(…, profile)`) and names
`assets/apparmor/proxd` instead.

## Candidate fix

Give the startup line the same file check the create hint has (the doctor cannot see proxd's state
dir and keeps the generic text), and print the real path, quoted, as the create hint does: today
the caveat prints an unquoted `<state_dir>` placeholder. The caveat's text is operator-approved wording, so the fix is a
wording change for the operator.
