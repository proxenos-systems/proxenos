// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

import CoreImage.CIFilterBuiltins
import CryptoKit
import SwiftUI

/// Root-pub display formats (byzantion/2.3) — the ceremony channel
/// authentication the M1.5 close recorded as the AirDrop fix. OUTPUT-ONLY:
/// the QR is displayed for an external reader; no camera or scanning code
/// enters this app.
enum RootFingerprint {
    /// The short fingerprint: the first 8 bytes of SHA-256 over the 65-byte
    /// SEC1 key, as four hex groups — e.g. "a1b2 c3d4 e5f6 0718". The Mac
    /// side computes the same 16 characters from the RECEIVED file:
    ///   shasum -a 256 root-pub.sec1 | cut -c1-16
    static func short(x963: Data) -> String {
        let hex = SHA256.hash(data: x963)
            .prefix(8)
            .map { String(format: "%02x", $0) }
            .joined()
        return stride(from: 0, to: hex.count, by: 4)
            .map { offset -> Substring in
                let start = hex.index(hex.startIndex, offsetBy: offset)
                let end = hex.index(start, offsetBy: 4)
                return hex[start..<end]
            }
            .joined(separator: " ")
    }

    /// The QR payload: the full key as 130 lowercase hex characters — any
    /// external QR reader yields a string byte-comparable against the
    /// received root-pub.sec1.
    static func qrPayload(x963: Data) -> String {
        x963.hexString
    }
}

/// The root-pub QR sheet: the full key as a QR code plus the short
/// fingerprint, with the comparison instruction inline.
struct RootQRView: View {
    let publicKeyX963: Data

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(spacing: 16) {
                    if let image = qrImage {
                        Image(decorative: image, scale: 1)
                            .interpolation(.none)
                            .resizable()
                            .scaledToFit()
                            .frame(maxWidth: 280)
                            .accessibilityLabel("Root public key QR code")
                    } else {
                        Label("Could not render the QR code", systemImage: "xmark.octagon")
                    }

                    VStack(spacing: 4) {
                        Text("Fingerprint")
                            .font(.footnote)
                            .foregroundStyle(.secondary)
                        Text(RootFingerprint.short(x963: publicKeyX963))
                            .font(.title3.monospaced().bold())
                    }

                    Text(
                        """
                        Compare this fingerprint against one computed from the \
                        received file — `shasum -a 256 root-pub.sec1`, first 16 \
                        characters — over a channel that is not the file \
                        transfer itself. The QR encodes the full public key as \
                        hex for an external reader; this app only displays it.
                        """
                    )
                    .font(.footnote)
                    .foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
                .padding()
            }
            .navigationTitle("Root public key")
            .navigationBarTitleDisplayMode(.inline)
        }
    }

    private var qrImage: CGImage? {
        let filter = CIFilter.qrCodeGenerator()
        filter.message = Data(RootFingerprint.qrPayload(x963: publicKeyX963).utf8)
        filter.correctionLevel = "M"
        guard let output = filter.outputImage else { return nil }
        // Scale up before rasterizing so the modules stay crisp.
        let scaled = output.transformed(by: CGAffineTransform(scaleX: 12, y: 12))
        return CIContext().createCGImage(scaled, from: scaled.extent)
    }
}
