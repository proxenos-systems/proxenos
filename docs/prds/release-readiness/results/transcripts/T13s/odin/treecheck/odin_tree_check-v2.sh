#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# rr-owed-verify: an after-the-fact check that odin's staged tree for t11/07 held exactly main
# 024850cb's files, since its runs record no head (the staged tree has no .git; owed t9/64).
# READ-ONLY on odin: one non-interactive ssh, inside odin's tools/fleet/fleet-lock.sh, under cf's
# token; it lists, hashes and prints, and writes nothing there.
#
# Odin side: for every regular file and symlink under ~/fleet/proxenos-rr-owed-verify, print
# "<mode> <git blob hash> <path>". A regular file's hash is `git hash-object <file>` (its bytes; no
# .git needed); a symlink's is the hash of its link text, as git stores it; mode is 100755 when the
# file is executable, else 100644, and 120000 for a symlink. If git is missing on odin the script
# prints GIT-MISSING and stops: no other hash is substituted.
# Mac side: compare that list with `git ls-tree -r 024850cb` and print three lists, MISSING (in the
# tree, not on odin), EXTRA (on odin, not in the tree) and DIFFER (hash or mode differs). Exit 0
# only when all three are empty; 1 otherwise; 3 when git is missing on odin or the ssh fails.
#
# EXCLUSIONS, decided before the run (what the staging leaves out, or what the box itself wrote):
#   - every directory named `target` (remote-gate's `target/` and `third_party/*/target/` excludes;
#     cargo's build output on odin);
#   - `.panoptest/` (panoptest's run store, written by the runs on odin);
#   - `.owed-verify/` (the patch, odin_run.sh and the runs' JSON, copied in by run_odin-v2.sh).
#   Paths under them are never listed, so never counted as a match; the script prints only how
#   many entries each holds. At 024850cb no tracked path lies under any of them, and no tracked path
#   is gitignored (`git ls-files -ci --exclude-standard` is empty), so remote-gate's other
#   excludes (`.git`, `app/src-tauri/gen`, the `.gitignore` filter) remove no tracked file; any
#   tracked file they did remove would show as MISSING, never as excluded.
# Writes: <out dir>/odin-list.txt (the odin side's raw output) and <out dir>/report.txt.
# Usage: odin_tree_check.sh <out dir>
set -euo pipefail
repo=<repo>
tree=$repo/.claude/worktrees/owed-verify-proof
head=024850cbf1668655c44e17f4d3e847180e78a39b
out=${1:?out dir}
mkdir -p "$out"
# shellcheck disable=SC1091
source "$repo/tools/fleet/fleet.env"
: "${FLEET_LINUX_HOST:?}"
dir=fleet/proxenos-rr-owed-verify

read -r -d '' odin_side <<'ODIN' || true
set -euo pipefail
command -v git >/dev/null 2>&1 || { echo GIT-MISSING; exit 3; }
for d in .panoptest .owed-verify; do
  [ -d "$d" ] && echo "EXCLUDED $d $(find "$d" \( -type f -o -type l \) | wc -l)" >&2
done
echo "EXCLUDED target-dirs $(find . -name target -type d -prune -print | wc -l)" >&2
find . \( -name target -type d -prune \) -o \( \( -path ./.panoptest -o -path ./.owed-verify \) -prune \) \
  -o \( -type f -o -type l \) -print | LC_ALL=C sort | while IFS= read -r f; do
  p=${f#./}
  if [ -L "$f" ]; then
    printf '120000 %s %s\n' "$(printf '%s' "$(readlink "$f")" | git hash-object --no-filters --stdin)" "$p"
  elif [ -x "$f" ]; then
    printf '100755 %s %s\n' "$(git hash-object --no-filters "$f")" "$p"
  else
    printf '100644 %s %s\n' "$(git hash-object --no-filters "$f")" "$p"
  fi
done
ODIN

lock="tools/fleet/fleet-lock.sh --name rr-owed-verify --eta 10 --wait 1800 --"
set +e
ssh "$FLEET_LINUX_HOST" "cd $dir && $lock bash -c $(printf '%q' "$odin_side")" \
  > "$out/odin-list.txt" 2> "$out/odin-stderr.txt"
rc=$?
set -e
if grep -qx GIT-MISSING "$out/odin-list.txt"; then echo "GIT-MISSING on odin: stopped" | tee "$out/report.txt"; exit 3; fi
[[ $rc == 0 ]] || { echo "ssh/odin side exited $rc: stopped (see odin-stderr.txt)" | tee "$out/report.txt"; exit 3; }

python3 -I - "$tree" "$head" "$out" <<'PY'
import subprocess, sys
tree, head, out = sys.argv[1:4]
want = {}
for line in subprocess.run(["git", "-C", tree, "ls-tree", "-r", head], check=True,
                           capture_output=True, text=True).stdout.splitlines():
    meta, path = line.split("\t", 1)
    mode, kind, obj = meta.split()
    want[path] = (mode, obj)
have = {}
for line in open(f"{out}/odin-list.txt", encoding="utf-8"):
    mode, obj, path = line.rstrip("\n").split(" ", 2)
    have[path] = (mode, obj)
missing = sorted(set(want) - set(have))
extra = sorted(set(have) - set(want))
differ = sorted(p for p in set(want) & set(have) if want[p] != have[p])
with open(f"{out}/report.txt", "w", encoding="utf-8") as r:
    r.write(f"head {head}: {len(want)} tracked paths; odin: {len(have)} listed outside the exclusions\n")
    for name, lst in (("MISSING", missing), ("EXTRA", extra), ("DIFFER", differ)):
        r.write(f"{name} {len(lst)}\n")
        for p in lst:
            r.write(f"  {p}  want={want.get(p)} have={have.get(p)}\n")
    ok = not (missing or extra or differ)
    r.write("RESULT: " + ("MATCH (every tracked path present with the same blob and mode; nothing extra)" if ok else "MISMATCH") + "\n")
print(open(f"{out}/report.txt", encoding="utf-8").read(), end="")
sys.exit(0 if ok else 1)
PY
