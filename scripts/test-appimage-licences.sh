#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Hermetic table for tools/licences/appimage-licences.py (owed release-readiness
# t13/72), which otherwise first runs at a release tag. It runs a copy of the
# script beside the committed components.json, texts and tooling sums, on a
# made-up AppDir, with a fake `apt` module in place of python3-apt that reads a
# made-up host. So the first row also proves that the committed entries agree
# with scripts/appimage-tooling.sha256.
#
# Run by ci.yml's agent-hooks job; panoptest's appimage-licences-table suite
# (expect pass) and its discriminate-appimage-licences twin (expect fail) read
# the counts written below with the `declared` parser.
set -uo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
tmp="$(mktemp -d "${TMPDIR:-/tmp}/appimage-licences-test.XXXXXX")" || exit 3
trap 'rm -rf "$tmp"' EXIT
instrument() { echo "INSTRUMENT: $*" >&2; exit 3; }

repo="$tmp/repo"
mkdir -p "$repo/scripts" "$repo/tools/licences" "$tmp/fake"
cp -R "$here/../tools/licences/appimage-licences.py" "$here/../tools/licences/components.json" \
    "$here/../tools/licences/texts" "$repo/tools/licences/" || instrument "nothing to test"
cp "$here/appimage-tooling.sha256" "$repo/scripts/" || instrument "no tooling sums"

# The fake: every folder under $FAKE_HOST is a package, its files the package's.
# "libb1:i386" is one of another architecture, named as python3-apt names it.
cat >"$tmp/fake/apt.py" <<'EOF'
import os
from types import SimpleNamespace as N

def Cache():
    for name in sorted(os.listdir(os.environ["FAKE_HOST"])):
        root = os.path.join(os.environ["FAKE_HOST"], name)
        paths = [os.path.join(d, n) for d, dirs, files in os.walk(root) for n in dirs + files]
        short, _, foreign = name.partition(":")
        version = N(version="1-1", architecture=foreign or "amd64", source_name=name + "-src", source_version="1-1",
                    record={"Built-Using": "gcc (= 1)"} if name == "liba1" else {})
        yield N(name=name, shortname=short, is_installed=True, installed_files=paths, installed=version)
EOF

# put <file> <text>
put() { mkdir -p "$(dirname "$1")" && printf '%s\n' "$2" >"$1" || instrument "could not write $1"; }
fresh() {
    rm -rf "$tmp/host" "$tmp/app" "$tmp/out"
    mkdir "$tmp/out" || instrument "no out dir"
    h="$tmp/host" a="$tmp/app"
    put "$h/base-files/usr/share/common-licenses/GPL-2" "the common GPL-2"
    put "$h/liba1/usr/lib/x/liba.so.1.0" "a"
    ln -s liba.so.1.0 "$h/liba1/usr/lib/x/liba.so.1"
    put "$h/liba1/usr/share/doc/liba1/copyright" "liba's copyright"
    # A -dev package's link names the same file and does not own it.
    mkdir -p "$h/liba-dev/usr/lib/x"
    ln -s ../../../../liba1/usr/lib/x/liba.so.1.0 "$h/liba-dev/usr/lib/x/liba.so"
    put "$h/libb1/usr/lib/x/libb.so.1" "b"
    put "$h/libb1/usr/share/doc/libb1/copyright" "libb's copyright"
    put "$a/AppRun" run
    put "$a/usr/bin/proxd" proxd
    put "$a/usr/lib/liba.so.1" "a, rewritten"
    put "$a/usr/lib/liba.so" "a, rewritten"
    put "$a/usr/lib/libb.so.1" "b, rewritten"
    put "$a/usr/share/doc/libb1/copyright" "libb's copyright"
}

run=0 failed=0
# row <name> <want exit> <want text in the output, the record or the texts>
row() {
    local name="$1" want_rc="$2" want="$3" rc=0
    run=$((run + 1))
    FAKE_HOST="$tmp/host" PYTHONPATH="$tmp/fake" PYTHONDONTWRITEBYTECODE=1 \
        python3 "$repo/tools/licences/appimage-licences.py" "$tmp/app" "$tmp/out" >"$tmp/log" 2>&1 || rc=$?
    cat "$tmp/log" "$tmp/out"/* >"$tmp/all" 2>/dev/null
    if [ "$rc" -eq "$want_rc" ] && grep -Fq -- "$want" "$tmp/all"; then
        printf 'PASS  %s\n' "$name"
    else
        printf 'FAIL  %s (exit %s, want %s: %s)\n' "$name" "$rc" "$want_rc" "$want"
        sed 's/^/    | /' "$tmp/log"
        failed=$((failed + 1))
    fi
}

fresh; row whole 0 'appimage-licences: ok (2 packages, 4 files'
# The copyright file that linuxdeploy left out is in the AppDir now.
cp "$a/usr/share/doc/liba1/copyright" "$tmp/out/" 2>/dev/null; rm "$h/liba1/usr/share/doc/liba1/copyright"
row copyright-added 0 "liba's copyright"
fresh; row record 0 '"built_using": "gcc (= 1)", "static_built_using": "", "files": ["usr/lib/liba.so", "usr/lib/liba.so.1"]'
fresh; row common-licences 0 'the common GPL-2'
fresh; row runtime-text 0 'squashfuse 0.5.2'
fresh; put "$a/usr/lib/libmystery.so.1" x
row unknown-library 1 'usr/lib/libmystery.so.1: comes from no installed package'
fresh; put "$a/usr/bin/helper" x
row unknown-program 1 'usr/bin/helper: comes from no installed package'
fresh; put "$h/libother/usr/lib/y/libb.so.1" x
row two-owners 1 'usr/lib/libb.so.1: comes from libb1, libother'
fresh; put "$h/libb1:i386/usr/lib/i386/libb.so.1" x
row foreign-copy-beside-ours 0 '"package": "libb1", "version": "1-1", "architecture": "amd64"'
# We bundle native files only, so a foreign package never accounts for one.
fresh; put "$h/libc9:i386/usr/lib/i386/libc9.so.1" x; put "$a/usr/lib/libc9.so.1" x
row only-a-foreign-holder 1 'usr/lib/libc9.so.1: comes from no installed package'
fresh; rm "$h/liba1/usr/share/doc/liba1/copyright"
row no-copyright 1 'liba1: no copyright file'
fresh; : >"$h/liba1/usr/share/doc/liba1/copyright"
row empty-copyright 1 'liba1: no copyright file'
fresh; rm -r "$h/base-files"
row no-common-licences 1 'no common licences from base-files'
fresh; sed 's/^2fca8b44/00000000/' "$here/appimage-tooling.sha256" >"$repo/scripts/appimage-tooling.sha256"
row runtime-bumped 1 'type2-runtime: components.json is for a file that appimage-tooling.sha256 does not name'

if [ -n "${PANOPTEST_COUNTS_FILE:-}" ]; then
    printf '{"run": %d, "failed": %d}\n' "$run" "$failed" >"$PANOPTEST_COUNTS_FILE" || instrument "counts not written"
fi
echo "test-appimage-licences: $run rows, $failed failed"
[ "$failed" -eq 0 ]
