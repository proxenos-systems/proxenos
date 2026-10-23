#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Build piv-spike on odin-dev (run ON odin, from a `git archive` of the pinned
# commit). odin ships libpcsclite.so.1 but no unversioned libpcsclite.so link
# and no libpcsclite.pc (no pcsc-lite-devel on the image), so pcsc-sys's
# pkg-config probe fails; its PCSC_LIB_DIR / PCSC_LIB_NAME override links the
# runtime library verbatim instead — the spike needs NO box change. (7.2a's CI
# image and build docs still need pcsc-lite-devel / libpcsclite-dev.)
#
#   spikes/piv-approval/linux/build.sh
set -eu
cd "$(dirname "$0")/.."
PCSC_LIB_DIR=/usr/lib64 PCSC_LIB_NAME='dylib:+verbatim=libpcsclite.so.1' \
    cargo build --release --locked
ls -l target/release/piv-spike
ldd target/release/piv-spike | grep -i pcsc
