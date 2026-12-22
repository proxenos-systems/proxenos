# owed/release-readiness/t9/153 — Shell scripts and other sources without a licence header, which CI does not check

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** None (operator, 2026-12-21).
> **Filed:** 2026-12-21 — packaging, from PR #986's delta review; number assigned by the orchestrator

## The gap

`CLAUDE.md` says every authored source file carries the SPDX and copyright header, and names CI's
`license` job. That job checks `.rs` and `.swift` files only. `docs/architecture/invariants.md`
states the rule in full for `.rs` files under `crates/` and `app/src-tauri/` and for the authored
frontend sources, so the headline is wider than the full rule, and both are wider than the check.

At `9f7399ef8c99b793e09c4ce14fa198f6f4556921`, 44 of the shell scripts outside the results records
have no `SPDX-License-Identifier` line in their first ten lines: 16 under `scripts/`, 11 under
`tools/`, 6 under `assets/`, 11 under `spikes/`. The packaging lane's group 2 adds the header to two
of them, `scripts/build-app-appimage-linux.sh` and `scripts/build-app-dmg-macos.sh`, which leaves 42.

## Bounds

- A missing header changes no licence: the repository's licence covers the file. A script copied out
  of the repository carries no licence with it.
- 82 more scripts without a header are part of closed results records. They stay as they are: records
  are not edited.
- Other languages, counted the same way outside results records, vendored code and the generated
  bindings in `app/src/lib/bindings/`: 7 of 37 `.py`, 2 of 6 `.ps1`, 1 of 2 `.js` and 3 of 29 `.ts`
  files have none; every `.mjs` and `.svelte` file has one. None of these is under `app/src/`.

## Candidate fix

Add the two header lines to the 42 scripts and the 13 other files, in one commit that changes nothing
else. Then either widen the `license` job's file list to those types, or
say in `CLAUDE.md` which types the rule covers. Either is the operator's decision.
