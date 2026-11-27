#!/usr/bin/env bash
# rr-bun-bump — odin's Firecracker VMM update (rr-odin-fc-vmm-2). Runs ON odin:
#   ssh odin-dev 'bash /home/dustin/fleet/proxenos-bun-bump/odin-fc-vmm-update.sh'
# Fetches the pinned VMM with the tree's assets/firecracker-vmm/fetch.sh into a NEW dir, checks its
# --version equals fetch.sh's FC_VERSION, copies the old binary aside as firecracker.v1.16.1 (no
# deletion), and renames the new one over /home/dustin/fc-spike/bin/firecracker. The new binary is
# first copied into the bin dir under a temporary name, so the final `mv -f` is a same-directory
# rename (atomic; a running VMM keeps its old inode). Refuses if any target it would create exists,
# or if the current binary is not the recorded v1.16.1 (sha256 2fd01713...). Takes no lock: it
# touches no build, cache or image, only the bin dir and the new fetch dir.
set -euo pipefail
S=/home/dustin/fleet/proxenos-bun-bump
TREE="$S/tree-ad9a6a9a"
FETCH="$TREE/assets/firecracker-vmm/fetch.sh"
BIN=/home/dustin/fc-spike/bin
NEW="$S/fc-vmm-fetch"
OLD_SHA=2fd0171309af7e24cf8dafc8a6f921c1434c49b5f9349bb996b7ed0a4deb8aa7

for p in "$NEW" "$BIN/firecracker.v1.16.1" "$BIN/.firecracker.new"; do
  [ ! -e "$p" ] || { echo "$p already exists; refusing"; exit 1; }
done
pinned="$(sed -n 's/^FC_VERSION="\(.*\)"$/\1/p' "$FETCH")"
[ -n "$pinned" ] || { echo "no FC_VERSION in $FETCH"; exit 1; }
echo "pinned FC_VERSION=$pinned (from $FETCH, sha256 $(sha256sum "$FETCH" | cut -d' ' -f1))"

echo "== before"
sha256sum "$BIN/firecracker"
before_ver="$("$BIN/firecracker" --version | head -1)"; echo "$before_ver"
[ "$(sha256sum "$BIN/firecracker" | cut -d' ' -f1)" = "$OLD_SHA" ] || { echo "current binary is not the recorded v1.16.1; refusing"; exit 1; }
[ "$before_ver" = "Firecracker v1.16.1" ] || { echo "current binary does not report v1.16.1; refusing"; exit 1; }

echo "== fetch"
bash "$FETCH" "$NEW"
new_ver="$("$NEW/firecracker" --version | head -1)"; echo "fetched: $new_ver"
sha256sum "$NEW/firecracker"
[ "$new_ver" = "Firecracker $pinned" ] || { echo "fetched VMM is not Firecracker $pinned; refusing"; exit 1; }

echo "== swap"
cp -p "$BIN/firecracker" "$BIN/firecracker.v1.16.1"
cmp "$BIN/firecracker" "$BIN/firecracker.v1.16.1"
cp -p "$NEW/firecracker" "$BIN/.firecracker.new"
mv -f "$BIN/.firecracker.new" "$BIN/firecracker"

echo "== after"
sha256sum "$BIN/firecracker" "$BIN/firecracker.v1.16.1"
after_ver="$("$BIN/firecracker" --version | head -1)"; echo "$after_ver"
[ "$after_ver" = "Firecracker $pinned" ] || { echo "after the swap the binary is not Firecracker $pinned"; exit 1; }
cmp "$NEW/firecracker" "$BIN/firecracker"
echo "UPDATE OK"
