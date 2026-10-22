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
# 2026 (CVE-2026-111943). Each chains to an emSign G3 root that no Debian store
# carries, and each is cross-signed by Sectigo's AAA Certificate Services, so
# in the system store the live path is AAA. Debian's ca-certificates
# 20250419+deb13u1 distrusts AAA and emSign ECC Root CA - G3; Node 24.22.1
# drops G3 from its bundled roots and refuses the eight intermediates by key.
# This check fails a build that ships any of those trust paths again: a stale
# cached apt layer, an older Node donor, or a Bun bump that still bundles G3.
#
# Certificates are matched by SHA-256 fingerprint. The slim userland has no
# openssl CLI, so node parses the PEMs.
set -eu

node - <<'EOF'
const fs = require("fs");
const path = require("path");
const { X509Certificate } = require("crypto");
const { execFileSync } = require("child_process");

// The distrust set: Debian's deb13u1 removals, measured 2026-10-21 from the
// trixie 20250419 bundle.
const AAA =
  "D7:A7:A0:FB:5D:7E:27:31:D7:71:E9:48:4E:BC:DE:F7:1D:5F:0C:3E:0A:29:48:78:2B:C8:3E:E0:EA:69:9E:F4";
const G3 =
  "86:A1:EC:BA:08:9C:4A:8D:3B:BE:27:34:C6:12:BA:34:1D:81:3E:04:3C:F9:E8:A8:62:CD:5C:57:A3:6B:BE:6B";
const DISTRUSTED = {
  [AAA]: "AAA Certificate Services (mozilla/Comodo_AAA_Services_root.crt)",
  [G3]: "emSign ECC Root CA - G3 (mozilla/emSign_ECC_Root_CA_-_G3.crt)",
};
// The first Node release with G3 out of its bundled roots and the
// eight-intermediate key blocklist.
const NODE_FLOOR = [24, 22, 1];
// Bun 1.4.2 still bundles G3 (owed/release-readiness/t7/25). The exception
// names that exact version, so any Bun bump has to pass the check in full.
const BUN_G3_EXCEPTION = "1.4.2";

const failures = [];

function pems(text) {
  return text.match(/-----BEGIN CERTIFICATE-----[\s\S]+?-----END CERTIFICATE-----/g) || [];
}

function distrustedIn(list) {
  return list.map((p) => new X509Certificate(p).fingerprint256).filter((fp) => fp in DISTRUSTED);
}

// The system store: the bundle and every file OpenSSL can load from the
// directory (the .pem links and the hash links), followed to their targets.
const dir = "/etc/ssl/certs";
for (const name of fs.readdirSync(dir)) {
  const file = path.join(dir, name);
  if (!fs.statSync(file).isFile()) continue;
  for (const fp of distrustedIn(pems(fs.readFileSync(file, "utf8")))) {
    failures.push(`${file}: ${DISTRUSTED[fp]}`);
  }
}

const nodeVersion = process.versions.node.split(".").map(Number);
const belowFloor = nodeVersion.findIndex((n, i) => n !== NODE_FLOOR[i]);
if (belowFloor !== -1 && nodeVersion[belowFloor] < NODE_FLOOR[belowFloor]) {
  failures.push(`node ${process.versions.node} is below ${NODE_FLOOR.join(".")}`);
}
for (const fp of distrustedIn(require("tls").rootCertificates)) {
  failures.push(`node ${process.versions.node} bundled roots: ${DISTRUSTED[fp]}`);
}

const bun = JSON.parse(
  execFileSync("bun", [
    "-e",
    'const { X509Certificate } = require("crypto");' +
      "console.log(JSON.stringify({ version: Bun.version," +
      ' fps: require("tls").rootCertificates.map((p) => new X509Certificate(p).fingerprint256) }))',
  ]).toString(),
);
for (const fp of bun.fps.filter((fp) => fp in DISTRUSTED)) {
  if (fp === G3 && bun.version === BUN_G3_EXCEPTION) {
    console.log(`guest-trust-check: bun ${bun.version} still bundles ${DISTRUSTED[fp]} (owed/release-readiness/t7/25)`);
    continue;
  }
  failures.push(`bun ${bun.version} bundled roots: ${DISTRUSTED[fp]}`);
}

if (failures.length > 0) {
  for (const f of failures) console.error(`guest-trust-check: DISTRUSTED ${f}`);
  process.exit(1);
}
console.log(`guest-trust-check: ok (node ${process.versions.node}, bun ${bun.version})`);
EOF
