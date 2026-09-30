#!/usr/bin/env bash
#
# Package a standalone `proxd` distribution bundle (docs/future/0028).
#
# Produces one self-contained tarball a seat can install from with no Rust
# toolchain and no repo checkout — the input to `tools/selfhost/selfhost
# update --from`. That is the whole point: a `selfhost update` used to run
# `cargo build --release` ON the target host, which on frigg meant an 11 GiB
# build competing with two 12 GiB CI guests on a 30 GiB box. The kernel
# resolved that competition on 2026-08-18 by OOM-killing a guest.
#
# PLATFORM-PARAMETERIZED ON PURPOSE. Only the Linux lane calls it today, but
# the bundle name, the manifest schema, and the binary list are exactly what a
# second platform would force you to change — and by then two seats are already
# parsing the old shape. macOS and Windows lanes pass different --os/--arch/
# --binary values and nothing here changes.
#
# The bundle carries `selfhost` itself, which is what lets a seat drop its
# checkout entirely: the script that installs the next bundle arrives in this
# one.
#
# Usage:
#   scripts/package-proxd-bundle.sh --os linux --arch x86_64 \
#       --binary proxd --binary proxenos-test-client \
#       [--from <dir>] [--out <dir>] [--extra <path>] [--signed <json>]
#
#   --os/--arch  REQUIRED. Bundle identity; `selfhost` refuses a bundle whose
#                manifest does not match the running host. That check happens
#                after extraction into a throwaway directory, because the
#                manifest lives inside the archive — what it guarantees is that
#                nothing is stamped or installed, not that nothing is unpacked.
#   --binary     Repeatable. Resolved under --from. At least one required.
#   --from       Directory holding the built binaries (default:
#                ${CARGO_TARGET_DIR:-<repo>/target}/release).
#   --out        Output directory (default: <repo>/dist).
#   --extra      Repeatable. Additional file to carry, staged at its basename.
#   --signed     Manifest `signed` value as raw JSON (default: `null`).
#                Dev bundles are ALWAYS unsigned — no CI test runner holds a
#                signing identity (the hardening spec's "no release authority
#                on test runners"). Only a release lane passes this.
#
# Output: <out>/proxd-<os>-<arch>-<sha>.tar.zst
#         plus SHA256SUMS + manifest.json INSIDE the tarball, and a sidecar
#         <bundle>.sha256 beside it for the CI attestation subject.

set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

OS="" ARCH="" FROM="" OUT="" SIGNED="null"
BINARIES=() EXTRAS=()

die() { echo "package-proxd-bundle.sh: $*" >&2; exit 1; }

# GNU coreutils ships sha256sum; macOS ships shasum. Both are present on the
# Linux runners, only one on a Mac — resolve once so the macOS lane needs no
# second code path. An ARRAY, not a function: the checksum pass invokes this
# through xargs, which execs a real binary and cannot see shell functions.
# Both emit the same `<hash>  <path>` format, so one SHA256SUMS verifies with
# either tool on the consuming side.
if command -v sha256sum >/dev/null 2>&1; then
    SHA256=(sha256sum)
elif command -v shasum >/dev/null 2>&1; then
    SHA256=(shasum -a 256)
else
    die "neither sha256sum nor shasum found"
fi

while [[ $# -gt 0 ]]; do
    case "$1" in
        --os)     OS="${2:?--os needs a value}"; shift 2 ;;
        --arch)   ARCH="${2:?--arch needs a value}"; shift 2 ;;
        --from)   FROM="${2:?--from needs a value}"; shift 2 ;;
        --out)    OUT="${2:?--out needs a value}"; shift 2 ;;
        --signed) SIGNED="${2:?--signed needs a value}"; shift 2 ;;
        --binary) BINARIES+=("${2:?--binary needs a value}"); shift 2 ;;
        --extra)  EXTRAS+=("${2:?--extra needs a value}"); shift 2 ;;
        *) die "unknown argument: $1" ;;
    esac
done

[[ -n "$OS"   ]] || die "--os is required"
[[ -n "$ARCH" ]] || die "--arch is required"
[[ ${#BINARIES[@]} -gt 0 ]] || die "at least one --binary is required"
# A macOS bundle carries the runtime-approval helper beside proxd
# (gortyn/phase-6, P6-6): a seat installing one without it would have a factor
# it cannot ask, and learn so only at the first ask.
if [[ "$OS" == "macos" ]]; then
    [[ " ${BINARIES[*]} " == *" proxenos-approval "* ]] \
        || die "a macos bundle must carry --binary proxenos-approval (scripts/build-approval-helper-macos.sh builds it)"
fi

FROM="${FROM:-${CARGO_TARGET_DIR:-${REPO_ROOT}/target}/release}"
OUT="${OUT:-${REPO_ROOT}/dist}"
[[ -d "$FROM" ]] || die "--from is not a directory: $FROM"

# The bundle's identity is the COMMIT, never the worktree state. A dirty tree
# is refused rather than stamped `-dirty`: a published artifact that cannot be
# reproduced from a commit is worse than no artifact, and `selfhost` names the
# installed binary from this value.
command -v git >/dev/null 2>&1 || die "git not found"
GIT_SHA="$(git -C "$REPO_ROOT" rev-parse --short HEAD 2>/dev/null)" \
    || die "not a git repo: $REPO_ROOT"
if [[ -n "$(git -C "$REPO_ROOT" status --porcelain 2>/dev/null)" ]]; then
    die "refusing to package a dirty tree (sha ${GIT_SHA}); commit or stash first"
fi

# `version.workspace = true` everywhere, so the root [workspace.package] entry
# is the single source. Read the first `version = "..."` after the header
# rather than shelling out to cargo-metadata: this script must run on a host
# with no cargo at all (the release lane packages a binary someone else built).
VERSION="$(awk '/^\[workspace\.package\]/{f=1;next} f && /^version *=/{
    gsub(/^version *= *"|"$/, ""); print; exit }' "${REPO_ROOT}/Cargo.toml")"
[[ -n "$VERSION" ]] || die "could not read version from ${REPO_ROOT}/Cargo.toml"

# RFC 3339 with the Z suffix — the same byte shape the audit log commits to.
#
# `built_at` is the ONLY nondeterministic byte in a bundle (it also changes
# SHA256SUMS, which hashes the manifest). Honour SOURCE_DATE_EPOCH so a
# reproducibility check can pin it and compare two builds of one commit
# byte-for-byte; BSD date spells epoch input `-r`, GNU date `-d @`.
if [[ -n "${SOURCE_DATE_EPOCH:-}" ]]; then
    BUILT_AT="$(date -u -r "$SOURCE_DATE_EPOCH" +%Y-%m-%dT%H:%M:%SZ 2>/dev/null \
        || date -u -d "@${SOURCE_DATE_EPOCH}" +%Y-%m-%dT%H:%M:%SZ 2>/dev/null)" \
        || die "SOURCE_DATE_EPOCH is not a unix timestamp: ${SOURCE_DATE_EPOCH}"
else
    BUILT_AT="$(date -u +%Y-%m-%dT%H:%M:%SZ)"
fi
TRIPLE="$(command -v rustc >/dev/null 2>&1 && rustc -vV | sed -n 's/host: //p' || true)"
TRIPLE="${TRIPLE:-unknown}"

# The FULL commit, alongside the short one. The build-provenance attestation
# records the full 40-character source digest, so a consumer can only compare
# the two if the bundle carries the same form.
GIT_SHA_FULL="$(git -C "$REPO_ROOT" rev-parse HEAD)"

BUNDLE_NAME="proxd-${OS}-${ARCH}-${GIT_SHA}"
STAGE="$(mktemp -d)"
trap 'rm -rf "$STAGE"' EXIT
PAYLOAD="${STAGE}/${BUNDLE_NAME}"
mkdir -p "$PAYLOAD"

echo "==> staging ${BUNDLE_NAME} (from ${FROM})"

manifest_binaries=""
for bin in "${BINARIES[@]}"; do
    src="${FROM}/${bin}"
    [[ -f "$src" ]] || die "binary not found: $src"
    cp "$src" "${PAYLOAD}/${bin}"
    chmod +x "${PAYLOAD}/${bin}"
    echo "    binary  ${bin} ($(du -h "$src" | cut -f1))"
    manifest_binaries+="${manifest_binaries:+,}
      {\"name\": \"${bin}\", \"path\": \"${bin}\"}"
done

# `selfhost` travels WITH the bundle so an artifact-only seat needs no checkout
# to install the next one. codesign-proxd-macos.sh rides along for the same
# reason on the macOS lane — the seat, never CI, holds the signing identity.
extra_sources=("${REPO_ROOT}/tools/selfhost/selfhost")
if [[ "$OS" == "macos" ]]; then
    # Both halves of signing, or neither: the script alone resolves its
    # entitlements repo-relative and would fail on a checkout-free seat.
    # The helper check rides along too: the codesign script runs it after
    # signing the approval helper, and selfhost runs it on install.
    extra_sources+=("${REPO_ROOT}/scripts/codesign-proxd-macos.sh"
                    "${REPO_ROOT}/scripts/check-approval-helper-macos.sh"
                    "${REPO_ROOT}/crates/proxenos-daemon/proxd.entitlements")
fi
extra_sources+=("${EXTRAS[@]+"${EXTRAS[@]}"}")

for src in "${extra_sources[@]}"; do
    [[ -f "$src" ]] || die "extra file not found: $src"
    cp "$src" "${PAYLOAD}/$(basename "$src")"
    echo "    extra   $(basename "$src")"
done
chmod +x "${PAYLOAD}/selfhost"

# SBOM: the dependency inventory for what is in this bundle. cargo-sbom when
# present, otherwise the lockfile verbatim — which is a complete and honest
# inventory even if it is not SPDX. A missing SBOM is not a reason to ship
# nothing, but a SILENTLY missing one would be: the manifest records which
# form this bundle carries so a consumer never has to guess.
if command -v cargo-sbom >/dev/null 2>&1; then
    cargo sbom --output-format spdx_json_2_3 >"${PAYLOAD}/sbom.spdx.json" 2>/dev/null \
        && SBOM_KIND="spdx-2.3" || SBOM_KIND=""
else
    SBOM_KIND=""
fi
if [[ -z "$SBOM_KIND" ]]; then
    cp "${REPO_ROOT}/Cargo.lock" "${PAYLOAD}/sbom.Cargo.lock"
    SBOM_KIND="cargo-lock"
fi
echo "    sbom    ${SBOM_KIND}"

cat >"${PAYLOAD}/manifest.json" <<EOF
{
  "schema": 1,
  "os": "${OS}",
  "arch": "${ARCH}",
  "triple": "${TRIPLE}",
  "git_sha": "${GIT_SHA}",
  "git_sha_full": "${GIT_SHA_FULL}",
  "version": "${VERSION}",
  "built_at": "${BUILT_AT}",
  "sbom": "${SBOM_KIND}",
  "binaries": [${manifest_binaries}
  ],
  "signed": ${SIGNED}
}
EOF

# Checksums cover every file EXCEPT the checksum file itself, and are computed
# last so nothing staged afterwards escapes them. Built in a temp file outside
# the payload and moved in: a redirect straight to SHA256SUMS would create the
# target before `find` walks the tree.
( cd "$PAYLOAD" && find . -type f -print0 \
    | sort -z \
    | xargs -0 "${SHA256[@]}" >"${STAGE}/SHA256SUMS" )
mv "${STAGE}/SHA256SUMS" "${PAYLOAD}/SHA256SUMS"

mkdir -p "$OUT"
BUNDLE="${OUT}/${BUNDLE_NAME}.tar.zst"

# Deterministic archive: fixed order, fixed mtimes, fixed ownership.
#
# SCOPE OF THE CLAIM, precisely: on ONE host, with identical input binaries and
# a pinned SOURCE_DATE_EPOCH, two runs of one commit produce byte-identical
# bundles. That is what makes a same-machine rebuild comparison meaningful, and
# it is as far as the guarantee goes. It is NOT cross-host reproducibility, and
# three things would have to change first: the manifest records the host rust
# triple; the SBOM is SPDX or a lockfile copy depending on whether cargo-sbom
# happens to be installed; and tar/zstd output is not normalized across
# implementations or versions. Runner identity was removed from the manifest
# because it broke even the same-host case, not because the rest is solved.
#
# GNU tar and bsdtar disagree on every one of the flags below, and this script
# runs on both: the Linux lane has GNU tar, a Mac has bsdtar.
#
# mtimes are normalized with `touch` rather than tar's --mtime because bsdtar
# has no such option; TZ=UTC makes the timestamp argument absolute on both
# touch implementations.
find "$PAYLOAD" -exec env TZ=UTC touch -t 197001010000 {} +

# Explicit sorted member list, so ordering does not depend on tar having
# --sort (GNU-only) or on readdir order. Paths are relative to $STAGE.
#
# NON-DIRECTORIES ONLY. Listing the payload directory as well would archive
# every file twice: tar recurses into a named directory AND still honours the
# individually listed members. tar recreates the parent on extract, so the
# directory entry is not needed. (--no-recursion would also fix it, but GNU
# tar and bsdtar spell it differently and this script runs on both.)
( cd "$STAGE" && find "$BUNDLE_NAME" ! -type d -print | LC_ALL=C sort >"${STAGE}.filelist" )

if tar --version 2>/dev/null | grep -qi 'gnu tar'; then
    tar_id=(--owner=0 --group=0)
else
    tar_id=(--uid 0 --gid 0 --uname "" --gname "")
fi
tar --numeric-owner "${tar_id[@]}" \
    -C "$STAGE" -cf - -T "${STAGE}.filelist" \
    | zstd -19 -T0 -q -o "$BUNDLE" -f
rm -f "${STAGE}.filelist"

"${SHA256[@]}" "$BUNDLE" | awk '{print $1}' >"${BUNDLE}.sha256"

echo "==> ${BUNDLE}"
echo "    sha256  $(cat "${BUNDLE}.sha256")"
echo "    size    $(du -h "$BUNDLE" | cut -f1)"
