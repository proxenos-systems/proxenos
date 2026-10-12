#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# check-bundle-sbom.sh <bundle.tar.zst> — refuse a proxd bundle whose SBOM is
# not SPDX 2.3.
#
# Every CI producer runs this on the bundle it just built. Installing
# cargo-sbom proves nothing by itself: package-proxd-bundle.sh falls back to
# the lockfile whenever cargo-sbom or jq is missing or fails, and records that
# in the manifest. The producers also set PROXENOS_REQUIRE_SPDX_SBOM=1, which
# turns that fallback into a packaging failure; this check reads the ARCHIVE,
# so it also catches a bundle that left the script some other way. It checks
# both what the manifest claims and what the shipped document says it is.
#
# Needs zstd, tar (GNU or bsd) and jq, which every producer runner has. On
# the Windows producer jq is the runner's native jq.exe under Git-Bash, which
# writes CRLF; `$()` strips only the LF, so each value drops a trailing CR.
#
#   scripts/check-bundle-sbom.sh --test   self-test against fixture bundles

set -euo pipefail

die() { echo "check-bundle-sbom.sh: $*" >&2; exit 1; }

check() {
    local bundle="$1" name kind version
    [[ -s "$bundle" ]] || die "no bundle at $bundle"
    name="$(basename "$bundle" .tar.zst)"
    kind="$(zstd -dc "$bundle" | tar -xOf - "${name}/manifest.json" | jq -r '.sbom')" \
        || die "${name}: no readable manifest.json"
    kind="${kind%$'\r'}"
    [[ "$kind" == "spdx-2.3" ]] \
        || die "${name}: manifest sbom is \"${kind}\", not \"spdx-2.3\""
    version="$(zstd -dc "$bundle" | tar -xOf - "${name}/sbom.spdx.json" | jq -r '.spdxVersion')" \
        || die "${name}: manifest says spdx-2.3 but sbom.spdx.json is missing or not JSON"
    version="${version%$'\r'}"
    [[ "$version" == "SPDX-2.3" ]] \
        || die "${name}: sbom.spdx.json spdxVersion is \"${version}\", not \"SPDX-2.3\""
    echo "${name}: sbom spdx-2.3 (spdxVersion ${version})"
}

self_test() {
    local dir failures=0
    dir="$(mktemp -d)"
    # One fixture bundle per case: a name, the manifest's sbom value, and the
    # SBOM file to ship ("" ships none).
    fixture() {
        local name="$1" kind="$2" doc="$3"
        mkdir -p "${dir}/${name}/${name}"
        printf '{"schema": 1, "sbom": "%s"}\n' "$kind" >"${dir}/${name}/${name}/manifest.json"
        [[ -n "$doc" ]] && printf '%s\n' "$doc" >"${dir}/${name}/${name}/sbom.spdx.json"
        ( cd "${dir}/${name}" && tar -cf - "$name" ) | zstd -q -o "${dir}/${name}.tar.zst"
    }
    expect() {
        local want="$1" name="$2" got
        if (check "${dir}/${name}.tar.zst") >/dev/null 2>&1; then got=pass; else got=refuse; fi
        if [[ "$got" == "$want" ]]; then
            echo "PASS  ${name}: ${got}"
        else
            echo "FAIL  ${name}: want ${want}, got ${got}"
            failures=$((failures + 1))
        fi
    }
    fixture spdx spdx-2.3 '{"spdxVersion": "SPDX-2.3"}'
    fixture lockfile-fallback cargo-lock ''
    fixture empty-kind '' ''
    fixture claim-without-document spdx-2.3 ''
    fixture document-not-json spdx-2.3 'Cargo.lock contents'
    fixture wrong-spdx-version spdx-2.3 '{"spdxVersion": "SPDX-2.2"}'
    expect pass spdx
    expect refuse lockfile-fallback
    expect refuse empty-kind
    expect refuse claim-without-document
    expect refuse document-not-json
    expect refuse wrong-spdx-version
    # A jq that ends its lines in CRLF, as jq.exe does under Git-Bash.
    mkdir -p "${dir}/crlf-bin"
    printf '#!/usr/bin/env bash\n%s "$@" | awk '"'"'{ printf "%%s\\r\\n", $0 }'"'"'\n' \
        "$(command -v jq)" >"${dir}/crlf-bin/jq"
    chmod +x "${dir}/crlf-bin/jq"
    if (PATH="${dir}/crlf-bin:$PATH" check "${dir}/spdx.tar.zst") >/dev/null 2>&1; then
        echo "PASS  spdx-under-crlf-jq: pass"
    else
        echo "FAIL  spdx-under-crlf-jq: want pass, got refuse"; failures=$((failures + 1))
    fi
    if (check "${dir}/absent.tar.zst") >/dev/null 2>&1; then
        echo "FAIL  absent: want refuse, got pass"; failures=$((failures + 1))
    else
        echo "PASS  absent: refuse"
    fi
    [[ "$failures" -eq 0 ]] || die "${failures} self-test case(s) failed"
}

case "${1:-}" in
    --test) self_test ;;
    "") die "usage: check-bundle-sbom.sh <bundle.tar.zst> | --test" ;;
    *) check "$1" ;;
esac
