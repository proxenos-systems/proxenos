#!/bin/sh
# SPDX-License-Identifier: AGPL-3.0-only
# Copyright 2026 Proxenos Systems PBC
#
# Build-time trust check, shared by every guest image: assets/base-image,
# assets/macos-guest, assets/firecracker-guest and assets/windows-guest. Each
# build.sh stages this file into its build context; each Containerfile runs it
# in the shipped stage after the Node and Bun COPYs. A non-zero exit fails the
# image build.
#
# Why: eight eMudhra intermediates had their private keys recovered in October
# 2026 (CVE-2026-111943). Each chains to emSign Root TLS CA - G3 or emSign Root
# CS CA - G3, which no Debian store carries, and each is cross-signed by Sectigo's AAA Certificate Services, so
# in the system store the live path is AAA. Debian's ca-certificates
# 20250419+deb13u1 distrusts AAA and emSign ECC Root CA - G3; Node 24.22.1
# drops G3 from its bundled roots and refuses the eight intermediates by key.
# This check fails a build that ships any of those trust paths again: a stale
# cached apt layer, an older Node donor, or a Bun bump that still bundles G3.
#
# Every certificate is matched by the SHA-256 of its DER bytes, hashed here
# in Node for all three lists (the system store, Node's bundled roots, Bun's
# bundled roots as raw PEMs), so no runtime's fingerprint string format can
# blind the match. An empty list fails too: a check that sees nothing passes
# nothing. The slim userland has no openssl CLI, so node parses the PEMs.
set -eu

node - <<'EOF'
const fs = require("fs");
const path = require("path");
const { X509Certificate, createHash } = require("crypto");
const { execFileSync } = require("child_process");

// The distrust set: Debian's deb13u1 removals, measured 2026-10-21 from the
// trixie 20250419 bundle (SHA-256 of the DER, lowercase hex).
const AAA = "d7a7a0fb5d7e2731d771e9484ebcdef71d5f0c3e0a2948782bc83ee0ea699ef4";
const G3 = "86a1ecba089c4a8d3bbe2734c612ba341d813e043cf9e8a862cd5c57a36bbe6b";
const DISTRUSTED = {
  [AAA]: "AAA Certificate Services (mozilla/Comodo_AAA_Services_root.crt)",
  [G3]: "emSign ECC Root CA - G3 (mozilla/emSign_ECC_Root_CA_-_G3.crt)",
};
// Per release line, the first Node with G3 out of its bundled roots and the
// eight-intermediate key blocklist. Each line gets its own fixed release, so
// a donor on a line with no floor here fails until its floor is added.
const NODE_FLOOR = { 24: [22, 1] };
// Bun 1.4.2 still bundles G3 (owed/release-readiness/t7/25). The exception
// names that exact version, so any Bun bump has to pass the check in full.
const BUN_G3_EXCEPTION = "1.4.2";

const failures = [];

function pems(text) {
  return text.match(/-----BEGIN CERTIFICATE-----[\s\S]+?-----END CERTIFICATE-----/g) || [];
}

function distrustedIn(list) {
  return list
    .map((p) => createHash("sha256").update(new X509Certificate(p).raw).digest("hex"))
    .filter((h) => h in DISTRUSTED);
}

// The system store: the bundle and every file OpenSSL can load from the
// directory (the .pem links and the hash links), followed to their targets.
const dir = "/etc/ssl/certs";
let systemCerts = 0;
for (const name of fs.readdirSync(dir)) {
  const file = path.join(dir, name);
  let text;
  try {
    if (!fs.statSync(file).isFile()) continue;
    text = fs.readFileSync(file, "utf8");
  } catch (err) {
    failures.push(`${file}: unreadable (${err.code}); the check cannot see it`);
    continue;
  }
  const list = pems(text);
  systemCerts += list.length;
  for (const h of distrustedIn(list)) {
    failures.push(`${file}: distrusted ${DISTRUSTED[h]}`);
  }
}
if (systemCerts === 0) {
  failures.push(`${dir}: no certificates parsed; the check cannot see the system store`);
}

const [major, minor, patch] = process.versions.node.split(".").map(Number);
const floor = NODE_FLOOR[major];
// Written so that a version part that is not a number fails closed.
if (!floor) {
  failures.push(`node ${process.versions.node}: no floor for the ${major} line; add its first release with the eMudhra fix`);
} else if (!(minor > floor[0] || (minor === floor[0] && patch >= floor[1]))) {
  failures.push(`node ${process.versions.node} is below ${major}.${floor.join(".")}`);
}
const nodeRoots = require("tls").rootCertificates;
if (nodeRoots.length === 0) {
  failures.push(`node ${process.versions.node}: no bundled roots; the check cannot see them`);
}
for (const h of distrustedIn(nodeRoots)) {
  failures.push(`node ${process.versions.node} bundled roots: distrusted ${DISTRUSTED[h]}`);
}

const bun = JSON.parse(
  execFileSync("bun", [
    "-e",
    'console.log(JSON.stringify({ version: Bun.version, pems: require("tls").rootCertificates }))',
  ]).toString(),
);
if (bun.pems.length === 0) {
  failures.push(`bun ${bun.version}: no bundled roots; the check cannot see them`);
}
for (const h of distrustedIn(bun.pems)) {
  if (h === G3 && bun.version === BUN_G3_EXCEPTION) {
    console.log(`guest-trust-check: bun ${bun.version} still bundles ${DISTRUSTED[h]} (owed/release-readiness/t7/25)`);
    continue;
  }
  failures.push(`bun ${bun.version} bundled roots: distrusted ${DISTRUSTED[h]}`);
}

if (failures.length > 0) {
  for (const f of failures) console.error(`guest-trust-check: FAIL ${f}`);
  process.exit(1);
}
console.log(`guest-trust-check: ok (node ${process.versions.node}, bun ${bun.version})`);
EOF
