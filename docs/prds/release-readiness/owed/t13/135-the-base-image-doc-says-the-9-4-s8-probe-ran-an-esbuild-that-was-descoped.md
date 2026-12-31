# owed/release-readiness/t13/135 — The base-image doc says the 9.4 S8 probe ran an esbuild that was descoped

> **Status:** Fixed
> **Kind:** defect
> **Severity:** trivial
> **Owed-because:** later-phase
> **Blocking:** None (operator, 2026-12-22)
> **Filed:** 2026-12-08 — the s8-exec lane (fix/fc-s8-small-exec), from the t13/134 prose sweep; number assigned by the orchestrator
> **Fixed:** PR #1151 (2026-12-28) — shipped docs/build/base-image.md::descoped; deviation none;
> pin none a dated comment in a document, which no test can pin; run none; applies when always

## The gap

`docs/build/base-image.md` :768–769, in the comment on the byzantion/9.4 guest re-pin, says the S8
probe of `live_fc_writable_bind_roundtrip` ran "node v24.16.0 from the share, and an npm-installed
native esbuild". The 9.4 close in `docs/prds/byzantion/phase-9-writable-workspace.md` :666–668 says
the npm-esbuild variant was descoped from the committed test, and that only node ran from the share.
Both passages came from the same commit (e561044cb, 2026-07-21), so the base-image line describes a
probe the committed test did not run.

## Bounds

- Found by the t13/134 sweep (owed/release-readiness/t13/134); not edited in the PR that files it.
- Since that PR, S8 runs neither node nor esbuild: it maps a copied `cat` and `libattr.so.1` from the
  share. The re-pin comment is a dated record, so the fix corrects what it says ran, not what S8 is now.
- The byzantion/9.4 close (`docs/prds/byzantion/phase-9-writable-workspace.md` :662–674) bases its S8
  verdict on the node-from-share probe and says that probe "passes on every live run" (:673). Since
  that PR its cited pin, `live_fc_writable_bind_roundtrip`, runs no node probe, so those words no
  longer describe the test. The close is a dated record and is not edited; its verdict now rests on
  S8's smaller vehicle, one ELF exec and one `ld.so` map from the share.

## Candidate fix

A one-line correction in a later docs PR: drop "and an npm-installed native esbuild" from
`docs/build/base-image.md` :769, or say that the variant was descoped (the 9.4 close).
