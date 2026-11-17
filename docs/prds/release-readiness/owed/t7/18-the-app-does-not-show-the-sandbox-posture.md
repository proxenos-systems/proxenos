# owed/release-readiness/t7/18 — the app does not show the Linux sandbox posture
> **Status:** Owed
> **Kind:** deferred-feature
> **Owed-because:** later-phase
> **Blocking:** after 1.0: A Linux AppImage user on Ubuntu 24.04+ who opts into the container tier
> first learns of the AppArmor restriction from a failed create (`unavailable`, with the hint and
> the fix), not from the app's status view. Nothing is admitted or refused differently. It needs a
> wire field and a plan first (rr-owed-bulk-1117-1).
> **Filed:** 2026-10-21 — release-readiness 0278 (the operator's ruling on who installs the AppArmor profile, paraphrased: ship the profile with the AppImage, and file the posture on the status read as owed)

## The gap

A Linux AppImage user does not see the container tier's host caveats until a
create fails. `proxenos-doctor sandbox` prints them, but the doctor is not in
the AppImage (only `proxd` is bundled, `scripts/build-app-appimage-linux.sh`).
proxd's startup line names them only with `[sandbox] allow_container` set, and
only in proxd's own journal. On Ubuntu 24.04+ the first sign of the AppArmor
userns restriction is therefore the `unavailable` error of a failed container
create (measured on Ubuntu 26.04.1, 2026-10-21: `results/transcripts/T7h/`).

## The fix (plan first)

proxd reports its sandbox posture on the status read the app already polls:
whether the container tier is on, the AppArmor userns sysctl, proxd's own
AppArmor label (`host_posture::AppArmorLabel`), and the classified residuals
and refusals. The app shows it where it shows the daemon's status, with the
fix each caveat names. A status field is wire: it needs the plan template's
Warrant line, and the field set is a design question.

## Not chosen

Bundling `proxenos-doctor` in the AppImage: a second binary in the bundle
contents (a normative headline), awkward to run from an AppImage, and still
read only after the user thinks to run it.
