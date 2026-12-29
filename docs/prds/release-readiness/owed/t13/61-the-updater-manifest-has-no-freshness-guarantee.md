# owed/release-readiness/t13/61 — the updater manifest has no freshness guarantee (freeze attacks)

> **Status:** Fixed
> **Kind:** hardening
> **Owed-because:** later-phase
> **Blocking:** **Gate: before 1.0 / general availability** (operator, 2026-11-06, taking the
> arbiter's recommendation in rr-w1-9's triage).
> **Filed:** 2026-11-06 — rr-release-env, from rr-w1-9's triage; number assigned by proxenos-cf
> **Fixed:** PR #1157 (2026-12-28) — shipped app/src-tauri/src/release_age.rs::release_age_notice; deviation no signed, expiring manifest and no second key: the app goes by its own release's date, so it says nothing in the first 90 days and trusts the computer's clock (rr-operator-3286, the rest is future/0336); pin app/src-tauri/src/release_age.rs::the_notice_shows_only_after_90_days; run 20261228-224555Z-42135-000000 MET 0/1; applies when the app was built by release.yml, or by hand with PROXENOS_RELEASE_TIME set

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

## What closed it (2026-12-28, PR #1157)

A release build carries the commit time of its tag. Once that is more than 90 days ago, Settings
says so and gets a dot. Nothing is blocked and no server is asked. We publish a release at least
every 60 days (`docs/build/release.md`). A withheld update can still go unnoticed for up to 90
days after the date of the installed release: `future/0336`.

The line in Settings gives the address of `docs/user/updating.md`, which says how to update by
hand. Released apps keep that address, so the file never moves. `app/tests/updateGuide.test.ts`
holds the address and the file. It failed before the guide was written; no fault was planted for it.

Fifteen planted faults, each caught (MET), at 0cc07b57ef7ddddac115832cd2d00edcda765f30. The counts
are passed/failed:

| Fault | Run | Counts |
|---|---|---|
| the notice already at exactly 90 days | `20261228-224555Z-42135-000000` | 0/1 |
| 60 days in place of 90 | `20261228-224559Z-42779-000000` | 0/1 |
| the dot's label names one reason only | `20261228-224605Z-43643-000000` | 0/1 |
| a current daemon clears the release's reason too | `20261228-224606Z-43778-000000` | 0/1 |
| the app asks only at its start | `20261228-224609Z-44378-000000` | 0/1 |
| the page calls a command by another name | `20261228-224606Z-43930-000000` | 0/1 |
| the app's core does not register the command | `20261228-224607Z-44080-000000` | 0/1 |
| a failed question leaves no console warning | `20261228-224610Z-44610-000000` | 0/1 |
| the dot stays when the clock is set right | `20261228-224611Z-44800-000000` | 0/1 |
| the DMG script does not refuse | `20261228-224612Z-45171-000000` | 16/4 |
| the AppImage script does not refuse | `20261228-224613Z-45549-000000` | 16/4 |
| a script takes any number of digits | `20261228-224614Z-45956-000000` | 19/1 |
| the DMG script does not warn | `20261228-224615Z-46423-000000` | 16/4 |
| the AppImage script does not warn | `20261228-224616Z-46923-000000` | 16/4 |
| only a notarized DMG build is warned about | `20261228-224617Z-47440-000000` | 18/2 |

Controls without a fault, all passed (VIOLATED): `20261228-224602Z-43124-000000` (2 tests),
`20261228-224608Z-44205-000000` (1), `20261228-224611Z-44954-000000` (6) and
`20261228-224618Z-47963-000000` (20).

No test covers the workflow's own date step, the line that makes the date required, the line in
Settings, the call at the app's start or the warning in the scripts' last line. Check 7 in
`docs/build/release.md` looks for the date in each built package before a release is published. It
has not run on a real package yet.
