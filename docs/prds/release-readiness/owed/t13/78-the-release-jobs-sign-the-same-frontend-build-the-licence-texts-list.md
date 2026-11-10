# owed/release-readiness/t13/78 — the release jobs sign the same frontend build the licence texts list

> **Status:** Owed
> **Kind:** hardening
> **Severity:** low
> **Owed-because:** cost
> **Blocking:** **Gate BETA, outside distribution** (operator ruling rr-licence-texts-22, 2026-11-09; PRD DIST-11, rr-licence-texts-25): fixed before the first tagged release whose DMG or AppImage goes outside the PBC. It does not gate a hand-built beta DMG or AppImage, an external TestFlight build of LLM Root, or the tag's proxd bundle.
> **Filed:** 2026-11-09 — the rr-licence-texts builder, from #833's `/review high opus` round (finding `.github/workflows/release.yml:345`); number assigned by proxenos-cf

## The gap

In `release.yml`, the `licence-texts` job builds the app's frontend with Vite to learn which npm
packages the bundle holds (`target/licences/app-js-packages.json`), and generates the DMG's and
the AppImage's licence texts from that list. The two signing jobs, `release` (the macOS DMG) and
`appimage-linux`, then build the frontend again, through tauri's `beforeBuildCommand`, on their
own runners. Each compares its own build's package list with the `licence-texts` job's and fails
on any difference.

That comparison makes a mismatch loud: a wrong text never ships, and no draft Release is made. But
it runs late. On the DMG it runs after signing and notarization, so a build-environment
difference between the runners fails the tag only after a notarization submission. #833 states
this as a residual (rr-licence-texts-18).

## What is owed

The signing jobs ship the very frontend build whose package list the texts came from, so there is
one build and no comparison step. One route: the `licence-texts` job uploads its built `app/dist`
with the package list, and the signing jobs build the app from it, skipping tauri's
`beforeBuildCommand`. The change reshapes the release jobs, which run only on a `v*` tag, so it
is proved on a `vX.Y.Z-rc.N` rehearsal tag before a production tag.
