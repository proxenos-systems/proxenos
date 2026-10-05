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
    /// never guesses an epoch. Between the two sits recovery: the blob is
    /// lost but the tamper-guard anchor survived, so the records were
    /// rebuilt from it — the epoch needs no manual entry (the anchor is
    /// authoritative from below), only an explicit acknowledgment.
    @ViewBuilder
    private var baselineStatus: some View {
        // The restore-reconciliation banner (session H) renders ABOVE the
        // baseline branches — it is orthogonal to them: an intact-looking
        // baseline is exactly what a same-device restore leaves behind.
        // The engine refuses to sign until the typed epoch is supplied;
        // this surface mirrors the loss path's field + explicit toggle.
        if model.restoreReconciliationNeeded {
            Label {
                Text(
                    """
                    This phone's ceremony records exist, but their restore \
                    witness is missing — the phone was likely RESTORED from a \
                    backup (or its passcode was removed). Restored records can \
                    be stale, and a stale baseline also means stale tombstones \
                    and a stale grant record. Read the fleet's \
                    currently-installed epoch from the Fleet pane of a seat \
                    you trust — and its installed grant-set seq from the \
                    Grants pane (0 if no set is installed) — and enter both \
                    below — the app never guesses.
                    """
                )
            } icon: {
                Image(systemName: "exclamationmark.arrow.trianglehead.2.clockwise.rotate.90")
                    .foregroundStyle(.red)
            }
            .font(.callout.bold())

            TextField(
                "Fleet's installed epoch (from a seat you trust)",
                text: $model.confirmedInstalledText
            )
            .keyboardType(.numberPad)
            .font(.body.monospaced())

            TextField(
                "Fleet's installed grant-set seq (0 if none)",
                text: $model.confirmedGrantSeqText
            )
            .keyboardType(.numberPad)
            .font(.body.monospaced())

            Toggle(isOn: $model.restoreConfirmed) {
                Text(
                    "I read both numbers from a seat I trust, not from this request"
                )
                .font(.footnote)
            }
        }
        if let baseline = model.baseline {
            Text(
                "Baseline: epoch \(baseline.lastSignedEpoch), "
                    + "\(baseline.members.count) members — will sign epoch "
                    + "\(baseline.lastSignedEpoch + 1)"
            )
            .font(.footnote)
            .foregroundStyle(.secondary)
        } else if let recovered = model.recoveredBaseline {
            // Typed as String outside `Text(...)`: inside the initializer's
            // overload set, Swift 6.4 (Xcode 27) gives up type-checking this
            // concatenation. The String init keeps it verbatim, as before.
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
            Label {
                Text(recoveredSummary)
            } icon: {
                Image(systemName: "exclamationmark.triangle.fill")
                    .foregroundStyle(.orange)
            }
            .font(.callout.bold())

            Toggle(isOn: $model.lossConfirmed) {
                Text(
                    "I understand this ceremony signs epoch "
                        + "\(recovered.lastSignedEpoch + 1) from the recovered records"
                )
                .font(.footnote)
            }
        } else {
            Label {
                Text(
                    model.baselineCorrupt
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

            TextField(
                "Last-signed grant-set seq (0 only if none was ever signed)",
                text: $model.confirmedLastGrantSeqText
            )
            .keyboardType(.numberPad)
            .font(.body.monospaced())

            Toggle(isOn: $model.lossConfirmed) {
                Text(
                    "I verified the last-signed epoch and grant-set seq independently"
                )
                .font(.footnote)
            }
        }
    }

    /// The operator's local display name for an identity: the petname
    /// map's entry, else the trailing uuid fragment. Naming comes from
    /// THIS side, never the wire.
    private func displayName(_ uuid: String) -> String {
        model.baseline?.petnames?[uuid] ?? "…\(uuid.suffix(12))"
    }

    /// The identity detail line: uuid fragment + confirmation words (the
    /// human cross-surface check; absent for a transition-era name-shaped
    /// identifier, which has no canonical words).
    private func identityDetail(_ uuid: String) -> String {
        let words = DeviceIdentity.confirmationWords(uuid).map { " · \($0)" } ?? ""
        return "…\(uuid.suffix(12))\(words)"
    }

    @ViewBuilder
    private var diffRows: some View {
        // The refusals the engine will enforce, shown at import — a loud
        // banner naming the rollback or the refused identity, never a
        // quietly-adjusted ceremony. Signing stays disabled.
        ForEach(model.preflightRefusals, id: \.self) { refusal in
            Label {
                Text(refusal).font(.callout.bold())
            } icon: {
                Image(systemName: "xmark.octagon.fill").foregroundStyle(.red)
            }
        }
        if let diff = model.diff {
            if !diff.hasChanges {
                Text(
                    "Membership and relay ceiling unchanged — a re-mint refreshing "
                        + "validity windows.")
                    .font(.footnote)
                    .foregroundStyle(.secondary)
            }
            ForEach(diff.newMembers) { row in
                newMemberRow(row)
            }
            ForEach(diff.removed) { member in
                memberRow(
                    "−", displayName(member.name), identityDetail(member.name), .red)
            }
            ForEach(diff.keyChanged, id: \.uuid) { change in
                VStack(alignment: .leading, spacing: 2) {
                    memberRow(
                        "~", displayName(change.uuid),
                        "\(change.oldEndpointIDHex.prefix(8))… → \(change.newEndpointIDHex.prefix(8))…",
                        .orange)
                    keyBindingWordsRows(uuid: change.uuid)
                }
            }
            ForEach(diff.capabilityKeyChanged, id: \.uuid) { change in
                VStack(alignment: .leading, spacing: 2) {
                    capabilityRow(change)
                    keyBindingWordsRows(uuid: change.uuid)
                }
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
        // The grant-plane block (Chunk E): third in the screen order —
        // Membership → Relays → Grant plane.
        if let grantDiff = model.grantDiff {
            grantPlaneRows(grantDiff)
        }
    }

    /// The grant-plane approval sections: set-level rows (seq from the
    /// phone's baseline, cadence, the affirmative fleet-scope row), then
    /// REVOKED first and always expanded, REISSUED (a revoked and an added
    /// record paired, gortyn/6.3), ADDED, CHANGED with field-level old → new
    /// sub-rows, and the collapsed unchanged count. Op `none` renders the
    /// one untouched line.
    @ViewBuilder
    private func grantPlaneRows(_ grantDiff: GrantDiff) -> some View {
        if let change = grantDiff.change {
            Text(GrantDiff.seqRow(oldSeq: change.oldSeq, newSeq: change.newSeq))
                .font(.callout.bold())
            Text(GrantDiff.cadenceRow(change.refreshIntervalSecs))
                .font(.footnote)
                .foregroundStyle(.secondary)
            Text(GrantDiff.scopeRow)
                .font(.footnote)
                .foregroundStyle(.secondary)
            if grantDiff.inventoryRebuilt {
                Label {
                    Text(GrantDiff.rebuiltBanner).font(.callout.bold())
                } icon: {
                    Image(systemName: "exclamationmark.triangle.fill")
                        .foregroundStyle(.orange)
                }
            }
            if change.revokesEverything {
                // The third leg of the revocation triple-loudness — the
                // ENGINE refuses without it; this is its UI half.
                Toggle(isOn: $model.revokeAllAcknowledged) {
                    Text(
                        grantDiff.inventoryRebuilt
                            ? "I understand this ceremony revokes EVERY standing grant "
                                + "(the rebuilt inventory cannot show the prior count) — "
                                + "fleet-wide revocation by omission"
                            : "I understand this ceremony revokes EVERY standing grant "
                                + "(\(change.revoked.count)) — fleet-wide revocation "
                                + "by omission")
                    .font(.footnote.bold())
                }
            }
            if !change.revoked.isEmpty {
                Label {
                    Text(GrantDiff.revokedHeader(change.revoked.count))
                        .font(.callout.bold())
                } icon: {
                    Image(systemName: "xmark.octagon.fill").foregroundStyle(.red)
                }
                ForEach(change.revoked) { record in
                    grantCard(
                        record, marker: "−", color: .red,
                        newUsers: [], previouslyRevokedAtSeq: nil)
                }
            }
            if !change.reissued.isEmpty {
                // One card per pair (decision 11): the new record in full,
                // then the old → new id, window and budget.
                Text(GrantDiff.reissuedHeader(change.reissued.count)).font(.callout.bold())
                ForEach(change.reissued) { row in
                    VStack(alignment: .leading, spacing: 4) {
                        grantCard(
                            row.new, marker: "↻", color: .blue,
                            newUsers: change.newUserIdentifiers,
                            previouslyRevokedAtSeq: row.previouslyRevokedAtSeq)
                        ForEach(row.fieldChanges, id: \.field) { fieldChange in
                            Text(
                                "\(fieldChange.field): \(fieldChange.old) → "
                                    + "\(fieldChange.new)")
                            .font(.footnote.monospaced())
                            .foregroundStyle(.blue)
                        }
                    }
                }
            }
            if !change.added.isEmpty {
                Text(GrantDiff.addedHeader(change.added.count)).font(.callout.bold())
                ForEach(change.added) { row in
                    grantCard(
                        row.record, marker: "+", color: .green,
                        newUsers: change.newUserIdentifiers,
                        previouslyRevokedAtSeq: row.previouslyRevokedAtSeq)
                }
            }
            if !change.changed.isEmpty {
                Text(GrantDiff.changedHeader(change.changed.count)).font(.callout.bold())
                ForEach(change.changed) { row in
                    VStack(alignment: .leading, spacing: 4) {
                        grantCard(
                            row.new, marker: "~", color: .orange,
                            newUsers: change.newUserIdentifiers,
                            previouslyRevokedAtSeq: nil)
                        ForEach(row.fieldChanges, id: \.field) { fieldChange in
                            Text(
                                "\(fieldChange.field): \(fieldChange.old) → "
                                    + "\(fieldChange.new)")
                            .font(.footnote.monospaced())
                            .foregroundStyle(.orange)
                        }
                    }
                }
            }
            if !change.unchanged.isEmpty {
                Text("\(change.unchanged.count) grants unchanged")
                    .font(.footnote)
                    .foregroundStyle(.secondary)
            }
        } else {
            Text(GrantDiff.untouchedRow)
                .font(.footnote)
                .foregroundStyle(.secondary)
        }
    }

    /// One grant card: the canonical rows from the view-model, styled by
    /// emphasis — the dynamic-pointer row deliberately unlike any list
    /// row, the `ANY …` badges amber.
    private func grantCard(
        _ record: GrantBaselineRecord, marker: String, color: Color,
        newUsers: Set<String>, previouslyRevokedAtSeq: UInt64?
    ) -> some View {
        let effective = model.baseline ?? model.recoveredBaseline
        let card = GrantCard(
            record: record,
            naming: GrantNaming(petnames: effective?.petnames ?? [:]),
            isNewUser: newUsers.contains(record.subjectUser),
            previouslyRevokedAtSeq: previouslyRevokedAtSeq)
        return HStack(alignment: .firstTextBaseline) {
            Text(marker)
                .font(.body.monospaced().bold())
                .foregroundStyle(color)
            VStack(alignment: .leading, spacing: 2) {
                ForEach(Array(card.rows.enumerated()), id: \.offset) { _, row in
                    grantCardRow(row)
                }
            }
        }
    }

    @ViewBuilder
    private func grantCardRow(_ row: GrantCard.Row) -> some View {
        switch row.emphasis {
        case .plain:
            Text("\(row.label): \(row.value)").font(.footnote)
        case .monospace:
            Text("\(row.label): \(row.value)").font(.footnote.monospaced())
        case .monospaceNonASCII:
            // The verbatim value stays readable; every non-ASCII scalar
            // is painted the alarm color so the unusual characters are
            // visible IN PLACE (the exact-scalars warning row follows).
            Text(highlightingNonASCII(row.value, prefix: "\(row.label): "))
                .font(.footnote.monospaced())
        case .badge:
            Text(row.value)
                .font(.caption.bold())
                .padding(.horizontal, 6)
                .padding(.vertical, 2)
                .background(Capsule().fill(Color.blue.opacity(0.15)))
        case .anyBadge:
            Text(row.value)
                .font(.caption.bold())
                .foregroundStyle(.orange)
                .padding(.horizontal, 6)
                .padding(.vertical, 2)
                .background(Capsule().fill(Color.orange.opacity(0.15)))
        case .dynamicPointer:
            Text(row.value)
                .font(.footnote.bold())
                .foregroundStyle(.purple)
                .padding(6)
                .background(
                    RoundedRectangle(cornerRadius: 6).fill(Color.purple.opacity(0.12)))
        case .warning:
            Label {
                Text(row.value).font(.footnote.bold())
            } icon: {
                Image(systemName: "exclamationmark.triangle.fill")
                    .foregroundStyle(.orange)
            }
        case .fingerprint:
            // Each chunk is one unbreakable Text: the line wraps between
            // chunks, and the gaps are layout, never a drawn character.
            HStack(alignment: .firstTextBaseline, spacing: 4) {
                Text("\(row.label):").font(.footnote.monospaced())
                ChunkFlow(spacing: 5) {
                    ForEach(
                        Array(GrantCard.fingerprintChunks(row.value).enumerated()),
                        id: \.offset
                    ) { _, chunk in
                        Text(chunk)
                            .font(.footnote.monospaced())
                            .lineLimit(1)
                            .fixedSize()
                    }
                }
            }
        }
    }

    /// The 8-word key-binding words on a key-change row (Chunk E): the
    /// old pair above the new — the operator compares the seat-side
    /// rendering against what this ceremony signs.
    @ViewBuilder
    private func keyBindingWordsRows(uuid: String) -> some View {
        let old = (model.baseline?.members.first { $0.name == uuid }).flatMap {
            pairWords(endpointHex: $0.endpointIDHex, capabilityHex: $0.capabilityPubkeyHex)
        }
        let new = (model.request?.existing.first { $0.uuid == uuid }).flatMap {
            pairWords(endpointHex: $0.endpointIDHex, capabilityHex: $0.capabilityPubkeyHex)
        }
        if let old {
            Text("was: \(old)")
                .font(.caption.monospaced())
                .foregroundStyle(.secondary)
        }
        if let new {
            Text("now: \(new)")
                .font(.caption.monospaced())
        }
    }

    private func pairWords(endpointHex: String, capabilityHex: String?) -> String? {
        guard let capabilityHex,
            let endpoint = Data(hexString: endpointHex),
            let capability = Data(hexString: capabilityHex)
        else { return nil }
        return DeviceIdentity.keyBindingWords(
            endpointID: endpoint, capabilityPubkey: capability)
    }

    /// The verbatim value with every non-ASCII scalar in the alarm
    /// color — the characters stay in place, the color says exactly
    /// which ones are unusual.
    private func highlightingNonASCII(_ value: String, prefix: String) -> AttributedString {
        var result = AttributedString(prefix)
        for scalar in value.unicodeScalars {
            var piece = AttributedString(String(scalar))
            if !(0x20...0x7E).contains(scalar.value) {
                piece.foregroundColor = .red
            }
            result += piece
        }
        return result
    }

    /// One enrolling member (gortyn/1.1): the identity THIS phone
    /// allocated (uuid + confirmation words — what approval binds), the
    /// key-continuity marker (a re-enrollment reads as one; foreign keys
    /// read as a LOUD genuine addition), the editable petname proposal
    /// (the composer's untrusted suggestion), and the collision flag
    /// naming a prior bearer when the proposal is already taken.
    private func newMemberRow(_ row: MembershipDiff.NewRow) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack(alignment: .firstTextBaseline) {
                Text("+")
                    .font(.body.monospaced().bold())
                    .foregroundStyle(
                        row.continuityOfUUID == nil ? Color.green : Color.blue)
                VStack(alignment: .leading) {
                    if let prior = row.continuityOfUUID {
                        Label(
                            "Re-enrollment of \(displayName(prior)) — same keys, "
                                + "fresh identity",
                            systemImage: "arrow.triangle.2.circlepath")
                        .font(.callout)
                    } else {
                        Label(
                            "New machine — keys match no current member",
                            systemImage: "plus.circle.fill")
                        .font(.callout.bold())
                    }
                    if row.index < model.allocatedNewUUIDs.count {
                        let uuid = model.allocatedNewUUIDs[row.index]
                        Text("Will enroll as \(identityDetail(uuid))")
                            .font(.footnote.monospaced())
                            .foregroundStyle(.secondary)
                    }
                    Text("endpoint \(row.endpointIDHex.prefix(8))…")
                        .font(.footnote.monospaced())
                        .foregroundStyle(.secondary)
                }
            }
            if row.index < model.editedPetnames.count {
                TextField(
                    "Petname (your local name — optional)",
                    text: $model.editedPetnames[row.index]
                )
                .font(.body.monospaced())
                .autocorrectionDisabled()
                .textInputAutocapitalization(.never)
            }
            if let collision = row.petnameCollision {
                Label {
                    Text(
                        "Proposed name “\(collision.petname)” is already borne by "
                            + (collision.isTombstone
                                ? "RETIRED member " : "current member ")
                            + identityDetail(collision.uuid)
                            + " — legitimate if intended (e.g. odin-old beside odin); "
                            + "edit above otherwise.")
                    .font(.footnote)
                } icon: {
                    Image(systemName: "person.crop.circle.badge.questionmark")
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
                        ? "\(displayName(change.uuid)) — capability key added"
                        : "\(displayName(change.uuid)) — capability key changed")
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
                // The counts ride the button (the revocation
                // triple-loudness's second leg).
                Label(
                    GrantDiff.approveTitle(epoch: epoch, diff: model.grantDiff),
                    systemImage: "signature")
            }
            .disabled(
                model.busy || !model.rootExists || !model.lossPathSatisfied
                    || !model.reconciliationSatisfied
                    || !model.revokeAllSatisfied
                    || !model.preflightRefusals.isEmpty)
        }
    }
}

/// Left-to-right flow that wraps only BETWEEN its children, each placed at
/// its own ideal size: a fingerprint chunk is never split, so no line break
/// (and no hyphen iOS would draw at one) can fall inside it.
struct ChunkFlow: Layout {
    var spacing: CGFloat = 5
    var lineSpacing: CGFloat = 2

    /// Each child's origin and the whole extent, for a given width.
    private func arrange(_ sizes: [CGSize], width: CGFloat) -> (origins: [CGPoint], size: CGSize) {
        var origins: [CGPoint] = []
        var x: CGFloat = 0
        var y: CGFloat = 0
        var lineHeight: CGFloat = 0
        var widest: CGFloat = 0
        for size in sizes {
            if x > 0, x + spacing + size.width > width {
                y += lineHeight + lineSpacing
                x = 0
                lineHeight = 0
            }
            if x > 0 { x += spacing }
            origins.append(CGPoint(x: x, y: y))
            x += size.width
            lineHeight = max(lineHeight, size.height)
            widest = max(widest, x)
        }
        return (origins, CGSize(width: widest, height: y + lineHeight))
    }

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        arrange(
            subviews.map { $0.sizeThatFits(.unspecified) },
            width: proposal.width ?? .infinity
        ).size
    }

    func placeSubviews(
        in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()
    ) {
        let sizes = subviews.map { $0.sizeThatFits(.unspecified) }
        let origins = arrange(sizes, width: bounds.width).origins
        for (index, subview) in subviews.enumerated() {
            subview.place(
                at: CGPoint(x: bounds.minX + origins[index].x, y: bounds.minY + origins[index].y),
                proposal: ProposedViewSize(sizes[index]))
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
    /// The anchor-seeded rebuild standing in when the baseline blob is
    /// corrupt or missing — DISPLAY-ONLY: sign re-derives the same seed
    /// from the store itself, so no UI state reaches the engine.
    var recoveredBaseline: Baseline?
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
    /// installed grant-set seq, read from a trusted seat's Grants pane —
    /// 0 when no set is installed. The engine demands BOTH numbers in
    /// the witness-absent state.
    var confirmedGrantSeqText = ""
    var restoreConfirmed = false
    var signedExports: [SignedExport] = SignedExport.loadAll()
    var status: String?
    var lastError: String?
    var busy = false

    private let store: BaselineStore = KeychainBaselineStore()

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
            // A REGRESSED baseline propagates out of the do/catch below —
            // it is present-but-backwards, an identity event that blocks
            // the import entirely, never a loss path.
            // With the blob lost but the anchor surviving, the same seed
            // sign will use drives the diff and the preflight — the
            // recovered tombstones and replay ledger stay visible at
            // import instead of going dark with the blob.
            recoveredBaseline =
                baseline == nil
                ? CeremonyEngine.recoveryBaseline(
                    anchor: store.recoveryAnchor(), confirmedLastSignedEpoch: nil)
                : nil
            let effective = baseline ?? recoveredBaseline
            request = loaded
            diff = MembershipDiff.compute(
                baseline: effective?.members ?? [],
                baselinePetnames: effective?.petnames,
                baselineTombstones: effective?.tombstones,
                baselineRelays: effective?.relays,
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
            witnessIntact = store.restoreWitnessPresent()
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
        } catch {
            request = nil
            diff = nil
            recoveredBaseline = nil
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
            // Bind EXACTLY the identities and petnames the diff showed:
            // the import-time allocations and the operator's (possibly
            // edited) proposals — an emptied field means "no petname".
            let artifacts = try CeremonyEngine.sign(
                request: request,
                signer: signer,
                store: store,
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

            // Persist under Documents (future/0044): a durable export per
            // epoch, never the purgeable tmp dir, never import-clobbered.
            // The grant set — public authorization metadata, never secrets
            // (ADR 0029 d9) — exports beside the snapshot.
            let dir = SignedExport.directory(forEpoch: artifacts.epoch)
            try FileManager.default.createDirectory(
                at: dir, withIntermediateDirectories: true)
            try artifacts.rootPublicKeyX963.write(
                to: dir.appendingPathComponent("root-pub.sec1"))
            try artifacts.snapshot.write(
                to: dir.appendingPathComponent("snapshot-\(artifacts.epoch).bin"))
            if let grantSet = artifacts.grantSet, let seq = artifacts.grantSetSeq {
                try grantSet.write(
                    to: dir.appendingPathComponent("grant-set-\(seq).bin"))
            }
            signedExports = SignedExport.loadAll()
            let elapsed = Date().timeIntervalSince(started)
            let grantSuffix = artifacts.grantSetSeq.map { " + grant set seq \($0)" } ?? ""
            status = String(
                format: "Signed epoch %llu: %d certs + the snapshot%@ in %.1f s",
                artifacts.epoch, artifacts.certCount, grantSuffix, elapsed)
            rootExists = true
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
            lastError = presentableDescription(error)
        }
    }
}

#Preview {
    ContentView()
}
