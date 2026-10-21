#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Make podman try the GHCR mirror before Docker Hub, on a GitHub-hosted runner.
#
# Every image a CI build starts FROM is pinned by digest, and
# .github/workflows/mirror-images.yml copies each of those digests to
# ghcr.io/proxenos-systems/mirror/<repository> (scripts/mirror-images.sh). With
# this drop-in, podman resolves docker.io/<repository>@sha256:<digest> against
# the mirror first and falls back to Docker Hub on a miss or any error, so a
# mirror that lags a digest bump costs one failed lookup, not a build. A digest
# names the content itself: the mirror cannot serve different bytes under it.
#
# Why: Docker Hub limits anonymous pulls per IP, hosted runners share their
# IPs, and the registry has outages of its own. On 2026-10-09
# guest-image-firecracker failed four times in 15 minutes pulling its node
# base image (two "toomanyrequests", two 504s from the token endpoint), and
# each failure held up ci-gate.
#
# podman only. Docker's registry-mirrors setting cannot name a path on another
# registry, so guest-image-macos, whose build prefers Docker, is not covered;
# it runs on a ci.yml dispatch on main only, never on a PR.
#
# A system-wide drop-in, so rootless builds (scripts/ci-app-exec.sh) and root
# ones read it alike. Needs sudo, which hosted runners have and the
# self-hosted guests do not give the runner: call it only on github-hosted.
set -euo pipefail

conf=/etc/containers/registries.conf.d/50-proxenos-ghcr-mirror.conf
sudo install -d -m 0755 /etc/containers/registries.conf.d
sudo tee "$conf" >/dev/null <<'TOML'
[[registry]]
prefix = "docker.io"
location = "docker.io"

[[registry.mirror]]
location = "ghcr.io/proxenos-systems/mirror"
TOML
echo "podman: docker.io pulls try ghcr.io/proxenos-systems/mirror first (${conf})"

# podman's own reading of it, so the job log shows the drop-in was parsed, not
# just written. A normal pull log cannot show it: "Trying to pull" names the
# image, and the mirror attempts inside a pull are logged only at debug level
# (mirror-images.yml proves the serving end that way). A warning, not a
# failure: the builds still work through Docker Hub without it.
parsed=$(podman info --format json | jq -c '.registries["docker.io"] // empty')
echo "podman's docker.io registry: ${parsed:-<none>}"
case "$parsed" in
    *'"ghcr.io/proxenos-systems/mirror"'*) ;;
    *) echo "::warning::podman did not load the GHCR mirror for docker.io; this job pulls from Docker Hub" ;;
esac
