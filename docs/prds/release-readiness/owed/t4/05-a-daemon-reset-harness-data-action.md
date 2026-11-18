# owed/release-readiness/t4/05 — A daemon "Reset harness data" action
> **Status:** Owed
> **Kind:** deferred-feature
> **Owed-because:** later-phase
> **Blocking:** after 1.0: A user who wants to clear a harness sign-in must find and delete the
> image by hand; a delete while a VM holds it is not refused, and no audit entry records it
> (rr-owed-bulk-1117-1).
> **Filed:** 2026-10-19 — the harness-image design session (unattended builder; operator rulings relayed by the coordinator)

## The gap

Purging a recipe's harness data (a sign-in, installed tools) is a manual step: the operator
deletes `<collection>/<recipe id>/harness_image` (VM tiers) or the `harness/` folder (Linux
container) while no sandbox holds it. The daemon never deletes user data. The operator ruled
manual delete for the first build (Q2, 2026-10-19).

## Bounds

- Works today: Reveal in the app, then delete; the lock refuses a launch while a sandbox holds
  the image, but a manual delete does not consult it (deleting a held image unlinks the name; the
  running VM keeps writing the orphaned inode until it exits).
- No audit trace of a reset.

## Candidate fixes (unverified)

- A capability-gated RPC that takes the image's lock (refusing if held), deletes the file and
  records the reset (a field on an existing `recipe.*` kind or a new kind — normative either
  way), plus an app button "Reset harness data".
- Trigger: users asking to reset a sign-in, or support load from manual deletes.

Source: the harness-image design session (release-readiness, 2026-10-19), Q2.
