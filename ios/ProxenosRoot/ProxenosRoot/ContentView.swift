// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

import LocalAuthentication
import Observation
import SwiftUI
import UniformTypeIdentifiers

/// The first screen of LLM Root: create the Secure-Enclave root, add a machine,
/// import a ceremony request or prepare a renewal, open its review (`ReviewView`,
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
    /// The error the sheet is showing: a swipe-dismissal clears only that
    /// one, never a newer error that arrived during it.
    @State private var shownErrorID: UUID?

    var body: some View {
        NavigationStack(path: $model.screens) {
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
                    CeremonyRows(model: model, importRequest: { showImporter = true })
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
                    RelayRows(model: model)
                        .disabled(model.busy)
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
            }
            .navigationDestination(for: Screen.self) { screen in
                switch screen {
                case .question: JoinQuestionView(model: model)
                case .newMachine: NewMachineView(model: model)
                case .review: ReviewView(model: model, close: { model.screens = [] })
                case .finish(let machine): FinishView(model: model, machine: machine)
                case .relay(let without): AddRelayView(model: model, without: without)
                case .connect: ConnectView(model: model)
                }
            }
            .onOpenURL { model.openIdentity($0) }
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

/// The first screen's three ways to a request, and the way back to an open one.
struct CeremonyRows: View {
    let model: CeremonyModel
    let importRequest: () -> Void

    var body: some View {
        Group {
            AddMachineRows(model: model)
                .disabled(model.busy)

            Button(action: importRequest) {
                // Verbatim: a localized text is set in its own language, and hyphenates.
                Label {
                    Text(verbatim: "Import ceremony request")
                } icon: {
                    Image(systemName: "square.and.arrow.down")
                }
            }
            .disabled(model.busy)

            RenewRows { model.start(.renewal) }
                .disabled(model.busy)

            if model.request != nil {
                Button {
                    model.screens = [.review]
                } label: {
                    Text(verbatim: ApprovalShortCopy.reopen(model.origin))
                }
            }
        }
        // The system's label style cuts these titles at the largest text sizes.
        .labelStyle(.reviewRow)
        .typesettingLanguage(
            Locale.Language(identifier: ApprovalRows.typesettingLanguageIdentifier))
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

/// What a request made here means for the files of earlier signings that never
/// reached a machine.
struct EarlierSigningRows: View {
    let model: CeremonyModel

    var body: some View {
        if model.origin == .thisPhone, let epoch = model.pendingEpoch, epoch > 1 {
            Group {
                Text(verbatim: ApprovalShortCopy.replaces(epoch))
                if let signed = model.signedGrantSet {
                    Text(verbatim: ApprovalShortCopy.grantSet(signed.file, list: signed.list))
                }
            }
            .font(.footnote)
            .foregroundStyle(.secondary)
        }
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
                    EarlierSigningRows(model: model)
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
    /// The screens over the first one. Signing completes the ceremony and closes
    /// them, onto the signed epoch's export or the new machine's last steps.
    var screens: [Screen] = []
    private(set) var waiting: [WaitingMachine] = []
    /// The list of the waiting machines could not be read. No machine is added
    /// before the person starts a new one.
    private(set) var waitingUnreadable = false
    /// Why the waiting list could not be brought in line at the last try: a code
    /// can then be missing on it.
    private var notSettled: Error?
    /// The epoch of the last signed list, as the record had it at that try.
    private var newestSigned: UInt64?
    private(set) var question: JoinQuestion?
    var newMachine = NewMachine()
    /// The relay that this build can add, or `nil`.
    let proxenosRelay: ProxenosRelay?
    /// Whether the record holds it, as of the last look.
    private(set) var usesRelay = false
    /// What machines that were in the mesh before the relay need to use it.
    /// `nil` without such a machine, as far as this phone has noted. One that
    /// still waits for its join code is left out: it has its own last steps, and
    /// if it had joined with an older list, `proxd join` sends the person to
    /// `proxd leave` first. The phone never learns that a machine was connected,
    /// so this stays.
    private(set) var toConnect: ToConnect?
    /// Whether a machine that was in the mesh before the relay still waits for its
    /// join code: the page of `toConnect` has no steps for it, and points to it.
    /// Read on that page alone, which is there once the relay is.
    private(set) var olderWaits = false
    /// Whether the mesh has a machine at all, one that waits included.
    private(set) var meshHasMachines = false

    struct ToConnect: Equatable {
        /// `nil` when this phone cannot read its newest list or its root key.
        let files: WaitingMachine.Files?
    }

    /// The error sheet's OK or swipe: clears the error only if it is still
    /// the one that sheet showed — a newer error that arrived meanwhile
    /// stays, and is shown.
    func dismissError(id: UUID) {
        if lastError?.id == id { lastError = nil }
    }

    private let store: BaselineStore
    private let files: SignedFiles
    private let root: RootKey
    private let adds: PendingAdds

    init(
        store: BaselineStore = KeychainBaselineStore(), files: SignedFiles = .onThisPhone,
        root: RootKey = .secureEnclave, adds: PendingAdds = .onThisPhone,
        relay: ProxenosRelay? = .offered
    ) {
        self.store = store
        self.files = files
        self.root = root
        self.adds = adds
        proxenosRelay = relay
        signedExports = []
        settleFiles(try? CeremonyEngine.StoredRecords(in: store))
        readRootKey()
        settleAdds()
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

    /// Brings the list of the waiting machines in line with what was signed: at
    /// every start of the app, before each step to a signing from here or a code,
    /// and once a signing has ended, however it ended. Never while one is open:
    /// `approveAndSign` runs from the entry to the record without giving up the
    /// main thread, so no other window's model can call this in it.
    ///
    /// An iPad can show two windows, each with its own model: the signed lists
    /// are read again too, since the other window can have signed one.
    private func settleAdds() {
        signedExports = files.exports()
        notSettled = nil
        var records: CeremonyEngine.StoredRecords?
        do { records = try .init(in: store) } catch { notSettled = error }
        newestSigned = records?.baseline?.lastSignedEpoch
        let key = rootPublicKeyHex.flatMap { Data(hexString: $0) }
        do {
            if let records {
                try adds.settle(records, root: key, exports: signedExports)
            }
        } catch PendingAdds.Failure.unreadable {
            // Said on the first screen, below.
        } catch {
            notSettled = error
            lastError = PresentedError(error)
        }
        let listed = try? adds.all()
        waitingUnreadable = listed == nil
        let record = records?.baseline
        waiting = (listed ?? []).map {
            WaitingMachine(
                $0, record: record, root: key, exports: signedExports, relay: proxenosRelay)
        }
        usesRelay = proxenosRelay?.isIn(record) == true
        let machines = record?.machines ?? []
        meshHasMachines = !machines.isEmpty
        toConnect =
            usesRelay && hasOlder(machines.filter { id in !waiting.contains { $0.uuid == id } })
            ? ToConnect(
                files: .init(
                    since: record?.lastSignedEpoch ?? 0, record: record, root: key,
                    exports: signedExports, relay: proxenosRelay))
            : nil
        olderWaits = hasOlder(waiting.map(\.uuid).filter(machines.contains))
    }

    /// Whether one of `machines` was in the mesh before the relay. When the note
    /// cannot be read, each of them may have been.
    private func hasOlder(_ machines: [String]) -> Bool {
        do {
            guard let noted = try BeforeTheRelay(beside: adds).ids() else { return false }
            return machines.contains(where: noted.contains)
        } catch {
            return !machines.isEmpty
        }
    }

    /// The person was told that the list cannot be read, and starts a new one.
    func startNewWaitingList() {
        do { try adds.startOver() } catch { lastError = PresentedError(error) }
        settleAdds()
    }

    /// The newest grant set that this phone's own root signed, and the list it was
    /// signed with. Another root's files can be in the list too. Whether a machine
    /// has the file is not known here.
    var signedGrantSet: (file: String, list: UInt64)? {
        guard let key = rootPublicKeyHex.flatMap({ Data(hexString: $0) }) else { return nil }
        for export in signedExports {
            let names = export.urls.map(\.lastPathComponent)
            guard let file = names.first(where: { $0.hasPrefix("grant-set-") }),
                JoinFiles(export)?.rootPublicKey == key
            else { continue }
            return (file, export.epoch)
        }
        return nil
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
            openFromFile(try CeremonyRequest.load(from: url))
        } catch {
            refuse(error)
        }
    }

    func openFromFile(_ loaded: CeremonyRequest) {
        do {
            if proxenosRelay != nil {
                try RequestFileRule.check(
                    loaded, against: CeremonyEngine.StoredRecords(in: store).baseline)
            }
            try review(loaded, from: .file)
            screens = [.review]
        } catch {
            refuse(error)
        }
    }

    /// The first screen's buttons for a request made here. Each machine that
    /// has not shown its join code is asked about first.
    func start(_ next: JoinQuestion.Next) {
        settleAdds()
        if case .newMachine = next, waitingUnreadable {
            lastError = PresentedError(PendingAdds.Failure.unreadable)
            return
        }
        question = JoinQuestion(next: next, open: waiting)
        goOn()
    }

    func keepIt() { answer { $0.keep() } }

    func takeItOut() { answer { $0.takeOut() } }

    /// A machine can have shown its code in another window since the question
    /// opened. It is not asked about any more and stays in the mesh, and the
    /// answer to it does not count for the next one.
    private func answer(_ given: (inout JoinQuestion) -> Void) {
        guard var question, let shown = question.open.first else { return }
        settleAdds()
        // `waiting` is empty now, and would read as if all had joined.
        if waitingUnreadable {
            lastError = PresentedError(PendingAdds.Failure.unreadable)
            return
        }
        question.keepOnly(waiting)
        if question.open.first?.uuid == shown.uuid { given(&question) }
        self.question = question
        goOn()
    }

    /// Leaves the request: the machine's own screen takes the code.
    func enterItsCode() {
        guard let machine = question?.open.first else { return }
        question = nil
        screens = [.finish(machine)]
    }

    private func goOn() {
        guard let question else { return }
        guard question.open.isEmpty else {
            screens = [.question]
            return
        }
        self.question = nil
        switch question.next {
        case .renewal:
            renew(without: question.without)
        case .newMachine(let identity):
            newMachine = NewMachine(without: question.without)
            screens = [.newMachine]
            if let identity { take { identity } }
        case .relay:
            openRelay(without: question.without)
        }
    }

    /// The page before the review of the relay. What cannot be added is refused
    /// here, before a person reads it.
    private func openRelay(without: Set<String>) {
        do {
            _ = try relayRequest(without: without)
            screens = [.relay(without: without)]
        } catch {
            screens = []
            lastError = PresentedError(error)
        }
    }

    private func relayRequest(without: Set<String>) throws -> CeremonyRequest? {
        lookForRoot()
        return try proxenosRelay?.request(
            from: CeremonyEngine.StoredRecords(in: store), rootExists: rootExists,
            without: without)
    }

    /// The review of the request with the relay. A machine that showed its code
    /// since the answer stays in the mesh, as in `answer`.
    func addRelay(without: Set<String>) {
        settleAdds()
        do {
            if waitingUnreadable, !without.isEmpty { throw PendingAdds.Failure.unreadable }
            let without = without.intersection(waiting.map(\.uuid))
            guard let prepared = try relayRequest(without: without) else { return }
            try review(prepared, from: .thisPhone)
            screens = [.relay(without: without), .review]
        } catch {
            lastError = PresentedError(error)
        }
    }

    /// Prepares a renewal from this phone's records and opens its review, in
    /// the place of a request that is open. One that is refused opens nothing
    /// and leaves the open request as it is, with the names typed into it:
    /// `review` throws only before it changes anything.
    func renew(without: Set<String> = []) {
        do {
            lookForRoot()
            let prepared = try Renewal.request(
                from: CeremonyEngine.StoredRecords(in: store), rootExists: rootExists,
                without: without)
            try review(prepared, from: .thisPhone)
            screens = [.review]
        } catch {
            screens = []
            lastError = PresentedError(error)
        }
    }

    func takeIdentity(_ text: String) { take { try MachineIdentity(Data(text.utf8)) } }

    func takeIdentity(_ file: Result<URL, Error>) { take { try Self.identity(in: file.get()) } }

    /// A tapped identity file: "Add a machine" with it, after the questions.
    func openIdentity(_ file: URL) {
        do {
            start(.newMachine(try Self.identity(in: file)))
        } catch {
            lastError = PresentedError(error)
        }
    }

    /// A file from the system's picker needs the access opened; one that the
    /// system copied to this app has none to open.
    private static func identity(in file: URL) throws -> MachineIdentity {
        let opened = file.startAccessingSecurityScopedResource()
        defer { if opened { file.stopAccessingSecurityScopedResource() } }
        return try MachineIdentity(file: file)
    }

    /// Refuses a machine that cannot be added before anyone compares its words.
    private func take(_ identity: () throws -> MachineIdentity) {
        do {
            lookForRoot()
            let identity = try identity()
            try identity.check(
                against: CeremonyEngine.StoredRecords(in: store), rootExists: rootExists,
                without: newMachine.without)
            newMachine.take(identity)
        } catch {
            lastError = PresentedError(error)
        }
    }

    /// The review of the request with the new machine. Only an identity whose
    /// words were entered makes one. The comparison can take minutes: a machine
    /// that showed its code meanwhile stays in the mesh, as in `answer`.
    func addMachine() {
        guard let compared = newMachine.compared else { return }
        settleAdds()
        do {
            if waitingUnreadable { throw PendingAdds.Failure.unreadable }
            newMachine.without.formIntersection(waiting.map(\.uuid))
            lookForRoot()
            let prepared = try compared.request(
                named: newMachine.name,
                from: CeremonyEngine.StoredRecords(in: store), rootExists: rootExists,
                without: newMachine.without)
            try review(prepared, from: .thisPhone)
            screens = [.newMachine, .review]
        } catch {
            lastError = PresentedError(error)
        }
    }

    enum CodeAnswer { case joined, wrong }

    /// `nil` when the code could not be judged; the error sheet says why.
    func enterCode(_ typed: String, for machine: WaitingMachine) -> CodeAnswer? {
        if rootPublicKeyHex == nil { readRootKey() }
        // The codes wait for the root's key (`PendingAdds.settle`).
        settleAdds()
        do {
            guard let add = try adds.all().first(where: { $0.uuid == machine.uuid }) else {
                // Entered or taken out in another window: nothing waits.
                screens = []
                return nil
            }
            if add.accepts(typed) {
                try adds.remove(add.uuid)
                settleAdds()
                return .joined
            }
            // Until the list is in line with every signed one, a code that is not
            // on it can still be right.
            if let notSettled { throw notSettled }
            if rootPublicKeyHex == nil {
                lastError = PresentedError(message: RootCopy.unreadableKey)
                return nil
            }
            // A list whose files cannot be read is left out there: as long as the
            // newest one's code is not noted, this can be it.
            let judged = newestSigned.map { add.codes[$0] != nil } ?? !add.codes.isEmpty
            guard !judged else { return .wrong }
            // An older list can still be read: then its files are on the screen.
            let hasFiles = waiting.contains { $0.uuid == add.uuid && $0.files != nil }
            lastError = PresentedError(
                message: hasFiles
                    ? AddMachineCopy.cannotCheck(machine.name)
                    : AddMachineCopy.noFiles(machine.name))
        } catch {
            lastError = PresentedError(error)
        }
        return nil
    }

    /// After a request from a file whose review did not open none is open, not
    /// even an earlier one.
    private func refuse(_ error: Error) {
        request = nil
        reviewed = nil
        diff = nil
        recoveredBaseline = nil
        screens = []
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
        // With the blob lost but the anchor surviving, the same seed
        // sign will use drives the diff and the preflight — the
        // recovered tombstones and replay ledger stay visible at
        // import instead of going dark with the blob.
        let recovered =
            records.baseline == nil
            ? CeremonyEngine.recoveryBaseline(
                anchor: records.anchor, confirmedLastSignedEpoch: nil)
            : nil
        let effective = records.baseline ?? recovered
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
        // Nothing throws from here on: a request that is open stays whole.
        reviewed = records
        baseline = records.baseline
        baselineCorrupt = records.record == .unreadable
        recoveredBaseline = recovered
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
        allocatedNewUUIDs = allocated
        // The review asks for no name for the built-in coordinator, so a file's
        // proposal would be recorded unseen.
        editedPetnames = loaded.new.map {
            proxenosRelay?.isCoordinator(
                $0.endpointIDHex, capabilityKey: $0.capabilityPubkeyHex) == true
                ? RelayCopy.coordinatorName : $0.proposedPetname ?? ""
        }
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

    /// A request made here leaves out only machines whose join code was never
    /// entered. It can have been entered since the answer, in this window or in
    /// another, while the request stayed open.
    private func checkWhoIsLeftOut(
        of request: CeremonyRequest, reviewed: CeremonyEngine.StoredRecords
    ) throws {
        guard origin == .thisPhone else { return }
        settleAdds()
        let kept = Set(request.existing.map(\.uuid))
        let leftOut = Set((reviewed.baseline?.members ?? []).map(\.name)).subtracting(kept)
        guard !leftOut.isEmpty else { return }
        if waitingUnreadable { throw PendingAdds.Failure.unreadable }
        guard leftOut.isSubset(of: waiting.map(\.uuid)) else {
            throw CeremonyError.recordsChangedSinceReview
        }
    }

    func approveAndSign() {
        guard let request, let reviewed else { return }
        busy = true
        defer { busy = false }
        let started = Date()
        do {
            try checkWhoIsLeftOut(of: request, reviewed: reviewed)
            // One shared LAContext: a single user-presence evaluation
            // authorizes the whole batch re-mint.
            let context = LAContext()
            context.localizedReason = "Sign the device certs and snapshot"
            // Never made here: a new root would sign for a mesh that does not
            // know it.
            guard let signer = try root.stored(context) else {
                throw CeremonyError.noStoredRoot
            }
            // Before the signing, so that no stop of the app forgets a machine
            // that was signed; a list that cannot take it stops the signing. A
            // request from a file has its machines set up some other way.
            // The relay's coordinator is no machine and never shows a code.
            // Read now: another window can have signed since this model looked, and
            // a signing that `sign` refuses must leave the note as it is.
            let records = try CeremonyEngine.StoredRecords(in: store)
            guard records == reviewed else { throw CeremonyError.recordsChangedSinceReview }
            let hadRelay = proxenosRelay?.isIn(records.baseline) == true
            // Before the signing too: afterwards nothing tells which machines were
            // there first. One that a file brings together with the relay is set up
            // by whoever made that file.
            if !hadRelay, proxenosRelay?.isIn(request) == true {
                try BeforeTheRelay(beside: adds).replace(
                    with: request.existing.filter { !($0.capabilityPubkeyHex ?? "").isEmpty }
                        .map(\.uuid))
            }
            var added: String?
            if origin == .thisPhone, let new = request.new.first,
                !(new.capabilityPubkeyHex ?? "").isEmpty,
                let uuid = allocatedNewUUIDs.first, let epoch = pendingEpoch
            {
                try adds.add(
                    PendingAdd(
                        uuid: uuid, name: editedPetnames.first ?? "",
                        endpointIDHex: new.endpointIDHex, epoch: epoch))
                added = uuid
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
            newMachine = NewMachine()
            settleAdds()
            screens =
                usesRelay && !hadRelay
                ? [.connect] : waiting.filter { $0.uuid == added }.map(Screen.finish)
        } catch {
            // An error of the save can come after the record: the epoch counts.
            signedExports = files.exports()
            settleAdds()
            lastError = PresentedError(error)
        }
    }
}

#Preview {
    ContentView()
}
