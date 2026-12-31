// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

import SwiftUI

/// The words of "Add the managed relay".
enum RelayCopy {
    static let add = "Add the managed relay"
    static let addMeans = "Your machines can then reach each other from different networks."
    static let inTheMesh = "Your mesh already uses the managed relay."

    // MARK: Before the review

    static let whoRunsIt = "Proxenos Systems PBC operates this relay."
    static let whatItGets =
        "The relay gets the random ids and public keys of your machines, the end dates of their "
        + "certificates, and your root's public key. It also gets the names and addresses of all "
        + "relays in your mesh, and which kinds of service each machine offers to the others, for "
        + "example that it serves AI models. It does not get the names of your machines or of "
        + "your models."
    static let why =
        "The relay uses the ids, the keys and the end dates to check that you approved each "
        + "machine of your mesh on this phone."
    static let whatItSees =
        "The relay also sees the network address of each machine, when the machine connects, and "
        + "which machines send data to each other through the relay."
    static let cannotRead = "It cannot read what your machines send to each other."
    static let secondService =
        "Each machine asks a second service of Proxenos Systems PBC for access to the relay. "
        + "That service gets your root's public key and the network address of the machine."
    static let access =
        "Your mesh needs access to the relay. In the beta, we add the access after you sign. "
        + "Connect your machines after that."

    // MARK: The review

    /// The local name of the coordinator's entry.
    static let coordinatorName = "Managed relay"
    static let coordinator = "Add the relay's coordinator"
    static let coordinatorMeans =
        "The coordinator helps your machines find each other and get the newest list. It can do "
        + "nothing else in your mesh."
    static let coordinatorIsKnown =
        "This app has the coordinator's id built in. You do not need to compare it."

    /// The whole id, so that a person who wants to compare it can.
    static func grouped(_ idHex: String) -> String {
        var groups: [Substring] = []
        var rest = idHex[...]
        while !rest.isEmpty {
            groups.append(rest.prefix(4))
            rest = rest.dropFirst(4)
        }
        return groups.joined(separator: " ")
    }

    // MARK: After signing

    static let connect = "Connect your machines"
    static let added = "The relay is in your mesh."
    static let waitForAccess =
        "Before you connect a machine, wait until we tell you that the access is there."
    static let addFirst = "Now add your first machine."
    static let notYet =
        "The machines that you added before the relay do not use it yet. Do these steps for them."
    static func listOnOne(_ listName: String) -> String {
        "On one of these machines, copy \(listName) over the member list that it uses now "
            + "(snapshot.bin in the mesh folder). The other machines get the new list from it."
    }
    static let shareList = "Share the member list"
    static let sendToEach = "Send the join file to each of these machines."
    static let shareFile = "Share the join file"
    static func joinOnEach(_ file: String) -> Sentence {
        Sentence(
            .words("On each machine, stop the Proxenos daemon. Then run "),
            .code("proxd join \(file)"), .words("."))
    }
    /// `proxd join` can refuse, or leave the settings to the person: it says why,
    /// and what to do.
    private static let somethingFirst =
        "If proxd join tells you to do something else first, do that."
    static let startOnEach =
        "\(somethingFirst) Then start the Proxenos daemon again. You do not need the join code "
        + "that the machine shows."
    static let olderWaits =
        "A machine that still waits for its join code has its own steps. Tap it on the first "
        + "screen."
    static let noFiles =
        "This phone cannot read its newest list or its root key. Close the app and open it again. "
        + "If that does not help, tap \"\(ApprovalShortCopy.renew)\" and sign: that makes new "
        + "files."

    // MARK: "Finish on" with the join file

    static func send(_ name: String) -> String { "Send the join file to \(name)." }
    static let fileIsPublic =
        "The file holds your root's public key and the list of your machines. It holds no "
        + "secret. A mail or message service can keep a copy."
    static func join(_ name: String, file: String) -> Sentence {
        Sentence(.words("On \(name), run "), .code("proxd join \(file)"), .words("."))
    }
    static let neverSend =
        "Read them from this screen. Never send them: they prove to the machine that the file "
        + "came from you."
    static func start(_ name: String) -> String {
        "\(somethingFirst) Then start the Proxenos daemon on \(name)."
    }
    static let others =
        "If one of your other machines does not use the relay yet, tap \"\(connect)\" on the "
        + "first screen."

    // MARK: Refusals

    static let noRoot = "Create your root first. The root signs the relay into your mesh."
    static let noMemberList =
        "This phone cannot read its record of your machines, or has none. It cannot add the "
        + "relay. This phone can sign only an all-new request (an identity reset)."
    static let notNoted =
        "Nothing was signed, because this phone could not save which machines were in your mesh "
        + "before the relay. If its storage is full, free some space, then try again."
    static func nameTaken(_ name: String) -> String {
        "Your mesh has another relay with the name \(name). Remove that relay first, with a "
            + "request from a computer."
    }
}

extension BeforeTheRelay.NotSaved: LocalizedError {
    var errorDescription: String? { RelayCopy.notNoted }
}

/// The first screen's way to the relay, in a build that offers it.
struct RelayRows: View {
    let model: CeremonyModel

    var body: some View {
        if model.proxenosRelay != nil {
            Group {
                if model.usesRelay {
                    Text(verbatim: RelayCopy.inTheMesh)
                    if model.toConnect != nil {
                        Button {
                            model.screens = [.connect]
                        } label: {
                            Text(verbatim: RelayCopy.connect)
                        }
                    }
                } else {
                    Button {
                        model.start(.relay)
                    } label: {
                        Label {
                            Text(verbatim: RelayCopy.add)
                        } icon: {
                            ApprovalGlyph.relay.image
                        }
                    }
                    Note(RelayCopy.addMeans)
                }
            }
            .labelStyle(.reviewRow)
            .copiedByHand()
        }
    }
}

/// What the relay gets and sees, before the review opens.
struct AddRelayView: View {
    let model: CeremonyModel
    let without: Set<String>

    var body: some View {
        Form { AddRelayRows { model.addRelay(without: without) } }
            .navigationTitle(Text(verbatim: RelayCopy.add))
            .navigationBarTitleDisplayMode(.inline)
    }
}

struct AddRelayRows: View {
    let review: () -> Void

    var body: some View {
        Group {
            ForEach(
                [
                    RelayCopy.whoRunsIt, RelayCopy.whatItGets, RelayCopy.why,
                    RelayCopy.whatItSees, RelayCopy.cannotRead, RelayCopy.secondService,
                    RelayCopy.access,
                ], id: \.self
            ) { Text(verbatim: $0) }
            Button(action: review) { Text(verbatim: AddMachineCopy.review) }
        }
        .copiedByHand()
    }
}

/// What is left to do once the relay is in the mesh.
struct ConnectView: View {
    let model: CeremonyModel

    var body: some View {
        Form {
            ConnectRows(
                toConnect: model.toConnect, olderWaits: model.olderWaits,
                addFirst: model.meshHasMachines ? nil : { model.start(.newMachine(nil)) })
        }
        .navigationTitle(Text(verbatim: RelayCopy.connect))
        .navigationBarTitleDisplayMode(.inline)
    }
}

struct ConnectRows: View {
    let toConnect: CeremonyModel.ToConnect?
    let olderWaits: Bool
    /// `nil` when the mesh has a machine already.
    let addFirst: (() -> Void)?

    var body: some View {
        Group {
            Text(verbatim: RelayCopy.added)
            Text(verbatim: RelayCopy.waitForAccess)
            if let toConnect {
                if let files = toConnect.files, let file = files.joinFile {
                    Text(verbatim: RelayCopy.notYet)
                    step(1, RelayCopy.listOnOne(files.listName))
                    if let list = files.urls.first(where: { $0.lastPathComponent == files.listName })
                    {
                        ShareLink(item: list) { Text(verbatim: RelayCopy.shareList) }
                    }
                    step(2, RelayCopy.sendToEach)
                    ShareJoinFile(file: file)
                    Note(RelayCopy.fileIsPublic)
                    NumberedStep(number: 3, sentence: RelayCopy.joinOnEach(file.name))
                    step(4, AddMachineCopy.typeCharacters)
                    Text(verbatim: files.fingerprint).font(.title.monospaced().bold())
                    Note(RelayCopy.neverSend)
                    step(5, RelayCopy.startOnEach)
                } else {
                    Text(verbatim: RelayCopy.noFiles)
                }
            } else if let addFirst {
                Text(verbatim: RelayCopy.addFirst)
                Button(action: addFirst) { Text(verbatim: AddMachineCopy.title) }
            }
            if olderWaits { Text(verbatim: RelayCopy.olderWaits) }
        }
        .copiedByHand()
    }

    private func step(_ number: Int, _ text: String) -> some View {
        NumberedStep(number: number, sentence: Sentence(.words(text)))
    }
}

struct ShareJoinFile: View {
    let file: JoinFile

    var body: some View {
        ShareLink(item: file, preview: SharePreview(file.name)) {
            Text(verbatim: RelayCopy.shareFile)
        }
    }
}
