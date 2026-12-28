#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Hermetic table for tools/licences/source-archive.py and source-archive.sh (owed
# release-readiness t13/72), which otherwise first run when a release or a
# dispatched bundle is built. It packs and checks a made-up archive with fakes in
# place of the network: `debsnap`, `pull-lp-source`, `curl` and `dpkg-query` first
# on PATH, and a `debian` module that reads a .dsc written as JSON. Then it damages
# the archive, a manifest or a source and expects the refusal by name. The last rows
# run source-archive.sh, with a `docker` that packs here instead of in a container.
#
# It does not run git, the container, the run.sh that source-archive.sh writes for
# it (its check and its mv) or a real server: only a real packing does.
#
# Run by ci.yml's agent-hooks job; panoptest's source-archive-table suite (expect
# pass) and its discriminate-source-archive twin (expect fail) read the counts
# written below with the `declared` parser.
set -uo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
tmp="$(mktemp -d "${TMPDIR:-/tmp}/source-archive-test.XXXXXX")" || exit 3
trap 'rm -rf "$tmp"' EXIT
instrument() { echo "INSTRUMENT: $*" >&2; exit 3; }
mkdir -p "$tmp/bin" "$tmp/lib/debian" "$tmp/t" || instrument "no temp dirs"
cp "$here/../tools/licences/source-archive.py" "$here/../tools/licences/source-archive.sh" "$tmp/" \
    || instrument "nothing to test"

touch "$tmp/lib/debian/__init__.py"
cat >"$tmp/lib/debian/deb822.py" <<'EOF'
import json

def Dsc(f):
    return json.load(f)

class Sources:
    @staticmethod
    def iter_paragraphs(lines, use_apt_pkg):
        return map(json.loads, lines)

class PkgRelation:
    @staticmethod
    def parse_relations(raw):
        out = []
        for part in raw.split(", "):
            name, _, rest = part.partition(" (")
            op, _, version = rest.rstrip(")").partition(" ")
            out.append([{"name": name, "version": (op, version) if rest else None}])
        return out
EOF
# A source package: one file and the .dsc that lists it. $1 folder, $2 name, $3 version
cat >"$tmp/bin/make-source" <<'EOF'
#!/usr/bin/env python3
import hashlib, json, os, sys
folder, name, version = sys.argv[1:]
os.makedirs(folder, exist_ok=True)
data = f"source of {name} {version}\n".encode()
open(f"{folder}/{name}.tar", "wb").write(data)
sums = [{"name": f"{name}.tar", "sha256": hashlib.sha256(data).hexdigest()}]
json.dump({"Source": name, "Version": version, "Checksums-Sha256": sums}, open(f"{folder}/{name}.dsc", "w"))
EOF
# GONE names a source the archive of old versions does not have.
cat >"$tmp/bin/debsnap" <<'EOF'
#!/usr/bin/env bash
# --force --destdir FOLDER NAME VERSION
[ "$4" != "${GONE:-}" ] || { echo "debsnap: No matching versions found for $4"; exit 2; }
make-source "$3" "$4" "$5"
EOF
cat >"$tmp/bin/pull-lp-source" <<'EOF'
#!/usr/bin/env bash
# --download-only NAME VERSION, into the current folder
make-source . "$2" "$3"
EOF
# UNKNOWN_KEY names a source whose uploader's key the keyring does not have.
cat >"$tmp/bin/dscverify" <<'EOF'
#!/usr/bin/env bash
[ "$(basename "$1" .dsc)" != "${UNKNOWN_KEY:-}" ] || { echo "gpg: Can't check signature: No public key"; exit 1; }
EOF
# INDEXED names the one source that Debian's signed index lists: at 1.3 and with
# the sum of the file debsnap gives, or with INDEXED_VERSION or INDEXED_SUM.
cat >"$tmp/bin/apt-cache" <<'EOF'
#!/usr/bin/env bash
# showsrc --only-source NAME
[ "$3" = "${INDEXED:-}" ] || { echo "E: Unable to locate package $3" >&2; exit 100; }
make-source "$TMPDIR/indexed" "$3" 1.3
sum="${INDEXED_SUM:-$(shasum -a 256 "$TMPDIR/indexed/$3.dsc" | cut -d' ' -f1)}"
printf '{"Package":"%s","Version":"%s","Checksums-Sha256":[{"name":"%s.dsc","sha256":"%s"}]}\n' "$3" "${INDEXED_VERSION:-1.3}" "$3" "$sum"
EOF
# SERVED: a file's text for a plain download. ALTERED: Launchpad gives another sum.
cat >"$tmp/bin/curl" <<'EOF'
#!/usr/bin/env python3
import hashlib, json, os, sys
args, url = sys.argv[1:], sys.argv[-1]
if "sourceFileUrls" in url:
    name = os.environ["LP_NAME"]
    files = [f"{name}.tar", f"{name}.dsc"]
    sums = {f: hashlib.sha256(open(f"{os.environ['LP_DIR']}/{f}", "rb").read()).hexdigest() for f in files}
    if "ALTERED" in os.environ:
        sums[files[0]] = "0" * 64
    print(json.dumps([{"url": f"https://launchpad.test/{f}", "sha256": s} for f, s in sums.items()]))
elif "api.launchpad.net" in url:
    print(json.dumps({"entries": [] if "UNKNOWN" in os.environ else [{"self_link": "https://launchpad.test/1"}]}))
elif "index.crates.io" in url:
    print(json.dumps({"vers": "0.9.0", "cksum": "f" * 64}))
    print(json.dumps({"vers": "1.0.0", "cksum": hashlib.sha256(b"crate\n").hexdigest()}))
else:
    open(args[args.index("-o") + 1], "w").write("crate\n" if "crates.io" in url else "upstream\n")
EOF
cat >"$tmp/bin/dpkg-query" <<'EOF'
#!/usr/bin/env bash
cat "${1#--admindir=}/status"
EOF
cat >"$tmp/bin/docker" <<'EOF'
#!/usr/bin/env bash
# run --rm -v FOLDER:/work:z IMAGE bash /work/in/run.sh ARCHIVE
work="${4%%:*}"
echo "container: $8"
python3 "$work/in/source-archive.py" pack "$8" "$work/in" "$work/out"
EOF
chmod 0755 "$tmp/bin"/* || instrument "no fakes"
export PATH="$tmp/bin:$PATH" PYTHONPATH="$tmp/lib" PYTHONDONTWRITEBYTECODE=1 SOURCE_ARCHIVE_NO_WAIT=1

UP="$(printf 'upstream\n' | shasum -a 256 | cut -d' ' -f1)"
in="$tmp/in" out="$tmp/out"
# package <package> <source> <version> [built_using] [static_built_using]
package() {
    printf '{"package":"%s","version":"%s","source":"%s","source_version":"%s","built_using":"%s","static_built_using":"%s"}\n' \
        "$1" "$3" "$2" "$3" "${4:-}" "${5:-}"
}
fresh() {
    rm -rf "$in" "$out" "$tmp/image"
    mkdir -p "$in/manifests" "$in/build" "$in/images" "$out" "$tmp/image/var/lib/dpkg" || instrument "no input"
    printf '{"linux":{"version":"6.6","archive":["source-linux-guests","source-windows-guest"],"sources":[{"file":"linux-6.6.tar","url":"https://k.test/linux-6.6.tar","sha256":"%s"}]}}\n' "$UP" >"$in/components.json"
    { package libc6 glibc 1:2.41-1; package sqv sqv 1.3 'rustc (= 1.85)' 'rust-nettle (= 7.3)'; } >"$in/manifests/guest-packages.jsonl"
    echo '{"crate":"mplcrate","version":"1.0.0"}' >"$in/manifests/proxd-crates.jsonl"
    echo 'our script' >"$in/build/build-kernel.sh"
    printf '["libc6","1:2.41-1","installed"]\n["sqv","1.3","installed"]\n["old","1","config-files"]\n' >"$tmp/image/var/lib/dpkg/status"
    pack_image
}
pack_image() { tar -C "$tmp/image" -cf "$tmp/i.tar" var && zstd -q -f "$tmp/i.tar" -o "$in/images/guest.tar.zst" || instrument "no image"; }
archive() { python3 "$tmp/source-archive.py" "$1" "${A:-source-linux-guests}" "$in" "$2"; }
packed() { fresh; archive pack "$out" >"$tmp/log" 2>&1 || instrument "could not pack: $(tail -3 "$tmp/log")"; }
# Change the packed archive: unpack, run the command inside, pack again.
damage() {
    local name="${A:-source-linux-guests}"
    rm -rf "$tmp/d"; mkdir "$tmp/d"
    tar -C "$tmp/d" -xf "$out/$name.tar" && (cd "$tmp/d/$name" && eval "$1") \
        && tar -C "$tmp/d" -cf "$out/$name.tar" "$name" || instrument "could not damage"
}
resum() { find . -type f ! -name SHA256SUMS | sed 's|^\./||' | LC_ALL=C sort | xargs shasum -a 256 >SHA256SUMS; }

run=0 failed=0
# row <name> <want exit> <want text> <command...>
row() {
    local name="$1" want_rc="$2" want="$3" rc=0
    shift 3
    run=$((run + 1))
    "$@" >"$tmp/log" 2>&1 || rc=$?
    if [ "$rc" -eq "$want_rc" ] && grep -Fq -- "$want" "$tmp/log"; then
        printf 'PASS  %s\n' "$name"
    else
        printf 'FAIL  %s (exit %s, want %s: %s)\n' "$name" "$rc" "$want_rc" "$want"
        tail -5 "$tmp/log" | sed 's/^/    | /'
        failed=$((failed + 1))
    fi
}
TAR="$out/source-linux-guests.tar"

packed; row whole 0 'ok source-linux-guests (4 packages, 1 crates, 1 images compared)' archive check "$TAR"
row built-using-is-in 0 'packages/rustc_1.85/rustc.dsc' tar -tf "$TAR"
row static-built-using-is-in 0 'packages/rust-nettle_7.3/rust-nettle.dsc' tar -tf "$TAR"
row epoch-in-the-name 0 'packages/glibc_1%3a2.41-1/' tar -tf "$TAR"
row our-script-is-in 0 'build/build-kernel.sh' tar -tf "$TAR"
cp "$TAR" "$tmp/first.tar"; packed; row same-bytes-again 0 same bash -c 'cmp "$0" "$1" && echo same' "$tmp/first.tar" "$TAR"

# Everyone can read what we publish, whatever the umask it was packed under.
fresh; chmod 0700 "$in/build/build-kernel.sh"
(umask 077; archive pack "$out") >"$tmp/log" 2>&1 || instrument "could not pack"
row plain-modes 0 'modes: -rw-r--r-- -rwxr-xr-x drwxr-xr-x.' \
    bash -c 'echo "modes:" $(tar -tvf "$0" | cut -c1-10 | LC_ALL=C sort -u | xargs).' "$TAR"

packed; damage 'rm packages/rustc_1.85/rustc.tar; resum'
row a-source-file-missing 1 'rustc 1.85: rustc.tar is missing or is another file' archive check "$TAR"
packed; damage 'rm -r packages/sqv_1.3; resum'
row a-package-missing 1 'sqv 1.3: 0 .dsc files' archive check "$TAR"
packed; damage 'echo x >>packages/sqv_1.3/sqv.tar; resum'
row a-source-file-altered 1 'sqv 1.3: sqv.tar is missing or is another file' archive check "$TAR"
packed; damage 'echo x >>build/build-kernel.sh'
row a-sum-off 1 'SHA256SUMS is not the list' archive check "$TAR"
packed; damage 'echo x >extra'
row a-file-without-a-sum 1 'SHA256SUMS is not the list' archive check "$TAR"
packed; damage 'rm upstream/linux-6.6/linux-6.6.tar; resum'
row an-upstream-source-missing 1 'linux 6.6: linux-6.6.tar is missing' archive check "$TAR"
packed; damage 'rm crates/*; resum'
row a-crate-missing 1 'mplcrate 1.0.0: no crate file' archive check "$TAR"
packed; damage 'sed -i.bak /sqv/d manifests/guest-packages.jsonl; rm manifests/*.bak; resum'
row another-manifest 1 'guest-packages.jsonl in the archive is another manifest' archive check "$TAR"
# Grown past the limit; the file takes no room on the disk.
packed; perl -e 'truncate($ARGV[0], 2000000001) or die' "$TAR" || instrument "could not grow the archive"
row too-large-for-a-release 1 'source-linux-guests: 2000000001 bytes, more than 2000000000' archive check "$TAR"
# The manifest and the archive agree, and the image holds one package more.
fresh; package libc6 glibc 1:2.41-1 >"$in/manifests/guest-packages.jsonl"
archive pack "$out" >"$tmp/log" 2>&1 || instrument "could not pack"
row a-package-not-in-the-manifest 1 "own package database differ: [('sqv', '1.3')]" archive check "$TAR"

fresh; GONE=rustc row a-version-gone 1 'rustc 1.85: exit 2, five times' archive pack "$out"
# Who proves a .dsc: its uploader's signature, or Debian's signed index.
export TMPDIR="$tmp/t"
fresh; row signed-by-its-uploader 0 "proof: the uploader's signature" archive pack "$out"
fresh; UNKNOWN_KEY=sqv INDEXED=sqv row in-the-signed-index 0 "proof: Debian's signed index" archive pack "$out"
fresh; UNKNOWN_KEY=sqv row proved-by-neither 1 'sqv 1.3: dscverify refuses its .dsc' archive pack "$out"
fresh; UNKNOWN_KEY=sqv INDEXED=sqv INDEXED_SUM="$(printf '%064d' 0)" row another-file-in-the-index 1 'sqv 1.3: dscverify refuses its .dsc' archive pack "$out"
fresh; UNKNOWN_KEY=sqv INDEXED=sqv INDEXED_VERSION=1.2 row another-version-in-the-index 1 'sqv 1.3: dscverify refuses its .dsc' archive pack "$out"

fresh; package sqv sqv 1.3 'rustc (>= 1.85)' >"$in/manifests/guest-packages.jsonl"
row built-using-without-a-version 1 'names no exact version' archive pack "$out"
fresh; : >"$in/manifests/empty-packages.jsonl"
row an-empty-manifest 1 'empty-packages.jsonl: names nothing' archive pack "$out"
fresh; echo '{"crate":"mplcrate","version":"2.0.0"}' >"$in/manifests/proxd-crates.jsonl"
row an-unknown-crate 1 'mplcrate 2.0.0: crates.io lists it 0 times' archive pack "$out"
fresh; sed -i.bak "s/$UP/$(printf '%064d' 0)/" "$in/components.json"
row an-upstream-sum-off 1 'https://k.test/linux-6.6.tar: sha256' archive pack "$out"
fresh; A=source-other row an-unknown-archive 1 'source-other: no such archive' archive pack "$out"
fresh; A=source-linux row part-of-an-archive-name 1 'source-linux: no such archive' archive pack "$out"
fresh; sed -i.bak 's/source-windows-guest/source-windows-guests/' "$in/components.json"
row a-part-for-an-unknown-archive 1 'components.json, linux: source-windows-guests is no archive' archive pack "$out"
# A bump of the version alone, and one that also renames the file.
fresh; sed -i.bak 's/"version":"6.6"/"version":"6.18"/' "$in/components.json"
row a-version-bumped-alone 1 "linux 6.18: its source is another version's, linux-6.6.tar" archive pack "$out"
fresh; sed -i.bak 's/"version":"6.6"/"version":"6.18"/; s/"file":"linux-6.6/"file":"linux-6.18/' "$in/components.json"
row an-address-left-behind 1 "linux 6.18: its source is another version's, https://k.test/linux-6.6.tar" archive pack "$out"
# Our own list, so that such a bump stops here. This archive takes no part from it.
fresh; cp "$here/../tools/licences/components.json" "$in/"
A=source-macos-guest row our-own-components 0 'packed source-macos-guest' archive pack "$out"
# The kernel goes into both archives.
fresh; A=source-windows-guest archive pack "$out" >"$tmp/log" 2>&1 || instrument "could not pack"
row the-kernel-in-the-second-archive 0 'source-windows-guest/upstream/linux-6.6/linux-6.6.tar' tar -tf "$out/source-windows-guest.tar"
fresh; sed -i.bak 's/\["source-linux-guests","source-windows-guest"\]/"source-linux-guests"/' "$in/components.json"
row one-archive-by-name 0 'linux 6.6: linux-6.6.tar' archive pack "$out"

# Ubuntu: every file against Launchpad's sum.
fresh; rm -r "$in/images" "$in/manifests/proxd-crates.jsonl"; package libjbig0 jbigkit 2.1 >"$in/manifests/guest-packages.jsonl"
export LP_NAME=jbigkit LP_DIR="$tmp/lp" A=source-appimage; make-source "$tmp/lp" jbigkit 2.1
row ubuntu 0 'packed source-appimage (1 packages, 0 crates)' archive pack "$out"
ALTERED=1 row ubuntu-another-file 1 'jbigkit.tar is not the file Launchpad has' archive pack "$out"
UNKNOWN=1 row ubuntu-unknown-version 1 'jbigkit 2.1: Launchpad names no such source' archive pack "$out"

# The runtimes' archive takes no packages: its one list names crates, or none.
runtimes() { fresh; rm -r "$in/images" "$in/manifests/guest-packages.jsonl"; }
export A=source-runtimes
crates="$in/manifests/proxd-crates.jsonl"
runtimes; archive pack "$out" >"$tmp/log" 2>&1 || instrument "could not pack"
row runtimes-with-a-crate 0 'ok source-runtimes (0 packages, 1 crates, 0 images compared)' archive check "$out/$A.tar"
damage 'rm crates/*; resum'
row runtimes-without-their-crate 1 'mplcrate 1.0.0: no crate file' archive check "$out/$A.tar"
runtimes; : >"$crates"
row runtimes-with-no-crate 0 'packed source-runtimes (0 packages, 0 crates)' archive pack "$out"
row runtimes-with-no-crate-checked 0 'ok source-runtimes (0 packages, 0 crates, 0 images compared)' archive check "$out/$A.tar"

# source-archive.sh, up to the container: which empty file it lets through.
script() { cp "$in/components.json" "$tmp/"; bash "$tmp/source-archive.sh" "$A" "$out" "$@"; }
runtimes; : >"$crates"; : >"$tmp/empty.sh"
row script-no-crate 0 'packed source-runtimes (0 packages, 0 crates)' script --manifest "$crates"
row script-no-crate-list 1 'gone-crates.jsonl: missing or empty' script --manifest "$in/manifests/gone-crates.jsonl"
row script-an-empty-file-of-ours 1 'empty.sh: missing or empty' script --manifest "$crates" --build "$tmp/empty.sh"
fresh; packages="$in/manifests/guest-packages.jsonl"; : >"$packages"
A=source-linux-guests row script-an-empty-guest-list 1 'guest-packages.jsonl: missing or empty' script --manifest "$packages"
A=source-appimage row script-an-empty-appimage-list 1 'guest-packages.jsonl: missing or empty' script --manifest "$packages"
A=source-appimage row an-empty-appimage-manifest 1 'guest-packages.jsonl: names nothing' archive pack "$out"

if [ -n "${PANOPTEST_COUNTS_FILE:-}" ]; then
    printf '{"run": %d, "failed": %d}\n' "$run" "$failed" >"$PANOPTEST_COUNTS_FILE" || instrument "counts not written"
fi
echo "test-source-archive: $run rows, $failed failed"
[ "$failed" -eq 0 ]
