# owed/release-readiness/t7/19 — the AppImage's AppArmor profile path has not run on a desktop
> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** cost
> **Filed:** 2026-10-21 — release-readiness 0278 (the operator's ruling of 2026-10-21, paraphrased: check the extracted CI AppImage now, and owe one desktop run before release)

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
