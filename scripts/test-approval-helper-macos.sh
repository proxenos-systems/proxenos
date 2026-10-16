#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# The approval helper's Swift tests (gortyn/7.2b; the operator's D5 option 3,
# 2026-10-14): macos/proxenos-approval/tests/*.swift, compiled with ONLY the
# files they test (Kind.swift, ClassifyToken.swift, ParentWatch.swift,
# Session.swift, FactorFile.swift, Banner.swift) into one executable, then run.
# Nothing touches a token, a dialog or the shim. The macos lane runs it
# beside the helper build; so can you:
#
#   scripts/test-approval-helper-macos.sh [output-dir]
#
# The executable lands in the output dir (default: the main workspace's
# target/, gitignored), named proxenos-approval-tests.

set -euo pipefail

if [[ "$(uname -s)" != "Darwin" ]]; then
    echo "test-approval-helper-macos.sh: skipping (not on macOS)" >&2
    exit 0
fi

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
OUT_DIR="${1:-${CARGO_TARGET_DIR:-${REPO_ROOT}/target}}"
SRC="${REPO_ROOT}/macos/proxenos-approval"
mkdir -p "$OUT_DIR"
# The helper's own language mode and target (build-approval-helper-macos.sh).
swiftc -swift-version 6 -target "$(uname -m)-apple-macos14.0" \
    "${SRC}/Kind.swift" "${SRC}/ClassifyToken.swift" "${SRC}/ParentWatch.swift" \
    "${SRC}/Session.swift" "${SRC}/FactorFile.swift" \
    "${SRC}/Banner.swift" "${SRC}/tests/BannerTests.swift" \
    "${SRC}/tests/main.swift" "${SRC}/tests/ParentWatchTests.swift" \
    "${SRC}/tests/SessionTests.swift" "${SRC}/tests/FactorFileTests.swift" \
    -o "${OUT_DIR}/proxenos-approval-tests"
"${OUT_DIR}/proxenos-approval-tests"
