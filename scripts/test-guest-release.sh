#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Hermetic table for the release mode of the guest images (assets/guest-release.sh,
# assets/guest-apt-snapshot.sh, scripts/rebuild-guest-image.sh,
# scripts/check-guest-snapshot-age.sh, owed release-readiness t9/163). A real build takes
# minutes and is whole, so the refusals fire only here. It runs the real build.sh
# and build-kernel.sh of the macOS, Firecracker and Windows guests from a copy of
# the tree, with the container engines, `cargo`, `apt-get`, `curl` and the packing
# tools replaced by fakes first on PATH.
#
# It does not show what a real container does with these scripts: only a real build
# does.
#
# panoptest's guest-release-table suite (expect pass) and its
# discriminate-guest-release twin (expect fail) read the counts written below with
# the `declared` parser.
set -uo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
tmp="$(mktemp -d "${TMPDIR:-/tmp}/guest-release-test.XXXXXX")" || exit 3
trap 'rm -rf "${tmp:?}"' EXIT
instrument() { echo "INSTRUMENT: $*" >&2; exit 3; }
mkdir -p "$tmp/bin" "$tmp/t" || instrument "no temp dirs"
unset PROXENOS_GUEST_RELEASE GUEST_RELEASE_NO_CACHE KERNEL_VERSION KERNEL_TARBALL_SHA256 DEBIAN_SNAPSHOT
export CALLS="$tmp/calls" TMPDIR="$tmp/t"

# Records each call, and leaves on the host what the real container would.
cat >"$tmp/bin/docker" <<'FAKE'
#!/usr/bin/env bash
echo "${0##*/} $*" >>"$CALLS"
verb=$1 all="$*" last="${!#}" out="" image=""
case $verb in
    --version) echo "${FAKE_VERSION:-Docker version 29.0.0, build 0}"; exit 0 ;;
    version) echo "${FAKE_SERVER:-Server: Docker Engine - Community}"; exit 0 ;;
    create) echo made-up-id; exit 0 ;;
    export) while [ "$1" != -o ]; do shift; done; echo tar >"$2"; exit 0 ;;
    cp) case $last in *:/*) ;; *) echo file >"$last" ;; esac; exit 0 ;;
esac
for a in "$@"; do
    case $a in
        type=tar,dest=*) echo tar >"${a#type=tar,dest=}" ;;
        *:/out | *:/out:z) out=${a%%:/out*} ;;
        debian:trixie-slim@*) image=kernel ;;
    esac
done
case $all in *"${FAKE_BROKEN:-nothing is broken}"*) exit 1 ;; esac
[ "$verb" = run ] || exit 0
case $all in *" -i "*) cat >"$CALLS.stdin" ;; esac
echo "vmlinuz=1 initrd=1 rootfs_kb=1"
[ -n "$out" ] || exit 0
if [ "$image" = kernel ]; then
    for f in vmlinux bzImage; do echo kernel >"$out/$f"; echo config >"$out/$f.config"; done
fi
case $all in
    *"cargo build"*) echo agent >"$out/$last/proxenos-agent-entrypoint" ;;
    *mkfs.ext4*) for f in rootdisk.ext4 rootdisk.raw rootdisk.vhdx; do echo disk >"$out/$f"; done ;;
    *zstd*) for g in macos firecracker windows; do echo packed >"$out/proxenos-$g-guest.tar.zst"; done ;;
esac
exit 0
FAKE
cp "$tmp/bin/docker" "$tmp/bin/podman"
cat >"$tmp/bin/cargo" <<'FAKE'
#!/usr/bin/env bash
echo "cargo $*" >>"$CALLS"
[ -z "${FAKE_CARGO:-}" ] || exit "$FAKE_CARGO"
while [ $# -gt 0 ]; do
    case $1 in --target) t=$2 ;; --target-dir) d=$2 ;; esac
    shift
done
mkdir -p "$d/$t/release" && echo agent >"$d/$t/release/proxenos-agent-entrypoint"
FAKE
cat >"$tmp/bin/zstd" <<'FAKE'
#!/usr/bin/env bash
echo "zstd $*" >>"$CALLS"
while [ $# -gt 0 ]; do [ "$1" != -o ] || echo packed >"$2"; shift; done
FAKE
printf '#!/bin/sh\necho "tar $*" >>"$CALLS"\n' >"$tmp/bin/tar"
# With the settings that an update finds in the made-up root.
cat >"$tmp/bin/apt-get" <<'FAKE'
#!/bin/sh
echo "apt-get $*" >>"$CALLS"
[ "$1" = update ] || exit 0
cat "$APT_ROOT"/etc/apt/apt.conf.d/* >>"$CALLS" 2>/dev/null
[ -z "${DEBIAN_SNAPSHOT:-}" ] || for l in debian/trixie debian/trixie-updates debian-security/trixie-security ${FAKE_MORE:-}; do
    [ "$l" = "${FAKE_LESS:-}" ] || echo "${FAKE_LIST:-made-up list}" \
        >"$APT_ROOT/var/lib/apt/lists/snapshot.debian.org_archive_${l%/*}_${DEBIAN_SNAPSHOT}_dists_${l#*/}_InRelease"
done
exit "${FAKE_APT:-0}"
FAKE
printf '#!/bin/sh\necho /made-up-sysroot\n' >"$tmp/bin/rustc"
# The made-up kernels get the sum that a row names; comparing with a list is real.
if command -v sha256sum >/dev/null; then REAL_SUM="$(command -v sha256sum)"; else REAL_SUM="shasum -a 256"; fi
export REAL_SUM
cat >"$tmp/bin/sha256sum" <<'FAKE'
#!/usr/bin/env bash
case ${1:-} in --strict) exec $REAL_SUM "$@" ;; */vmlinux | */bzImage) echo "${KERNEL_SUM:-0000}  $1" ;; *) printf '%064d  %s\n' 1 "${1:--}" ;; esac
FAKE
# A release's list, or no such release.
cat >"$tmp/bin/curl" <<'FAKE'
#!/usr/bin/env bash
echo "curl $*" >>"$CALLS"
[ -n "${FAKE_SUMS:-}" ] || exit 22
printf '%b' "$FAKE_SUMS"
FAKE
chmod +x "$tmp"/bin/* || instrument "no fakes"
# With all but an engine, for the row without one.
mkdir "$tmp/no-engine" && for t in bash cat date dirname; do
    ln -s "$(command -v "$t")" "$tmp/no-engine/$t" || instrument "no $t"
done
export PATH="$tmp/bin:$PATH"

# A new copy of what the builds read, an empty output folder and an empty record.
fresh() {
    rm -rf "${tmp:?}/tree" "${tmp:?}/out"
    mkdir -p "$tmp/tree/tools" "$tmp/out" && : >"$CALLS" || instrument "no tree"
    cp -R "$here/../assets" "$tmp/tree/assets" && cp -R "$here/../tools/licences" "$tmp/tree/tools/licences" \
        && cp "$here/../rust-toolchain.toml" "$tmp/tree/" || instrument "no copy of the tree"
    export OUT_DIR="$tmp/out" WORKSPACE_DIR="$tmp/tree"
}
guest() { bash "$tmp/tree/assets/$1-guest/build.sh"; }
kernel() { bash "$tmp/tree/assets/$1-guest/build-kernel.sh"; }

# A Debian root file system, its files stamped with the image's day.
debian_root() {
    root="$tmp/root"; export APT_ROOT="$root"
    rm -rf "${tmp:?}/root"
    mkdir -p "$root/etc/apt/sources.list.d" "$root/etc/apt/apt.conf.d" "$root/var/lib/dpkg" "$root/var/lib/apt/lists" "$root/sbin" \
        || instrument "no root"
    echo "live mirror" >"$root/etc/apt/sources.list.d/debian.sources"
    touch -t 202612181200 "$root/var/lib/dpkg/status" || instrument "no image day"
    echo init >"$root/sbin/proxenos-init" && chmod +x "$root/sbin/proxenos-init" || instrument "no init"
}
# The script with the sum of the made-up lists in place of its own three.
made_up="$(echo 'made-up list' | $REAL_SUM | cut -d' ' -f1)"
sed "s/^[0-9a-f]\{64\}  snapshot/$made_up  snapshot/" "$here/../assets/guest-apt-snapshot.sh" >"$tmp/apt-snapshot.sh"
[ "$(grep -c "^$made_up  snapshot" "$tmp/apt-snapshot.sh")" -eq 3 ] || instrument "not three sums"
snapshot() { sh "$tmp/apt-snapshot.sh" "$@"; }

run=0 failed=0
verdict() { # NAME PROBLEM
    run=$((run + 1))
    if [ -z "$2" ]; then echo "PASS $1"; return; fi
    failed=$((failed + 1))
    echo "FAIL $1: $2"
    tail -5 "$tmp/log" | sed 's/^/    /'
}
# row NAME EXIT TEXT COMMAND...: the exit code, and TEXT (if any) in what it printed.
row() {
    local name=$1 want=$2 text=$3 got=0 problem=""
    shift 3
    "$@" >"$tmp/log" 2>&1 </dev/null || got=$?
    [ "$got" -eq "$want" ] || problem="exit $got, want $want"
    [ -z "$text" ] || grep -qF -- "$text" "$tmp/log" || problem="$problem; no '$text' in its output"
    verdict "$name" "$problem"
}
# called NAME REGEX / uncalled NAME REGEX: whether the last row made such a call.
called() { if grep -qE -- "$2" "$CALLS"; then verdict "$1" ""; else verdict "$1" "no call '$2'"; fi; }
uncalled() { if grep -qE -- "$2" "$CALLS"; then verdict "$1" "a call '$2'"; else verdict "$1" ""; fi; }

# --- What stops a release build before it starts ---
for g in macos firecracker windows; do
    fresh; PROXENOS_GUEST_RELEASE=yes row "$g-another-value" 1 "is 'yes'; set it to 1" guest "$g"
done
export PROXENOS_GUEST_RELEASE=1
fresh; echo 2026-12-26 >"$tmp/tree/assets/guest-snapshot"
row a-malformed-date 1 'holds no date like' guest macos
fresh; echo 20261226T120000Z >"$tmp/tree/assets/guest-snapshot"
row a-date-that-is-no-midnight 1 'holds no date like' guest macos
fresh; rm "$tmp/tree/assets/guest-snapshot"
row no-date 1 'no assets/guest-snapshot' guest macos
fresh; echo old >"$OUT_DIR/vmlinux"
row a-kernel-lies-there 1 'already holds a kernel' guest firecracker
fresh; echo old >"$OUT_DIR/bzImage"
row a-windows-kernel-lies-there 1 'already holds a kernel' guest windows
fresh; FAKE_VERSION="podman version 5.7.0" row podman-as-docker 1 'this docker is podman' guest macos
uncalled podman-as-docker-builds-nothing '^docker build'
fresh; FAKE_SERVER=" Podman Engine:" row podman-behind-docker 1 'this docker is podman' guest macos
fresh; echo 20991231T000000Z >"$tmp/tree/assets/guest-snapshot"
row a-day-still-to-come 1 'is still to come' guest macos
fresh; row no-docker 1 'there is no docker in PATH' \
    env PATH="$tmp/no-engine" bash "$tmp/tree/assets/macos-guest/build.sh"

# --- A whole release build, with fakes ---
day="$(cat "$here/../assets/guest-snapshot")"
# The sum that each build-kernel.sh expects, as its own refusal of another kernel names it.
refused() { fresh; kernel "$1" 2>&1 </dev/null | grep -oE 'expects [0-9a-f]{64}$' | cut -d' ' -f2; }
vmlinux="$(refused firecracker)" bzimage="$(refused windows)"
expected() { case $1 in firecracker) echo "${vmlinux:-none}" ;; windows) echo "${bzimage:-none}" ;; esac; }
# mkfs.ext4's option line: without it an SELinux host's labels go into the disk.
no_labels='^[^#]*-E hash_seed=[0-9a-f-]+,no_copy_xattrs '
for g in macos firecracker windows; do
    case $g in
        macos) sum="" last='finish /proxenos-build/rootfs sbin/proxenos-init$' ;;
        firecracker) sum="$(expected "$g")" last='finish /stage sbin/proxenos-init$' ;;
        windows) sum="$(expected "$g")" last='finish /stage sbin/proxenos-init init$' ;;
    esac
    fresh; KERNEL_SUM=$sum row "$g-release" 0 "Debian packages as of $day" guest "$g"
    # The image is built once for its tag, once as the packing tool, and, but for
    # macOS, once more as the exported root file system.
    called "$g-release-image-takes-the-date" "--target rootfs --build-arg DEBIAN_SNAPSHOT=$day --tag"
    called "$g-release-builder-takes-the-date" "--target builder --build-arg DEBIAN_SNAPSHOT=$day --tag"
    [ "$g" = macos ] || called "$g-release-export-takes-the-date" "--build-arg DEBIAN_SNAPSHOT=$day --output"
    called "$g-release-agent-from-the-container" 'cargo build --locked'
    uncalled "$g-release-leaves-the-host-tools" '^(cargo|tar|zstd|podman) '
    called "$g-release-checks-the-root-file-system" "$last"
    called "$g-release-disk-takes-no-host-labels" "$no_labels"
done
if [ -s "$OUT_DIR/rootdisk.raw" ]; then verdict windows-release-keeps-the-raw-disk ""
else verdict windows-release-keeps-the-raw-disk "no rootdisk.raw"; fi
for g in firecracker windows; do
    fresh; row "$g-another-kernel" 1 "build-kernel.sh expects $(expected "$g")" guest "$g"
    fresh; KERNEL_SUM="$(expected "$g")" row "$g-kernel-alone" 0 "sha256 = $(expected "$g")" kernel "$g"
    called "$g-kernel-takes-the-date" "-e DEBIAN_SNAPSHOT=$day"
    if cmp -s "$CALLS.stdin" "$here/../assets/guest-apt-snapshot.sh"; then verdict "$g-kernel-gets-the-script" ""
    else verdict "$g-kernel-gets-the-script" "another stdin"; fi
done
# A compile that fails, or whose container cannot be built, leaves nothing behind.
empty_folder() { [ -z "$(/bin/ls -A "$OUT_DIR")" ]; }
for g in macos firecracker windows; do
    fresh; FAKE_BROKEN='cargo build' row "$g-failed-compile" 1 'compiling proxenos-agent-entrypoint' guest "$g"
    called "$g-failed-compile-drops-the-container-image" '^docker rmi -f proxenos-guest-tools-'
    row "$g-failed-compile-leaves-no-file" 0 '' empty_folder
    fresh; FAKE_BROKEN=/guest-tools-context/ row "$g-failed-compiler-container" 1 'compiling proxenos-agent-entrypoint' guest "$g"
    row "$g-failed-compiler-container-leaves-no-file" 0 '' empty_folder
done
# Each of a guest's builds, the one that writes out the root file system included.
# Not the `node` stage, which only names an image by its digest.
all_without_cache() {
    grep -q '^docker build' "$CALLS" || { echo "no build"; return 1; }
    ! grep '^docker build' "$CALLS" | grep -v -e --no-cache -e '--target node '
}
for g in macos firecracker windows; do
    fresh; KERNEL_SUM="$(expected "$g")" GUEST_RELEASE_NO_CACHE=1 row "$g-no-cache" 0 'release mode' guest "$g"
    row "$g-no-cache-reaches-each-build" 0 '' all_without_cache
done

# --- An ordinary build ---
unset PROXENOS_GUEST_RELEASE
for g in macos firecracker windows; do
    fresh; row "$g-ordinary" 0 'compiling proxenos-agent-entrypoint' guest "$g"
    uncalled "$g-ordinary-starts-no-compiler-container" 'guest-tools'
    uncalled "$g-ordinary-names-no-date" 'DEBIAN_SNAPSHOT=2'
    called "$g-ordinary-compiles-on-the-host" '^cargo build'
    called "$g-ordinary-checks-the-root-file-system" 'finish /.* sbin/proxenos-init'
    called "$g-ordinary-disk-takes-no-host-labels" "$no_labels"
done
# These two choose their engine after the compile, so a failed one has none to call.
for g in firecracker windows; do
    fresh; FAKE_CARGO=101 row "$g-ordinary-failed-compile" 101 'compiling proxenos-agent-entrypoint' guest "$g"
    uncalled "$g-ordinary-failed-compile-calls-no-engine" '^(docker|podman) '
done
# The advice is printed, not run.
fresh; row macos-ordinary-without-an-engine 1 "or \`brew install colima docker && colima start\`" \
    env PATH="$tmp/no-engine" bash "$tmp/tree/assets/macos-guest/build.sh"
fresh; row an-ordinary-build-takes-another-kernel 0 'sha256 = 0000' kernel firecracker
# As in the archive of the kernel's sources: build-kernel.sh without our other files,
# and, as a release publishes it, with the three of the release mode beside it.
for g in firecracker windows; do
    fresh; rm -rf "${tmp:?}/alone" && mkdir "$tmp/alone" \
        && cp "$tmp/tree/assets/$g-guest/build-kernel.sh" "$tmp/alone/" || instrument "no lone script"
    row "$g-kernel-script-alone-builds" 0 'sha256 = 0000' bash "$tmp/alone/build-kernel.sh"
    called "$g-kernel-script-alone-starts-its-container" '^podman run .*KERNEL_VERSION='
    : >"$CALLS"
    PROXENOS_GUEST_RELEASE=1 row "$g-kernel-script-alone-is-no-release" 1 'guest-release.sh' bash "$tmp/alone/build-kernel.sh"
    uncalled "$g-kernel-script-alone-starts-no-release" ' run '
    fresh; cp "$tmp"/tree/assets/{guest-release.sh,guest-apt-snapshot.sh,guest-snapshot} "$tmp/alone/" || instrument "no three files"
    PROXENOS_GUEST_RELEASE=1 KERNEL_SUM="$(expected "$g")" row "$g-kernel-script-from-a-release-builds" 0 "sha256 = $(expected "$g")" \
        bash "$tmp/alone/build-kernel.sh"
    called "$g-kernel-script-from-a-release-takes-the-date" "^docker run .*-e DEBIAN_SNAPSHOT=$day"
    if cmp -s "$CALLS.stdin" "$here/../assets/guest-apt-snapshot.sh"; then verdict "$g-kernel-script-from-a-release-gets-the-script" ""
    else verdict "$g-kernel-script-from-a-release-gets-the-script" "another stdin"; fi
    fresh; PROXENOS_GUEST_RELEASE=yes row "$g-kernel-another-value" 1 "is 'yes'; set it to 1" kernel "$g"
done

# --- Inside the containers: guest-apt-snapshot.sh on a made-up root ---
export DEBIAN_SNAPSHOT=20261226T000000Z
debian_root; : >"$CALLS"; row apt-takes-the-date 0 "packages as of $DEBIAN_SNAPSHOT" snapshot use "$root"
called the-image-moves-to-the-date '^apt-get .*dist-upgrade'
called a-missing-list-is-an-error '^APT::Update::Error-Mode "any";$'
row the-date-is-in-the-sources 0 "debian-security/$DEBIAN_SNAPSHOT" cat "$root/etc/apt/sources.list.d/debian.sources"
row a-release-root-finishes 0 '' snapshot finish "$root" sbin/proxenos-init
row apt-has-its-own-settings-again 1 '' test -e "$root/etc/apt/apt.conf.d/99guest-release"
row the-live-mirror-is-back 0 'live mirror' cat "$root/etc/apt/sources.list.d/debian.sources"
debian_root; FAKE_APT=100 row a-failed-update-stops 100 '' snapshot use "$root"
# The lists: at the first update, and at a later one in the same image.
not_ours="not the lists of $DEBIAN_SNAPSHOT"
debian_root; row the-scripts-own-sums-count 1 "$not_ours" sh "$here/../assets/guest-apt-snapshot.sh" use "$root"
debian_root; FAKE_LIST=older row lists-of-another-day 1 "$not_ours" snapshot use "$root"
debian_root; snapshot use "$root" >/dev/null 2>&1; : >"$CALLS"
row a-later-update 0 '' snapshot update "$root"
called a-later-update-updates '^apt-get update$'
FAKE_LIST=older row a-later-update-to-another-day 1 "$not_ours" snapshot update "$root"
for l in debian/trixie debian/trixie-updates debian-security/trixie-security; do
    debian_root; FAKE_LESS=$l row "no-list-${l#*/}" 1 "$not_ours" snapshot update "$root"
done
# One digit short, as after a careless paste.
sed '/trixie-security_InRelease$/s/^.//' "$tmp/apt-snapshot.sh" >"$tmp/mistyped.sh"
debian_root; row a-mistyped-sum 1 "$not_ours" sh "$tmp/mistyped.sh" update "$root"
debian_root; FAKE_MORE=debian/sid row a-fourth-list 1 'a list that this script does not name' snapshot update "$root"
debian_root; snapshot use "$root" >/dev/null 2>&1
DEBIAN_SNAPSHOT='' row a-release-step-without-the-day 1 'was not told the package day' snapshot update "$root"
debian_root; DEBIAN_SNAPSHOT=20261115T000000Z row a-date-before-the-image 1 "lies before the Debian image's own" snapshot use "$root"
debian_root; echo more >"$root/etc/apt/sources.list.d/other.sources"
row another-source 1 "not the pinned Debian image's" snapshot use "$root"
debian_root; row the-switch-did-not-reach-it 1 'did not reach this image' snapshot finish "$root" sbin/proxenos-init
debian_root; snapshot use "$root" >/dev/null 2>&1; rm "$root/etc/apt/apt.conf.d/99guest-release"
row a-release-root-without-the-strict-setting 1 'not told to stop on a missing list' snapshot finish "$root" sbin/proxenos-init
debian_root; snapshot use "$root" >/dev/null 2>&1; rm "$root/sbin/proxenos-init"
row a-release-root-without-its-last-step 1 'has no /sbin/proxenos-init' snapshot finish "$root" sbin/proxenos-init
debian_root; snapshot use "$root" >/dev/null 2>&1
row a-windows-root-without-its-last-step 1 'has no /init' snapshot finish "$root" sbin/proxenos-init init
debian_root; snapshot use "$root" >/dev/null 2>&1; ln -s /sbin/proxenos-init "$root/init"
row a-link-counts 0 '' snapshot finish "$root" sbin/proxenos-init init

export DEBIAN_SNAPSHOT=
debian_root; : >"$CALLS"; row an-ordinary-image-keeps-its-source 0 '' snapshot use "$root"
uncalled an-ordinary-image-runs-no-apt '^apt-get'
row an-ordinary-update 0 '' snapshot update "$root"
called an-ordinary-update-updates '^apt-get update$'
FAKE_APT=100 row an-ordinary-failed-update-stops 100 '' snapshot update "$root"
row an-ordinary-root-finishes 0 '' snapshot finish "$root" sbin/proxenos-init
debian_root; rm "$root/sbin/proxenos-init"
row an-ordinary-root-without-its-last-step 1 'has no /sbin/proxenos-init' snapshot finish "$root" sbin/proxenos-init
debian_root; echo "live mirror" >"$root/etc/apt/debian.sources.live"
row an-ordinary-build-of-a-release-root 1 "holds a release build's apt settings" snapshot finish "$root" sbin/proxenos-init
debian_root; echo strict >"$root/etc/apt/apt.conf.d/99guest-release"
row an-ordinary-build-with-the-strict-setting 1 "holds a release build's apt settings" snapshot finish "$root" sbin/proxenos-init

# --- The command: scripts/rebuild-guest-image.sh in a checkout of its own ---
unset DEBIAN_SNAPSHOT
checkout() {
    fresh
    mkdir "$tmp/tree/scripts" && cp "$here/rebuild-guest-image.sh" "$tmp/tree/scripts/" \
        && git -C "$tmp/tree" init -q && git -C "$tmp/tree" add -A \
        && git -C "$tmp/tree" -c user.name=t -c user.email=t@example.invalid -c commit.gpgsign=false \
            -c core.hooksPath=/dev/null commit -qm made-up || instrument "no checkout"
}
rebuild() { env -u OUT_DIR -u WORKSPACE_DIR bash "$tmp/tree/scripts/rebuild-guest-image.sh" "$@"; }
same="$(printf '%064d' 1)" other="$(printf '%064d' 2)"
checkout
row the-command-matches 0 MATCHES rebuild macos --expect "$same" --out "$tmp/out"
called the-command-builds-in-release-mode "--build-arg DEBIAN_SNAPSHOT=$day"
row another-hash 1 'DOES NOT MATCH' rebuild macos --expect "$other"
row nothing-to-compare 0 'NOTHING COMPARED' rebuild macos
: >"$CALLS"; row the-command-without-a-cache 0 MATCHES rebuild macos --no-cache --expect "$same"
called the-command-passes-no-cache-on '^docker build .*--no-cache'
for g in firecracker windows; do
    case $g in firecracker) image=linux ;; *) image=windows ;; esac
    KERNEL_SUM="$(expected "$g")" row "the-command-matches-$image" 0 MATCHES rebuild "$image" --expect "$same"
    row "another-kernel-is-no-mismatch-$image" 2 'nothing was compared' rebuild "$image" --expect "$same"
done
FAKE_BROKEN=build row a-failed-build-is-no-mismatch 2 'nothing was compared' rebuild macos --expect "$other"
row an-unknown-image 2 'usage:' rebuild container
row no-image 2 'usage:' rebuild
row an-unknown-option 2 'usage:' rebuild macos --expected "$same"
row a-short-hash 2 '--expect needs a sha256' rebuild macos --expect 1234
echo old >"$tmp/out/vmlinux"; row a-folder-in-use 2 'is not empty' rebuild macos --out "$tmp/out"
echo new >"$tmp/tree/assets/new"; row a-file-that-git-does-not-know 2 'the checkout has changes' rebuild macos
git -C "$tmp/tree" config status.showUntrackedFiles no || instrument "no git setting"
row a-file-that-git-is-told-to-hide 2 'the checkout has changes' rebuild macos
checkout; echo "# changed" >>"$tmp/tree/rust-toolchain.toml"
row a-changed-file 2 'the checkout has changes' rebuild macos

# At a release's tag the hash comes from the release.
checkout; git -C "$tmp/tree" -c tag.gpgsign=false tag v9.9.9 || instrument "no tag"
listed="$same  proxenos-macos-guest.tar.zst\n$same  proxenos-firecracker-guest.tar.zst\n"
FAKE_SUMS=$listed row the-releases-hash 0 MATCHES rebuild macos
called the-list-of-this-tag "^curl .*/releases/download/v9\.9\.9/guest-images\.sha256$"
FAKE_SUMS="$other  proxenos-macos-guest.tar.zst\n$same  proxenos-firecracker-guest.tar.zst\n" \
    row another-hash-than-the-releases 1 'DOES NOT MATCH' rebuild macos
: >"$CALLS"; KERNEL_SUM="$(expected windows)" row the-windows-guest-at-a-tag 0 'NOTHING COMPARED' rebuild windows
uncalled the-windows-guest-asks-no-release '^curl '
: >"$CALLS"; row a-release-without-a-list 2 'guest-images.sha256; give the expected sha256 with --expect' rebuild macos
uncalled a-release-without-a-list-builds-nothing '^docker build'
: >"$CALLS"; FAKE_SUMS="Not Found\n" row a-list-without-the-guest 2 'does not name proxenos-macos-guest.tar.zst' rebuild macos
uncalled a-list-without-the-guest-builds-nothing '^docker build'
: >"$CALLS"; row a-given-hash-at-a-tag 0 MATCHES rebuild macos --expect "$same"
uncalled a-given-hash-asks-no-release '^curl '

# --- A release's package day: scripts/check-guest-snapshot-age.sh ---
ago() { date -u -d "$1 days ago" +%Y%m%d 2>/dev/null || date -u -v"-$1d" +%Y%m%d; }
tomorrow="$(date -u -d tomorrow +%Y%m%d 2>/dev/null || date -u -v+1d +%Y%m%d)"
age() { echo "$1T000000Z" >"$tmp/tree/assets/guest-snapshot"; bash "$tmp/tree/scripts/check-guest-snapshot-age.sh"; }
cp "$here/check-guest-snapshot-age.sh" "$tmp/tree/scripts/" || instrument "no age script"
row a-package-day-of-today 0 'not older than 14 days' age "$(ago 0)"
row a-package-day-14-days-ago 0 'not older than 14 days' age "$(ago 14)"
row a-package-day-15-days-ago 1 'more than 14 days ago' age "$(ago 15)"
row a-package-day-of-tomorrow 1 'still to come' age "$tomorrow"
row a-package-day-that-is-no-date 1 'holds no date like' age 2026-12-26
rm "$tmp/tree/assets/guest-snapshot"
row no-package-day 1 'no assets/guest-snapshot' bash "$tmp/tree/scripts/check-guest-snapshot-age.sh"

if [ -n "${PANOPTEST_COUNTS_FILE:-}" ]; then
    printf '{"run": %d, "failed": %d}\n' "$run" "$failed" >"$PANOPTEST_COUNTS_FILE" || instrument "counts not written"
fi
echo "test-guest-release: $run rows, $failed failed"
[ "$failed" -eq 0 ]
