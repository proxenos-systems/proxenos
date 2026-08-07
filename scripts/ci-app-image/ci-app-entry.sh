#!/usr/bin/env bash
# Container entrypoint for the linux-app-build CI image: make sure rustup
# exists in the persistent /root mount, then exec the CI command. The real
# install happens once, during the documented off-CI pre-warm run
# (docs/build/self-hosted-ci-runner.md); afterwards this is a no-op check.
# rust-toolchain.toml (channel + components) drives the toolchain itself on
# the first cargo invocation.
set -euo pipefail

if ! command -v rustup >/dev/null 2>&1; then
    echo "ci-app-entry.sh: rustup not present in /root — installing" >&2
    curl --proto '=https' --tlsv1.2 -fsSL https://sh.rustup.rs \
        | sh -s -- -y --no-modify-path --profile minimal
fi

exec "$@"
