#!/bin/bash
# rr-bun-bump pre-plan measurements. Arg 1: output dir. Run under macdev-lock-v2 --class quiet.
set -u
O="$1"; mkdir -p "$O"; exec > >(tee "$O/measure.log") 2>&1
WT=/Users/dustin/workspace/proxenos/.claude/worktrees/bun-bump
S=/private/tmp/claude-501/-Users-dustin-workspace-proxenos/ff78701f-aee9-4bf2-9189-03b1bcef8e40/scratchpad
B42=/opt/homebrew/Cellar/bun@1.4.2/1.4.2/bin/bun
B44=$WT/.claude/scratch/bun-1.4.4/bun-darwin-aarch64/bun
D42=docker.io/oven/bun:1.4.2-debian@sha256:4f6e31d1a54d6a3dd312daef655fc998101b5043d52e12592ac293ef04b9bc73
D44=docker.io/oven/bun:1.4.4-debian@sha256:93d5032fe06d163427822dc1598f420363759bb18155c9cc90eb1be05a64a19e
ts() { date '+%Y-%m-%d %H:%M:%S %Z'; }
echo "START $(ts) head $(git -C $WT rev-parse HEAD) load $(sysctl -n vm.loadavg)"
echo "B42 $($B42 --revision)  B44 $($B44 --revision)"

echo "== A. bundled roots per donor (network none)"
ROOTS='const {X509Certificate,createHash}=require("crypto");const r=require("tls").rootCertificates;console.log("version",Bun.version,"roots",r.length);for(const p of r){const c=new X509Certificate(p);const h=createHash("sha256").update(c.raw).digest("hex");if(/emSign|AAA Certificate/i.test(c.subject))console.log(h,c.subject.replace(/\n/g,", "))}'
for D in $D42 $D44; do echo "-- $D"; docker run --rm --network none "$D" bun -e "$ROOTS"; echo "rc=$?"; done

echo "== B. trust check rows (old/new donor x current/proposed check)"
for row in "42 cur" "42 prop" "44 cur" "44 prop"; do set -- $row
  D=$([ $1 = 42 ] && echo $D42 || echo $D44)
  C=$([ $2 = cur ] && echo $WT/assets/guest-trust-check.sh || echo $S/proposed/guest-trust-check.sh)
  cp "$C" $S/tc/check.sh; echo "-- row donor=$1 check=$2 sha256(check)=$(shasum -a 256 $S/tc/check.sh | cut -c1-64) $(ts)"
  docker build --no-cache --progress=plain --build-arg BUN_DONOR=$D -t rr-bun-bump-tc:$1-$2 $S/tc 2>&1 | /usr/bin/grep -E "guest-trust-check|ca-certificates\s|ERROR|exit code" 
  echo "row donor=$1 check=$2 build_rc=${PIPESTATUS[0]}"
done
docker image rm rr-bun-bump-tc:42-cur rr-bun-bump-tc:42-prop rr-bun-bump-tc:44-cur rr-bun-bump-tc:44-prop >/dev/null 2>&1

echo "== C. frozen lockfile (fresh copies of app/'s tracked files)"
LOCK0=$(shasum -a 256 $WT/app/bun.lock | cut -c1-64); echo "bun.lock at head $LOCK0"
for V in 42 44; do B=$([ $V = 42 ] && echo $B42 || echo $B44); F=$O/lock-$V; rm -rf "$F"; mkdir -p "$F"
  git -C $WT archive HEAD app | tar -x -C "$F"
  (cd "$F/app" && "$B" install --frozen-lockfile --ignore-scripts > "$O/lock-$V.out" 2>&1; echo "bun $V frozen install rc=$?")
  echo "bun $V lock after $(shasum -a 256 $F/app/bun.lock | cut -c1-64)"; cmp $WT/app/bun.lock $F/app/bun.lock && echo "bun $V: byte-unchanged"
  tail -3 "$O/lock-$V.out"; rm -rf "$F/app/node_modules"
done

echo "== D. autofix-table.sh"
for V in 42 44; do B=$([ $V = 42 ] && echo $B42 || echo $B44)
  (cd $WT && BUN=$B bash scripts/advisories/autofix-table.sh > "$O/table-$V.out" 2>&1; echo "table bun $V rc=$?")
  /usr/bin/grep -c '^PASS' "$O/table-$V.out" | sed "s/^/table bun $V PASS rows: /"; /usr/bin/grep -v '^PASS' "$O/table-$V.out" | head -20
done

echo "== E. bun audit fix vs minimumReleaseAge (pre-#706 lock 5d5793ca, gate 60 d = 5184000 s)"
for V in 42 44; do B=$([ $V = 42 ] && echo $B42 || echo $B44); F=$O/audit-$V; rm -rf "$F"; mkdir -p "$F"
  git -C $WT archive 5d5793ca6d03836f3fd44d81b990779ed3aa7714 app/package.json app/bun.lock | tar -x -C "$F"
  printf '[install]\nminimumReleaseAge = 5184000\n' > "$F/app/bunfig.toml"
  cp "$F/app/bun.lock" "$F/bun.lock.before"
  (cd "$F/app" && echo "$(ts) bun $V audit fix" && "$B" audit fix > "$O/audit-$V.out" 2>&1; echo "bun $V audit fix rc=$?")
  /usr/bin/grep -i "minimum-release-age\|newer than" "$O/audit-$V.out" | head
  diff <(python3 -I $S/lockpkgs.py "$F/bun.lock.before") <(python3 -I $S/lockpkgs.py "$F/app/bun.lock") > "$O/audit-$V.delta"
  echo "bun $V changed entries: $(/usr/bin/grep -c '^>' "$O/audit-$V.delta")"; /usr/bin/grep '^>' "$O/audit-$V.delta" | head -30
  rm -rf "$F/app/node_modules"
done
diff "$O/audit-42.delta" "$O/audit-44.delta" > /dev/null && echo "E: 1.4.2 and 1.4.4 deltas IDENTICAL" || { echo "E: deltas DIFFER"; diff "$O/audit-42.delta" "$O/audit-44.delta"; }
echo "END $(ts)"
