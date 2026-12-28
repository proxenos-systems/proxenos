#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Record what a guest image carries: its Debian packages, and the licence texts
# of its Debian packages and of the parts in components.json (owed
# release-readiness t13/72). The npm packages that come with Node.js keep their
# own files inside the image. The three guest build.sh scripts call this on the
# very image they export, after building it.
#
#   guest-licences.sh ENGINE CONTAINERFILE ROOTFS_TAG OUT_PREFIX COMPONENT...
#
# ENGINE is podman or docker. CONTAINERFILE names the `node` donor stage, whose
# LICENSE file the guests do not copy. COMPONENT is an entry of components.json:
# what the image holds that no Debian package carries. PLATFORM (env, optional)
# is passed on as --platform; KERNEL_VERSION (env) goes with `linux`.
#
# Writes, beside the image and never into it:
#   OUT_PREFIX-packages.jsonl   one JSON object per installed Debian package
#   OUT_PREFIX-LICENSES.txt     the texts
#
# guest-licences.mjs does the work, inside a container of the image, so dpkg
# reads its own database and the image's own node and bun give their versions.
# It fails when a package has no copyright file, or when components.json names
# another Node.js or Bun than the image holds, or another kernel than the build
# was asked for.
set -euo pipefail

ENGINE=$1 CONTAINERFILE=$2 ROOTFS_TAG=$3 OUT_PREFIX=$4
shift 4
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
platform=()
[[ -z "${PLATFORM:-}" ]] || platform=(--platform "$PLATFORM")

donor_tag="$ROOTFS_TAG-node-donor"
stage="$(mktemp -d "${TMPDIR:-/tmp}/guest-licences.XXXXXX")"
donor_id='' id=''
cleanup() {
    [[ -z "$donor_id" ]] || "$ENGINE" rm -f "$donor_id" >/dev/null 2>&1 || true
    [[ -z "$id" ]] || "$ENGINE" rm -f "$id" >/dev/null 2>&1 || true
    "$ENGINE" rmi -f "$donor_tag" >/dev/null 2>&1 || true
    rm -rf "$stage"
}
trap cleanup EXIT

mkdir "$stage/in" "$stage/out"
cp "$here/guest-licences.mjs" "$here/components.json" "$stage/in/"
cp -R "$here/texts" "$stage/in/texts"

"$ENGINE" build ${platform[@]+"${platform[@]}"} --target node --tag "$donor_tag" \
    --file "$CONTAINERFILE" "$(dirname "$CONTAINERFILE")" >&2
donor_id="$("$ENGINE" create ${platform[@]+"${platform[@]}"} "$donor_tag" true)"
"$ENGINE" cp "$donor_id:/usr/local/LICENSE" "$stage/in/texts/node-LICENSE" >&2

# Copied in and out, not bind-mounted: no root-owned file on the host, no
# SELinux relabel.
id="$("$ENGINE" create ${platform[@]+"${platform[@]}"} -e "KERNEL_VERSION=${KERNEL_VERSION:-}" \
    "$ROOTFS_TAG" node /guest-licences/in/guest-licences.mjs "$@")"
"$ENGINE" cp "$stage" "$id:/guest-licences" >&2
"$ENGINE" start -a "$id" >&2
"$ENGINE" cp "$id:/guest-licences/out/packages.jsonl" "$OUT_PREFIX-packages.jsonl" >&2
"$ENGINE" cp "$id:/guest-licences/out/LICENSES.txt" "$OUT_PREFIX-LICENSES.txt" >&2
