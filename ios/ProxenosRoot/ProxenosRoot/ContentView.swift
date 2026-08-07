// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

import LocalAuthentication
import Observation
import SwiftUI
import UniformTypeIdentifiers

/// The one screen of Proxenos Root: create the Secure-Enclave root, import
/// a ceremony request, review the diff against this phone's OWN baseline,
/// sign the next epoch, export the artifacts, and display the root public
/// key as a QR code. A signing ceremony tool and nothing else — not the
/// fleet UI, never a harness.
///
/// Signed artifacts PERSIST (byzantion/5.2, the `future/0044` fix): every
/// signed epoch's root-pub + snapshot are written under the app's Documents
/// directory and stay exportable from a standing list — importing a later
/// request (including a refused replay) can no longer clobber the export of
/// an already-signed snapshot. The artifacts are PUBLIC material (a public
/// key + a signed, self-authenticating snapshot — no secrets), so durable
/// on-device persistence is custody-safe.
struct ContentView: View {
    @State private var model = CeremonyModel()
    @State private var showImporter = false
    @State private var showRootQR = false

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    Text(
                        """
                        This iPhone's Secure Enclave is the mesh's root of \
                        trust. It signs device certificates and membership \
                        snapshots at exactly the next epoch after the one it \
                        last signed; device secrets are generated on the Mac \
                        and never reach this phone.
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
                            Button {
                                showRootQR = true
                            } label: {
                                Label("Show root key QR + fingerprint", systemImage: "qrcode")
                            }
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

                Section("Ceremony") {
                    Button {
                        showImporter = true
                    } label: {
                        Label("Import ceremony request", systemImage: "square.and.arrow.down")
                    }
                    .disabled(model.busy)

                    if model.request != nil {
                        baselineStatus
                        diffRows
                        signButton
                    }
                }

                if !model.signedExports.isEmpty {
                    // Standing and import-independent (the future/0044 fix):
                    // every signed epoch stays exportable here, newest first.
                    Section("Signed artifacts") {
                        if let status = model.status {
                            Text(status)
                                .font(.footnote)
                                .foregroundStyle(.secondary)
                        }
                        ForEach(model.signedExports) { export in
                            ShareLink(items: export.urls) {
                                Label(
                                    "Share epoch \(export.epoch) "
                                        + "(root-pub.sec1 + snapshot-\(export.epoch).bin)",
                                    systemImage: "square.and.arrow.up")
                            }
                        }
                    }
                }

                // The app's ONE network-bearing surface (byzantion/10.4), kept
                // a navigation push away from the ceremony flow rather than
                // folded into it: nothing on this screen gained an origin.
                Section("Relays") {
                    NavigationLink {
                        SubscriptionView(rootExists: model.rootExists)
                    } label: {
                        Label("Relay subscription", systemImage: "antenna.radiowaves.left.and.right")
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
            .sheet(isPresented: $showRootQR) {
                if let hex = model.rootPublicKeyHex,
                    let key = Data(hexString: hex)
                {
                    RootQRView(publicKeyX963: key)
                }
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

    /// The baseline the diff was computed against — or the LOUD loss path:
    /// warning, manual last-signed entry, explicit confirmation. The app
    /// never guesses an epoch.
    @ViewBuilder
    private var baselineStatus: some View {
        if let baseline = model.baseline {
            Text(
                "Baseline: epoch \(baseline.lastSignedEpoch), "
                    + "\(baseline.members.count) members — will sign epoch "
                    + "\(baseline.lastSignedEpoch + 1)"
            )
            .font(.footnote)
            .foregroundStyle(.secondary)
        } else {
            Label {
                Text(
                    model.baselineCorrupt
                        ? """
                        The stored baseline exists but cannot be read. This phone \
                        cannot verify what it last signed — the diff below cannot \
                        show removals or changes.
                        """
                        : """
                        This phone has no record of what it last signed. The diff \
                        below cannot show removals or changes.
                        """
                )
            } icon: {
                Image(systemName: "exclamationmark.triangle.fill")
                    .foregroundStyle(.red)
            }
            .font(.callout.bold())

            TextField(
                "Last-signed epoch (from your records)",
                text: $model.confirmedEpochText
            )
            .keyboardType(.numberPad)
            .font(.body.monospaced())

            Toggle(isOn: $model.lossConfirmed) {
                Text(
                    "I verified the last-signed epoch independently"
                )
                .font(.footnote)
            }
        }
    }

    @ViewBuilder
    private var diffRows: some View {
        if let diff = model.diff {
            if !diff.hasChanges {
                Text(
                    "Membership and relay ceiling unchanged — a re-mint refreshing "
                        + "validity windows.")
                    .font(.footnote)
                    .foregroundStyle(.secondary)
            }
            ForEach(diff.added) { member in
                memberRow("+", member.name, member.endpointIDHex, .green)
            }
            ForEach(diff.removed) { member in
                memberRow("−", member.name, member.endpointIDHex, .red)
            }
            ForEach(diff.keyChanged, id: \.name) { change in
                memberRow(
                    "~", change.name,
                    "\(change.oldEndpointIDHex.prefix(8))… → \(change.newEndpointIDHex.prefix(8))…",
                    .orange)
            }
            ForEach(diff.capabilityKeyChanged, id: \.name) { change in
                capabilityRow(change)
            }
            if !diff.unchanged.isEmpty {
                Text("\(diff.unchanged.count) unchanged")
                    .font(.footnote)
                    .foregroundStyle(.secondary)
            }
            // Relay-ceiling rows (byzantion/5.2) — rendered DISTINCTLY from
            // member rows: the first relay ceremony must read as "relay
            // authorized", never as member churn. The ceiling binds whose
            // infrastructure may observe connection metadata.
            ForEach(diff.relaysAdded) { relay in
                relayRow(
                    "Relay authorized — \(relay.name)",
                    relay.url + (relay.region.map { "  (\($0))" } ?? ""),
                    .green)
            }
            ForEach(diff.relaysRemoved) { relay in
                relayRow("Relay de-authorized — \(relay.name)", relay.url, .red)
            }
            ForEach(diff.relayChanged, id: \.name) { change in
                relayRow(
                    "Relay changed — \(change.name)",
                    "\(change.old.url) → \(change.new.url)",
                    .orange)
            }
            if model.request?.relays.isEmpty == true {
                // The explicit LAN-only banner: an EMPTY requested ceiling
                // is a deliberate posture, stated in words — never a silent
                // absence.
                Label {
                    Text("LAN-only — no relays authorized by this ceremony")
                        .font(.callout.bold())
                } icon: {
                    Image(systemName: "antenna.radiowaves.left.and.right.slash")
                        .foregroundStyle(.orange)
                }
            }
        }
    }

    /// A relay-ceiling event — its own visual vocabulary (antenna, worded
    /// title), deliberately unlike the member rows.
    private func relayRow(_ title: String, _ detail: String, _ color: Color) -> some View {
        HStack(alignment: .firstTextBaseline) {
            Image(systemName: "antenna.radiowaves.left.and.right")
                .foregroundStyle(color)
            VStack(alignment: .leading) {
                Text(title)
                Text(detail)
                    .font(.footnote.monospaced())
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
                    .truncationMode(.middle)
            }
        }
    }

    /// A capability-key event, worded — never just a marker: the epoch-4
    /// re-key diff must read unmistakably as "key added" per member,
    /// distinct from membership change and from endpoint-key change.
    private func capabilityRow(_ change: MembershipDiff.CapabilityKeyChange) -> some View {
        HStack(alignment: .firstTextBaseline) {
            Text(change.isAddition ? "+" : "~")
                .font(.body.monospaced().bold())
                .foregroundStyle(change.isAddition ? Color.blue : Color.orange)
            VStack(alignment: .leading) {
                Text(
                    change.isAddition
                        ? "\(change.name) — capability key added"
                        : "\(change.name) — capability key changed")
                Text(
                    change.isAddition
                        ? "\(change.newCapabilityPubkeyHex.prefix(16))…"
                        : "\((change.oldCapabilityPubkeyHex ?? "").prefix(8))… → "
                            + "\(change.newCapabilityPubkeyHex.prefix(8))…"
                )
                .font(.footnote.monospaced())
                .foregroundStyle(.secondary)
            }
        }
    }

    private func memberRow(
        _ marker: String, _ name: String, _ detail: String, _ color: Color
    ) -> some View {
        HStack(alignment: .firstTextBaseline) {
            Text(marker)
                .font(.body.monospaced().bold())
                .foregroundStyle(color)
            VStack(alignment: .leading) {
                Text(name)
                Text(detail.count > 20 ? "\(detail.prefix(20))…" : detail)
                    .font(.footnote.monospaced())
                    .foregroundStyle(.secondary)
            }
        }
    }

    @ViewBuilder
    private var signButton: some View {
        if let epoch = model.pendingEpoch {
            Button {
                model.approveAndSign()
            } label: {
                Label(
                    "Approve & sign epoch \(epoch)",
                    systemImage: "signature")
            }
            .disabled(model.busy || !model.rootExists || !model.lossPathSatisfied)
        }
    }
}

/// The alert text for a thrown error: the designed message when the type
/// carries one (every app error enum is `LocalizedError`), the raw
/// description otherwise — foreign errors keep their debug detail.
/// `String(describing:)` on a `LocalizedError` prints the bare enum case
/// ("alreadySigned(epoch: 2)") and leaves every designed message unreachable
/// — the byzantion/2.4 run-surfaced presentation bug.
func presentableDescription(_ error: Error) -> String {
    (error as? LocalizedError)?.errorDescription ?? String(describing: error)
}

/// One signed epoch's persisted, always-exportable artifacts (the
/// `future/0044` fix): PUBLIC material only (root pub + signed snapshot).
struct SignedExport: Identifiable, Equatable {
    let epoch: UInt64
    let urls: [URL]
    var id: UInt64 { epoch }

    /// `Documents/SignedArtifacts/epoch-<N>/` — durable app storage; the
    /// pre-5.2 tmp-dir export was purgeable AND its UI affordance died on
    /// the next import (the epoch-7 phantom's mechanism).
    static var root: URL {
        FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)[0]
            .appendingPathComponent("SignedArtifacts", isDirectory: true)
    }

    static func directory(forEpoch epoch: UInt64) -> URL {
        root.appendingPathComponent("epoch-\(epoch)", isDirectory: true)
    }

    /// Every persisted export, newest first — rebuilt by scanning the
    /// directory, so the list survives restarts and needs no second ledger.
    static func loadAll() -> [SignedExport] {
        let fm = FileManager.default
        guard
            let entries = try? fm.contentsOfDirectory(
                at: root, includingPropertiesForKeys: nil)
        else { return [] }
        return
            entries
            .compactMap { dir -> SignedExport? in
                guard dir.lastPathComponent.hasPrefix("epoch-"),
                    let epoch = UInt64(dir.lastPathComponent.dropFirst("epoch-".count)),
                    let files = try? fm.contentsOfDirectory(
                        at: dir, includingPropertiesForKeys: nil),
                    !files.isEmpty
                else { return nil }
                return SignedExport(
                    epoch: epoch,
                    urls: files.sorted { $0.lastPathComponent < $1.lastPathComponent })
            }
            .sorted { $0.epoch > $1.epoch }
    }
}

@Observable
final class CeremonyModel {
    var rootExists = SecureEnclaveSigner.rootExists
    var rootPublicKeyHex: String? =
        UserDefaults.standard.string(forKey: "root-public-key-hex")
    var request: CeremonyRequest?
    var baseline: Baseline?
    var baselineCorrupt = false
    var diff: MembershipDiff?
    var confirmedEpochText = ""
    var lossConfirmed = false
    var signedExports: [SignedExport] = SignedExport.loadAll()
    var status: String?
    var lastError: String?
    var busy = false

    private let store: BaselineStore = KeychainBaselineStore()

    /// The epoch the sign button will produce: stored baseline + 1, or the
    /// manually confirmed last-signed + 1 on the loss path. Nil until the
    /// loss path has a parseable epoch.
    var pendingEpoch: UInt64? {
        if let baseline { return baseline.lastSignedEpoch + 1 }
        guard let confirmed = UInt64(confirmedEpochText) else { return nil }
        return confirmed + 1
    }

    /// On the loss path the explicit confirmation toggle must be set; with
    /// a stored baseline there is nothing extra to satisfy.
    var lossPathSatisfied: Bool {
        baseline != nil || lossConfirmed
    }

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
            // A fresh root has signed nothing: seed the baseline so the
            // first ceremony signs epoch 1 without the loss path. Never
            // overwrite an existing baseline.
            if try store.load() == nil {
                try store.save(
                    Baseline(lastSignedEpoch: 0, members: [], signedRequestDigests: [:]))
            }
        } catch {
            lastError = presentableDescription(error)
        }
    }

    func importRequest(_ result: Result<URL, Error>) {
        do {
            let url = try result.get()
            guard url.startAccessingSecurityScopedResource() else {
                throw CeremonyRequestError.unreadable
            }
            defer { url.stopAccessingSecurityScopedResource() }
            let loaded = try CeremonyRequest.load(from: url)

            baselineCorrupt = false
            do {
                baseline = try store.load()
            } catch BaselineStoreError.corrupt {
                baseline = nil
                baselineCorrupt = true
            }
            request = loaded
            diff = MembershipDiff.compute(
                baseline: baseline?.members ?? [],
                baselineRelays: baseline?.relays,
                requested: loaded.members,
                requestedRelays: loaded.relays)
            confirmedEpochText = ""
            lossConfirmed = false
            // Deliberately NOT touching signedExports (future/0044): an
            // import — including a refused replay — never takes an
            // already-signed snapshot's export away.
            status = nil
        } catch {
            lastError = presentableDescription(error)
        }
    }

    func approveAndSign() {
        guard let request else { return }
        busy = true
        defer { busy = false }
        let started = Date()
        do {
            // One shared LAContext: a single user-presence evaluation
            // authorizes the whole batch re-mint.
            let context = LAContext()
            context.localizedReason = "Sign the device certs and snapshot"
            let signer = try SecureEnclaveSigner.loadOrCreate(context: context)
            let confirmed: UInt64? =
                baseline == nil ? UInt64(confirmedEpochText) : nil
            let artifacts = try CeremonyEngine.sign(
                request: request,
                signer: signer,
                store: store,
                confirmedLastSignedEpoch: confirmed)

            // Persist under Documents (future/0044): a durable export per
            // epoch, never the purgeable tmp dir, never import-clobbered.
            let dir = SignedExport.directory(forEpoch: artifacts.epoch)
            try FileManager.default.createDirectory(
                at: dir, withIntermediateDirectories: true)
            try artifacts.rootPublicKeyX963.write(
                to: dir.appendingPathComponent("root-pub.sec1"))
            try artifacts.snapshot.write(
                to: dir.appendingPathComponent("snapshot-\(artifacts.epoch).bin"))
            signedExports = SignedExport.loadAll()
            let elapsed = Date().timeIntervalSince(started)
            status = String(
                format: "Signed epoch %llu: %d certs + the snapshot in %.1f s",
                artifacts.epoch, artifacts.certCount, elapsed)
            rootExists = true
            baseline = try? store.load()
            baselineCorrupt = false
        } catch {
            lastError = presentableDescription(error)
        }
    }
}

#Preview {
    ContentView()
}
