#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# MEASUREMENT BRANCH ONLY, never merged: build one guest image in release mode
# and write text that says what is in it, or compare two such texts.
#   assets/guest-measure.sh IMAGE LABEL    -> gate-out/LABEL-IMAGE/*.txt
#   assets/guest-measure.sh --compare DIR_A DIR_B
#   assets/guest-measure.sh --runner       -> gate-out/runner.txt: does it offer KVM?
# IMAGE: macos, firecracker, container, windows, compile (the agent alone), or
# kernels (both self-built kernels at the version they are to move to, 6.18.70).
# LABEL "ordinary" builds without the switch. Env: GUEST_MEASURE_ENGINE
# (docker or podman), GUEST_MEASURE_DATE, GUEST_MEASURE_NO_CACHE.
set -euo pipefail
cd "$(dirname "$0")/.."

if [[ "${1:-}" == --compare ]]; then
    a=$2 b=$3
    for f in "$a/top.txt" "$b/top.txt" "$a/meta.txt" "$b/meta.txt"; do
        [[ -s "$f" ]] || { echo "NO READING: $f is missing or empty"; exit 2; }
    done
    grep -h -E "^(commit|inputs)" "$a/meta.txt" "$b/meta.txt"
    if [[ "$(grep "^inputs" "$a/meta.txt")" != "$(grep "^inputs" "$b/meta.txt")" ]]; then
        echo "NO READING: the build inputs differ"; exit 2
    fi
    if cmp -s "$a/top.txt" "$b/top.txt"; then echo "EQUAL: $a $b"; exit 0; fi
    echo "DIFFERENT: $a $b; the first line below is the first layer that differs"
    for f in top.txt packages.txt files.txt sums.txt; do
        [[ ! -e "$a/$f" && ! -e "$b/$f" ]] || diff "$a/$f" "$b/$f" || true
    done
    exit 1
fi

if [[ "${1:-}" == --runner ]]; then
    # Opens the device, boots nothing. An absent device is a result, not a failure.
    mkdir -p gate-out
    {
        echo "image ${ImageOS:-unknown} ${ImageVersion:-unknown} $(uname -m)"
        ls -l /dev/kvm 2>/dev/null || echo "/dev/kvm is absent"
        if [[ ! -c /dev/kvm ]]; then
            :  # <> would create a missing file
        elif (: 3<>/dev/kvm) 2>/dev/null; then
            echo "the runner user can open it for reading and writing"
        else
            echo "the runner user cannot open it"
            if sudo -n sh -c ': 3<>/dev/kvm' 2>/dev/null; then echo "sudo can"; else echo "sudo cannot"; fi
        fi
    } | tee gate-out/runner.txt
    exit 0
fi

image=$1 label=$2 engine=${GUEST_MEASURE_ENGINE:?docker or podman}
out="$PWD/gate-out/$label-$image"
work="$PWD/gate-work/$label-$image"
for d in "$out" "$work"; do
    [[ ! -e "$d" ]] || { echo "$d exists; every arm starts empty" >&2; exit 2; }
done
mkdir -p "$out" "$work"
release=1
[[ "$label" != ordinary ]] || release=
export OUT_DIR="$work" WORKSPACE_DIR="$PWD" PROXENOS_GUEST_RELEASE="$release"

start=$(date +%s)
case "$image" in
    macos) bash assets/macos-guest/build.sh ;;
    firecracker) bash assets/firecracker-guest/build.sh ;;
    windows) bash assets/windows-guest/build.sh ;;
    container) bash assets/base-image/build.sh ;;
    compile)
        log() { echo "guest-measure: $*" >&2; }
        SCRIPT_DIR="$PWD/assets/base-image"
        # shellcheck source=assets/guest-release.sh
        . assets/guest-release.sh
        guest_release_start
        guest_release_compile aarch64-unknown-linux-musl agent-arm64
        guest_release_compile x86_64-unknown-linux-musl agent-x86_64
        ;;
    kernels)
        ENGINE="$engine"
        DEBIAN_SNAPSHOT="$(cat assets/guest-snapshot)"
        KERNEL_VERSION=6.18.70
        # From kernel.org's sha256sums.asc, its signature checked.
        KERNEL_TARBALL_SHA256=92226180b2aebb92a50e71842f84d94d032ac5bbca38adbb9fd975ddeba4c31c
        export ENGINE DEBIAN_SNAPSHOT KERNEL_VERSION KERNEL_TARBALL_SHA256
        OUT_DIR="$work/firecracker" bash assets/firecracker-guest/build-kernel.sh
        OUT_DIR="$work/windows" bash assets/windows-guest/build-kernel.sh
        ;;
    *) echo "unknown image $image" >&2; exit 2 ;;
esac
seconds=$(($(date +%s) - start))

# Read the result in a container of the pinned Debian, on the machine's own
# platform. Its tools come from the live mirror: they only read.
# shellcheck disable=SC2016 # the container's shell expands these
"$engine" run --rm --security-opt label=disable -v "$work:/w:ro" -v "$out:/o" -e "IMAGE=$image" \
    debian:trixie-slim@sha256:cedb1ef40439206b673ee8b33a46a03a0c9fa90bf3732f54704f99cb061d2c5a \
    bash -c '
    set -euo pipefail
    sum() { printf "%s\t%s\n" "$1" "$(sha256sum "$2" | cut -d" " -f1)" >> /tmp/top.txt; }
    # The kernels as they were configured, to see what a new version changes.
    for c in $(find /w -maxdepth 2 -name "*.config"); do cp "$c" "/o/$(basename "$c").txt"; done
    if [ "$IMAGE" = compile ]; then
        sum agent-arm64 /w/agent-arm64/proxenos-agent-entrypoint
        sum agent-x86_64 /w/agent-x86_64/proxenos-agent-entrypoint
        cp /tmp/top.txt /o/top.txt
        exit 0
    fi
    if [ "$IMAGE" = kernels ]; then
        sum vmlinux /w/firecracker/vmlinux
        sum bzImage /w/windows/bzImage
        cp /tmp/top.txt /o/top.txt
        exit 0
    fi
    apt-get update -qq
    apt-get install -y -qq --no-install-recommends e2fsprogs zstd >/dev/null
    mkdir /t /r
    case "$IMAGE" in
        macos) archive=/w/proxenos-macos-guest.tar.zst; disk=/t/rootdisk.raw; parts="vmlinuz initrd.img" ;;
        firecracker) archive=/w/proxenos-firecracker-guest.tar.zst; disk=/t/rootdisk.ext4; parts=vmlinux ;;
        windows) archive=; disk=/w/rootdisk.raw; parts=bzImage ;;
        container) archive=/w/proxenos-base-image.tar.zst; disk=; parts= ;;
    esac
    if [ -n "$archive" ]; then zstd -q -d --long=27 "$archive" -o /tmp/a.tar; fi
    case "$IMAGE" in
        container) tar -p -C /r -xf /tmp/a.tar ;;
        windows) cp /w/bzImage /t/ ;;
        *) tar -C /t -xf /tmp/a.tar ;;
    esac
    if [ -n "$disk" ]; then debugfs -R "rdump / /r" "$disk" 2>/tmp/debugfs.txt; fi
    cd /r
    { find . -mindepth 1 -type f -printf "%P\t%y\t%m\t%U:%G\t%s\n"
      find . -mindepth 1 ! -type f -printf "%P\t%y\t%m\t%U:%G\t%l\n"; } | LC_ALL=C sort > /o/files.txt
    find . -type f -print0 | LC_ALL=C sort -z | xargs -0 sha256sum > /o/sums.txt
    dpkg-query --admindir=/r/var/lib/dpkg -W -f="\${Package}\t\${Version}\n" | LC_ALL=C sort > /o/packages.txt
    [ "$(wc -l < /o/sums.txt)" -gt 1000 ] || { echo "the rootfs was not read" >&2; exit 1; }
    sum agent "$(find /r -name proxenos-agent-entrypoint -type f)"
    for p in $parts; do sum "$p" "/t/$p"; done
    cat /o/files.txt /o/sums.txt > /tmp/tree
    sum tree /tmp/tree
    if [ -n "$disk" ]; then sum disk "$disk"; fi
    if [ -n "$archive" ]; then sum tar /tmp/a.tar; sum archive "$archive"; fi
    cp /tmp/top.txt /o/top.txt
' >&2

{
    echo "commit $(git rev-parse HEAD)"
    # What the build reads, this script left out: a repair of the measuring does
    # not spoil an earlier arm. Taken from the files, so an uncommitted change shows.
    echo "inputs $(git ls-files -z --cached --others --exclude-standard -- assets crates proto third_party \
        Cargo.toml Cargo.lock rust-toolchain.toml ':!assets/guest-measure.sh' \
        | LC_ALL=C sort -z | xargs -0 shasum -a 256 | shasum -a 256 | cut -d" " -f1)"
    echo "release=$release date=${GUEST_MEASURE_DATE:-$(cat assets/guest-snapshot)} no_cache=${GUEST_MEASURE_NO_CACHE:-}"
    echo "seconds $seconds"
    echo "machine $(uname -sm)"
    # An emulated x86_64 program shows its emulator here; a native one does not.
    # cat reads it, not the shell itself: QEMU hides from a process its own line.
    # shellcheck disable=SC2016 # the container's shell expands this
    [[ "$image" == macos ]] || echo "x86_64 $("$engine" run --rm --platform linux/amd64 \
        debian:trixie-slim@sha256:cedb1ef40439206b673ee8b33a46a03a0c9fa90bf3732f54704f99cb061d2c5a \
        sh -c 'cat /proc/1/cmdline; true' 2>&1 | tr '\0' ' ' | tail -1 | cut -c1-60)"
    "$engine" --version
    "$engine" system df
    df -h .
} > "$out/meta.txt"
cat "$out/top.txt" "$out/meta.txt"
