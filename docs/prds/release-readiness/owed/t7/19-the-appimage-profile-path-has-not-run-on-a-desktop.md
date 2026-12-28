# owed/release-readiness/t7/19 — the AppImage's AppArmor profile path has not run on a desktop
> **Status:** Fixed
> **Kind:** limitation
> **Owed-because:** cost
> **Blocking:** Gate RELEASE (T7's 0278 batch; REL-9; the run uses REL-5's release AppImage): The
> AppImage's own profile path (the app's `deploy_bundled_copies`, the two printed lines, a
> container create) has never run on a desktop, and Ubuntu 24.04's `abi <abi/4.0>` parse is
> unmeasured; a public Ubuntu desktop user who opts into the container tier would be the first to
> run it. The item's body already says "before release". No desktop run is recorded under
> `docs/prds/release-readiness/results/` (rr-owed-gates-1117-1).
> **Filed:** 2026-10-21 — release-readiness 0278 (the operator's ruling of 2026-10-21, paraphrased: check the extracted CI AppImage now, and owe one desktop run before release)
> **Fixed:** e05ac1bcb42b19b21cad10c457a4f9bdc2c60142 (2026-12-27) — by removal: the AppImage
> carries no AppArmor profile any more, because only a container needed it (ADR 0039). The run
> below was never made.

**2026-12-27 (ADR 0039):** proxd starts no container any more, so the run below can no longer be
made, and no user meets this path. The profile went out of the AppImage with the rest of the
container's code, and this item closed with it.

## The gap

T7h measured the profile on an Ubuntu 26.04.1 Server VM, which has no desktop, so no AppImage was
launched. The filled profile there came from a `sed` line applying the app's fill rule, not from
the app's own `deploy_bundled_copies` (`results/transcripts/T7h/README.md`, instrument note). The
app's code is covered by unit tests and splices; the extracted CI AppImage is checked for the
template's place beside `usr/bin/proxd` (T7h record).

## The run (before release)

On a desktop Ubuntu 24.04+ host with the sysctl at its default 1: launch the release AppImage,
enable launch-at-login, confirm `~/.local/share/proxenos/apparmor/proxd` holds the resolved stable
path, load it with the two printed lines, set `[sandbox] allow_container = true`, restart proxd,
and create a container sandbox. 24.04 itself also covers the unmeasured `abi <abi/4.0>` parse.
Also run it once with a stable path that holds a space (a custom `XDG_DATA_HOME`): the fill accepts
it and the parser reads it whole (T7h), but its attachment by exec is unmeasured.
