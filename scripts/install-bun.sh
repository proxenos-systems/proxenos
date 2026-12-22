#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Install the bun .bun-version pins, and refuse the download unless it matches
# the sha256 committed in .bun-version.sha256 (owed release-readiness t9/36).
# Nothing is unzipped, and no bun runs, before that check.
#
# Usage:  scripts/install-bun.sh <empty-dir>
# Output: <empty-dir>/bun, and bunx beside it. Put the directory first on PATH.
#         Nothing is written on a refusal.
#
# To bump bun: change .bun-version and both lines of .bun-version.sha256 in one
# reviewed change. The sums are the ones in the release's SHASUMS256.txt;
# compare them with the digests GitHub shows for the release's assets.
#
# Pinned by scripts/test-install-bun.sh.

set -euo pipefail

OUT_DIR="${1:?usage: install-bun.sh <empty-dir>}"
REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
SUMS="${REPO_ROOT}/.bun-version.sha256"

refuse() { echo "install-bun.sh: $*" >&2; exit 1; }

[[ -d "${OUT_DIR}" && -z "$(ls -A "${OUT_DIR}")" ]] || refuse "${OUT_DIR} is not an empty directory"

platform="$(uname -s)-$(uname -m)"
case "${platform}" in
    Darwin-arm64) name=bun-darwin-aarch64 ;;
    Linux-x86_64) name=bun-linux-x64 ;;
    *) refuse "no bun is pinned for ${platform}" ;;
esac
version="$(cat "${REPO_ROOT}/.bun-version")"

work="$(mktemp -d)"
trap 'rm -rf "${work}"' EXIT

curl -fsSL --retry 3 -o "${work}/${name}.zip" \
    "https://github.com/oven-sh/bun/releases/download/bun-v${version}/${name}.zip" \
    || refuse "could not download ${name}.zip for bun ${version}"

# What shasum prints for the file must be a whole line of the list. shasum, not
# sha256sum: both macOS and the Linux runners have it.
got="$(cd "${work}" && shasum -a 256 "${name}.zip")"
grep -Fxq -- "${got}" "${SUMS}" || refuse "${got} (bun ${version}) is not a line of ${SUMS}"

unzip -q "${work}/${name}.zip" -d "${work}"
chmod 0755 "${work}/${name}/bun"
ln -s bun "${work}/${name}/bunx"
mv "${work}/${name}/bun" "${work}/${name}/bunx" "${OUT_DIR}/"
echo "install-bun.sh: bun ${version} matches ${SUMS}: ${got}"
