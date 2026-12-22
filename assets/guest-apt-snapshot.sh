#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Point apt at one snapshot.debian.org date. Runs as the first step of every
# guest image's Debian stage, of the compiler container and of both kernel
# builds, before any apt-get. Without DEBIAN_SNAPSHOT (an ordinary build) it
# does nothing.
#
# Debian's own sources file is moved aside, not deleted: build.sh puts it back
# before packing, and stops when it is not there, so a stage this script did not
# reach cannot ship.
#
# http, not https: the base image has no CA certificates yet. apt checks
# Debian's signature on what it fetches either way. Check-Valid-Until is off
# because an old Release file has expired by design; the date is ours to pick.
set -eu
[ -n "${DEBIAN_SNAPSHOT:-}" ] || exit 0

sources=/etc/apt/sources.list.d/debian.sources
aside=/etc/apt/debian.sources.live
if [ ! -f "$sources" ] || [ -e "$aside" ] || [ -e /etc/apt/sources.list ] \
    || [ "$(ls /etc/apt/sources.list.d)" != debian.sources ]; then
    echo "guest-apt-snapshot: /etc/apt is not the pinned Debian image's" >&2
    exit 1
fi
mv "$sources" "$aside"
cat > "$sources" <<EOF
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
EOF
# The packages that came with the base image move to the date too.
# SOURCE_DATE_EPOCH keeps the build day out of what the upgrades write.
export DEBIAN_FRONTEND=noninteractive SOURCE_DATE_EPOCH=1
apt-get update
apt-get -y --no-install-recommends dist-upgrade
rm -rf /var/lib/apt/lists/*
echo "guest-apt-snapshot: packages as of $DEBIAN_SNAPSHOT" >&2
