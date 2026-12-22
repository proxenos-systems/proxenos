#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Put the guest images' licence texts and package lists into a bundle that
# embeds those images (owed release-readiness t13/72).
#
#   stage-guest-licences.sh DEST ARCHIVE...
#
# ARCHIVE is a guest archive, <name>.tar.zst, with the two files that
# guest-licences.sh wrote beside it. Writes DEST/GUEST-LICENSES.txt, the texts of
# every ARCHIVE in the order given, and DEST/guest-packages/<name>-packages.jsonl.
# A missing or empty file is a refusal.
set -euo pipefail

dest=$1
shift
die() { echo "stage-guest-licences.sh: $*" >&2; exit 1; }
[[ $# -gt 0 ]] || die "no guest archive named"

for archive in "$@"; do
    [[ "$archive" == *.tar.zst ]] || die "${archive}: not a .tar.zst"
    for f in "$archive" "${archive%.tar.zst}-LICENSES.txt" "${archive%.tar.zst}-packages.jsonl"; do
        [[ -s "$f" ]] || die "${f}: missing or empty (the guest's build.sh writes it)"
    done
done

mkdir -p "$dest/guest-packages"
for archive in "$@"; do
    prefix="${archive%.tar.zst}"
    printf 'Guest image: %s\n\n' "$(basename "$prefix")"
    cat "${prefix}-LICENSES.txt"
    cp "${prefix}-packages.jsonl" "$dest/guest-packages/"
done >"$dest/GUEST-LICENSES.txt"
chmod 0644 "$dest/GUEST-LICENSES.txt" "$dest"/guest-packages/*
