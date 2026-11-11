# owed/release-readiness/t13/84 — a seat that started on lapsed certs stayed unreachable after a hot-installed epoch

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** cost
> **Blocking:** none (operator ruling rr-seat-versions-15). It gates no bundle and no release.
> **Filed:** 2026-11-11 — proxenos-cf, from rr-seat-updates' reads of saga during the 2026-11-11
> seat updates and the operator's ruling rr-seat-versions-15; number assigned by proxenos-cf

## What was seen

On the iPad test mesh (three seats: frigg, fulla, saga), every epoch-1 certificate lapsed on
2026-10-30. Epoch 2, with fresh certificates, was installed on all three on 2026-11-11 by copying
the snapshot file in, with no restart.

- **saga** (Windows, 0.28.0) last started on 2026-11-11 06:33:15Z after a Windows Update reboot.
  Both starts in that reboot logged `snapshot_installed epoch=1 members=0`, then
  `mesh_started ... epoch=1 members=0` (its 10-14 starts on the same file read `members=3`).
  At 19:28:08Z the running daemon logged `snapshot_installed epoch=2 members=3 source=file`, and
  no `mesh_started` followed. At 19:53:58Z its fleet status read epoch 2 installed and served,
  with frigg and fulla both **gone**. frigg's view (0.31.0, restarted at 19:41Z) and fulla's
  (19:56:38Z) showed saga gone.
- **fulla** (macOS, 0.27.2), in the same position (its proxd started 2026-11-10, before the epoch-2
  install, so it took epoch 2 hot), saw frigg **up, direct**. Its own log (members at start, its
  install line) was not read.
- **After saga was restarted onto 0.31.0** (20:05:50Z): `mesh_started epoch=2 members=3`, and all
  six directions among the three seats read up and direct within six minutes.

## What is not known

- **The cause.** A restart and a version change happened together, so this does not show which
  one fixed it, nor that a hot install cannot bring a members=0 mesh up.
- **The network shape was not excluded by measurement.** saga's log is INFO-only (`RUST_LOG`
  empty), and 0.28.0 logged nothing about dials, accepts, refusals or timeouts after the install,
  so a quiet log is weak evidence of "not dialing". A read-only check of saga's network at
  19:58Z found the profile Private, the address unchanged and the inbound rule intact, but no
  dial was observed either way. saga's log from 19:56:37Z to the 20:05:40Z stop was not read.
- **Whether 0.31.0 behaves differently.** No 0.31.0 seat has been seen starting on lapsed certs
  and then taking a fresh epoch hot.
- **What the invariants predict.** `docs/architecture/invariants.md`'s mesh section says a cert
  dropped as expired stays sticky until a newer epoch. saga's install did what that says (epoch 2,
  `members=3`); what did not follow was presence. So the measurement reads supervision after the
  install, not the installed set.

## What is owed

One measurement: does a 0.31.0 seat whose certificates have lapsed (started with `members=0`)
recover by a hot-installed fresh epoch, without a restart? Read its log for `mesh_started` after
the install, and both directions' fleet views. If it does not recover, a fix is owed. Until the
measurement, `tools/fleet/test-mesh.md` carries the precaution: after installing an epoch on a
seat whose certificates had lapsed, restart proxd.

## Evidence

The read scripts' shapes (log filters, fleet-status reads) and the excerpt are held by the
coordinator outside the repository: excerpt sha256
`ab1e853c67447eee2f8b4896989ab5cbdc82f6854c76327dd1149cf85d1c58fc`; scripts
`read-saga-epoch-view.ps1` (e2ddf01d…), `read-saga-mesh-since-hot-install.ps1` (ab306e0f…),
`read-windows-seat-after.ps1` (217a6028…).
