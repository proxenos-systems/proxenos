// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Dustin Douglas

import LocalAuthentication
import Observation
import SwiftUI
import UniformTypeIdentifiers

/// The one screen of Proxenos Root: create the Secure-Enclave root, import
/// a provisioning request, mint the certs + epoch-1 snapshot, export the
/// artifacts. A provisioning tool and nothing else — not the fleet UI,
/// never a harness.
struct ContentView: View {
    @State private var model = ProvisionModel()
    @State private var showImporter = false

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    Text(
                        """
                        This iPhone's Secure Enclave becomes the mesh's root \
                        of trust. It signs device certificates and the \
                        membership snapshot; device secrets are generated on \
                        the Mac and never reach this phone.
                        """
                    )
                    .font(.callout)
                    .foregroundStyle(.secondary)
                }

                Section("Root") {
                    if !SecureEnclaveSigner.isSupported {
                        Label(
                            "No Secure Enclave on this device",
                            systemImage: "exclamationmark.triangle")
                    } else if model.rootExists {
                        Label("Secure Enclave root ready", systemImage: "key.fill")
                        if let hex = model.rootPublicKeyHex {
                            Text("Public key \(hex.prefix(16))…")
                                .font(.footnote.monospaced())
                                .foregroundStyle(.secondary)
                        }
                    } else {
                        Button {
                            model.createRoot()
                        } label: {
                            Label("Create Secure Enclave root", systemImage: "key")
                        }
                        .disabled(model.busy)
                    }
                }

                Section("Provision") {
                    Button {
                        showImporter = true
                    } label: {
                        Label("Import provisioning request", systemImage: "square.and.arrow.down")
                    }
                    .disabled(model.busy)

                    if let request = model.request {
                        ForEach(request.members) { member in
                            VStack(alignment: .leading) {
                                Text(member.name)
                                Text(member.endpointIDHex.prefix(16) + "…")
                                    .font(.footnote.monospaced())
                                    .foregroundStyle(.secondary)
                            }
                        }
                        Button {
                            model.provision()
                        } label: {
                            Label(
                                "Mint \(request.members.count) certs + snapshot",
                                systemImage: "signature")
                        }
                        .disabled(model.busy || !model.rootExists)
                    }
                }

                if let urls = model.exportURLs {
                    Section("Export") {
                        ShareLink(items: urls) {
                            Label(
                                "Share root-pub.sec1 + snapshot-1.bin",
                                systemImage: "square.and.arrow.up")
                        }
                        if let status = model.status {
                            Text(status)
                                .font(.footnote)
                                .foregroundStyle(.secondary)
                        }
                    }
                }

                Section {
                    Text(
                        """
                        Personal-team build: migrating the app to another \
                        team makes this root unreachable by design — \
                        re-root and re-pair.
                        """
                    )
                    .font(.footnote)
                    .foregroundStyle(.secondary)
                }
            }
            .navigationTitle("Proxenos Root")
            .fileImporter(
                isPresented: $showImporter,
                allowedContentTypes: [.json]
            ) { result in
                model.importRequest(result)
            }
            .alert(
                "Error",
                isPresented: Binding(
                    get: { model.lastError != nil },
                    set: { if !$0 { model.lastError = nil } })
            ) {
                Button("OK", role: .cancel) {}
            } message: {
                Text(model.lastError ?? "")
            }
        }
    }
}

@Observable
final class ProvisionModel {
    var rootExists = SecureEnclaveSigner.rootExists
    var rootPublicKeyHex: String? =
        UserDefaults.standard.string(forKey: "root-public-key-hex")
    var request: ProvisionRequest?
    var exportURLs: [URL]?
    var status: String?
    var lastError: String?
    var busy = false

    func createRoot() {
        busy = true
        defer { busy = false }
        do {
            let context = LAContext()
            context.localizedReason = "Create the Secure Enclave mesh root"
            let signer = try SecureEnclaveSigner.loadOrCreate(context: context)
            let hex = signer.publicKeyX963.hexString
            UserDefaults.standard.set(hex, forKey: "root-public-key-hex")
            rootPublicKeyHex = hex
            rootExists = true
        } catch {
            lastError = String(describing: error)
        }
    }

    func importRequest(_ result: Result<URL, Error>) {
        do {
            let url = try result.get()
            guard url.startAccessingSecurityScopedResource() else {
                throw ProvisionRequestError.empty
            }
            defer { url.stopAccessingSecurityScopedResource() }
            request = try ProvisionRequest.load(from: url)
            exportURLs = nil
            status = nil
        } catch {
            lastError = String(describing: error)
        }
    }

    func provision() {
        guard let request else { return }
        busy = true
        defer { busy = false }
        let started = Date()
        do {
            // One shared LAContext: a single user-presence evaluation
            // authorizes the whole batch.
            let context = LAContext()
            context.localizedReason = "Sign the device certs and snapshot"
            let signer = try SecureEnclaveSigner.loadOrCreate(context: context)
            let artifacts = try ProvisionFlow.provision(request: request, signer: signer)

            let dir = FileManager.default.temporaryDirectory
                .appendingPathComponent("ProxenosRootExport", isDirectory: true)
            try FileManager.default.createDirectory(
                at: dir, withIntermediateDirectories: true)
            let rootURL = dir.appendingPathComponent("root-pub.sec1")
            let snapshotURL = dir.appendingPathComponent("snapshot-1.bin")
            try artifacts.rootPublicKeyX963.write(to: rootURL)
            try artifacts.snapshot1.write(to: snapshotURL)

            exportURLs = [rootURL, snapshotURL]
            let elapsed = Date().timeIntervalSince(started)
            status = String(
                format: "Minted %d certs + the epoch-1 snapshot in %.1f s",
                artifacts.certCount, elapsed)
            rootExists = true
        } catch {
            lastError = String(describing: error)
        }
    }
}

#Preview {
    ContentView()
}
