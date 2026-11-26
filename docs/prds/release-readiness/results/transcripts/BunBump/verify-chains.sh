#!/usr/bin/env bash
# Offline: does each eMudhra test chain verify against Bun's bundled root list?
# Inputs (untrusted web data, kept under ca-src/): chains.zip from
# https://emudhra.we-have-a-problem.com/ ; bun roots from require("tls").rootCertificates
# by full path (nothing on PATH). OpenSSL 4.1.0 (/opt/homebrew/bin/openssl).
# -attime 1793214000 = 2026-10-28 12:00 PST, after every test leaf was issued.
set -u
cd "$(dirname "$0")/ca-src"
O=/opt/homebrew/bin/openssl
B44=/Users/dustin/workspace/proxenos/.claude/worktrees/bun-bump/.claude/scratch/bun-1.4.4/bun-darwin-aarch64/bun
B42=/opt/homebrew/Cellar/bun@1.4.2/1.4.2/bin/bun
$O version
for v in 42 44; do eval B=\$B$v; $B -e 'console.log(require("tls").rootCertificates.join("\n"))' > bun$v-roots.pem; echo "bun $($B --version): $(grep -c 'BEGIN CERT' bun$v-roots.pem) roots, sha256 $(shasum -a 256 < bun$v-roots.pem | cut -c1-16)"; done
ok42=0; ok44=0; n=0
for f in chains/chains/regular/*.pem chains/chains/rollover/*.pem; do
  n=$((n+1)); b=$(basename $f .pem | sed 's/-emudhra.we-have-a-problem.com//')
  r44=$($O verify -attime 1793214000 -no-CApath -CAfile bun44-roots.pem -untrusted $f $f 2>&1 | head -3 | tr '\n' ' ')
  r42=$($O verify -attime 1793214000 -no-CApath -CAfile bun42-roots.pem -untrusted $f $f 2>&1 | head -3 | tr '\n' ' ')
  case "$r44" in *": OK"*) ok44=$((ok44+1));; esac
  case "$r42" in *": OK"*) ok42=$((ok42+1));; esac
  echo "$b | 1.4.4: $(echo $r44 | sed 's#chains/chains/[a-z]*/[^ ]*##g' | cut -c1-90) | 1.4.2: $(echo $r42 | sed 's#chains/chains/[a-z]*/[^ ]*##g' | cut -c1-90)"
done
echo "chains $n; verify OK under bun 1.4.2's roots: $ok42; under bun 1.4.4's roots: $ok44"
