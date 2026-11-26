# owed/release-readiness/t9/16 — a Cargo age exception is not checked against advisory-db
> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** later-phase
> **Blocking:** after 1.0: A PR can list a made-up advisory id to pass its own young crate; the
> exception line is plain in the diff, so review is a real control here (rr-owed-bulk-1117-1).
> **Filed:** 2026-10-21 — rr-advisories builder (advisories signed-autofix PR), from its pre-push adversarial read, by the operator ruling of 2026-10-21

## The gap

`scripts/check-cargo-lock-age.sh` lets a crates.io release younger than 3 days into a `Cargo.lock`
when `.github/cargo-lock-age-exceptions.txt` lists it as `name@version RUSTSEC-…|GHSA-…`. It checks
only the line's format, so any PR can list a made-up or unrelated advisory id for its own young
crate. Review sees the line; nothing else checks it.

## Candidate fix

For a RUSTSEC id, read `crates/<name>/<id>.md` from advisory-db and require the version to be in its
patched list; for a GHSA id, the GitHub advisory API's affected package and first-patched version.
Fail on no answer, as the age check does.
