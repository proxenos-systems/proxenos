#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Fetch the pinned Firecracker release binary (+ jailer) for the ADR-0023
# spike, verifying the upstream-published SHA-256 before extraction.
#
# Inputs (env, optional):
#   FC_VERSION -- release tag                      (default: v1.16.1)
#   BIN_DIR    -- where the binaries land          (default: $SCRIPT_DIR/bin)

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
FC_VERSION="${FC_VERSION:-v1.16.1}"
BIN_DIR="${BIN_DIR:-$SCRIPT_DIR/bin}"
ARCH="x86_64"
mkdir -p "$BIN_DIR"

log() { echo "get-firecracker: $*" >&2; }

TGZ="firecracker-${FC_VERSION}-${ARCH}.tgz"
BASE="https://github.com/firecracker-microvm/firecracker/releases/download/${FC_VERSION}"

cd "$BIN_DIR"
log "fetching ${TGZ} + published sha256"
curl -fsSL -O "${BASE}/${TGZ}"
curl -fsSL -O "${BASE}/${TGZ}.sha256.txt"
sha256sum -c "${TGZ}.sha256.txt"
tar -xzf "$TGZ"

FC_BIN=$(find . -type f -name "firecracker-${FC_VERSION}-${ARCH}" | head -1)
JL_BIN=$(find . -type f -name "jailer-${FC_VERSION}-${ARCH}" | head -1)
[ -n "$FC_BIN" ] || { log "firecracker binary not found in archive"; exit 1; }
cp "$FC_BIN" firecracker && chmod +x firecracker
[ -n "$JL_BIN" ] && cp "$JL_BIN" jailer && chmod +x jailer

log "ok -> $BIN_DIR/firecracker ($(./firecracker --version | head -1))"
sha256sum firecracker
