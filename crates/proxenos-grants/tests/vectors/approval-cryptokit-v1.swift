// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// Generates approval-cryptokit-v1.json (gortyn/phase-6, P6-2): the `ssh-sign`
// approval request built INDEPENDENTLY of the Rust builder, from the layout
// `proxenos_grants::approval::ApprovalRequest::ssh_sign` documents, and signed
// by CryptoKit's P256.Signing — the API the helper's Secure Enclave key shares
// (`rawRepresentation`, SHA-256 prehash). The Rust test rebuilds the request,
// requires byte equality, and verifies the signature with `p256`.
//
// A software key, not the Secure Enclave: the vector must be reproducible
// anywhere, and the Enclave key's signature format is the same type.
//
//   swiftc -O approval-cryptokit-v1.swift -o /tmp/gen && /tmp/gen > approval-cryptokit-v1.json

import CryptoKit
import Foundation

func hex(_ d: some Sequence<UInt8>) -> String { d.map { String(format: "%02x", $0) }.joined() }
func be64(_ n: Int) -> [UInt8] { withUnsafeBytes(of: UInt64(n).bigEndian, Array.init) }
func be32(_ n: UInt32) -> [UInt8] { withUnsafeBytes(of: n.bigEndian, Array.init) }

// The approval_table fixture.
let nonce = (0..<32).map { UInt8($0) }
let keyBlob = be32(11) + Array("ssh-ed25519".utf8) + be32(32) + [UInt8](repeating: 0x5a, count: 32)
let data = Array("SSHSIG\0\0\0\u{03}git\0\0\0\0\0\0\0\u{06}sha512\0\0\0\u{40}fixture".utf8)
let flags: UInt32 = 0
let grantId = Array("github-push-mac-dev".utf8)
let sandboxId = Array("0f5d6c1e-8a3b-4d2f-9e71-6b8c2a4d9f10".utf8)

var inner: [UInt8] = []
for f in [keyBlob, data] { inner += be64(f.count) + f }
inner += be32(flags)
for f in [grantId, sandboxId] { inner += be64(f.count) + f }
let digest = Array(SHA256.hash(data: inner))

let kind = Array("ssh-sign".utf8)
let request = Array("proxenos-approval-v1\0".utf8) + be64(kind.count) + kind + nonce + digest

let scalar = Data([0x11] + [UInt8](repeating: 0, count: 30) + [0x2a])
let key = try P256.Signing.PrivateKey(rawRepresentation: scalar)
let sig = try key.signature(for: Data(request))

print("""
{"note":"gortyn/phase-6 P6-2: the approval_table fixture's ssh-sign request, built and signed by CryptoKit (approval-cryptokit-v1.swift)","request_hex":"\(hex(request))","public_key_hex":"\(hex(key.publicKey.x963Representation))","signature_hex":"\(hex(sig.rawRepresentation))"}
""")
