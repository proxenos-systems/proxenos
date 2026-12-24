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
#       [--from <dir>] [--out <dir>] [--extra <path>] [--signed <json>] \
#       [--firecracker <dir>] [--sbom <cargo-sbom spdx json>] \
#       [--licences <third-party licence texts>] [--guest <guest archive>]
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
#   --firecracker  The output directory of assets/firecracker-vmm/fetch.sh
#                (Linux; ADR 0023 decision 7, as built 2026-10-01). Stages the
#                pinned `firecracker` VMM beside `proxd` (the daemon looks
#                there after env and config.toml), its upstream LICENSE /
#                NOTICE / THIRD-PARTY under licenses/firecracker/, a
#                `third_party` manifest entry, and sbom.third-party.spdx.json.
#                Without it the manifest still carries `"third_party": []`.
#
#   --sbom       cargo-sbom's raw SPDX 2.3 JSON for this commit, normalized
#                and shipped as sbom.spdx.json instead of running cargo-sbom
#                here (CI's `bundle-sbom` job makes it; see the SBOM block).
#
#   --licences   The third-party licence texts for this bundle's crates,
#                made by `node tools/licences/licences.mjs generate
#                --artifact proxd-<os>` (CI's `licence-texts` job; owed
#                release-readiness t13/59). Shipped as
#                licenses/THIRD-PARTY-LICENSES.txt beside NOTICE. Without
#                it, the script generates the file itself when cargo-about
#                and node are on PATH.
#
#   --guest      Repeatable. An archive of a guest image embedded in proxd, with
#                the licence texts and the package list its build.sh wrote beside
#                it (tools/licences/guest-licences.sh; owed release-readiness
#                t13/72). Shipped as licenses/GUEST-LICENSES.txt and
#                licenses/guest-packages/. Every guest the --os embeds must be
#                named: linux proxenos-base-image and proxenos-firecracker-guest,
#                macos proxenos-macos-guest, windows proxenos-windows-guest.
#                Any other guest is refused.
#
# Environment: PROXENOS_REQUIRE_SPDX_SBOM=1 requires --sbom and refuses to
# fall back to the lockfile SBOM (every CI producer sets it).
# Without the licence texts (from --licences or generated here), or without its
# guests' (--guest), the script refuses (rr-licence-texts-12): a bundle carries
# no marker of where it goes.
# PROXENOS_ALLOW_NO_LICENCES=1 opts out, for a hand-packaged bundle bound for
# one of the house's own seats only; PROXENOS_REQUIRE_LICENCES=1 (every CI
# producer) overrides it.
#
# Output: <out>/proxd-<os>-<arch>-<sha>.tar.zst
#         plus SHA256SUMS + manifest.json INSIDE the tarball, and a sidecar
#         <bundle>.sha256 beside it for the CI attestation subject.

set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

OS="" ARCH="" FROM="" OUT="" SIGNED="null" FC_DIR="" SBOM_IN="" LICENCES_IN=""
BINARIES=() EXTRAS=() GUESTS=()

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
        --firecracker) FC_DIR="${2:?--firecracker needs a value}"; shift 2 ;;
        --sbom)   SBOM_IN="${2:?--sbom needs a value}"; shift 2 ;;
        --licences) LICENCES_IN="${2:?--licences needs a value}"; shift 2 ;;
        --guest) GUESTS+=("${2:?--guest needs a value}"); shift 2 ;;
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
# And a Linux bundle carries the YubiKey approval helper (gortyn/phase-7,
# P7-15): proxd resolves it beside itself and never from PATH (decision 3), so
# a seat installing a bundle without it would hold an enrolled YubiKey that
# never asks, and learn so only at the first ask.
if [[ "$OS" == "linux" ]]; then
    [[ " ${BINARIES[*]} " == *" proxenos-factor "* ]] \
        || die "a linux bundle must carry --binary proxenos-factor (cargo build --release -p proxenos-factor; it links pcsc-lite)"
fi

# And a bundle carries the licence texts of every guest image in its proxd.
case "$OS" in
    linux)   guests_needed=(proxenos-base-image proxenos-firecracker-guest) ;;
    macos)   guests_needed=(proxenos-macos-guest) ;;
    windows) guests_needed=(proxenos-windows-guest) ;;
    *)       guests_needed=() ;;
esac
guests_given=" "
for guest in ${GUESTS[@]+"${GUESTS[@]}"}; do
    guests_given+="$(basename "$guest" .tar.zst) "
done
if [[ ${#GUESTS[@]} -gt 0 || "${PROXENOS_ALLOW_NO_LICENCES:-}" != "1" || "${PROXENOS_REQUIRE_LICENCES:-}" == "1" ]]; then
    for guest in ${guests_needed[@]+"${guests_needed[@]}"}; do
        [[ "$guests_given" == *" ${guest} "* ]] \
            || die "a ${OS} bundle must carry the licence texts of ${guest}: name its archive with --guest (PROXENOS_ALLOW_NO_LICENCES=1 for a bundle bound for the house's own seats only)"
    done
fi
# And of no other: they would name software that this bundle does not hold.
for guest in $guests_given; do
    [[ " ${guests_needed[*]-} " == *" ${guest} "* ]] \
        || die "a ${OS} bundle does not carry ${guest}: leave out its --guest"
done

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

# The bundled VMM (Linux). Its identity comes from fetch.sh's component.env,
# read as plain KEY=VALUE lines (never sourced), and the staged bytes are
# re-checked against the pin it records.
manifest_third_party=""
SBOM_THIRD_PARTY=""
if [[ -n "$FC_DIR" ]]; then
    for f in firecracker LICENSE NOTICE THIRD-PARTY component.env; do
        [[ -f "${FC_DIR}/${f}" ]] \
            || die "--firecracker ${FC_DIR}: missing ${f} (run assets/firecracker-vmm/fetch.sh)"
    done
    fc_field() { sed -n "s/^$1=//p" "${FC_DIR}/component.env" | head -1; }
    FC_VERSION="$(fc_field FC_VERSION)"
    FC_URL="$(fc_field FC_URL)"
    FC_TGZ_SHA256="$(fc_field FC_TGZ_SHA256)"
    FC_BIN_SHA256="$(fc_field FC_BIN_SHA256)"
    [[ -n "$FC_VERSION" && -n "$FC_URL" && -n "$FC_TGZ_SHA256" && -n "$FC_BIN_SHA256" ]] \
        || die "--firecracker ${FC_DIR}: component.env is incomplete"
    got="$("${SHA256[@]}" "${FC_DIR}/firecracker" | awk '{print $1}')"
    [[ "$got" == "$FC_BIN_SHA256" ]] \
        || die "--firecracker: firecracker sha256 ${got} != the pinned ${FC_BIN_SHA256}"
    cp "${FC_DIR}/firecracker" "${PAYLOAD}/firecracker"
    chmod 0755 "${PAYLOAD}/firecracker"
    mkdir -p "${PAYLOAD}/licenses/firecracker"
    for f in LICENSE NOTICE THIRD-PARTY; do
        cp "${FC_DIR}/${f}" "${PAYLOAD}/licenses/firecracker/${f}"
    done
    echo "    vmm     firecracker ${FC_VERSION} ($(du -h "${FC_DIR}/firecracker" | cut -f1))"
    # Nested keys deliberately avoid the top-level scalar names (version, os,
    # arch, ...): selfhost's jq-less manifest_field reads the FIRST matching
    # "key": line in the file.
    manifest_third_party="
    {\"name\": \"firecracker\", \"path\": \"firecracker\", \"release\": \"${FC_VERSION}\",
     \"sha256\": \"${FC_BIN_SHA256}\", \"license\": \"Apache-2.0 AND BSD-3-Clause\",
     \"license_files\": [\"licenses/firecracker/LICENSE\", \"licenses/firecracker/NOTICE\",
                       \"licenses/firecracker/THIRD-PARTY\"],
     \"source_url\": \"${FC_URL}\", \"source_sha256\": \"${FC_TGZ_SHA256}\"}"
    SBOM_THIRD_PARTY="sbom.third-party.spdx.json"
    cat >"${PAYLOAD}/${SBOM_THIRD_PARTY}" <<SPDX
{
  "spdxVersion": "SPDX-2.3",
  "dataLicense": "CC0-1.0",
  "SPDXID": "SPDXRef-DOCUMENT",
  "name": "${BUNDLE_NAME}-third-party",
  "documentNamespace": "https://github.com/proxenos-systems/proxenos/bundles/${GIT_SHA_FULL}/${BUNDLE_NAME}/third-party",
  "creationInfo": {
    "created": "${BUILT_AT}",
    "creators": ["Tool: package-proxd-bundle.sh"]
  },
  "packages": [
    {
      "SPDXID": "SPDXRef-Package-firecracker",
      "name": "firecracker",
      "versionInfo": "${FC_VERSION#v}",
      "packageFileName": "firecracker",
      "downloadLocation": "${FC_URL}",
      "filesAnalyzed": false,
      "checksums": [{"algorithm": "SHA256", "checksumValue": "${FC_BIN_SHA256}"}],
      "licenseConcluded": "NOASSERTION",
      "licenseDeclared": "Apache-2.0 AND BSD-3-Clause",
      "copyrightText": "Copyright 2017-2020 Amazon.com, Inc. or its affiliates. Portions Copyright 2017 The Chromium OS Authors.",
      "externalRefs": [{"referenceCategory": "PACKAGE-MANAGER", "referenceType": "purl",
                        "referenceLocator": "pkg:github/firecracker-microvm/firecracker@${FC_VERSION}"}],
      "comment": "The release binary from the upstream tarball (sha256 ${FC_TGZ_SHA256}); the jailer is not shipped."
    }
  ],
  "relationships": [
    {"spdxElementId": "SPDXRef-DOCUMENT", "relationshipType": "DESCRIBES",
     "relatedSpdxElement": "SPDXRef-Package-firecracker"}
  ]
}
SPDX
    echo "    sbom    ${SBOM_THIRD_PARTY} (firecracker)"
fi

# Third-party licence texts (owed release-readiness t13/59) and NOTICE. NOTICE
# always ships. The generated texts come from --licences, or from
# tools/licences/licences.mjs run here when cargo-about and node are on PATH.
# Their absence is a refusal, unless PROXENOS_ALLOW_NO_LICENCES=1 (and not
# PROXENOS_REQUIRE_LICENCES=1) marks an internal bundle, which then ships with
# a warning (rr-licence-texts-12).
mkdir -p "${PAYLOAD}/licenses"
cp "${REPO_ROOT}/NOTICE" "${PAYLOAD}/NOTICE"
echo "    notice  NOTICE"
LICENCES_OUT="${PAYLOAD}/licenses/THIRD-PARTY-LICENSES.txt"
if [[ -n "$LICENCES_IN" ]]; then
    [[ -s "$LICENCES_IN" ]] || die "--licences ${LICENCES_IN}: missing or empty"
    cp "$LICENCES_IN" "$LICENCES_OUT"
elif command -v node >/dev/null 2>&1 && command -v "${CARGO_ABOUT:-cargo-about}" >/dev/null 2>&1; then
    node "${REPO_ROOT}/tools/licences/licences.mjs" generate --artifact "proxd-${OS}" --out "$LICENCES_OUT" \
        || die "tools/licences/licences.mjs refused proxd-${OS}'s licence texts (see above)"
elif [[ "${PROXENOS_ALLOW_NO_LICENCES:-}" != "1" || "${PROXENOS_REQUIRE_LICENCES:-}" == "1" ]]; then
    die "a bundle ships its third-party licence texts: no --licences and no cargo-about/node to generate them (cargo install --locked cargo-about --version 0.9.3 --features cli; PROXENOS_ALLOW_NO_LICENCES=1 for a bundle bound for the house's own seats only)"
fi
if [[ -s "$LICENCES_OUT" ]]; then
    # The texts cover the executables their "Covers:" line names
    # (tools/licences/licences.mjs ARTIFACTS); a --binary it doesn't name
    # would ship without its crates' texts.
    covers=" $(sed -n 's/^Covers: //p' "$LICENCES_OUT" | head -1) "
    for bin in "${BINARIES[@]}"; do
        [[ "$covers" == *" ${bin%.exe} "* ]] \
            || die "the licence texts do not cover --binary ${bin} (Covers:${covers}); add it to tools/licences/licences.mjs ARTIFACTS proxd-${OS}"
    done
    echo "    licence licenses/THIRD-PARTY-LICENSES.txt"
else
    echo "package-proxd-bundle.sh: WARNING: no third-party licence texts; this bundle must not leave the PBC (t13/59)" >&2
fi
if [[ ${#GUESTS[@]} -gt 0 ]]; then
    "${REPO_ROOT}/tools/licences/stage-guest-licences.sh" "${PAYLOAD}/licenses" "${GUESTS[@]}"
    echo "    licence licenses/GUEST-LICENSES.txt (${#GUESTS[@]} guest image(s))"
else
    echo "package-proxd-bundle.sh: WARNING: no guest images' licence texts; this bundle must not leave the PBC (t13/72)" >&2
fi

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
    # An --extra is staged at its basename; one named NOTICE would silently
    # replace the project's NOTICE staged above.
    [[ "$(basename "$src")" != "NOTICE" ]] || die "extra file ${src} would replace the bundle's NOTICE; rename it"
    cp "$src" "${PAYLOAD}/$(basename "$src")"
    echo "    extra   $(basename "$src")"
done
chmod +x "${PAYLOAD}/selfhost"

# SBOM: the dependency inventory for what is in this bundle. cargo-sbom when
# present, otherwise the lockfile verbatim — which is a complete and honest
# inventory even if it is not SPDX. A missing SBOM is not a reason to ship
# nothing, but a SILENTLY missing one would be: the manifest records which
# form this bundle carries so a consumer never has to guess.
#
# The SPDX document covers the whole workspace, a superset of the binaries
# staged here (it lists the desktop app's graph too). Over-listing is the
# honest direction for an inventory; per-binary documents would be exact and
# are not worth the merge code yet.
#
# cargo-sbom 0.10.0's raw output differs on every run of one tree: a random
# UUID in documentNamespace, the wall clock in `created`, and `packages` /
# `relationships` in hash order. jq pins all of them (the namespace takes the
# third-party document's shape, `created` the manifest's built_at), so the
# same-host byte-identical claim below still holds. No jq means no
# normalization, so the lockfile fallback applies. `tr -d '\r'`: the Windows
# producer's jq.exe writes CRLF, and every platform's bundle should carry the
# same LF document.
#
# CI producers set PROXENOS_REQUIRE_SPDX_SBOM=1 and pass --sbom: the raw
# document comes from a `bundle-sbom` job that holds no id-token, because
# `cargo install cargo-sbom` builds and runs crates.io code, and a producer
# that attests its bundle must run none. Under the flag the script refuses to
# run cargo-sbom itself, and the fallback is a failure, not a quieter bundle.
# cargo-sbom reads `cargo metadata` without a platform filter, so one
# document, generated once per commit, serves every platform's bundle.
SBOM_KIND=""
SBOM_RAW=""
if [[ -n "$SBOM_IN" ]]; then
    [[ -s "$SBOM_IN" ]] || die "--sbom ${SBOM_IN}: missing or empty"
    SBOM_RAW="$SBOM_IN"
elif [[ "${PROXENOS_REQUIRE_SPDX_SBOM:-}" == "1" ]]; then
    SBOM_WHY="no --sbom given (a CI producer never runs cargo-sbom itself)"
elif command -v cargo-sbom >/dev/null 2>&1; then
    SBOM_WHY="cargo sbom failed"
    # A subshell cd, not --project-directory: Git-Bash would hand a native
    # cargo an MSYS path.
    if (cd "$REPO_ROOT" && cargo sbom --output-format spdx_json_2_3) \
        >"${STAGE}/sbom.raw.json" 2>"${STAGE}/sbom.err"; then
        SBOM_RAW="${STAGE}/sbom.raw.json"
    fi
else
    SBOM_WHY="cargo-sbom not on PATH"
fi
if [[ -n "$SBOM_RAW" ]]; then
    SBOM_WHY="jq not on PATH"
    if command -v jq >/dev/null 2>&1; then
        SBOM_WHY="jq could not normalize the SPDX document"
        jq --sort-keys \
            --arg name "$BUNDLE_NAME" \
            --arg ns "https://github.com/proxenos-systems/proxenos/bundles/${GIT_SHA_FULL}/${BUNDLE_NAME}" \
            --arg created "$BUILT_AT" '
            .name = $name
            | .documentNamespace = $ns
            | .creationInfo.created = $created
            | .packages |= sort_by(.SPDXID)
            | .files |= sort_by(.SPDXID)
            | .relationships |= sort_by(.spdxElementId, .relationshipType, .relatedSpdxElement)
            ' "$SBOM_RAW" | tr -d '\r' >"${STAGE}/sbom.spdx.json" \
            && mv "${STAGE}/sbom.spdx.json" "${PAYLOAD}/sbom.spdx.json" \
            && SBOM_KIND="spdx-2.3"
    fi
fi
if [[ -z "$SBOM_KIND" ]]; then
    if [[ "${PROXENOS_REQUIRE_SPDX_SBOM:-}" == "1" ]]; then
        [[ -s "${STAGE}/sbom.err" ]] && cat "${STAGE}/sbom.err" >&2
        die "PROXENOS_REQUIRE_SPDX_SBOM=1 and no SPDX SBOM: ${SBOM_WHY}"
    fi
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
  "sbom_third_party": "${SBOM_THIRD_PARTY}",
  "binaries": [${manifest_binaries}
  ],
  "third_party": [${manifest_third_party}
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
# and jq are installed (CI producers require SPDX, a local run may not have
# it), and the SPDX bytes depend on the cargo-sbom and jq versions; and
# tar/zstd output is not normalized across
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

# From standard input: given a path that holds a backslash (a Windows runner's
# temp folder), GNU sha256sum prints one before the hash too (owed t13/182).
"${SHA256[@]}" <"$BUNDLE" | awk '{print $1}' >"${BUNDLE}.sha256"

echo "==> ${BUNDLE}"
echo "    sha256  $(cat "${BUNDLE}.sha256")"
echo "    size    $(du -h "$BUNDLE" | cut -f1)"
