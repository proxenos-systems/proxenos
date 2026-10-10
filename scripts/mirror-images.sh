#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Copy every digest-pinned Docker Hub image the CI builds pull to
# ghcr.io/proxenos-systems/mirror/<repository>, keeping its digest, so that
# scripts/ci-registry-mirror.sh can resolve those pulls there first.
#
#   scripts/mirror-images.sh          # copy what the mirror lacks (needs skopeo
#                                     # logged in to ghcr.io with packages: write)
#   scripts/mirror-images.sh --list   # print source -> mirror, copy nothing
#
# The list is read from the build inputs, never kept by hand, so a digest
# bump reaches the mirror when it merges (the workflow runs on those paths).
# Only references pinned by digest are mirrored: a tag can move, and podman
# would then pull whatever the mirror happened to copy. A digest already in the
# mirror is skipped, which makes a re-run cheap and keeps the scheduled run from
# pulling Docker Hub at all on a quiet week.
#
# --all --preserve-digests: a pinned digest is usually a multi-platform index,
# and only copying every platform it lists, unmodified, keeps that digest.
set -euo pipefail

mirror=ghcr.io/proxenos-systems/mirror
list_only=0
[ "${1:-}" = "--list" ] && list_only=1

cd "$(dirname "$0")/.."
# FROM lines, and the kernel builds' BUILD_IMAGE pin (build-kernel.sh runs the
# kernel compile inside a container of its own).
refs=$( { grep -h -E '^FROM ' assets/*/Containerfile scripts/ci-app-image/Containerfile
          grep -h -E '^BUILD_IMAGE=' assets/*/build-kernel.sh; } \
    | grep -o -E '[^[:space:]"=]+@sha256:[0-9a-f]{64}' | sort -u)
[ -n "$refs" ] || { echo "no digest-pinned image references found" >&2; exit 1; }

# docker.io repository path for a pinned reference, or nothing for one on
# another registry. Bare names are Docker Official images (library/).
hub_repository() {
    local name=${1%@*}
    name=${name%:*}            # the tag, if any; a pin is the digest alone
    case "$name" in
        docker.io/*) name=${name#docker.io/} ;;
        *.*/*) return 0 ;;
    esac
    case "$name" in */*) ;; *) name="library/${name}" ;; esac
    printf '%s\n' "$name"
}

failed=0
while IFS= read -r ref; do
    digest=${ref##*@}
    name=$(hub_repository "$ref")
    [ -n "$name" ] || { echo "skip (not Docker Hub): ${ref}"; continue; }
    src="docker://docker.io/${name}@${digest}"
    dst="${mirror}/${name}"

    if [ "$list_only" = 1 ]; then
        echo "${src} -> docker://${dst}@${digest}"
        continue
    fi
    if skopeo inspect --raw "docker://${dst}@${digest}" >/dev/null 2>&1; then
        echo "present: ${dst}@${digest}"
        continue
    fi
    # The tag only gives the push a name; every consumer pulls by digest.
    if skopeo copy --all --preserve-digests --retry-times 3 \
        "$src" "docker://${dst}:sha256-${digest#sha256:}" \
        && skopeo inspect --raw "docker://${dst}@${digest}" >/dev/null; then
        echo "mirrored: ${dst}@${digest}"
    else
        echo "::error::could not mirror ${src}" >&2
        failed=1
        continue
    fi
done <<<"$refs"
[ "$list_only" = 1 ] && exit 0

# The consuming jobs pull WITHOUT logging in, and podman falls back to Docker
# Hub on any mirror error, so a mirror they cannot read fails silently: every
# build still passes, all of it from Docker Hub. GitHub creates a new package
# private. Check each digest the way a consuming job will, anonymously, and fail
# loudly until it is public.
while IFS= read -r ref; do
    digest=${ref##*@}
    name=$(hub_repository "$ref")
    [ -n "$name" ] || continue
    dst="${mirror}/${name}"
    if skopeo inspect --raw --no-creds "docker://${dst}@${digest}" >/dev/null 2>&1; then
        echo "public: ${dst}@${digest}"
    else
        echo "::error::${dst} is not pullable anonymously, so CI falls back to Docker Hub for it. Make the package public: https://github.com/orgs/proxenos-systems/packages/container/$(printf '%s' "mirror/${name}" | sed 's|/|%2F|g')/settings (if its visibility switch is disabled, the org first has to allow public packages: https://github.com/organizations/proxenos-systems/settings/packages)" >&2
        failed=1
    fi
done <<<"$refs"
exit "$failed"
