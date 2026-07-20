# future/0044 — Proxenos Root ceremony app loses the signed-snapshot export after a subsequent ceremony import

> **Status:** Resolved
> **Kind:** defect
> **Severity:** medium
> **Resolved:** byzantion/5.2 (2026-07-09) — signed artifacts persist under
> `Documents/SignedArtifacts/epoch-<N>/` with the per-epoch export list
> decoupled from import state; the epoch-7-phantom hazard and its
> export-first workaround are retired.
> **Blocking:** signed artifacts now persist under the app's
> `Documents/SignedArtifacts/epoch-<N>/` (public material only: root pub +
> signed snapshot) with a standing per-epoch export list DECOUPLED from
> import state; importing a later request — including the monotonic-guard
> replay — can no longer clobber an already-signed snapshot's export. The
> pre-fix hazard (surfaced live at byzantion/4.4 as the epoch-7 phantom) and
> its export-first workaround are retired; the m55 three-pass runbook no
> longer depends on operator discipline here.
> **Note:** Resolved (byzantion/5.2, operator-approved scope rider — the
> milestone was already rewriting `ContentView`/`CeremonyEngine`). Fix
> directions (1) + (2) below, together: signed artifacts persist under the
> app's `Documents/SignedArtifacts/epoch-<N>/` (public material only — root
> pub + signed snapshot) and a standing per-epoch export list is DECOUPLED
> from import state, so the monotonic-guard replay re-import can no longer
> clobber an export. Originally: Open — a real bug surfaced live at
> byzantion/4.4 (the m44 run). (Original Severity:) Medium — a signed epoch's
> snapshot can be lost, forcing an epoch advance to recover; no security
> compromise (the SE root is intact and the monotonic guard is unaffected),
> but it is a data-loss hazard in the root-of-trust ceremony flow and it cost
> a live run an extra epoch.
> **Date:** 2026-07-09 (recorded at byzantion/4.4, from the m44 live run).
> **Related:** [[0041-phone-app-packaging-and-third-party-surfacing]] (the ios/
> "Proxenos Root" app); the byzantion/4.4 close text (run-surfaced app finding);
> the byzantion/phase-1 M1.5 / phase-2 2.3 / phase-3 3.3 ceremony flows.

## What happened

During byzantion/4.4 the operator signed the **epoch-7** ceremony on the phone
(Proxenos Root, the `ios/` app), confirmed the fingerprint, and then — per the
run's monotonic-guard step — **re-imported the already-signed epoch-6 and
epoch-7 requests** to observe the on-device replay refusal (each correctly
refused: *"This exact request was already signed as epoch N — replaying it is
refused."*).

After those replay imports, **the app no longer offered an export action for the
signed epoch-7 snapshot**, and there was no history / re-export path to recover
it. Force-quitting and reopening the app surfaced nothing. The signed epoch-7
`snapshot-N.bin` was effectively lost from the app.

Consequence: the fleet could not be advanced to epoch 7 (no exportable
snapshot), so the run pivoted to **epoch 8** (a fresh ceremony, same durable
membership) for the revocation arm. Epoch 7 remained a **signed-but-unpublished
phantom** on the phone's monotonic counter.

## Root cause (as understood)

The app ties the **export** action to the *currently-imported* ceremony request
rather than persisting the **signed snapshot** as a durable, re-exportable
artifact. Importing ANY subsequent request — including a request the app then
*refuses* (a replay) — replaces the app's "current ceremony" state and drops the
prior signed snapshot's export affordance.

The replay/monotonic-guard test is therefore a foot-gun in the current UX: the
correct-in-spirit act of demonstrating the replay refusal destroys the export of
the epoch you just signed.

## Fix directions (pick at ceremony-app hardening)

1. **Persist signed snapshots** — a history/list of signed ceremonies, each
   re-exportable at any time (the natural fix; the signed bytes exist, they just
   need a durable home + a re-export UI).
2. **Make export a distinct, sticky action** — decouple export from the
   import/current-request state so a new import never clobbers a prior signed
   snapshot's export.
3. **Guard the replay workflow** — refuse to *import* a replay (or warn) until
   the current signed snapshot has been exported; or run the replay check in a
   sandboxed view that does not touch the exportable state.
4. **Belt-and-suspenders:** auto-export the signed snapshot to Files immediately
   on signing (before any further import is possible).

Any of (1)/(2) is sufficient; (3)/(4) are cheap mitigations.

## Trigger to fix

Ceremony-app productionization — before the mesh (byzantion) generation is
offered as a production posture, the ceremony flow that mints the fleet's root
of trust must not be able to lose a signed snapshot. Until then the operational
workaround is: **export the signed snapshot BEFORE performing any replay/guard
re-import**, and if lost, advance one epoch (the m44 recovery).
