# Homebrew Cask for the Proxenos control-plane app (v1.0/8.6).
#
# PENDING-PUBLIC: this is the secondary distribution channel. It needs a
# PUBLIC download URL (a published GitHub Release DMG) and the repository
# going public (ADR-0009 go-public territory), so it is NOT yet activated
# — it is a ship-checklist item, not a phase-8 deliverable. See
# packaging/homebrew/README.md for the activation steps. The `version` and
# `sha256` below are placeholders filled at the first public release.
cask "proxenos" do
  version "0.8.0"
  sha256 "0000000000000000000000000000000000000000000000000000000000000000" # shasum -a 256 Proxenos.dmg

  url "https://github.com/proxenos-systems/proxenos/releases/download/v#{version}/Proxenos.dmg"
  name "Proxenos"
  desc "Local control plane for a Proxenos node"
  homepage "https://github.com/proxenos-systems/proxenos"

  # minimumSystemVersion 14.0 in tauri.conf.json (Apple Silicon / AVF).
  depends_on macos: ">= :sonoma"
  depends_on arch: :arm64

  app "Proxenos.app"

  # The daemon (proxd) ships inside the .app and is registered as a
  # per-user LaunchAgent from the app's Settings (launch at login) — the
  # cask installs no system service. Uninstall quits the app and removes
  # the agent; zap clears the per-user daemon state too.
  uninstall quit:      "systems.proxenos.app",
            launchctl: "systems.proxenos.daemon"

  zap trash: [
    "~/Library/Application Support/proxenos",
    "~/Library/LaunchAgents/systems.proxenos.daemon.plist",
  ]
end
