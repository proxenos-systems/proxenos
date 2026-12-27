# owed/release-readiness/t13/61 — the updater manifest has no freshness guarantee (freeze attacks)

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** later-phase
> **Blocking:** **Gate: before 1.0 / general availability** (operator, 2026-11-06, taking the
> arbiter's recommendation in rr-w1-9's triage).
> **Filed:** 2026-11-06 — rr-release-env, from rr-w1-9's triage; number assigned by proxenos-cf

## The residual

The updater trusts any `latest.json` whose tarball signature verifies against the pinned
pubkey. Nothing says when the manifest was made or how long it stays valid. So whoever can serve
the endpoint can keep serving an old manifest, validly signed for an old version, and the app
can't tell that a newer release exists. That withholds updates, security fixes included: a
**freeze attack**.

## What it isn't

- It isn't installing old code under a new version number. That replay was
  owed/release-readiness/t13/60, fixed by binding each signature to its version
  (`--app-version`, `requireSignedVersion`).
- It doesn't let an attacker install anything the release key didn't sign.

## Candidate fix (not designed)

- **A signed, expiring manifest:** `latest.json` carries an issue time and an expiry, under a
  signature the app verifies.
- **A separate timestamp key** signs the freshness statement, so the release key stays offline
  between releases.
- **A scheduled re-sign** (CI or a timer) refreshes the expiry, and alerts when it fails.
- **An app-side verify** through the plugin's `restore_update` hook (or a pre-check in the Rust
  core), keeping verification out of the WebView.
- **A staleness warning that never blocks:** an expired manifest tells the user that updates
  may be withheld, and nothing stops the app.
- **An ops runbook** for the timestamp key's custody, rotation and the re-sign schedule.

## Bounds

- No release exists yet, and the repository is private. The endpoint is a GitHub release URL
  on it, so today only GitHub and holders of repository write access can serve it.
  *(2026-12-25: the repository is public. No release exists yet.)*
- The gate is before 1.0 / general availability, not the beta.
