# owed/release-readiness/t7/18 — the app does not show the Linux sandbox posture
> **Status:** Owed
> **Kind:** deferred-feature
> **Owed-because:** later-phase
> **Blocking:** after 1.0: A Linux AppImage user whose machine cannot run the micro-VM first learns
> why from a failed launch (`unavailable`, with the reason), not from the app's status view. Nothing is
> admitted or refused differently. It needs a wire field and a plan first (rr-owed-bulk-1117-1).
> **Filed:** 2026-10-21 — release-readiness 0278 (the operator's ruling on who installs the AppArmor profile, paraphrased: ship the profile with the AppImage, and file the posture on the status read as owed)

## The gap

A Linux AppImage user does not see that their machine cannot run the micro-VM,
or why, until a launch fails. Since ADR 0039 (2026-12-27) that machine has no
sandbox at all. `proxenos-doctor virtualization` prints the reason, but the
doctor is not in the AppImage (only `proxd` is bundled,
`scripts/build-app-appimage-linux.sh`), and proxd's startup line (`firecracker
(micro-VM) tier ABSENT`) is only in proxd's own journal.

As filed, the item was about the container tier's AppArmor caveat (measured on
Ubuntu 26.04.1, 2026-10-21: `results/transcripts/T7h/`). That tier is gone.

## The fix (plan first)

proxd reports its sandbox posture on the status read the app already polls:
whether the micro-VM tier is offered, and if not, the reason. The
app shows it where it shows the daemon's status. A status field is wire: it
needs the plan template's Warrant line, and the field set is a design question.

## Not chosen

Bundling `proxenos-doctor` in the AppImage: a second binary in the bundle
contents (a normative headline), awkward to run from an AppImage, and still
read only after the user thinks to run it.
