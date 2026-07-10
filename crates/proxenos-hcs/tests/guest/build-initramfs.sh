#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Build the throwaway smoke guest: a static /init (the connect-from-guest probe)
# and a single-file initramfs. Run on a Linux box with gcc (a devbox, or WSL).
# Outputs land in ./out next to this script. See README.md for staging on Mjolnir.
set -eu

HERE=$(cd "$(dirname "$0")" && pwd)
OUT="$HERE/out"
mkdir -p "$OUT"

echo "[build] compiling static init"
gcc -static -O2 -Wall -o "$OUT/init" "$HERE/init.c"
strip "$OUT/init" 2>/dev/null || true

echo "[build] assembling single-file initramfs (no cpio/root needed)"
python3 "$HERE/mkcpio.py" "$OUT/init" "$OUT/initramfs.cpio"
gzip -9 -f -k "$OUT/initramfs.cpio"

echo "[build] artifacts:"
ls -l "$OUT/init" "$OUT/initramfs.cpio.gz"
echo "[build] sha256:"
sha256sum "$OUT/init" "$OUT/initramfs.cpio.gz"
