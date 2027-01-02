# owed/release-readiness/t9/193 — Writes to a Release and to Actions secrets stay guarded by the hook alone

> **Status:** Owed
> **Kind:** hardening
> **Severity:** low
> **Owed-because:** later-phase
> **Blocking:** **Gate: before 1.0 / general availability**, as for t13/62.
> **Filed:** 2027-01-01 — #1227's review (run 53235737219)

## The gap

Agent sessions get a GitHub account of their own with the write role (rr-operator-3486). That role, which a push needs, also allows every write to a Release (making, changing, publishing or deleting one, or its files) and every change of the repository's own Actions secrets and variables. So for these steps `.claude/hooks/git-destructive-guard.py` stays the only guard, and it stops mistakes, not attacks.

## Bounds

- A new `v*` tag, the `desktop-release` approval, the rulesets and that environment with its secrets and variables need an admin or the reviewer, so they are not part of this.
- The nine signing secrets are in the environment, not in the repository (`docs/build/release.md` §0). Only a job that the operator has approved can read them.
- The app's updater installs an update file only with a valid signature. `latest.json`, which names that file, is not signed itself. A person who downloads by hand can check the DMG, the AppImage and the proxd bundles against GitHub's record of where they came from (`docs/build/release.md` §2, point 8); the other files have no such record.

## Candidate fix

Look whether GitHub's immutable releases fit our steps: once a Release is published, its files and its tag can no longer change. The hook alone would then still guard drafts, a Release's title, text and marks (pre-release, latest), deleting a Release, and the repository's own secrets and variables.
