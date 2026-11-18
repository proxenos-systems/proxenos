# owed/release-readiness/t7/22 — the app's binary copy writes through a symlinked `.tmp`
> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** second-opinion
> **Blocking:** after 1.0: A process that can write `<state_dir>/bin/` (the same user, or a
> sandbox given a writable state-dir bind, WARNed at create) can plant a `.tmp` link so the app's
> next deploy overwrites another of the user's files with a binary. Either writer can already
> replace the stable proxd, so it adds no authority; it is a second layer (rr-owed-bulk-1117-1).
> **Filed:** 2026-10-21 — release-readiness 0278, review round 2 (the medium fixer; the operator's ruling of 2026-10-21, paraphrased: fix the new profile write now, file the existing copy helper)

## The gap

`stage_executable_copy` (app/src-tauri/src/systemd.rs; named `deploy_executable_copy_to` when this was
filed, renamed by `c9e384cd`, same copy at `:204-205` and `:446-448`), which stages the stable proxd and the
Firecracker VMM, copies into `<dest>.tmp` with `std::fs::copy`, which follows a symlink planted
there. So a process that can write `<state_dir>/bin/` can make the next deploy or refresh overwrite
another of the user's files with the binary before the rename. The AppArmor profile's staging
(`deploy_apparmor_profile`) no longer does: it drops a leftover `.tmp` and creates it with
`O_CREAT|O_EXCL` (release-readiness 0278).

## Bounds

The writer is the same user's processes, or a sandbox with a writable state-dir bind, which create
WARNs about (N12) and does not refuse. Either can already replace the stable proxd directly.

## Candidate fix

The same as the profile's: `remove_file` the leftover `.tmp`, then
`OpenOptions::new().write(true).create_new(true)` and copy into the handle, mode set through it.
