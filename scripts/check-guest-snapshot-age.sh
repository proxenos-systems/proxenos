#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Refuse a release whose guest images would take Debian packages of a day more than
# 14 days ago, and so miss its later security updates (docs/build/base-image.md,
# "Rebuilding a guest image"). A day still to come is refused too: until it
# begins, snapshot.debian.org answers with its newest packages, which change.
#
#   scripts/check-guest-snapshot-age.sh
set -euo pipefail

stop() { echo "check-guest-snapshot-age: $*" >&2; exit 1; }

snapshot="$(cat "$(dirname "${BASH_SOURCE[0]}")/../assets/guest-snapshot")" || stop "no assets/guest-snapshot"
[[ "$snapshot" =~ ^20[0-9]{6}T000000Z$ ]] || stop "assets/guest-snapshot holds no date like 20261226T000000Z"
day="${snapshot%%T*}" today="$(date -u +%Y%m%d)"
# GNU's date, then a Mac's.
oldest="$(date -u -d '14 days ago' +%Y%m%d 2>/dev/null || date -u -v-14d +%Y%m%d)" || stop "no date of 14 days ago"
[[ ! "$day" > "$today" ]] || stop "the package day $day is still to come"
[[ ! "$day" < "$oldest" ]] || stop "the package day $day is more than 14 days ago; set a newer one, with its three sums (docs/build/base-image.md, \"A new package day\")"
echo "guest package day $day: not older than 14 days"
