#!/usr/bin/env bash
# Build the Proxenos control-plane app into a Linux AppImage (v1.0/phase-10).
#
# The Linux counterpart of build-app-dmg-macos.sh: bundles the daemon (`proxd`)
# as a Tauri externalBin sidecar and produces a self-contained AppImage (GUI +
# proxd + the webkit2gtk-4.1 runtime). AppImage is the sole Linux vehicle —
# Flatpak is a structural non-goal because its bubblewrap sandbox cannot host
# proxd's rootless youki containers (see docs/prds/v1.0/phase-10-design-notes.md).
#
# Build on the OLDEST supported glibc (Ubuntu 22.04, the Tauri-2 floor) for
# portability across distros, incl. immutable ones (Bazzite/ucore) that ship a
# same-or-newer glibc. externalBin is injected via --config (not the committed
# tauri.conf.json) so `cargo build`/CI compile proxenos-app without the
# gitignored, build-only sidecar present (mirrors the macOS script). `deb` is a
# build convenience only, NOT a distribution target.
#
# Env:
#   UPDATER_ENDPOINT             override the committed updater endpoint (a local
#                                test manifest; sets dangerousInsecureTransportProtocol)
#   CREATE_UPDATER_ARTIFACTS=1   emit the signed .AppImage.tar.gz + .sig for the
#                                updater (needs TAURI_SIGNING_PRIVATE_KEY[_PASSWORD])
#   PROXENOS_PREBUILT_BASE_IMAGE passed through to proxd's build.rs (skip the
#                                podman rootfs rebuild; must be an ABSOLUTE path)
#
# Output: the .AppImage under <target>/release/bundle/appimage/.

set -euo pipefail

if [[ "$(uname -s)" != "Linux" ]]; then
    echo "build-app-appimage-linux.sh: skipping (not on Linux)" >&2
    exit 0
fi

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TRIPLE="$(rustc -vV | sed -n 's/host: //p')"
TARGET_DIR="${CARGO_TARGET_DIR:-${REPO_ROOT}/target}"

echo "build-app-appimage-linux.sh: triple=${TRIPLE} target_dir=${TARGET_DIR}"

# 1. Build proxd (release). build.rs embeds the Linux base image, or copies
#    PROXENOS_PREBUILT_BASE_IMAGE when set (skipping the podman rootfs rebuild).
echo "==> building proxd (release)"
cargo build --release -p proxenos-daemon

# 2. Stage proxd as the Tauri externalBin sidecar (triple-suffixed). Tauri
#    strips the suffix and places `proxd` beside proxenos-app in the AppImage's
#    usr/bin/ — where systemd.rs::bundled_proxd_path() looks for it.
echo "==> staging proxd sidecar"
mkdir -p "${REPO_ROOT}/app/src-tauri/binaries"
cp "${TARGET_DIR}/release/proxd" \
   "${REPO_ROOT}/app/src-tauri/binaries/proxd-${TRIPLE}"

# 3. Build the AppImage (+ deb convenience). `tauri build` runs
#    beforeBuildCommand (bun run build → vite) itself. `--features desktop`
#    compiles the Tauri runtime half (the feature replaced the macOS target
#    gate in v1.0/10.2; without it the app is the types-only stub).
echo "==> building the AppImage bundle"
BUNDLE='"externalBin":["binaries/proxd"],"targets":["appimage","deb"]'
if [[ "${CREATE_UPDATER_ARTIFACTS:-0}" == "1" ]]; then
    # The committed config has createUpdaterArtifacts:false; turn it on for the
    # release path so tauri emits the signed .AppImage.tar.gz + .sig.
    BUNDLE="${BUNDLE},\"createUpdaterArtifacts\":true"
fi
TAURI_CFG="{\"bundle\":{${BUNDLE}}"
if [[ -n "${UPDATER_ENDPOINT:-}" ]]; then
    echo "    updater endpoint override: ${UPDATER_ENDPOINT}"
    # dangerousInsecureTransportProtocol allows a non-https (local) endpoint —
    # release builds otherwise hard-error on http. Test-only.
    TAURI_CFG="${TAURI_CFG},\"plugins\":{\"updater\":{\"endpoints\":[\"${UPDATER_ENDPOINT}\"],\"dangerousInsecureTransportProtocol\":true}}"
fi
TAURI_CFG="${TAURI_CFG}}"

( cd "${REPO_ROOT}/app" && bun install \
    && bun tauri build --features desktop --bundles appimage deb --config "${TAURI_CFG}" )

APPIMAGE="$(find "${TARGET_DIR}" -type f -name '*.AppImage' -path '*bundle/appimage*' 2>/dev/null | head -1)"
if [[ -z "${APPIMAGE}" || ! -f "${APPIMAGE}" ]]; then
    echo "build-app-appimage-linux.sh: could not locate the .AppImage under ${TARGET_DIR}" >&2
    exit 1
fi
echo "build-app-appimage-linux.sh: done -> ${APPIMAGE}"
