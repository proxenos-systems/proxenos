#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Build the Proxenos control-plane app into a Linux AppImage (v1.0/phase-10).
#
# The Linux counterpart of build-app-dmg-macos.sh: bundles the daemon (`proxd`)
# as a Tauri externalBin sidecar and produces a self-contained AppImage (GUI +
# proxd + the webkit2gtk-4.1 runtime). AppImage is the sole Linux vehicle —
# Flatpak is a non-goal: proxd needs the host's folders, /dev/kvm and the session
# bus, so little of its sandbox would be left (docs/architecture/linux-packaging.md).
#
# After `tauri build` the AppImage is REPACKED to exclude the build host's
# libwayland-*/libepoxy (transitive GTK/WebKit deps): on a host with a newer
# Mesa (Fedora/Atomic, Mesa 26+) the bundled copies make the webkit web process
# abort with EGL_BAD_PARAMETER and the webview never paints, so the host's modern
# copies must load instead. The build also asserts the repacked AppImage carries
# the checked type-2 runtime (no libfuse2 dep — runs on FUSE2-less Atomic hosts).
# The AppImage tooling is fetched and checked by sha256 on every build
# (scripts/fetch-appimage-tooling.sh), never taken from tauri's own downloads.
# A HARD step, not optional: the target audience (Atomic, bleeding-edge Mesa)
# is the worst case. See docs/architecture/linux-packaging.md.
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
#   PROXENOS_RELEASE_TIME        the time of the commit it is built from, in seconds
#                                since 1970 (git log -1 --format=%ct). The app says
#                                when that is more than 90 days ago. Set it for every
#                                build that leaves this machine: without it, the app
#                                never says that it is old
#   PROXENOS_PREBUILT_BASE_IMAGE passed through to proxd's build.rs (skip the
#                                podman rootfs rebuild; must be an ABSOLUTE path)
#   APPIMAGE_OUT                 also copy the final .AppImage into this dir (one
#                                host-visible path wherever CARGO_TARGET_DIR
#                                points); nothing in CI sets it now
#   PROXENOS_APPIMAGE_UNOPTIMIZED=1  compile the WORKSPACE crates at opt-level 0
#                                (dependencies stay optimized): a check build
#                                (ci.yml sets it on every run but a push to
#                                main). Unset, everything is optimized.
#   PROXENOS_FIRECRACKER_VMM_DIR the output dir of assets/firecracker-vmm/fetch.sh
#                                (release.yml sets it): the pinned `firecracker`
#                                VMM is added beside proxd in the repacked AppDir
#                                (usr/bin/firecracker) with its upstream license
#                                texts (usr/share/licenses/firecracker/). Unset,
#                                the AppImage ships without it (warned): the
#                                micro-VM tier then needs a host-installed VMM.
#
#   PROXENOS_PREBUILT_APP_DIST   a built app/dist to ship instead of building the
#                                frontend here; set together with
#                                PROXENOS_THIRD_PARTY_LICENCES: either one
#                                alone is refused
#
# Output: the .AppImage under <target>/release/bundle/appimage/. The updater's
# tarball is release.yml's, and its signature is made in another job: no build
# script here runs on a machine that holds the updater key (owed
# release-readiness t9/161).

set -euo pipefail

if [[ "$(uname -s)" != "Linux" ]]; then
    echo "build-app-appimage-linux.sh: skipping (not on Linux)" >&2
    exit 0
fi

# The updater key has no use here: release.yml signs in another job. Refused, or
# every build script below would have it in its environment. The flag goes with it:
# this script made the signed tarball until 2026-12-22.
for v in CREATE_UPDATER_ARTIFACTS TAURI_SIGNING_PRIVATE_KEY TAURI_SIGNING_PRIVATE_KEY_PASSWORD; do
    if [[ -n "${!v:-}" ]]; then
        echo "build-app-appimage-linux.sh: this script does not sign for the updater: unset ${v}" >&2
        exit 1
    fi
done

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TRIPLE="$(rustc -vV | sed -n 's/host: //p')"
TARGET_DIR="${CARGO_TARGET_DIR:-${REPO_ROOT}/target}"

echo "build-app-appimage-linux.sh: triple=${TRIPLE} target_dir=${TARGET_DIR}"

# PROXENOS_REQUIRE_RELEASE_TIME=1 (release.yml sets it): an app without its
# release's date could never say that it is old (owed release-readiness t13/61).
# Ten digits: seconds since 1970, from 2001 to 2286.
if [[ "${PROXENOS_REQUIRE_RELEASE_TIME:-}" == "1" && ! "${PROXENOS_RELEASE_TIME:-}" =~ ^[0-9]{10}$ ]]; then
    echo "build-app-appimage-linux.sh: PROXENOS_REQUIRE_RELEASE_TIME=1 needs PROXENOS_RELEASE_TIME, the release commit's time in seconds since 1970 (git log -1 --format=%ct); it is '${PROXENOS_RELEASE_TIME:-}'" >&2
    exit 1
fi
# An AppImage built by hand is warned about, not refused. The warning is printed
# again at the end, where it is seen.
RELEASE_TIME_WARNING=""
if [[ ! "${PROXENOS_RELEASE_TIME:-}" =~ ^[0-9]{10}$ ]]; then
    RELEASE_TIME_WARNING="build-app-appimage-linux.sh: WARNING: this app gets no release date and can never say that it is old: set PROXENOS_RELEASE_TIME to its commit's time (git log -1 --format=%ct); it is '${PROXENOS_RELEASE_TIME:-}'"
    echo "${RELEASE_TIME_WARNING}" >&2
fi

# PROXENOS_PREBUILT_APP_DIST: a frontend built elsewhere (release.yml's
# app-frontend job, owed release-readiness t13/78). It needs licence texts made
# from that same build, because this host's package list describes another one.
if [[ -n "${PROXENOS_PREBUILT_APP_DIST:-}" ]] \
    && [[ ! -s "${PROXENOS_PREBUILT_APP_DIST}/index.html" || -z "${PROXENOS_THIRD_PARTY_LICENCES:-}" ]]; then
    echo "build-app-appimage-linux.sh: PROXENOS_PREBUILT_APP_DIST=${PROXENOS_PREBUILT_APP_DIST} needs an index.html there and PROXENOS_THIRD_PARTY_LICENCES set" >&2
    exit 1
fi
# The other way round: licence texts made elsewhere describe a frontend built
# elsewhere, not the one tauri would build here.
if [[ -n "${PROXENOS_THIRD_PARTY_LICENCES:-}" && -z "${PROXENOS_PREBUILT_APP_DIST:-}" ]]; then
    echo "build-app-appimage-linux.sh: PROXENOS_THIRD_PARTY_LICENCES is set and PROXENOS_PREBUILT_APP_DIST is not: those licence texts are not for a frontend built here" >&2
    exit 1
fi

# The AppImage tooling (owed release-readiness t13/121), first so that a refusal
# costs seconds, not a release compile. A fresh directory on every build:
# whatever ~/.cache/tauri holds is never used. `tauri` is the folder tauri-cli
# looks in under XDG_CACHE_HOME.
echo "==> fetching the checked AppImage tooling"
TOOLING="$(mktemp -d)"
trap 'rm -rf "${TOOLING}"' EXIT
mkdir "${TOOLING}/tauri"
"${REPO_ROOT}/scripts/fetch-appimage-tooling.sh" "${TOOLING}/tauri"
RUNTIME="${TOOLING}/tauri/runtime-x86_64"
# tauri-cli 2.13 looks for these two in a folder of their own.
mkdir "${TOOLING}/tauri/linuxdeploy-07333c6-x86_64" "${TOOLING}/tauri/linuxdeploy-plugin-appimage-x86_64"
mv "${TOOLING}/tauri/linuxdeploy-07333c6-x86_64.AppImage" "${TOOLING}/tauri/linuxdeploy-07333c6-x86_64/"
PLUGIN="${TOOLING}/tauri/linuxdeploy-plugin-appimage-x86_64/linuxdeploy-plugin-appimage.AppImage"
mv "${TOOLING}/tauri/linuxdeploy-plugin-appimage.AppImage" "${PLUGIN}"

# A check build (PRs, the merge queue) needs to know the app compiles, bundles
# and repacks, not that its code is fast. Unoptimized, our crates compile ~8x
# faster (proxd's 20 on odin, 2026-10-08: 11 s against 93 s). Each WORKSPACE
# member is named in its own profile override, because that is the one shape
# that leaves every dependency's build identical to the optimized one, so the
# dependency cache main saves still hits. Two shapes that do not:
# CARGO_PROFILE_RELEASE_OPT_LEVEL=0 with the dependencies pinned back through
# `package."*"` (same opt-level, different metadata hash: 331 dependencies
# rebuilt), and opt-level 0 for everything, which rebuilds them all by
# definition. Same bundle, sidecar and EGL repack. Releases, main pushes and
# anything else leaving this unset build fully optimized.
UNOPT=()
TAURI_RUNNER_ARGS=()
if [[ "${PROXENOS_APPIMAGE_UNOPTIMIZED:-0}" == "1" ]]; then
    # bun, not jq/python3: the ubuntu-22.04 CI image has neither, and this
    # script needs bun for `tauri build` anyway.
    members="$(cargo metadata --no-deps --format-version 1 --manifest-path "${REPO_ROOT}/Cargo.toml" \
        | bun -e 'for (const p of JSON.parse(await Bun.stdin.text()).packages) console.log(p.name)')"
    if [[ -z "${members}" ]]; then
        echo "build-app-appimage-linux.sh: could not list the workspace members" >&2
        exit 1
    fi
    for m in ${members}; do
        UNOPT+=(--config "profile.release.package.${m}.opt-level=0")
    done
    TAURI_RUNNER_ARGS=(-- "${UNOPT[@]}")
    echo "build-app-appimage-linux.sh: UNOPTIMIZED build (PROXENOS_APPIMAGE_UNOPTIMIZED=1):" \
         "$(wc -w <<<"${members}") workspace crates at opt-level 0, dependencies optimized." \
         "A check build, NOT a release build."
fi

# 1. Build proxd (release). build.rs still builds the former container's base
#    image, which proxd does not hold, or copies PROXENOS_PREBUILT_BASE_IMAGE
#    when set (skipping the podman rootfs rebuild).
#    Then proxenos-factor, the YubiKey approval helper (gortyn/phase-7), which
#    links pcsc-lite (libpcsclite-dev); the repack below adds it beside proxd.
#    Its own invocation: cargo unifies dependency features across the
#    packages one build names, so building the two together could change the
#    shipped proxd's dependencies. Every Linux path that ships proxd builds it
#    alone (ci.yml's and branch-bundles.yml's bundle jobs too; #651's review).
echo "==> building proxd (release)"
cargo build --release -p proxenos-daemon "${UNOPT[@]}"
echo "==> building proxenos-factor (release)"
cargo build --release -p proxenos-factor "${UNOPT[@]}"

# 2. Stage proxd as the Tauri externalBin sidecar (triple-suffixed). Tauri
#    strips the suffix and places `proxd` beside proxenos-app in the AppImage's
#    usr/bin/ — where systemd.rs::bundled_proxd_path() looks for it.
echo "==> staging proxd sidecar"
mkdir -p "${REPO_ROOT}/app/src-tauri/binaries"
cp "${TARGET_DIR}/release/proxd" \
   "${REPO_ROOT}/app/src-tauri/binaries/proxd-${TRIPLE}"

# 3. Build the AppImage (+ deb convenience). `tauri build` runs
#    beforeBuildCommand (bun run build → vite) itself, unless
#    PROXENOS_PREBUILT_APP_DIST names a built frontend. `--features desktop`
#    compiles the Tauri runtime half (the feature replaced the macOS target
#    gate in v1.0/10.2; without it the app is the types-only stub).
#
#    VITE_PROXENOS_CRITIC=1 unhides the dev-only Critic pane in this packaged
#    build via the frontend's build-time escape hatch (App.svelte / ui.svelte.ts
#    already gate on it — no source change). Temporary dogfooding enablement
#    (v1.0/10.4); set VITE_PROXENOS_CRITIC=0 to ship without it / drop before a
#    public release. The Rust command degrades gracefully when offload is absent.
echo "==> building the AppImage bundle"
export VITE_PROXENOS_CRITIC="${VITE_PROXENOS_CRITIC:-1}"
BUNDLE='"externalBin":["binaries/proxd"],"targets":["appimage","deb"]'
TAURI_CFG="{\"bundle\":{${BUNDLE}}"
if [[ -n "${UPDATER_ENDPOINT:-}" ]]; then
    echo "    updater endpoint override: ${UPDATER_ENDPOINT}"
    # dangerousInsecureTransportProtocol allows a non-https (local) endpoint —
    # release builds otherwise hard-error on http. Test-only.
    TAURI_CFG="${TAURI_CFG},\"plugins\":{\"updater\":{\"endpoints\":[\"${UPDATER_ENDPOINT}\"],\"dangerousInsecureTransportProtocol\":true}}"
fi
if [[ -n "${PROXENOS_PREBUILT_APP_DIST:-}" ]]; then
    echo "    frontend: ${PROXENOS_PREBUILT_APP_DIST} (tauri builds none)"
    # app/dist itself is used as it is: the copy below would delete it first.
    if [[ ! "${PROXENOS_PREBUILT_APP_DIST}" -ef "${REPO_ROOT}/app/dist" ]]; then
        rm -rf "${REPO_ROOT}/app/dist"
        cp -R "${PROXENOS_PREBUILT_APP_DIST}" "${REPO_ROOT}/app/dist"
    fi
    # tauri-cli skips an empty hook.
    TAURI_CFG="${TAURI_CFG},\"build\":{\"beforeBuildCommand\":\"\"}"
fi
TAURI_CFG="${TAURI_CFG}}"

# tauri finds the checked tools in its cache and downloads nothing. The mirror
# host does not exist, so a GitHub release file a later tauri-cli adds or renames
# fails to download instead of arriving unchecked. The switch covers no other
# URL; tauri-cli 2.13.1 fetches these tools from no other. LDAI_RUNTIME_FILE is
# the AppImage plugin's own switch: without it the plugin downloads a runtime
# itself.
( cd "${REPO_ROOT}/app" && bun install \
    && XDG_CACHE_HOME="${TOOLING}" LDAI_RUNTIME_FILE="${RUNTIME}" \
        TAURI_BUNDLER_TOOLS_GITHUB_MIRROR_TEMPLATE='https://unchecked-download.invalid/<owner>/<repo>/<version>/<asset>' \
        bun tauri build --features desktop --bundles appimage deb --config "${TAURI_CFG}" \
        "${TAURI_RUNNER_ARGS[@]}" )

# Only this build's folder, which tauri empties before it bundles: an AppImage
# left elsewhere in the target dir was not made with the files checked here.
BUNDLE_DIR="${TARGET_DIR}/release/bundle/appimage"
APPIMAGE="$(find "${BUNDLE_DIR}" -maxdepth 1 -type f -name '*.AppImage' 2>/dev/null | head -1)" || true
if [[ -z "${APPIMAGE}" || ! -f "${APPIMAGE}" ]]; then
    echo "build-app-appimage-linux.sh: could not locate the .AppImage under ${BUNDLE_DIR}" >&2
    exit 1
fi
# tauri copies its tools here. Without a plugin in its cache it only logs an
# error and goes on with the one inside linuxdeploy, so that is checked.
if ! cmp "${PLUGIN}" "${BUNDLE_DIR}/tools/linuxdeploy-plugin-appimage.AppImage" >&2; then
    echo "build-app-appimage-linux.sh: tauri did not use the checked linuxdeploy-plugin-appimage: does this tauri-cli look for it elsewhere?" >&2
    exit 1
fi

# The AppImage must start with the checked type-2 runtime (the FUSE2-less
# guarantee), before the repack and again after it. The bytes are compared
# before the script runs the AppImage: appimagetool copies the runtime file to its
# front and writes one 16-byte digest into it, so no more than 16 bytes differ.
RUNTIME_VERSION="$("${RUNTIME}" --appimage-version 2>&1)" || {
    echo "build-app-appimage-linux.sh: the checked runtime does not report its version: ${RUNTIME_VERSION}" >&2
    exit 1
}
check_runtime() {
    local size differ got
    size="$(stat -c %s "${RUNTIME}")"
    # cmp exits 1 when bytes differ, as here; anything above 1 means it did not compare.
    cmp -l -n "${size}" "${RUNTIME}" "${APPIMAGE}" >"${TOOLING}/differ" || [[ $? -eq 1 ]]
    differ="$(wc -l <"${TOOLING}/differ")"
    if (( $(stat -c %s "${APPIMAGE}") <= size || differ > 16 )); then
        echo "build-app-appimage-linux.sh: the $1 AppImage does not start with the checked type-2 runtime (${differ} bytes differ)" >&2
        exit 1
    fi
    got="$("${APPIMAGE}" --appimage-version 2>&1)" || true
    echo "    runtime of the $1 AppImage: ${got} (${differ} bytes differ from the checked file)"
    if [[ "${got}" != *type2-runtime* || "${got}" != "${RUNTIME_VERSION}" ]]; then
        echo "build-app-appimage-linux.sh: the $1 AppImage does not report the checked type-2 runtime (${RUNTIME_VERSION})" >&2
        exit 1
    fi
}
check_runtime "tauri-built"

# 4. EGL fix (v1.0/10.4) — the load-bearing repack. tauri/linuxdeploy pull the
#    build host's (Ubuntu 22.04) libwayland-*/libepoxy as transitive GTK/WebKit
#    deps; on a host with a much newer Mesa the webkit web process aborts with
#    "Could not create default EGL display: EGL_BAD_PARAMETER" and the webview
#    never paints. Strip those host-coupled libs so the host's modern copies load
#    (the standard AppImage posture for driver/display-server libs), then repack.
#    The repack embeds the same checked type-2 runtime (no libfuse2 dep). See
#    docs/architecture/linux-packaging.md.
echo "==> EGL fix: excluding host-coupled libs (libwayland-*/libepoxy) + repacking"
WORK="$(mktemp -d)"
trap 'rm -rf "${TOOLING}" "${WORK}"' EXIT
( cd "${WORK}" && "${APPIMAGE}" --appimage-extract >/dev/null )
APPDIR="${WORK}/squashfs-root"
rm -f "${APPDIR}"/usr/lib/libwayland-*.so* "${APPDIR}"/usr/lib/libepoxy.so*
if compgen -G "${APPDIR}/usr/lib/libwayland-*.so*" >/dev/null \
   || compgen -G "${APPDIR}/usr/lib/libepoxy.so*" >/dev/null; then
    echo "build-app-appimage-linux.sh: host-coupled libs still present after exclusion" >&2
    exit 1
fi

# What tauri and linuxdeploy took from the build host (owed release-readiness
# t13/72): each library's package, the copyright files linuxdeploy left out, and
# the texts of the parts that come from no package. Before our own files go in
# below, so that it sees only theirs. It reads the host's package database
# through python3-apt, so it needs Ubuntu or Debian. The same opt-out as the
# licence texts further down.
LICENCES_DIR="${APPDIR}/usr/share/licenses/proxenos"
install -d "${LICENCES_DIR}"
if [[ "${PROXENOS_ALLOW_NO_LICENCES:-}" == "1" && "${PROXENOS_REQUIRE_LICENCES:-}" != "1" ]]; then
    echo "build-app-appimage-linux.sh: WARNING: PROXENOS_ALLOW_NO_LICENCES=1: no record of the bundled libraries; this AppImage must not leave the PBC (t13/72)" >&2
else
    echo "==> recording the bundled libraries' packages and licence texts"
    /usr/bin/python3 -I "${REPO_ROOT}/tools/licences/appimage-licences.py" "${APPDIR}" "${LICENCES_DIR}" || {
        echo "build-app-appimage-linux.sh: an AppImage ships the record and licence texts of its bundled libraries: build it on Ubuntu 22.04 with python3-apt installed (PROXENOS_ALLOW_NO_LICENCES=1 for an internal build only)" >&2
        exit 1
    }
    # For release.yml, which packs these packages' sources next.
    install -D -m 0644 "${LICENCES_DIR}/appimage-packages.jsonl" "${REPO_ROOT}/target/licences/appimage-packages.jsonl"
fi

# The pinned Firecracker VMM (ADR 0023 decision 7, as built 2026-10-01), added
# to the AppDir here rather than as a Tauri externalBin so the `deb`
# convenience target does not install a /usr/bin/firecracker. It sits beside
# proxd (usr/bin/), the sibling systemd.rs copies next to the stable proxd, and
# so where the daemon looks after env and config.toml. The binary is static
# (no libs for linuxdeploy to chase).
if [[ -n "${PROXENOS_FIRECRACKER_VMM_DIR:-}" ]]; then
    echo "==> adding the pinned firecracker VMM beside proxd"
    for f in firecracker LICENSE NOTICE THIRD-PARTY; do
        [[ -f "${PROXENOS_FIRECRACKER_VMM_DIR}/${f}" ]] || {
            echo "build-app-appimage-linux.sh: ${PROXENOS_FIRECRACKER_VMM_DIR}/${f} missing (run assets/firecracker-vmm/fetch.sh)" >&2
            exit 1
        }
    done
    install -m 0755 "${PROXENOS_FIRECRACKER_VMM_DIR}/firecracker" "${APPDIR}/usr/bin/firecracker"
    install -d "${APPDIR}/usr/share/licenses/firecracker"
    for f in LICENSE NOTICE THIRD-PARTY; do
        install -m 0644 "${PROXENOS_FIRECRACKER_VMM_DIR}/${f}" "${APPDIR}/usr/share/licenses/firecracker/${f}"
    done
else
    echo "build-app-appimage-linux.sh: WARNING: PROXENOS_FIRECRACKER_VMM_DIR unset — this AppImage ships no firecracker VMM" >&2
fi

# The YubiKey approval helper (gortyn/phase-7, P7-15), beside proxd for the
# same reason as the VMM: proxd resolves a factor kind's helper beside its own
# executable, never from PATH (decision 3), and systemd.rs copies it next to
# the stable proxd. Not linuxdeploy'd: it links the HOST's libpcsclite.so.1,
# the one that speaks the host's pcscd.
echo "==> adding proxenos-factor beside proxd"
install -m 0755 "${TARGET_DIR}/release/proxenos-factor" "${APPDIR}/usr/bin/proxenos-factor"

# Third-party licence texts (owed release-readiness t13/59): the crates in
# proxd, proxenos-factor and the app core, plus the npm packages this build's
# Vite bundle carries (app/vite.config.ts lists them), beside NOTICE under
# usr/share/licenses/proxenos/. PROXENOS_THIRD_PARTY_LICENCES names a file
# made elsewhere (release.yml's producer job); otherwise it is generated here.
# Without them the build refuses by construction (rr-licence-texts-11): an
# AppImage carries no marker of whether it goes outside the PBC.
# PROXENOS_ALLOW_NO_LICENCES=1 is the opt-out, set only by CI's two internal
# AppImage builds (ci.yml's app job, nightly-cache-refresh.yml).
echo "==> adding the third-party licence texts and NOTICE"
install -d "${APPDIR}/usr/share/licenses/proxenos"
install -m 0644 "${REPO_ROOT}/NOTICE" "${APPDIR}/usr/share/licenses/proxenos/NOTICE"
LICENCES_OUT="${APPDIR}/usr/share/licenses/proxenos/THIRD-PARTY-LICENSES.txt"
if [[ -n "${PROXENOS_THIRD_PARTY_LICENCES:-}" ]]; then
    [[ -s "${PROXENOS_THIRD_PARTY_LICENCES}" ]] || {
        echo "build-app-appimage-linux.sh: PROXENOS_THIRD_PARTY_LICENCES=${PROXENOS_THIRD_PARTY_LICENCES}: missing or empty" >&2
        exit 1
    }
    install -m 0644 "${PROXENOS_THIRD_PARTY_LICENCES}" "${LICENCES_OUT}"
elif command -v node >/dev/null 2>&1 && command -v "${CARGO_ABOUT:-cargo-about}" >/dev/null 2>&1; then
    node "${REPO_ROOT}/tools/licences/licences.mjs" generate --artifact appimage \
        --js-packages "${REPO_ROOT}/target/licences/app-js-packages.json" --out "${LICENCES_OUT}"
elif [[ "${PROXENOS_ALLOW_NO_LICENCES:-}" == "1" && "${PROXENOS_REQUIRE_LICENCES:-}" != "1" ]]; then
    echo "build-app-appimage-linux.sh: WARNING: PROXENOS_ALLOW_NO_LICENCES=1: no third-party licence texts; this AppImage must not leave the PBC (t13/59)" >&2
else
    echo "build-app-appimage-linux.sh: an AppImage ships its third-party licence texts: no PROXENOS_THIRD_PARTY_LICENCES and no cargo-about/node to generate them (cargo install --locked cargo-about --version 0.9.3 --features cli; PROXENOS_ALLOW_NO_LICENCES=1 for an internal build only)" >&2
    exit 1
fi

# The guest images' licence texts and package lists (owed release-readiness
# t13/72), from beside the two archives embedded in proxd. The same opt-out as
# above.
if [[ "${PROXENOS_ALLOW_NO_LICENCES:-}" == "1" && "${PROXENOS_REQUIRE_LICENCES:-}" != "1" ]]; then
    echo "build-app-appimage-linux.sh: WARNING: PROXENOS_ALLOW_NO_LICENCES=1: no guest images' licence texts; this AppImage must not leave the PBC (t13/72)" >&2
elif [[ -n "${PROXENOS_PREBUILT_BASE_IMAGE:-}" && -n "${PROXENOS_PREBUILT_FIRECRACKER_GUEST_IMAGE:-}" ]]; then
    echo "==> adding the guest images' licence texts"
    "${REPO_ROOT}/tools/licences/stage-guest-licences.sh" "${APPDIR}/usr/share/licenses/proxenos" \
        "${PROXENOS_PREBUILT_BASE_IMAGE}" "${PROXENOS_PREBUILT_FIRECRACKER_GUEST_IMAGE}"
else
    echo "build-app-appimage-linux.sh: an AppImage ships its guest images' licence texts: build both guests first (assets/base-image/build.sh, assets/firecracker-guest/build.sh) and set PROXENOS_PREBUILT_BASE_IMAGE and PROXENOS_PREBUILT_FIRECRACKER_GUEST_IMAGE to their archives (PROXENOS_ALLOW_NO_LICENCES=1 for an internal build only)" >&2
    exit 1
fi

# appimagetool ships inside the checked linuxdeploy-plugin-appimage.AppImage;
# extract it (--appimage-extract needs no FUSE, unlike a normal run).
# --runtime-file below: without it appimagetool downloads a runtime itself.
( cd "${WORK}" && mkdir -p tool && cd tool && "${PLUGIN}" --appimage-extract >/dev/null )
APPIMAGETOOL="${WORK}/tool/squashfs-root/usr/bin/appimagetool"

# Make the whole AppDir readable and traversable by all before the repack. The
# pinned runtime extracts at 0755, so today this changes little; it is kept for
# the next bump. Runtimes since upstream type2-runtime 8f39b89e (2026-09-28)
# extract every directory 0700, and appimagetool build 370 refuses an AppDir
# that other users cannot read.
chmod -R a+rX "${APPDIR}"

rm -f "${APPIMAGE}"
ARCH=x86_64 NO_STRIP=1 "${APPIMAGETOOL}" --no-appstream --runtime-file "${RUNTIME}" "${APPDIR}" "${APPIMAGE}"

check_runtime "repacked"

# 5. Staging (optional; nothing in CI sets APPIMAGE_OUT now). It gives the
#    AppImage one path valid on both runner environments: on the self-hosted
#    runner CARGO_TARGET_DIR points at a cache mount outside the workspace, so
#    the in-target path isn't host-visible there. Optional so release.yml (which
#    uploads the updater artifacts straight from the target dir) stays untouched.
if [[ -n "${APPIMAGE_OUT:-}" ]]; then
    echo "==> staging the AppImage into ${APPIMAGE_OUT}"
    mkdir -p "${APPIMAGE_OUT}"
    cp "${APPIMAGE}" "${APPIMAGE_OUT}/"
fi

echo "build-app-appimage-linux.sh: done -> ${APPIMAGE}"
if [[ -n "${RELEASE_TIME_WARNING}" ]]; then echo "${RELEASE_TIME_WARNING}" >&2; fi
