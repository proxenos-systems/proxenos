# owed/release-readiness/t7/21 — a stale AppArmor profile outlives a switch to an external proxd
> **Status:** Fixed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** second-opinion
> **Blocking:** after 1.0: A user who ran the AppImage and then switched to an external proxd
> outside `/usr{,/local}/bin` keeps the old profile file; a failed container create names it, the
> user loads it, and the create still fails. The profile is still written or removed only on the
> bundled path (`app/src-tauri/src/systemd.rs:503`) (rr-owed-bulk-1117-1).
> **Filed:** 2026-10-21 — release-readiness 0278, review round 2 (the medium fixer; the operator's ruling of 2026-10-21, paraphrased: file it as owed)
> **Fixed:** e05ac1bcb42b19b21cad10c457a4f9bdc2c60142 (2026-12-27) — shipped
> crates/proxenos-sandbox/src/registry_impl.rs::HOST_NATIVE_KIND; deviation by removal, not by a
> fix: the Linux container and libcontainer are gone (ADR 0039). The app writes no AppArmor
> profile, and no create error names one; pin none the code that had the fault is gone, so nothing
> is left that a test could reach; run none; applies when always

## The gap

`deploy_unit` writes or removes `<state_dir>/apparmor/proxd` only for a bundled proxd
(`deploy_bundled_copies`). A user who ran the AppImage and then switches to an external proxd
outside `/usr{,/local}/bin` (e.g. `~/.cargo/bin/proxd`) keeps the old file, which attaches only to
the stable copy's path and the `/usr` paths. A failed container create then names that file
(`apparmor_likely_cause`, which checks only that it exists), the user loads it, restarts, and the
create still fails.

## Candidate fixes

Remove the file when the unit is deployed for an external proxd outside the `/usr` paths, or have
the hint name the file only when its attachment covers proxd's own `/proc/self/exe`. Each changes
what the hint offers an external `/usr/bin/proxd`, which the file does cover: a behaviour choice.
