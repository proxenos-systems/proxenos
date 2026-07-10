<!-- SPDX-License-Identifier: AGPL-3.0-only
     Copyright 2026 Proxenos Systems PBC -->

# Homebrew Cask (pending-public)

[`proxenos.rb`](proxenos.rb) is the Homebrew Cask for the control-plane
app — the **secondary** distribution channel (the signed + notarized DMG
is primary). It is **not activated**: a cask needs a public download URL,
and the repository going public is ADR-0009 (open-core / go-public)
territory. Activation is a **ship-checklist item, not a phase-8
deliverable** — phase-8 close (`0.8.0`) is feature-complete, not v1.0
ship.

## What it does

Installs `Proxenos.app` (which carries the bundled `proxd`). The daemon
runs as a per-user LaunchAgent registered from the app's Settings
(*launch at login*), so the cask installs no system service. `uninstall`
quits the app and removes the agent; `zap` also clears
`~/Library/Application Support/proxenos` and the agent plist.

## Activation steps (at first public release)

1. Publish a GitHub Release with `Proxenos.dmg` attached
   (`release.yml`), repo public.
2. Fill `version` and `sha256` (`shasum -a 256 Proxenos.dmg`) in
   `proxenos.rb`; confirm the `url` matches the release asset path.
3. Create the tap repo `homebrew-tap` (→ `proxenos-systems/homebrew-tap`)
   and commit `Casks/proxenos.rb` there.
4. `brew install --cask proxenos-systems/tap/proxenos`; verify
   `brew audit --cask --new proxenos` and `brew style` are clean.
5. Keep the cask `version`/`sha256` in lockstep with each release (a CI
   bump step in the tap repo, or `brew bump-cask-pr`).

Until then this file is the maintained source of truth for the cask
definition; it lives in-repo so it versions with the app.
