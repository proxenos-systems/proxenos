#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Fetch the AppImage tooling build-app-appimage-linux.sh builds with, and
# refuse it unless every file matches the sha256 committed beside this script
# in appimage-tooling.sha256 (owed release-readiness t13/121). Left to itself,
# tauri downloads these unchecked.
#
# Usage:  scripts/fetch-appimage-tooling.sh <empty-dir>
# Output: <empty-dir>/<file> for each file below, mode 0755; tauri's three under
#         the names tauri-cli looks for in its cache (two of them in a folder of
#         their own there: build-app-appimage-linux.sh moves them). Nothing is
#         written on a refusal.
#
# The linuxdeploy file carries the commit tauri-cli names
# (LINUXDEPLOY_COMMIT_HASH in tauri-bundler's linuxdeploy.rs, read at
# tauri-cli 2.13.1), so a tauri-cli bump may need a new row here.
#
# To bump a file: change its URL here and its line in appimage-tooling.sha256
# in one reviewed change, comparing the sum with the one GitHub shows for the
# release asset. GitHub shows none for the plugin's 2025 release: its sum was
# taken from the file as first downloaded, on 2026-12-21.
#
# Pinned by scripts/test-appimage-tooling.sh.

set -euo pipefail

OUT_DIR="${1:?usage: fetch-appimage-tooling.sh <empty-dir>}"
SUMS="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/appimage-tooling.sha256"

refuse() { echo "fetch-appimage-tooling.sh: $*" >&2; exit 1; }

[[ -d "${OUT_DIR}" && -z "$(ls -A "${OUT_DIR}")" ]] || refuse "${OUT_DIR} is not an empty directory"

work="$(mktemp -d)"
trap 'rm -rf "${work}"' EXIT

# fetch <file name> <path on github.com>
fetch() {
    curl -fsSL --retry 3 -o "${work}/$1" "https://github.com/$2" || refuse "could not download $1"
}
fetch AppRun-x86_64 \
    tauri-apps/binary-releases/releases/download/apprun-old/AppRun-x86_64
fetch linuxdeploy-07333c6-x86_64.AppImage \
    tauri-apps/binary-releases/releases/download/linuxdeploy-07333c6/linuxdeploy-x86_64.AppImage
# Not `continuous`, which tauri takes: its bytes change upstream.
fetch linuxdeploy-plugin-appimage.AppImage \
    linuxdeploy/linuxdeploy-plugin-appimage/releases/download/1-alpha-20250213-1/linuxdeploy-plugin-appimage-x86_64.AppImage
# The type-2 runtime every AppImage we ship starts with. tauri does not look for
# it: build-app-appimage-linux.sh hands it to the plugin and to appimagetool.
fetch runtime-x86_64 \
    AppImage/type2-runtime/releases/download/20251108/runtime-x86_64

# The list must be, byte for byte, what sha256sum prints for the fetched files
# in name order. `sha256sum -c` would check only the rows it reads: a missing
# row, a `#` in front of one or a row given twice hides an unchecked file.
( cd "${work}" && export LC_ALL=C && sha256sum -- * ) | diff "${SUMS}" - >&2 \
    || refuse "the fetched files (>) do not match ${SUMS} (<)"

chmod 0755 "${work}"/*
mv "${work}"/* "${OUT_DIR}/"
echo "fetch-appimage-tooling.sh: the fetched files match ${SUMS}:"
cat "${SUMS}"
