#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Build a guest image so that the same commit gives the same bytes on another
# machine and another day, and compare it (docs/build/base-image.md, "Rebuilding a
# guest image").
#
#   scripts/rebuild-guest-image.sh macos|linux|windows [--expect SHA256] [--no-cache] [--out DIR]
#
# IMAGE: the guest of the macOS app, the Firecracker guest of the Linux builds, or
# the Windows guest.
# --expect    the sha256 to compare with: of the archive, or for `windows` of the raw
#             disk, because qemu-img writes random ids into the .vhdx it is packed as.
#             Without it, at a release's tag, the hash comes from that release's
#             guest-images.sha256; not for `windows`, which that list never names
# --no-cache  take no layer that an earlier build left in Docker
# --out       an empty or new folder for what is built (default: a new temporary one)
#
# Needs git and Docker, and curl to read a release's list; no Rust, tar or zstd on the
# host. The last line says MATCHES (exit 0), DOES NOT MATCH (exit 1), or that nothing
# was compared (exit 0). A build that failed, or never started, exits 2: that is no
# mismatch.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
stop() { echo "rebuild-guest-image: $*" >&2; exit 2; }
usage() { stop "usage: rebuild-guest-image.sh macos|linux|windows [--expect SHA256] [--no-cache] [--out DIR]"; }
sha256() { if command -v sha256sum >/dev/null 2>&1; then sha256sum "$1"; else shasum -a 256 "$1"; fi | cut -d' ' -f1; }

case "${1:-}" in
    macos) guest=macos-guest file=proxenos-macos-guest.tar.zst ;;
    linux) guest=firecracker-guest file=proxenos-firecracker-guest.tar.zst ;;
    windows) guest=windows-guest file=rootdisk.raw ;;
    *) usage ;;
esac
image=$1 expect="" out=""
shift
while [[ $# -gt 0 ]]; do
    case $1 in
        --expect)
            [[ "${2:-}" =~ ^[0-9a-f]{64}$ ]] || stop "--expect needs a sha256, 64 digits 0-9 and a-f"
            expect=$2; shift 2 ;;
        --no-cache) export GUEST_RELEASE_NO_CACHE=1; shift ;;
        --out) [[ -n "${2:-}" ]] || usage; out=$2; shift 2 ;;
        *) usage ;;
    esac
done

# A changed or added file could change the image: the whole tree is the source.
# Named, because status.showUntrackedFiles=no would hide an added file.
changes="$(git -C "$root" status --porcelain --untracked-files=normal)" || stop "$root is no git checkout"
[[ -z "$changes" ]] || stop "the checkout has changes; commit them, or use a clean clone"
if [[ -n "$out" ]]; then
    mkdir -p "$out" && [[ -z "$(ls -A "$out")" ]] || stop "$out is not empty"
else
    out="$(mktemp -d "${TMPDIR:-/tmp}/proxenos-guest.XXXXXX")" || stop "no temporary folder"
fi
out="$(cd "$out" && pwd -P)"

# Before the build, so that a release without a list stops here and not after it.
listed="" tag=""
if [[ -z "$expect" && "$image" != windows ]]; then tag="$(git -C "$root" describe --tags --exact-match --match 'v*' 2>/dev/null)" || tag=""; fi
if [[ -n "$tag" ]]; then
    url="https://github.com/proxenos-systems/proxenos/releases/download/$tag/guest-images.sha256"
    sums="$(curl -fsSL --retry 3 "$url")" || stop "no $url; give the expected sha256 with --expect"
    listed="$(grep -F -- "  $file" <<<"$sums")" || listed=""
    [[ -n "$listed" ]] || stop "$url does not name $file; give the expected sha256 with --expect"
    echo "Release $tag lists $listed"
fi

commit="$(git -C "$root" rev-parse HEAD)"
start=$(date +%s)
echo "Building the $image guest of commit $commit, with Debian's packages of $(cat "$root/assets/guest-snapshot")"
PROXENOS_GUEST_RELEASE=1 OUT_DIR="$out" WORKSPACE_DIR="$root" bash "$root/assets/$guest/build.sh" \
    || stop "the build failed, so nothing was compared"
[[ -s "$out/$file" ]] || stop "the build left no $file, so nothing was compared"
got="$(sha256 "$out/$file")" || stop "no sha256 of $out/$file, so nothing was compared"
echo "Built in $(($(date +%s) - start)) s: $out/$file"
echo "  sha256   $got"
if [[ "$image" != macos ]]; then
    # build-kernel.sh has stopped the build on any other.
    echo "  kernel   the one that assets/$guest/build-kernel.sh names"
fi
if [[ -n "$listed" ]]; then
    echo "  listed   ${listed%% *}"
    # Not `sha256sum --ignore-missing -c`: a Mac's own exits 0 when it compared nothing.
    if [[ "$got  $file" == "$listed" ]]; then echo "MATCHES"; exit 0; fi
    echo "DOES NOT MATCH"
    exit 1
fi
if [[ -z "$expect" ]]; then
    echo "NOTHING COMPARED: give the expected sha256 with --expect"
    exit 0
fi
echo "  expected $expect"
if [[ "$got" == "$expect" ]]; then echo "MATCHES"; exit 0; fi
echo "DOES NOT MATCH"
exit 1
