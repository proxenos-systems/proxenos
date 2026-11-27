#!/bin/bash
# rr-bun-bump: trust-check rows re-run (instrument fix: -f Containerfile) + Node's emSign roots. Arg 1: output dir.
set -u
O="$1"; mkdir -p "$O"; exec > >(tee "$O/measure-b.log") 2>&1
WT=/Users/dustin/workspace/proxenos/.claude/worktrees/bun-bump
S=/private/tmp/claude-501/-Users-dustin-workspace-proxenos/ff78701f-aee9-4bf2-9189-03b1bcef8e40/scratchpad
D42=docker.io/oven/bun:1.4.2-debian@sha256:4f6e31d1a54d6a3dd312daef655fc998101b5043d52e12592ac293ef04b9bc73
D44=docker.io/oven/bun:1.4.4-debian@sha256:93d5032fe06d163427822dc1598f420363759bb18155c9cc90eb1be05a64a19e
ND=node:24-trixie-slim@sha256:43b9ba1142b8dcf33fa8f922ca1be85714adc444e0586c7cf7726daaeabc1bea
ts() { date '+%Y-%m-%d %H:%M:%S %Z'; }
echo "START $(ts) head $(git -C $WT rev-parse HEAD) load $(sysctl -n vm.loadavg)"
echo "== node donor emSign/AAA roots"
docker run --rm --network none "$ND" node -e 'const {X509Certificate,createHash}=require("crypto");const r=require("tls").rootCertificates;console.log("node",process.version,"roots",r.length);for(const p of r){const c=new X509Certificate(p);if(/emSign|AAA Certificate/i.test(c.subject))console.log(createHash("sha256").update(c.raw).digest("hex"),c.subject.replace(/\n/g,", "))}'
echo "== B. trust check rows"
for row in "42 cur" "42 prop" "44 cur" "44 prop"; do set -- $row
  D=$([ $1 = 42 ] && echo $D42 || echo $D44)
  C=$([ $2 = cur ] && echo $WT/assets/guest-trust-check.sh || echo $S/proposed/guest-trust-check.sh)
  cp "$C" $S/tc/check.sh; echo "-- row donor=$1 check=$2 sha256(check)=$(shasum -a 256 $S/tc/check.sh | cut -c1-64) $(ts)"
  docker build --no-cache --progress=plain -f $S/tc/Containerfile --build-arg BUN_DONOR=$D -t rr-bun-bump-tc:$1-$2 $S/tc > "$O/row-$1-$2.log" 2>&1
  echo "row donor=$1 check=$2 build_rc=$?"
  /usr/bin/grep -E "guest-trust-check|^#[0-9]+ [0-9.]+ ca-certificates" "$O/row-$1-$2.log"
done
docker image rm rr-bun-bump-tc:42-cur rr-bun-bump-tc:42-prop rr-bun-bump-tc:44-cur rr-bun-bump-tc:44-prop >/dev/null 2>&1
echo "END $(ts)"
