#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# The two ends of a guest image's root file system. Runs inside the containers,
# with DEBIAN_SNAPSHOT set in a release build and empty in an ordinary one
# (assets/guest-release.sh).
#
#   guest-apt-snapshot.sh use [ROOT]
#     Before any apt-get: point apt at the one snapshot.debian.org date. The first
#     step of each guest's Debian stage, of the compiler container and of both
#     kernel builds. An ordinary build: does nothing.
#
#   guest-apt-snapshot.sh finish ROOT FILE...
#     Before packing ROOT: put Debian's own sources file back, so that apt in a
#     running sandbox works as ever, and refuse a ROOT without each FILE, which
#     the last steps of its image make.
#
# `use` moves Debian's sources file aside, and `finish` stops when it is not
# there: a stage that the switch did not reach cannot ship. The same goes for the
# setting that makes apt stop on a list it cannot fetch.
set -eu
stop() { echo "guest-apt-snapshot: $*" >&2; exit 1; }

verb=${1:-} root=${2:-}
sources=$root/etc/apt/sources.list.d/debian.sources
aside=$root/etc/apt/debian.sources.live
strict=$root/etc/apt/apt.conf.d/99guest-release

case $verb in
use)
    [ -n "${DEBIAN_SNAPSHOT:-}" ] || exit 0
    if [ ! -f "$sources" ] || [ -e "$aside" ] || [ -e "$root/etc/apt/sources.list" ] \
        || [ "$(ls "$root/etc/apt/sources.list.d")" != debian.sources ]; then
        stop "/etc/apt is not the pinned Debian image's"
    fi
    # An older date would mix two days: apt moves no package back. Debian stamps
    # the image's files with the day it was made.
    newer=$(TZ=UTC find "$root/var/lib/dpkg" -type f -newermt "${DEBIAN_SNAPSHOT%%T*}")
    [ -z "$newer" ] || stop "the package date $DEBIAN_SNAPSHOT lies before the Debian image's own"
    mv "$sources" "$aside"
    # http, not https: the image has no CA certificates yet. apt checks Debian's
    # signature on what it fetches either way. Check-Valid-Until is off because an
    # old Release file has expired by design; the date is ours to pick.
    cat > "$sources" <<END
Types: deb
URIs: http://snapshot.debian.org/archive/debian/$DEBIAN_SNAPSHOT
Suites: trixie trixie-updates
Components: main
Signed-By: /usr/share/keyrings/debian-archive-keyring.pgp
Check-Valid-Until: no

Types: deb
URIs: http://snapshot.debian.org/archive/debian-security/$DEBIAN_SNAPSHOT
Suites: trixie-security
Components: main
Signed-By: /usr/share/keyrings/debian-archive-keyring.pgp
Check-Valid-Until: no
END
    # `apt-get update` alone succeeds without the lists it could not fetch, and the
    # image would miss their packages in silence. As a file, this holds for every
    # later update in the image too.
    echo 'APT::Update::Error-Mode "any";' > "$strict"
    # The packages that came with the image move to the date too.
    # SOURCE_DATE_EPOCH keeps the build day out of what the upgrades write.
    export DEBIAN_FRONTEND=noninteractive SOURCE_DATE_EPOCH=1
    apt-get update
    apt-get -y --no-install-recommends dist-upgrade
    rm -rf "$root"/var/lib/apt/lists/*
    echo "guest-apt-snapshot: packages as of $DEBIAN_SNAPSHOT" >&2
    ;;
finish)
    [ -n "$root" ] || stop "finish needs the root file system's folder"
    if [ -n "${DEBIAN_SNAPSHOT:-}" ]; then
        [ -f "$aside" ] || stop "the release mode did not reach this image; not packing it"
        [ -f "$strict" ] || stop "apt was not told to stop on a missing list; not packing it"
        mv "$aside" "$sources"
        rm "$strict"
        # Rosetta, which runs x86_64 steps on a Mac, leaves this behind.
        rm -rf "$root/root/.cache/rosetta"
        rmdir "$root/root/.cache" 2>/dev/null || true
    else
        [ ! -e "$aside" ] && [ ! -e "$strict" ] || stop "an ordinary build holds a release build's apt settings; not packing it"
    fi
    shift 2
    # podman 5.7.0 lost the last step of three images and reported success.
    for f in "$@"; do
        [ -x "$root/$f" ] || [ -L "$root/$f" ] || stop "the root file system has no /$f; not packing it"
    done
    ;;
*) stop "usage: use [ROOT] | finish ROOT FILE..." ;;
esac
