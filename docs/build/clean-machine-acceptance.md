<!-- SPDX-License-Identifier: AGPL-3.0-only
     Copyright 2026 Proxenos Systems PBC -->

# Clean-machine acceptance (v1.0/8.6)

The runbook for acceptance **#7** (a signed + notarized DMG installs on a
clean machine, the launchd helper registers, and an in-app update from
**vN → vN+1** completes, and the daemon is refreshed on the user's word) and **#8**
(onboarding under 10 minutes). The harness is
[`scripts/acceptance/tart-clean-machine.sh`](../../scripts/acceptance/tart-clean-machine.sh).

The clean machine is a **[Tart](https://tart.run)** macOS VM —
Apple-silicon-native, scriptable, free under 100 CPU cores, with no code
dependency and no AGPL impact. The harness scripts the deterministic
parts; the one irreducibly-manual step is the in-app **update click**
(a real user action — that's the point of the acceptance).

> **Nested-virt caveat.** In-VM AVF needs nested virtualization (M3+
> host, macOS 15+ guest). Where it's unavailable the daemon comes up
> **AVF-degraded**, which is fine for #7 — install, launchd registration,
> and the updater swap don't exercise sandbox creation. (Sandbox launches
> stay a host-level / devbox concern.)

## Prerequisites

```sh
brew install cirruslabs/cli/tart
brew install sshpass     # optional; else set up an SSH key (cirruslabs images: admin/admin)
```

## The loop (acceptance #7)

```sh
A=scripts/acceptance/tart-clean-machine.sh

$A up                       # clone + boot a clean macOS VM (downloads the base image once)
# (in another terminal) tart run proxenos-accept   # the VM window; log in admin/admin

$A install dist/Proxenos-vN.dmg     # scp + install to /Applications inside the VM
#   In the VM window: open Proxenos, walk onboarding, enable launch-at-login.
$A verify                   # bundled proxd version + launchd agent loaded + endpoint responding

#   Publish vN+1 + its latest.json (see docs/build/updater.md). Then, in the VM:
#   Settings ▸ Software updates ▸ Check for updates ▸ Install — app downloads,
#   verifies, installs, relaunches. Connect to the daemon, which is still vN: Settings
#   says so and carries a dot. Press Refresh daemon there; the version-skew callout clears.
$A verify                   # the bundled proxd is now vN+1 (it reads the file, not the running daemon)

$A down                     # delete the VM (restore-clean)
```

The DMG must be the **real Developer ID-signed + notarized + stapled**
build (so Gatekeeper accepts it offline), with its commit's time, so that the
app can say when it is old:

```sh
PROXENOS_RELEASE_TIME="$(git log -1 --format=%ct)" \
  PROXENOS_PREBUILT_MACOS_GUEST_IMAGE=<the guest archive> \
  SIGN_IDENTITY="Developer ID Application: …" NOTARIZE=1 NOTARY_PROFILE=<profile> \
  scripts/build-app-dmg-macos.sh
```

`docs/build/release.md` says how to build the guest archive and how to install the
licence tool, which it needs too; without them it stops.

An ad-hoc DMG is quarantined on a clean machine and won't validate.

### Verifying the update against a local manifest first

Before relying on GitHub Releases, exercise the whole updater path with a
local manifest so nothing has to be published:

```sh
mkdir -p /tmp/upd && cp Proxenos.app.tar.gz Proxenos.app.tar.gz.sig latest.json /tmp/upd
scripts/acceptance/tart-clean-machine.sh serve /tmp/upd     # python http.server on :8000
```

Point the app's updater `endpoints` at `http://<host-ip>:8000/latest.json`
(the plugin accepts any URL). The VM reaches the host over Tart's shared
network — find the host's IP on that interface (`ifconfig bridge100` /
the gateway the VM sees) rather than `127.0.0.1`, which is the VM itself.

## Onboarding under 10 minutes (acceptance #8)

Run this on **this Mac** (where oMLX actually lives), not the VM — it's a
real timed walk: fresh state dir → launch the app → onboarding detects +
registers the running oMLX → optional hosted provider → the seeded
`claude-code` recipe is ready → launch + attach. Time it end to end; the
goal is under ten minutes for someone who already has oMLX installed.

## Orchestrating Tart in CI (docs only — NOT wired)

This is a sketch for a **future** workflow; it is deliberately **not**
added to `release.yml` (the org is out of GitHub Actions minutes, and the
GUI update click can't run unattended anyway). When revisited:

- **Runner.** GitHub's hosted `macos-14`/`macos-15` runners do **not**
  expose nested virtualization, so a Tart VM there boots AVF-degraded —
  acceptable for the install/launchd/updater checks (#7), not for
  in-VM sandbox tests. For nested virt, a **self-hosted Apple-silicon
  runner** (M3+) is required.
- **Action.** `cirruslabs/tart` ships a GitHub Action
  (`cirruslabs/tart-github-action` / the `tart` CLI directly) to pull a
  base image, `tart run` it, and SSH in — the same calls this harness
  makes.
- **Shape.** A job that: provisions the VM → `install` the
  release DMG (from the `release.yml` artifact) → asserts the launchd
  agent + endpoint via `verify` → (the update click stays manual, or is
  driven by a UI-automation tool against the VM's screen — out of scope
  for v1.0) → `down`. The deterministic half (install + launchd +
  endpoint) is CI-automatable today; the update-install click is not.
- **Cost.** Self-hosted keeps it free; hosted-runner minutes for the
  degraded subset are the only spend.
