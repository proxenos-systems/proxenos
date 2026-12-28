#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Fetch the exact sources of the third-party software in a build, pack them into
# one archive and check it (owed release-readiness t13/72).
#
#   source-archive.sh ARCHIVE OUT_DIR [--manifest FILE | --image FILE | --build FILE]...
#
# ARCHIVE is source-linux-guests, source-macos-guest, source-windows-guest,
# source-runtimes or source-appimage: components.json names it for the parts that no package
# manager carries. --manifest is a package list that guest-licences.sh or
# appimage-licences.py wrote, or the crates that licences.mjs generate --crates
# lists. --image is a guest archive whose own package database must agree with
# the manifest of the same name. --build is a file of ours that goes in as it is.
# Writes OUT_DIR/ARCHIVE.tar, only when the check passes.
#
# The fetching runs in a throwaway container of the pinned Debian image, where
# its tools come from (devscripts, ubuntu-dev-tools, python3-debian), with
# debian-keyring and Debian's signed source index, one of which has to prove each
# Debian source. The container gets one fresh folder and nothing else of this
# machine: no environment, no checkout, no engine socket.
set -euo pipefail

# As in assets/*/Containerfile.
IMAGE="debian:trixie-slim@sha256:faa19aad47c2bab02ff384beff2e98af8a452d6a089015a639b502e123d48979"

die() { echo "source-archive.sh: $*" >&2; exit 1; }
[[ $# -ge 2 ]] || die "usage: source-archive.sh ARCHIVE OUT_DIR [--manifest FILE | --image FILE | --build FILE]..."
archive=$1 out=$2
shift 2
[[ -d "$out" ]] || die "$out is not a directory"
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
engine="$(command -v docker || command -v podman)" || die "neither docker nor podman in PATH"

work="$(mktemp -d "${TMPDIR:-/tmp}/source-archive.XXXXXX")"
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/in/manifests" "$work/out"
cp "$here/source-archive.py" "$here/components.json" "$work/in/"
while [[ $# -gt 0 ]]; do
    # source-runtimes takes no packages, only crates, and a build may link none
    # under the MPL-2.0. An empty package list is always a mistake.
    [[ $# -ge 2 && -e "$2" ]] && [[ -s "$2" || "$1 $archive" == "--manifest source-runtimes" ]] \
        || die "${2:-$1}: missing or empty"
    case "$1" in
        --manifest) to=manifests ;;
        --image) to=images ;;
        --build) to=build ;;
        *) die "unknown option $1" ;;
    esac
    mkdir -p "$work/in/$to"
    [[ ! -e "$work/in/$to/$(basename "$2")" ]] || die "$(basename "$2") given twice"
    cp "$2" "$work/in/$to/"
    shift 2
done

cat >"$work/in/run.sh" <<'EOF'
set -euo pipefail
# Whatever happens, the host can delete the folder.
trap 'chmod -R a+rwX /work' EXIT
export DEBIAN_FRONTEND=noninteractive HOME=/root
# apt checks the index's signature. An index that cannot be fetched is an error.
sed -i 's/^Types: deb$/& deb-src/' /etc/apt/sources.list.d/debian.sources
apt-get update -qq -o APT::Update::Error-Mode=any
apt-get install -y -qq --no-install-recommends ca-certificates curl debian-keyring devscripts \
    e2fsprogs git python3-debian qemu-utils ubuntu-dev-tools zstd >/dev/null
python3 -I /work/in/source-archive.py pack "$1" /work/in /tmp
# For the log, with every checkout still there. The check needs more room yet: it
# unpacks the archive and each image.
df -h /tmp
python3 -I /work/in/source-archive.py check "$1" /work/in "/tmp/$1.tar"
mv "/tmp/$1.tar" /work/out/
EOF
"$engine" run --rm -v "$work:/work:z" "$IMAGE" bash /work/in/run.sh "$archive"
mv "$work/out/$archive.tar" "$out/"
echo "source-archive.sh: $out/$archive.tar"
