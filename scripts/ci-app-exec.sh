#!/usr/bin/env bash
# Transparent execution shim for the linux-app-check and linux-app-build CI jobs.
#
# On a GitHub-hosted runner (or a dev machine) this execs the given command
# unchanged — the job's gate commands stay byte-identical in ci.yml and the
# per-step timing decomposition stays comparable across runner environments.
#
# On the self-hosted runner (frigg, FCOS — modern glibc) it runs the command
# inside an ubuntu-22.04 container instead, because the AppImage must be built
# against the Tauri-2 glibc floor (v1.0/phase-10 decision 5): the floor is a
# property of the ARTIFACT, not the host. The image is built on demand from
# scripts/ci-app-image/ via the host's rootless podman; freshness is a content
# hash carried in an image LABEL on a stable tag — a rebuild retags `:current`,
# the superseded image goes dangling, and the runner's existing TTL
# `podman system prune` (no -a) collects it. Hash-suffixed TAGS would never
# become dangling and would accumulate ~2 GB per edit.
#
# scripts/gate.sh's app tier runs its cargo steps through this shim too, so
# the second trigger, PROXENOS_CI_APP_CONTAINER=1, is for a gate host that
# cannot build the desktop tier natively: odin is an atomic Fedora image with
# the GTK/webkit RUNTIME but no -devel half (docs/future/0124). The box opts
# in from its toolchain env (tools/fleet/README.md) and gets this lane's own
# image, so a green app step there predicts a green linux-app-check.
#
# Design + measurements: docs/build/self-hosted-ci-runner.md ("Phase 2").

set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

# RUNNER_ENVIRONMENT is a documented Actions default env var
# ('github-hosted' | 'self-hosted'); unset (local dev) behaves as hosted.
# KEEP IN LOCKSTEP with the label predicate in scripts/gate.sh's app tier
# (scripts/app-gate-table.sh pins both).
if [[ "${RUNNER_ENVIRONMENT:-github-hosted}" != "self-hosted" \
      && "${PROXENOS_CI_APP_CONTAINER:-0}" != "1" ]]; then
    exec "$@"
fi

IMAGE=localhost/proxenos-ci-app:current
CTX="${REPO_ROOT}/scripts/ci-app-image"
HASH_LABEL=systems.proxenos.ci-app-hash

# The hash covers every context file, .bun-version and its sums, so a Containerfile edit
# or a bun bump rebuilds automatically; nothing else ever pulls at job time
# (--pull=never below — the base is digest-pinned in the Containerfile).
want="$( (find "${CTX}" -type f -print0 | LC_ALL=C sort -z | xargs -0 cat; \
          cat "${REPO_ROOT}/.bun-version" "${REPO_ROOT}/.bun-version.sha256") | sha256sum | cut -c1-12)"
have="$(podman image inspect \
          --format "{{index .Config.Labels \"${HASH_LABEL}\"}}" \
          "${IMAGE}" 2>/dev/null || true)"
if [[ "${have}" != "${want}" ]]; then
    echo "ci-app-exec.sh: (re)building ${IMAGE} (hash ${have:-<none>} -> ${want})" >&2
    podman build \
        --label "${HASH_LABEL}=${want}" \
        --build-arg "BUN_VERSION=$(cat "${REPO_ROOT}/.bun-version")" \
        --build-arg "BUN_SHA256SUMS=$(cat "${REPO_ROOT}/.bun-version.sha256")" \
        -t "${IMAGE}" "${CTX}"
fi

WS="${GITHUB_WORKSPACE:-${REPO_ROOT}}"
CACHE="${HOME}/ci-app-cache"
# Per-runner-instance target dir, never shared: tauri's bundle phase writes
# release/bundle/appimage/ OUTSIDE any cargo lock, so two concurrent app-builds
# sharing one target could interleave into a corrupt-but-green artifact. Also
# never the in-tree target/ — that belongs to the host-side `linux` job (brew
# link paths, host glibc).
TARGET="${CACHE}/target-${RUNNER_NAME:-local}"
mkdir -p "${TARGET}" "${CACHE}/root"

# Step-level `env:` in ci.yml does NOT reach the container by itself; forward
# an explicit allowlist. (RUSTDOCFLAGS silently vanishing would un-deny doc
# warnings — the quiet-gate-weakening class.) podman passes no host env by
# default, which is load-bearing the other way too: the runner's
# ~/.proxenos-ci-env brew paths must never leak into the 22.04 container —
# never add --env-host.
envargs=(
    -e CI=true
    -e "CARGO_TARGET_DIR=${TARGET}"
    -e PROXENOS_PREBUILT_BASE_IMAGE=/opt/proxenos/empty-base-image.tar.zst
)
for v in RUSTDOCFLAGS APPIMAGE_EXTRACT_AND_RUN APPIMAGE_OUT VITE_PROXENOS_CRITIC PROXENOS_APPIMAGE_UNOPTIMIZED PROXENOS_ALLOW_NO_LICENCES PROXENOS_THIRD_PARTY_LICENCES PROXENOS_REQUIRE_LICENCES PROXENOS_PREBUILT_APP_DIST; do
    if [[ -n "${!v:-}" ]]; then
        envargs+=(-e "${v}=${!v}")
    fi
done

# - Workspace + target mounted at their IDENTICAL host paths: one APPIMAGE_OUT
#   expression is valid in both environments and diagnostics stay
#   host-meaningful.
# - One persistent /root mount covers ~/.cargo, ~/.rustup and ~/.bun. The
#   AppImage tooling is not among them: each build fetches it afresh and checks
#   it (scripts/fetch-appimage-tooling.sh).
# - Container root == host ghrunner under the rootless userns mapping, so all
#   cache writes land runner-owned (and git's dubious-ownership check is moot:
#   file-owner uid == euid inside; --userns=keep-id would reintroduce it).
# - label=disable: FCOS SELinux is enforcing and :Z would recursively relabel
#   a ~20 GB target dir on every run; a trusted single-tenant CI container
#   doesn't need the compartment.
# - --cgroup-parent: rootless podman payloads land in user-manager scopes
#   OUTSIDE the gh-runner unit's CPUQuota/MemoryHigh; the iac-provisioned
#   ci-app.slice bounds a release compile against the box's inference tenant.
#   If the slice unit is absent, systemd creates it on demand with default
#   (unbounded) properties — degraded, never failing.
exec podman run --rm \
    --security-opt label=disable \
    --cgroup-parent=ci-app.slice \
    --pull=never \
    --ulimit nofile=65536:65536 \
    -v "${WS}:${WS}" \
    -v "${TARGET}:${TARGET}" \
    -v "${CACHE}/root:/root" \
    -w "${WS}" \
    "${envargs[@]}" \
    "${IMAGE}" "$@"
