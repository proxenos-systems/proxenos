#!/bin/bash
set -u; O="$1"; mkdir -p "$O"; exec > >(tee "$O/measure-c.log") 2>&1
D44=docker.io/oven/bun:1.4.4-debian@sha256:93d5032fe06d163427822dc1598f420363759bb18155c9cc90eb1be05a64a19e
ND=node:24-trixie-slim@sha256:43b9ba1142b8dcf33fa8f922ca1be85714adc444e0586c7cf7726daaeabc1bea
J='const {X509Certificate,createHash}=require("crypto");for(const p of require("tls").rootCertificates)console.log(createHash("sha256").update(new X509Certificate(p).raw).digest("hex"))'
echo "START $(date '+%Y-%m-%d %H:%M:%S %Z')"
docker run --rm --network none "$D44" bun -e "$J" | sort > "$O/bun144.roots"
docker run --rm --network none "$ND" node -e "$J" | sort > "$O/node24221.roots"
wc -l "$O/bun144.roots" "$O/node24221.roots"; shasum -a 256 "$O/bun144.roots" "$O/node24221.roots"
diff "$O/bun144.roots" "$O/node24221.roots" && echo "SETS IDENTICAL"
echo "END $(date '+%Y-%m-%d %H:%M:%S %Z')"
