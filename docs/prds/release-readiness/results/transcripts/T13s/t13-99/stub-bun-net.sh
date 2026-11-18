#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# rr-owed-verify (#865 round 1, F4): a bun that reports the pinned version but whose install
# fails as a network fault would, with the lockfile untouched.
case "$1" in
  --version) echo 1.4.2 ;;
  install) echo "error: GET https://registry.npmjs.org/marked - ConnectionRefused" >&2; exit 1 ;;
  *) exit 1 ;;
esac
