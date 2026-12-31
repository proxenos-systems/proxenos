// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

import SwiftUI

/// A sentence with commands in it, which are set in the code font. Made from
/// pieces and never read as markup: a machine's name stands in some.
struct Sentence: Equatable {
    enum Piece: Equatable { case words(String), code(String) }
    let pieces: [Piece]

    init(_ pieces: Piece...) { self.pieces = pieces }

    var plain: String {
        pieces.map { piece in
            switch piece {
            case .words(let text), .code(let text): return text
            }
        }.joined()
    }

    var text: Text {
        Text(
            pieces.reduce(into: AttributedString()) { sentence, piece in
                switch piece {
                case .words(let text): sentence += AttributedString(text)
                case .code(let text):
                    var code = AttributedString(text)
                    code.inlinePresentationIntent = .code
                    sentence += code
                }
            })
    }
}

/// The words of "Add a machine" (rr-operator-3354).
enum AddMachineCopy {
    static let title = "Add a machine"
    static let explanation =
        "Takes a new machine into your mesh. You compare eight words with it, then sign."
    static func waiting(_ name: String) -> String { "\(name) · waiting for its join code" }

    // MARK: The identity

    static let runIdentity = Sentence(
        .words("On the new machine, stop the Proxenos daemon and run "),
        .code("proxd identity"), .words("."))
    static let whereProxdIs =
        "If the command isn't found, the guide \"Adding a machine\" shows where proxd is."
    static let bringIdentity =
        "It prints one line, the machine's identity, and saves it as the file identity.proxid. "
        + "Bring one of them to this phone, for example by mail or as a message."
    static let identityIsPublic =
        "The identity holds two public keys and the machine's name, nothing secret."
    static let chooseFile = "Choose the file"

    // MARK: The eight words

    static let compareTitle = "Compare the words"
    static let compare =
        "The machine shows eight words under its identity. Enter them here in the same order."
    static let readOnTheMachine =
        "Read them on the machine itself, not in the message that brought the identity."
    static func wordNumber(_ number: Int, of count: Int) -> String { "Word \(number) of \(count)" }
    static let firstLetters = "First letters"
    static let deleteLast = "Delete the last word"
    static let match = "The words match."
    static let noMatch =
        "The words don't match, so nothing was added. Either a word is wrong, or this identity "
        + "is not the one your machine shows."
    static let enterAgain = "Enter the words again"
    static let useAnother = "Use another identity"

    // MARK: The name and the review

    static let name = "Name"
    static let nameIsLocal =
        "The machine proposed this name. You can change it; it stays on this phone."
    static let review = "Review and sign"
    static func words(_ words: String) -> String { "Words: \(words)" }
    static let withoutRelay =
        "Without a relay, your machines reach each other only on the same network."

    // MARK: After signing

    static func finish(_ name: String) -> String { "Finish on \(name)" }
    static func send(_ name: String) -> String { "Send the join files to \(name)." }
    static let shareFiles = "Share the files"
    static let shareText = "Share as text"
    static let filesArePublic =
        "They hold your root's public key and the list of your machines, no secret. A mail or "
        + "message service can keep a copy."
    static func joinWithFiles(_ name: String, listName: String) -> Sentence {
        Sentence(
            .words("On \(name), run "), .code("proxd join root-pub.sec1 \(listName)"),
            .words(" with the two files."))
    }
    static let joinWithText = Sentence(
        .words("Or run "), .code("proxd join -"), .words(" and paste the text."))
    static let typeCharacters = "It asks for 16 characters. Type these:"
    static let neverSend =
        "Read them from this screen. Never send them: they prove to the machine that the files "
        + "came from you."
    static func config(_ name: String) -> String {
        "\(RelayCopy.somethingFirst) If \(name) prints lines for its config.toml, add them. Then "
            + "start the Proxenos daemon."
    }
    static func configWithRelay(_ name: String) -> String {
        "\(RelayCopy.somethingFirst) If \(name) prints lines for its config.toml, add them. Take "
            + "the values to fill in, and any subscription lines, from what your relay's operator "
            + "gives you. Then start the Proxenos daemon."
    }
    static func configOnOthers(_ name: String) -> String {
        "Your mesh has no relay: also add the entry that \(name) prints for itself to "
            + "config.toml on each of your other machines. Then restart the "
            + "Proxenos daemon there."
    }
    static func listOnOthers(_ name: String, listName: String) -> String {
        "Your other machines don't know \(name) yet. On one of them, copy \(listName) over the "
            + "member list it uses now (snapshot.bin in the mesh folder). The others take it "
            + "from there."
    }
    static func enterCode(_ name: String) -> String {
        "\(name) also shows a join code. Enter it here."
    }
    static let joinCode = "Join code"
    static func joined(_ name: String) -> String { "\(name) has joined." }
    static func wrongCode(_ name: String) -> String {
        "This is not the join code of \(name). Check it on the machine."
    }
    static let later = "Later"

    // MARK: Before the next request

    static func question(_ name: String) -> String { "Did \(name) join?" }
    static func neverEntered(_ name: String) -> String {
        "You signed \(name) into your mesh, but its join code was never entered here."
    }
    static let enterItsCode = "Enter its join code"
    static let keepIt = "Keep it"
    static let keepItMeans =
        "It stays in your mesh. You will be asked again before the next request."
    static let takeItOut = "Take it out"
    static let takeItOutMeans =
        "The next list you sign leaves it out. If it did join, it loses its place in your mesh."

    // MARK: What cannot be read or written

    static let waitingUnreadable =
        "The list of machines that wait for their join code can't be read, so no machine can be "
        + "added. Start a new list: the old one stays on this phone, but nothing here asks about "
        + "its machines any more."
    static let startNewList = "Start a new list"
    static let waitingNotSaved =
        "Nothing was signed, because this phone could not save its list of waiting machines. If "
        + "its storage is full, free some space, then try again."
    static let fileUnreadable =
        "This file could not be opened. Save it to Files on this phone and choose it there."
    static func noFiles(_ name: String) -> String {
        "The join files of \(name) are not on this phone any more. Tap \"Renew certificates\" "
            + "and sign: that makes new ones. If the phone asks whether \(name) joined, tap "
            + "\"Keep it\"."
    }
    static func cannotCheck(_ name: String) -> String {
        "This phone can't check the code now, because it can't read the files of the newest list "
            + "it signed. Compare the code with the one on \(name). If it is the same, close the "
            + "app, open it again and type the code once more."
    }
}

extension PendingAdds.Failure: LocalizedError {
    var errorDescription: String? {
        switch self {
        case .unreadable: return AddMachineCopy.waitingUnreadable
        case .notSaved: return AddMachineCopy.waitingNotSaved
        }
    }
}
