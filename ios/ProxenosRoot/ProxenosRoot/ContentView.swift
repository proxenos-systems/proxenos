// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

import LocalAuthentication
import Observation
import SwiftUI
import UniformTypeIdentifiers

/// The first screen of LLM Root: create the Secure-Enclave root, import
/// a ceremony request or prepare a renewal, open its review (`ReviewView`,
/// where the diff against this phone's OWN baseline is read and the next
/// epoch signed), export the artifacts, and display the root public key as a QR code. A signing
/// ceremony tool and nothing else — not the fleet UI, never a harness.
///
/// Signed artifacts PERSIST (byzantion/5.2, the `future/0044` fix): every
/// signed epoch's root-pub + snapshot are written under the app's Documents
/// directory and stay exportable from a standing list — importing a later
/// request (including a refused replay) can no longer clobber the export of
/// an already-signed snapshot. The artifacts are PUBLIC material (a public
/// key + a signed, self-authenticating snapshot — no secrets), so durable
/// on-device persistence is custody-safe.
struct ContentView: View {
    /// The title names the ring from the same compile-time flag as the
    /// origin and the banner (`RingBanner.swift`), so a build cannot title
    /// itself one ring while talking to the other. It matches each
    /// configuration's home-screen name.
    #if PROXENOS_RING_BETA
    private static let appName = "LLM Root Beta"
    #else
    private static let appName = "LLM Root"
    #endif

    @State private var model = CeremonyModel()
    @State private var showImporter = false
    @State private var showRootQR = false
    @State private var showReview = false
    /// The error the sheet is showing: a swipe-dismissal clears only that
    /// one, never a newer error that arrived during it.
    @State private var shownErrorID: UUID?

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    Text(
                        """
                        This iPhone's Secure Enclave is your mesh's root of \
                        trust. It signs members, relays and grants, always at \
                        the next epoch after the one it last signed. Each \
                        machine generates its own secret keys; they never \
                        reach this phone.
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
                        } else {
                            Text(verbatim: RootCopy.unreadableKey)
                                .font(.footnote)
                                .foregroundStyle(.red)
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

                    RenewRows {
                        // Not `request != nil`: after a refusal that may be
                        // an earlier request, and its review must not open.
                        showReview = model.renew()
                    }
                    .disabled(model.busy)

                    if model.request != nil {
                        Button {
                            showReview = true
                        } label: {
                            Text(verbatim: ApprovalShortCopy.reopen(model.origin))
                        }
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
                            // The label lists the actual files, so a
                            // grant-set-bearing epoch reads as exactly what
                            // it shares.
                            ShareLink(items: export.urls) {
                                Label(
                                    "Share epoch \(export.epoch) ("
                                        + export.urls.map(\.lastPathComponent)
                                        .joined(separator: " + ") + ")",
                                    systemImage: "square.and.arrow.up")
                            }
                        }
                    }
                }

                // The app's ONE surface that can reach the network
                // (byzantion/10.4), and only in a build that offers the
                // subscription. It is kept a navigation push away from the
                // ceremony flow rather than folded into it: nothing on this
                // screen gained an origin.
                Section("Relays") {
                    RelayPageLink(rootExists: model.rootExists)
                }

                Section {
                    Text(
                        """
                        Moving the app to another Apple team makes this \
                        root unreachable by design — re-root and re-pair.
                        """
                    )
                    .font(.footnote)
                    .foregroundStyle(.secondary)
                }
            }
            .navigationTitle(Self.appName)
            .fileImporter(
                isPresented: $showImporter,
                allowedContentTypes: [.json]
            ) { result in
                model.importRequest(result)
                showReview = model.request != nil
            }
            .navigationDestination(isPresented: $showReview) {
                ReviewView(model: model, close: { showReview = false })
            }
            // Signing completes the ceremony and clears the request: the
            // review closes with it, onto the signed epoch's export.
            .onChange(of: model.request == nil) { _, cleared in
                if cleared { showReview = false }
            }
            .sheet(isPresented: $showRootQR) {
                if let hex = model.rootPublicKeyHex,
                    let key = Data(hexString: hex)
                {
                    RootQRView(publicKeyX963: key)
                        .ringBanner()
                }
            }
        }
        // On the stack, not the first screen: a refusal to sign is shown
        // over the review.
        .sheet(
            item: Binding(
                get: { model.lastError },
                set: { if $0 == nil, let id = shownErrorID { model.dismissError(id: id) } })
        ) { error in
            // The presented error itself, not the model's current one:
            // the sheet keeps its text while it slides away.
            ErrorSheet(error: error) { model.dismissError(id: error.id) }
                .ringBanner()
                .onAppear { shownErrorID = error.id }
        }
    }
}

/// The way to a renewal without a computer, and what it signs.
struct RenewRows: View {
    let renew: () -> Void

    var body: some View {
        Group {
            Button(action: renew) {
                Label {
                    Text(verbatim: ApprovalShortCopy.renew)
                } icon: {
                    ApprovalGlyph.renew.image
                }
            }
            Text(verbatim: ApprovalShortCopy.renewExplanation)
                .font(.footnote)
                .foregroundStyle(.secondary)
        }
        .typesettingLanguage(
            Locale.Language(identifier: ApprovalRows.typesettingLanguageIdentifier))
    }
}

/// The review of a request, on its own screen: where it came from, this
/// phone's records, every change, and signing last. Closing it
/// signs nothing and keeps the request loaded.
struct ReviewView: View {
    @Bindable var model: CeremonyModel
    let close: () -> Void
    @State private var details: BaselineDetails?
    @State private var openChange: Int?

    var body: some View {
        Form {
            // Signing clears the request and reloads the baseline before this
            // screen has slid away: with no request there is nothing to
            // review, and the next epoch must not show here with a sign
            // button (future/0066).
            if model.request != nil {
                Section {
                    ReviewHeader(origin: model.origin, pendingEpoch: model.pendingEpoch)
                    baselineStatus
                    ApprovalRows(
                        model: model,
                        openDetails: { openChange = $0 },
                        close: close)
                }
            }
        }
        .labelStyle(.reviewRow)
        // The records' rows and the loss path's are approved from too: no
        // added hyphen in them either. Their long texts are `verbatim`: a
        // localizable literal does not take this setting.
        .typesettingLanguage(
            Locale.Language(identifier: ApprovalRows.typesettingLanguageIdentifier))
        .navigationTitle(Text(verbatim: "Review this request"))
        .navigationBarTitleDisplayMode(.inline)
        .navigationDestination(item: $openChange) { index in
            ChangeDetailView(model: model, index: index)
        }
        .sheet(item: $details) { details in
            BaselineDetailsSheet(details: details)
                .ringBanner()
        }
    }

    /// The baseline the diff was computed against — or the LOUD loss path:
    /// a red state, manual last-signed entry, explicit confirmation. The app
    /// never guesses an epoch. Between the two sits recovery: the blob is
    /// lost but the tamper-guard anchor survived, so the records were
    /// rebuilt from it — the epoch needs no manual entry (the anchor is
    /// authoritative from below), only an explicit acknowledgment. Each
    /// state is one glyph, a title and one line (`BaselineHealth`); the
    /// longer explanation is a Details sheet away (T3, W2/W3).
    @ViewBuilder
    private var baselineStatus: some View {
        // The restore-reconciliation badge (session H) renders ABOVE the
        // baseline state — it is orthogonal to it: an intact-looking
        // baseline is exactly what a same-device restore leaves behind.
        // The engine refuses to sign until the typed epoch is supplied;
        // this surface mirrors the loss path's field + explicit toggle.
        if model.restoreReconciliationNeeded {
            StatusRow(
                glyph: RestoreBadge.glyph, tint: .red, title: RestoreBadge.title,
                line: RestoreBadge.line,
                showDetails: {
                    details = BaselineDetails(title: RestoreBadge.title, text: RestoreBadge.details)
                })

            numberField(
                hint: "Fleet's installed epoch, from a seat you trust", placeholder: "epoch",
                text: $model.confirmedInstalledText)

            numberField(
                hint: "Fleet's installed grant-set sequence (0 if none)", placeholder: "sequence",
                text: $model.confirmedGrantSeqText)

            Toggle(isOn: $model.restoreConfirmed) {
                Text(
                    verbatim: "I read both numbers from a seat I trust, not from this request"
                )
                .font(.footnote)
            }
        }
        if let baseline = model.baseline {
            StatusRow(
                .intact(
                    lastSignedEpoch: baseline.lastSignedEpoch,
                    memberCount: baseline.members.count),
                showDetails: nil)
        } else if let recovered = model.recoveredBaseline {
            // Typed as String outside `Text(...)`: inside the initializer's
            // overload set, Swift 6.4 (Xcode 27) gives up type-checking this
            // concatenation. The Details sheet keeps the earlier inline text.
            let recoveredSummary: String =
                (model.baselineCorrupt
                    ? "The stored baseline exists but cannot be read. "
                    : "The stored baseline is missing. ")
                + "Its tamper-guard anchor survived, and this phone's "
                + "records were recovered from it: last signed epoch "
                + "\(recovered.lastSignedEpoch), "
                + "\((recovered.tombstones ?? []).count) retired "
                + "identities remembered, "
                + "\(recovered.signedRequestDigests.count) prior requests "
                + "still replay-refused. Membership is NOT recoverable — "
                + "the diff below cannot show removals or changes, and "
                + "only an all-new request (an identity reset) can sign "
                + "on this path."
            let health = BaselineHealth.recovered(lastSignedEpoch: recovered.lastSignedEpoch)
            StatusRow(health) {
                details = BaselineDetails(title: health.title, text: recoveredSummary)
            }

            Toggle(isOn: $model.lossConfirmed) {
                Text(
                    verbatim: "I understand this ceremony signs epoch "
                        + "\(recovered.lastSignedEpoch + 1) from the recovered records"
                )
                .font(.footnote)
            }
        } else {
            let health: BaselineHealth = model.baselineCorrupt ? .unreadable : .lost
            StatusRow(health) {
                details = BaselineDetails(
                    title: health.title,
                    text: model.baselineCorrupt
                        ? """
                        The stored baseline exists but cannot be read. This phone \
                        cannot verify what it last signed — the diff below cannot \
                        show removals or changes. Only an all-new request (an \
                        identity reset) can sign on this path.
                        """
                        : """
                        This phone has no record of what it last signed. The diff \
                        below cannot show removals or changes. Only an all-new \
                        request (an identity reset) can sign on this path.
                        """)
            }

            numberField(
                hint: "Last-signed epoch, from your records", placeholder: "epoch",
                text: $model.confirmedEpochText)

            numberField(
                hint: "Last-signed grant-set sequence (0 only if none was ever signed)",
                placeholder: "sequence",
                text: $model.confirmedLastGrantSeqText)

            Toggle(isOn: $model.lossConfirmed) {
                Text(
                    verbatim: "I verified the last-signed epoch and grant-set sequence independently"
                )
                .font(.footnote)
            }
        }
    }

    /// A numeric refusal input: its hint on its own line, a short
    /// placeholder in the field. The hints ran 389–662 pt in the field's
    /// monospaced 17 pt, wider than the field, so they were cut off.
    private func numberField(hint: String, placeholder: String, text: Binding<String>)
        -> some View
    {
        VStack(alignment: .leading, spacing: 4) {
            Text(hint).font(.footnote).foregroundStyle(.secondary)
            TextField(placeholder, text: text)
                .keyboardType(.numberPad)
                .font(.body.monospaced())
                .accessibilityLabel(hint)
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

/// A baseline or restore state's full explanation, shown out-of-flow.
struct BaselineDetails: Identifiable {
    let title: String
    let text: String
    var id: String { title }
}

struct BaselineDetailsSheet: View {
    let details: BaselineDetails
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            ScrollView {
                Text(details.text)
                    .font(.callout)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding()
            }
            .navigationTitle(details.title)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) {
                    Button("Done") { dismiss() }
                }
            }
        }
        .presentationDetents([.medium, .large])
    }
}

/// How the model reaches the root key: a test passes a software key.
struct RootKey {
    /// The stored root, or `nil`; never makes one.
    let stored: (LAContext) throws -> RootSigner?
    let loadOrCreate: (LAContext) throws -> RootSigner

    static let secureEnclave = RootKey(
        stored: { try SecureEnclaveSigner.load(context: $0) },
        loadOrCreate: { try SecureEnclaveSigner.loadOrCreate(context: $0) })
}

@Observable
final class CeremonyModel {
    var rootExists = SecureEnclaveSigner.rootExists
    /// Read from the stored key itself, so the screen shows the key that
    /// signs. `nil` beside a root: its key could not be read.
    var rootPublicKeyHex: String?
    var request: CeremonyRequest?
    /// Where `request` came from.
    private(set) var origin = RequestOrigin.file
    var baseline: Baseline?
    var baselineCorrupt = false
    /// The anchor-seeded rebuild standing in when the baseline blob is
    /// corrupt or missing — DISPLAY-ONLY: sign re-derives the same seed
    /// from the store itself, so no UI state reaches the engine.
    var recoveredBaseline: Baseline?
    /// What the review was made from; sign refuses when the store holds
    /// anything else by then.
    private var reviewed: CeremonyEngine.StoredRecords?
    var diff: MembershipDiff?
    /// The manually reconstructed baseline on bare total loss. BOTH
    /// signer-owned counters come from independently verified records; the
    /// grant inventory remains honestly unknown under the rebuilt marker.
    private var manuallyRecoveredBaseline: Baseline? {
        guard baseline == nil, recoveredBaseline == nil,
            let epoch = UInt64(confirmedEpochText),
            let grantSeq = UInt64(confirmedLastGrantSeqText)
        else { return nil }
        return CeremonyEngine.recoveryBaseline(
            anchor: nil, confirmedLastSignedEpoch: epoch,
            confirmedLastSignedGrantSeq: grantSeq)
    }

    private var approvalBaseline: Baseline? {
        baseline ?? recoveredBaseline ?? manuallyRecoveredBaseline
    }

    /// The grant-plane diff (Chunk E), recomputed as the operator types the
    /// bare-loss floors so the displayed seq is exactly what sign will use.
    var grantDiff: GrantDiff? {
        guard let request else { return nil }
        return GrantDiff.compute(
            baseline: approvalBaseline?.grants,
            knownUserIDs: approvalBaseline?.knownUserIDs,
            grants: request.grants)
    }
    /// The engine-enforced revoke-everything acknowledgment's UI half —
    /// surfaced when the request's empty record list revokes a non-empty
    /// standing set OR a rebuilt inventory whose prior count is unknown.
    var revokeAllAcknowledged = false
    /// The identities allocated at IMPORT (aligned with `request.new`) so
    /// the approver SEES what they approve; sign binds exactly these.
    var allocatedNewUUIDs: [String] = []
    /// The editable petname proposals (aligned with `request.new`) — the
    /// composer's untrusted suggestions until the operator confirms or
    /// edits them.
    var editedPetnames: [String] = []
    /// Refusals the engine will enforce, recomputed over the exact recovery
    /// seed the approval surface shows. Non-empty disables signing.
    var preflightRefusals: [String] {
        guard let request else { return [] }
        let effective = approvalBaseline
        return CeremonyEngine.preflight(
            request: request, baseline: effective,
            recovering: baseline == nil && effective != nil)
    }
    var confirmedEpochText = ""
    /// The signer-owned grant counter on bare total loss, independently
    /// recovered from operator records. This is distinct from the fleet's
    /// currently installed grant floor: a signed set may not be installed.
    var confirmedLastGrantSeqText = ""
    var lossConfirmed = false
    /// Whether the restore witness was present at import. `false` beside
    /// any prior records means this phone was likely restored from a
    /// backup: the engine will refuse until the operator confirms the
    /// fleet's installed epoch (read off a trusted seat's Fleet pane).
    var witnessIntact = true
    var confirmedInstalledText = ""
    /// The grant plane's reconciliation twin (Chunk E): the fleet's
    /// installed grant-set sequence, read from a trusted seat's Grants pane —
    /// 0 when no set is installed. The engine demands BOTH numbers in
    /// the witness-absent state.
    var confirmedGrantSeqText = ""
    var restoreConfirmed = false
    var signedExports: [SignedExport]
    var status: String?
    var lastError: PresentedError?
    var busy = false

    /// The error sheet's OK or swipe: clears the error only if it is still
    /// the one that sheet showed — a newer error that arrived meanwhile
    /// stays, and is shown.
    func dismissError(id: UUID) {
        if lastError?.id == id { lastError = nil }
    }

    private let store: BaselineStore
    private let files: SignedFiles
    private let root: RootKey

    init(
        store: BaselineStore = KeychainBaselineStore(), files: SignedFiles = .onThisPhone,
        root: RootKey = .secureEnclave
    ) {
        self.store = store
        self.files = files
        self.root = root
        signedExports = []
        settleFiles(try? CeremonyEngine.StoredRecords(in: store))
        readRootKey()
    }

    /// Finishes or removes what a stop of the app left of a signing. A file
    /// that cannot be moved or removed now is told, and tried again: at the
    /// next start, import or signing, and the signing refuses until it is
    /// done. A list that cannot be read is told too: the screen would only
    /// show it empty. The import goes on, so an error of its own comes later
    /// and is the one shown.
    private func settleFiles(_ records: CeremonyEngine.StoredRecords?) {
        do {
            try files.settle(records)
            _ = try files.signers()
        } catch {
            lastError = PresentedError(error)
        }
        signedExports = files.exports()
    }

    private func readRootKey() {
        rootPublicKeyHex = (try? root.stored(LAContext()))??.publicKeyX963.hexString
    }

    /// The epoch the sign button will produce: stored baseline + 1, the
    /// anchor-recovered last-signed + 1, or the manually confirmed
    /// last-signed + 1 on the bare loss path. Nil until the loss path has
    /// a parseable epoch.
    var pendingEpoch: UInt64? {
        if let baseline { return baseline.lastSignedEpoch + 1 }
        if let recoveredBaseline { return recoveredBaseline.lastSignedEpoch + 1 }
        guard let confirmed = UInt64(confirmedEpochText) else { return nil }
        return confirmed + 1
    }

    /// On the loss path the explicit confirmation toggle must be set; with
    /// a stored baseline there is nothing extra to satisfy.
    var lossPathSatisfied: Bool {
        baseline != nil
            || (lossConfirmed && recoveredBaseline != nil)
            || (lossConfirmed && manuallyRecoveredBaseline != nil)
    }

    /// The restore-reconciliation state (session H): prior records beside
    /// an absent witness. Mirrors the engine's gate exactly — the UI
    /// surfaces it, the engine enforces it.
    var restoreReconciliationNeeded: Bool {
        !witnessIntact && (baseline != nil || recoveredBaseline != nil || baselineCorrupt)
    }

    /// Satisfied when not needed, or when the operator has typed BOTH
    /// parseable fleet numbers (epoch + grant seq) AND set the
    /// independent-verification toggle — mirroring the engine's widened
    /// gate exactly.
    var reconciliationSatisfied: Bool {
        !restoreReconciliationNeeded
            || (UInt64(confirmedInstalledText) != nil
                && UInt64(confirmedGrantSeqText) != nil && restoreConfirmed)
    }

    /// Satisfied unless the request revokes every standing grant — including
    /// an honestly-lost rebuilt inventory — then the explicit toggle must be
    /// on (the engine refuses anyway; this keeps the button honest).
    var revokeAllSatisfied: Bool {
        !(grantDiff?.change?.revokesEverything ?? false) || revokeAllAcknowledged
    }

    func createRoot() {
        busy = true
        defer { busy = false }
        do {
            let context = LAContext()
            context.localizedReason = "Create the Secure Enclave mesh root"
            rootPublicKeyHex = try root.loadOrCreate(context).publicKeyX963.hexString
            rootExists = true
            // A fresh root has signed nothing: seed the baseline so the
            // first ceremony signs epoch 1 without the loss path. Never
            // overwrite an existing baseline.
            if try store.load() == nil {
                try store.save(
                    Baseline(lastSignedEpoch: 0, members: [], signedRequestDigests: [:]))
            }
        } catch {
            lastError = PresentedError(error)
        }
    }

    /// Only ever raises `rootExists`: a read that fails is not a missing root.
    private func lookForRoot() {
        if SecureEnclaveSigner.rootExists { rootExists = true }
        if rootPublicKeyHex == nil { readRootKey() }
    }

    func importRequest(_ result: Result<URL, Error>) {
        do {
            lookForRoot()
            let url = try result.get()
            guard url.startAccessingSecurityScopedResource() else {
                throw CeremonyRequestError.unreadable
            }
            defer { url.stopAccessingSecurityScopedResource() }
            try review(CeremonyRequest.load(from: url), from: .file)
        } catch {
            refuse(error)
        }
    }

    /// Prepares a renewal from this phone's records and opens its review, in
    /// the place of a request that is open. One that is refused before that
    /// leaves the open request as it is, with the names typed into it. True
    /// when the renewal's own review opened.
    @discardableResult
    func renew() -> Bool {
        let prepared: CeremonyRequest
        do {
            lookForRoot()
            prepared = try Renewal.request(
                from: CeremonyEngine.StoredRecords(in: store), rootExists: rootExists)
        } catch {
            lastError = PresentedError(error)
            return false
        }
        do {
            try review(prepared, from: .thisPhone)
            return true
        } catch {
            refuse(error)
            return false
        }
    }

    /// After a request whose review did not open none is open, not even an
    /// earlier one.
    private func refuse(_ error: Error) {
        request = nil
        reviewed = nil
        diff = nil
        recoveredBaseline = nil
        lastError = PresentedError(error)
    }

    /// Opens the review of a decoded request: this phone's records, the
    /// diffs against them and the new members' identities.
    func review(_ loaded: CeremonyRequest, from origin: RequestOrigin) throws {
        // One read for everything the review shows. A REGRESSED baseline
        // propagates to the caller — it is present-but-backwards, an identity
        // event that blocks the import entirely, never a loss path.
        let records = try CeremonyEngine.StoredRecords(in: store)
        settleFiles(records)
        reviewed = records
        baseline = records.baseline
        baselineCorrupt = records.record == .unreadable
        // With the blob lost but the anchor surviving, the same seed
        // sign will use drives the diff and the preflight — the
        // recovered tombstones and replay ledger stay visible at
        // import instead of going dark with the blob.
        recoveredBaseline =
            baseline == nil
            ? CeremonyEngine.recoveryBaseline(
                anchor: records.anchor, confirmedLastSignedEpoch: nil)
            : nil
        let effective = baseline ?? recoveredBaseline
        request = loaded
        self.origin = origin
        diff = MembershipDiff.compute(
            baseline: effective?.members ?? [],
            baselinePetnames: effective?.petnames,
            baselineTombstones: effective?.tombstones,
            baselineRelays: effective?.relays,
            // A recovered record has no member list, so it can name no holder.
            keys: baseline?.keys,
            existing: loaded.existing,
            new: loaded.new,
            requestedRelays: loaded.relays)
        revokeAllAcknowledged = false
        // Allocate every new member's identity NOW so the diff shows
        // the exact uuids approval will bind (ADR 0030: the phone
        // allocates; a re-import re-allocates — nothing persists
        // until sign).
        let taken = Set((effective?.members ?? []).map(\.name))
            .union((effective?.tombstones ?? []).map(\.uuid))
            .union(loaded.existing.map(\.uuid))
        var allocated: [String] = []
        for _ in loaded.new {
            allocated.append(
                try DeviceIdentity.allocateDeviceUUID(
                    excluding: taken.union(allocated)))
        }
        allocatedNewUUIDs = allocated
        editedPetnames = loaded.new.map { $0.proposedPetname ?? "" }
        witnessIntact = records.witnessPresent
        confirmedInstalledText = ""
        confirmedGrantSeqText = ""
        restoreConfirmed = false
        confirmedEpochText = ""
        confirmedLastGrantSeqText = ""
        lossConfirmed = false
        // Deliberately NOT touching signedExports (future/0044): an
        // import — including a refused replay — never takes an
        // already-signed snapshot's export away.
        status = nil
    }

    func approveAndSign() {
        guard let request, let reviewed else { return }
        busy = true
        defer { busy = false }
        let started = Date()
        do {
            // One shared LAContext: a single user-presence evaluation
            // authorizes the whole batch re-mint.
            let context = LAContext()
            context.localizedReason = "Sign the device certs and snapshot"
            // Never made here: a new root would sign for a mesh that does not
            // know it.
            guard let signer = try root.stored(context) else {
                throw CeremonyError.noStoredRoot
            }
            let confirmed: UInt64? =
                baseline == nil ? UInt64(confirmedEpochText) : nil
            // Bind EXACTLY the identities and petnames the diff showed:
            // the import-time allocations and the operator's (possibly
            // edited) proposals — an emptied field means "no petname".
            let artifacts = try CeremonyEngine.sign(
                request: request,
                signer: signer,
                store: store,
                reviewed: reviewed,
                files: files,
                confirmedLastSignedEpoch: confirmed,
                confirmedLastSignedGrantSeq:
                    baseline == nil && recoveredBaseline == nil
                    ? UInt64(confirmedLastGrantSeqText) : nil,
                confirmedInstalledEpoch: restoreReconciliationNeeded
                    ? UInt64(confirmedInstalledText) : nil,
                confirmedInstalledGrantSeq: restoreReconciliationNeeded
                    ? UInt64(confirmedGrantSeqText) : nil,
                revokeAllAcknowledged: revokeAllAcknowledged,
                allocatedNewUUIDs: allocatedNewUUIDs,
                newMemberPetnames: editedPetnames.map { name in
                    let trimmed = name.trimmingCharacters(in: .whitespacesAndNewlines)
                    return trimmed.isEmpty ? nil : name
                })

            signedExports = files.exports()
            let elapsed = Date().timeIntervalSince(started)
            let grantSuffix = artifacts.grantSetSeq.map { " + grant set sequence \($0)" } ?? ""
            status = String(
                format: "Signed epoch %llu: %d certs + the snapshot%@ in %.1f s",
                artifacts.epoch, artifacts.certCount, grantSuffix, elapsed)
            rootExists = true
            rootPublicKeyHex = signer.publicKeyX963.hexString
            baseline = try? store.load()
            baselineCorrupt = false
            recoveredBaseline = nil
            // The ceremony is COMPLETE: retire the approval surface with
            // the act it authorized. Left in place, the import-time diff
            // re-renders against the RELOADED baseline as a phantom
            // next-epoch ceremony ("will sign epoch N+1" over
            // already-applied rows — the epoch-18 run's operator
            // confusion, future/0066), with a live sign button whose only
            // outcome is a replay refusal. The signed epoch's record is
            // the status line + its import-independent export row
            // (future/0044). A sign FAILURE deliberately keeps the
            // request visible, so a refusal stays inspectable beside the
            // rows that provoked it.
            self.request = nil  // `guard let request` shadows the property
            self.reviewed = nil
            diff = nil
            revokeAllAcknowledged = false
            allocatedNewUUIDs = []
            editedPetnames = []
            confirmedEpochText = ""
            confirmedLastGrantSeqText = ""
            lossConfirmed = false
            // The save that recorded this ceremony re-armed the witness.
            witnessIntact = store.restoreWitnessPresent()
            confirmedInstalledText = ""
            confirmedGrantSeqText = ""
            restoreConfirmed = false
        } catch {
            // An error of the save can come after the record: the epoch counts.
            signedExports = files.exports()
            lastError = PresentedError(error)
        }
    }
}

#Preview {
    ContentView()
}
