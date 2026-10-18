#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
# T9r: READ-ONLY re-hash and diff of the build dirs under ~/fleet/t9-repro on
# odin (no build; run from that dir). Prints the shas, the per-file diffs, the
# raw inode-96 difference and the xattr tallies the close texts cite.
set -uo pipefail
echo "== HOST $(uname -r) $(grep -E '^(NAME|VERSION)=' /etc/os-release | tr '\n' ' ') podman=$(podman --version)"
echo "== SHAS"
sha256sum ep*/entrypoint-build/x86_64-unknown-linux-musl/release/proxenos-agent-entrypoint \
  fc1/rootdisk.ext4 fc2/rootdisk.ext4 fc1/proxenos-firecracker-guest.tar.zst fc2/proxenos-firecracker-guest.tar.zst \
  fcfix1/rootdisk.ext4 fcfix2/rootdisk.ext4 fcfix1/proxenos-firecracker-guest.tar.zst fcfix2/proxenos-firecracker-guest.tar.zst \
  fc-final/rootdisk.ext4 fc-final/proxenos-firecracker-guest.tar.zst fc-close-odin/rootdisk.ext4 \
  ci-close/proxenos-firecracker-guest.tar.zst ci-close/rootdisk.ext4 fc1/vmlinux win1/bzImage \
  base1/proxenos-base-image.tar.zst base2/proxenos-base-image.tar.zst base-final/proxenos-base-image.tar.zst \
  avf-nc1/* avf-nc2/*
echo "== WINDOWS raw ext4 (build logs)"
grep -H 'rootdisk.raw  sha256' win1.build.log win2.build.log winfix1.build.log winfix2.build.log win-final.build.log
echo "== ENTRYPOINTS dumped from the images"
for d in fc1 fc2 fcfix1 fcfix2 fc-close-odin ci-close; do printf '%s ' $d; sha256sum $d.entrypoint | cut -d' ' -f1; done
echo "== diff -rq fc1 fc2 (file data + tree; prints nothing when identical)"
diff -rq --no-dereference rd1 rd2; echo "lines=$(diff -rq --no-dereference rd1 rd2 | wc -l)"
echo "== inode 96 (/etc/hostname), fc1 vs fc2, raw"
diff fc1.ino96.hex fc2.ino96.hex
echo "== ea_list tallies (all paths in ea-cmds.txt)"
for i in fc1/rootdisk.ext4 fcfix1/rootdisk.ext4 fc-close-odin/rootdisk.ext4 ci-close/rootdisk.ext4 win1.raw-from-vhdx winfix1.raw-from-vhdx; do
  printf '%s: ' $i; debugfs -f ea-cmds.txt $i 2>/dev/null | grep -E '^  [a-z]' | sed -E 's/ \(.*//' | sort | uniq -c | tr '\n' ' '; echo
done
echo "== odin vs CI close image (b85462d5), per file"
cat close-odin-vs-ci.diff
echo "== AVF cold pair (thor builds, members copied here), per file"
cat avf-nc.diff; cmp avf-nc1/initrd.img avf-nc2/initrd.img; diff -rq ird1 ird2 && echo "initrd trees identical"
