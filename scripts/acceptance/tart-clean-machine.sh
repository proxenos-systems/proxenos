#!/usr/bin/env bash
# Clean-machine acceptance harness for the Proxenos app (v1.0/8.6,
# acceptance #7/#8) on a Tart macOS VM.
#
# Tart (https://tart.run) runs Apple-silicon-native macOS VMs, scriptable
# and free under 100 CPU cores — no code dependency, no AGPL impact. This
# harness scripts the DETERMINISTIC parts of the loop (provision a clean
# VM, install vN, inspect the daemon, restore-clean) and a local manifest
# server for the updater e2e. The one step it cannot script is the GUI
# update click (Settings ▸ Software updates ▸ Install) — that's a real
# user action, done over Screen Sharing / `tart run`'s window; this
# harness verifies the state before and after it.
#
# Caveat: in-VM AVF needs NESTED virtualization (M3+ host, macOS 15+
# guest). Where unavailable the daemon comes up AVF-degraded, which is
# fine for acceptance #7 — install / launchd registration / the updater
# swap don't exercise sandbox creation.
#
# Prereqs:
#   brew install cirruslabs/cli/tart
#   (optional) brew install sshpass   # else use an SSH key; see VM_* below
#
# Usage:
#   scripts/acceptance/tart-clean-machine.sh up [base-image-ref]
#   scripts/acceptance/tart-clean-machine.sh install <path-to.dmg>
#   scripts/acceptance/tart-clean-machine.sh verify
#   scripts/acceptance/tart-clean-machine.sh serve <dir-with-latest.json>
#   scripts/acceptance/tart-clean-machine.sh down
#
# Env:
#   VM_NAME   (default proxenos-accept)
#   VM_USER   (default admin)   VM_PASS (default admin — cirruslabs images)
#   BASE_IMAGE(default ghcr.io/cirruslabs/macos-sequoia-base:latest)

set -euo pipefail

VM_NAME="${VM_NAME:-proxenos-accept}"
VM_USER="${VM_USER:-admin}"
VM_PASS="${VM_PASS:-admin}"
BASE_IMAGE="${BASE_IMAGE:-ghcr.io/cirruslabs/macos-sequoia-base:latest}"

need() { command -v "$1" >/dev/null 2>&1 || { echo "missing: $1" >&2; exit 1; }; }

vm_ip() { tart ip "$VM_NAME"; }

# SSH/SCP into the VM. Prefer sshpass (cirruslabs images use admin/admin);
# fall back to a plain ssh that assumes key-based auth is set up.
ssh_vm() {
    local ip; ip="$(vm_ip)"
    local opts=(-o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null)
    if command -v sshpass >/dev/null 2>&1; then
        sshpass -p "$VM_PASS" ssh "${opts[@]}" "$VM_USER@$ip" "$@"
    else
        ssh "${opts[@]}" "$VM_USER@$ip" "$@"
    fi
}
scp_vm() {
    local ip; ip="$(vm_ip)"
    local opts=(-o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null)
    if command -v sshpass >/dev/null 2>&1; then
        sshpass -p "$VM_PASS" scp "${opts[@]}" "$1" "$VM_USER@$ip:$2"
    else
        scp "${opts[@]}" "$1" "$VM_USER@$ip:$2"
    fi
}

cmd_up() {
    need tart
    local base="${1:-$BASE_IMAGE}"
    echo "==> cloning $base -> $VM_NAME (downloads the base image on first run)"
    tart clone "$base" "$VM_NAME"
    tart set "$VM_NAME" --cpu 4 --memory 8192
    echo "==> booting $VM_NAME (a window opens; log in with $VM_USER/$VM_PASS)"
    echo "    leave it running in another terminal: tart run $VM_NAME"
    echo "    then: $0 install <dmg>"
}

cmd_install() {
    need tart
    local dmg="${1:?usage: install <path-to.dmg>}"
    [[ -f "$dmg" ]] || { echo "no such DMG: $dmg" >&2; exit 1; }
    echo "==> copying $(basename "$dmg") into the VM"
    scp_vm "$dmg" "/tmp/Proxenos.dmg"
    echo "==> installing to /Applications inside the VM"
    ssh_vm 'set -e
        MP=$(hdiutil attach -nobrowse /tmp/Proxenos.dmg | grep -o "/Volumes/.*" | head -1)
        rm -rf /Applications/Proxenos.app
        cp -R "$MP/Proxenos.app" /Applications/
        hdiutil detach "$MP" >/dev/null
        echo "installed: $(/usr/bin/codesign -dv /Applications/Proxenos.app 2>&1 | head -1)"'
    echo "==> next: open Proxenos in the VM, enable launch-at-login, then: $0 verify"
}

cmd_verify() {
    need tart
    echo "==> bundled proxd version:"
    ssh_vm '/Applications/Proxenos.app/Contents/MacOS/proxd --version' || true
    echo "==> launchd agent state:"
    ssh_vm 'launchctl print gui/$(id -u)/systems.proxenos.daemon >/dev/null 2>&1 \
        && echo "  loaded" || echo "  not loaded (enable launch-at-login in the app)"'
    echo "==> inference endpoint:"
    ssh_vm 'curl -fsS -m 3 http://127.0.0.1:8645/v1/models >/dev/null 2>&1 \
        && echo "  responding on 127.0.0.1:8645" || echo "  not responding"'
}

cmd_serve() {
    need python3
    local dir="${1:?usage: serve <dir-with-latest.json + artifact>}"
    echo "==> serving $dir on :8000 — point the updater endpoint at"
    echo "    http://<this-host-ip>:8000/latest.json for the e2e (see the runbook"
    echo "    for host-reachability from the VM). Ctrl-C to stop."
    ( cd "$dir" && python3 -m http.server 8000 )
}

cmd_down() {
    need tart
    echo "==> deleting $VM_NAME (restore-clean)"
    tart delete "$VM_NAME"
}

case "${1:-}" in
    up)      shift; cmd_up "$@" ;;
    install) shift; cmd_install "$@" ;;
    verify)  shift; cmd_verify "$@" ;;
    serve)   shift; cmd_serve "$@" ;;
    down)    shift; cmd_down "$@" ;;
    *) echo "usage: $0 {up|install <dmg>|verify|serve <dir>|down}" >&2; exit 1 ;;
esac
