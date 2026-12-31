// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

import SwiftUI
import UniformTypeIdentifiers

struct Note: View {
    let text: String

    init(_ text: String) { self.text = text }

    var body: some View {
        Text(verbatim: text).font(.footnote).foregroundStyle(.secondary)
    }
}

/// A numbered step, with its number beside it at every text size.
struct NumberedStep: View {
    let number: Int
    let sentence: Sentence

    var body: some View {
        HStack(alignment: .firstTextBaseline) {
            Text(verbatim: "\(number).").foregroundStyle(.secondary)
            sentence.text
        }
        .ownHeight()
    }
}

extension View {
    /// The rows of these screens hold commands, words and characters that a
    /// person copies: no added hyphen in any of them (`ApprovalRows`).
    func copiedByHand() -> some View {
        typesettingLanguage(
            Locale.Language(identifier: ApprovalRows.typesettingLanguageIdentifier))
    }
}

/// The first screen's rows: the way to a new machine, and the machines that
/// wait for their join code.
struct AddMachineRows: View {
    let model: CeremonyModel

    var body: some View {
        Group {
            Button {
                model.start(.newMachine(nil))
            } label: {
                Label {
                    Text(verbatim: AddMachineCopy.title)
                } icon: {
                    ApprovalGlyph.addMachine.image
                }
            }
            Note(AddMachineCopy.explanation)
            ForEach(model.waiting) { machine in
                Button {
                    model.screens = [.finish(machine)]
                } label: {
                    Text(verbatim: AddMachineCopy.waiting(machine.name))
                }
            }
            if model.waitingUnreadable {
                Text(verbatim: AddMachineCopy.waitingUnreadable)
                    .font(.footnote)
                    .foregroundStyle(.red)
                Button {
                    model.startNewWaitingList()
                } label: {
                    Text(verbatim: AddMachineCopy.startNewList)
                }
            }
        }
        .copiedByHand()
    }
}

/// "Add a machine", up to its review: the identity, its words, the name.
struct NewMachineView: View {
    @Bindable var model: CeremonyModel
    @State private var showImporter = false

    var body: some View {
        Form { NewMachineRows(model: model, chooseFile: { showImporter = true }) }
            .navigationTitle(
                Text(
                    verbatim: model.newMachine.identity == nil
                        ? AddMachineCopy.title : AddMachineCopy.compareTitle)
            )
            .navigationBarTitleDisplayMode(.inline)
            // Any file: what a mail app made of the name says nothing. The
            // content decides.
            .fileImporter(isPresented: $showImporter, allowedContentTypes: [.data]) {
                model.takeIdentity($0)
            }
    }
}

struct NewMachineRows: View {
    @Bindable var model: CeremonyModel
    let chooseFile: () -> Void

    var body: some View {
        Group {
            if let identity = model.newMachine.identity {
                if model.newMachine.compared != nil {
                    name
                } else if model.newMachine.doesNotMatch {
                    Text(verbatim: AddMachineCopy.noMatch)
                    Button {
                        model.newMachine.enterAgain()
                    } label: {
                        Text(verbatim: AddMachineCopy.enterAgain)
                    }
                    Button {
                        model.newMachine.useAnother()
                    } label: {
                        Text(verbatim: AddMachineCopy.useAnother)
                    }
                } else {
                    WordRows(machine: $model.newMachine, count: identity.words.count)
                }
            } else {
                NumberedStep(number: 1, sentence: AddMachineCopy.runIdentity)
                Note(AddMachineCopy.whereProxdIs)
                NumberedStep(number: 2, sentence: Sentence(.words(AddMachineCopy.bringIdentity)))
                Note(AddMachineCopy.identityIsPublic)
                PasteButton(payloadType: String.self) { texts in
                    if let text = texts.first { model.takeIdentity(text) }
                }
                Button(action: chooseFile) { Text(verbatim: AddMachineCopy.chooseFile) }
            }
        }
        .copiedByHand()
    }

    @ViewBuilder
    private var name: some View {
        Text(verbatim: AddMachineCopy.match)
        LabeledContent {
            TextField(AddMachineCopy.name, text: $model.newMachine.name)
                .autocorrectionDisabled()
                .textInputAutocapitalization(.never)
        } label: {
            Text(verbatim: AddMachineCopy.name)
        }
        Note(AddMachineCopy.nameIsLocal)
        Button {
            model.addMachine()
        } label: {
            Text(verbatim: AddMachineCopy.review)
        }
    }
}

/// The eight words, each picked by its first letters. The phone never shows its
/// own: a person who could read them here would not look at the machine.
private struct WordRows: View {
    @Binding var machine: NewMachine
    let count: Int
    @State private var typed = ""
    @FocusState private var typing: Bool

    var body: some View {
        Text(verbatim: AddMachineCopy.compare)
        Note(AddMachineCopy.readOnTheMachine)
        ForEach(Array(machine.entered.enumerated()), id: \.offset) { index, word in
            HStack(alignment: .firstTextBaseline) {
                Text(verbatim: "\(index + 1).").foregroundStyle(.secondary)
                Text(verbatim: word).monospaced()
            }
        }
        VStack(alignment: .leading, spacing: 4) {
            Text(verbatim: AddMachineCopy.wordNumber(machine.entered.count + 1, of: count))
            TextField(AddMachineCopy.firstLetters, text: $typed)
                .autocorrectionDisabled()
                .textInputAutocapitalization(.never)
                .focused($typing)
                .onSubmit {
                    let words = NewMachine.words(startingWith: typed)
                    // "ten" is a word of its own beside "tennis".
                    if let word = words.count == 1 ? words[0] : words.first(where: isTyped) {
                        enter(word)
                    }
                    typing = true
                }
        }
        ForEach(NewMachine.words(startingWith: typed), id: \.self) { word in
            Button {
                enter(word)
            } label: {
                Text(verbatim: word).monospaced()
            }
        }
        if !machine.entered.isEmpty {
            Button {
                machine.deleteLast()
            } label: {
                Text(verbatim: AddMachineCopy.deleteLast)
            }
        }
    }

    private func isTyped(_ word: String) -> Bool {
        word == typed.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
    }

    private func enter(_ word: String) {
        machine.enter(word)
        typed = ""
    }
}

/// What a person still does once the new machine is signed.
struct FinishView: View {
    let model: CeremonyModel
    let machine: WaitingMachine

    var body: some View {
        Form {
            FinishRows(
                machine: machine, othersToConnect: model.toConnect != nil,
                check: { model.enterCode($0, for: machine) }, later: { model.screens = [] })
        }
        .navigationTitle(Text(verbatim: AddMachineCopy.finish(machine.name)))
        .navigationBarTitleDisplayMode(.inline)
    }
}

struct FinishRows: View {
    /// The steps in order. The config lines and the list on another machine are
    /// steps of their own, so that each can go once nobody does it by hand.
    enum Step: Equatable {
        case send, run, characters, config, listOnOthers, code
        /// With the one file that names the coordinator, in place of the config
        /// lines: the machine finds the relay, and the others get the list there.
        case start

        static func list(for machine: WaitingMachine) -> [Step] {
            guard let files = machine.files else { return [.code] }
            if files.joinFile != nil { return [.send, .run, .characters, .start, .code] }
            return [.send, .run, .characters, .config]
                + (machine.meshHasOthers ? [.listOnOthers] : []) + [.code]
        }
    }

    let machine: WaitingMachine
    /// Whether the first screen has the button that the last line names.
    let othersToConnect: Bool
    let check: (String) -> CeremonyModel.CodeAnswer?
    let later: () -> Void
    @State var typed = ""
    @State var answer: CeremonyModel.CodeAnswer?

    var body: some View {
        Group {
            if answer == .joined {
                Text(verbatim: AddMachineCopy.joined(machine.name))
            } else {
                if let text = machine.withoutFiles { Text(verbatim: text) }
                let steps = Step.list(for: machine)
                ForEach(Array(steps.enumerated()), id: \.offset) { index, step in
                    rows(step, number: index + 1)
                }
                Button(action: later) { Text(verbatim: AddMachineCopy.later) }
            }
        }
        .copiedByHand()
    }

    @ViewBuilder
    private func rows(_ step: Step, number: Int) -> some View {
        switch step {
        case .send:
            if let files = machine.files {
                if let file = files.joinFile {
                    numbered(number, RelayCopy.send(machine.name))
                    ShareJoinFile(file: file)
                    ShareLink(item: files.text) { Text(verbatim: AddMachineCopy.shareText) }
                    Note(RelayCopy.fileIsPublic)
                } else {
                    numbered(number, AddMachineCopy.send(machine.name))
                    ShareLink(items: files.urls) { Text(verbatim: AddMachineCopy.shareFiles) }
                    ShareLink(item: files.text) { Text(verbatim: AddMachineCopy.shareText) }
                    Note(AddMachineCopy.filesArePublic)
                }
            }
        case .run:
            if let file = machine.files?.joinFile {
                NumberedStep(number: number, sentence: RelayCopy.join(machine.name, file: file.name))
            } else if let files = machine.files {
                NumberedStep(
                    number: number,
                    sentence: AddMachineCopy.joinWithFiles(machine.name, listName: files.listName))
            }
            AddMachineCopy.joinWithText.text
        case .characters:
            numbered(number, AddMachineCopy.typeCharacters)
            if let files = machine.files {
                Text(verbatim: files.fingerprint).font(.title.monospaced().bold())
            }
            Note(machine.files?.joinFile == nil ? AddMachineCopy.neverSend : RelayCopy.neverSend)
        case .config:
            numbered(number, machine.configStep)
            if machine.meshHasOthers && !machine.meshHasRelay {
                Note(AddMachineCopy.configOnOthers(machine.name))
            }
        case .start:
            numbered(number, RelayCopy.start(machine.name))
        case .listOnOthers:
            if let files = machine.files {
                numbered(
                    number,
                    AddMachineCopy.listOnOthers(machine.name, listName: files.listName))
            }
        case .code:
            numbered(number, AddMachineCopy.enterCode(machine.name))
            TextField(AddMachineCopy.joinCode, text: $typed)
                .font(.body.monospaced())
                .autocorrectionDisabled()
                .textInputAutocapitalization(.characters)
                .onChange(of: typed) { judge(whole: true) }
                .onSubmit { judge(whole: false) }
            if answer == .wrong { Text(verbatim: AddMachineCopy.wrongCode(machine.name)) }
            if machine.files?.joinFile != nil, othersToConnect { Note(RelayCopy.others) }
        }
    }

    private func numbered(_ number: Int, _ text: String) -> some View {
        NumberedStep(number: number, sentence: Sentence(.words(text)))
    }

    /// While a code is typed it is judged only once it is `whole`.
    private func judge(whole: Bool) {
        answer = nil
        guard !typed.isEmpty, !whole || JoinCode.isWhole(typed) else { return }
        answer = check(typed)
    }
}

/// The question about a machine that has not shown its join code, before the
/// next request.
struct JoinQuestionView: View {
    let model: CeremonyModel

    var body: some View {
        Form {
            // The last answer clears the question while this screen slides away.
            if let machine = model.question?.open.first {
                JoinQuestionRows(model: model, machine: machine)
            }
        }
        .navigationTitle(
            Text(verbatim: AddMachineCopy.question(model.question?.open.first?.name ?? ""))
        )
        .navigationBarTitleDisplayMode(.inline)
    }
}

/// The three answers. A machine can have joined and wait here all the same: a
/// restored backup brings its entry back, and the person may no longer have its
/// code. So "Keep it" is the one that stands out, and "Take it out" comes last.
struct JoinQuestionRows: View {
    let model: CeremonyModel
    let machine: WaitingMachine

    var body: some View {
        Group {
            Text(verbatim: AddMachineCopy.neverEntered(machine.name))
            Button {
                model.enterItsCode()
            } label: {
                Text(verbatim: AddMachineCopy.enterItsCode)
            }
            VStack(alignment: .leading, spacing: 4) {
                Button {
                    model.keepIt()
                } label: {
                    Text(verbatim: AddMachineCopy.keepIt)
                }
                .buttonStyle(.borderedProminent)
                Note(AddMachineCopy.keepItMeans)
            }
            .ownHeight()
            VStack(alignment: .leading, spacing: 4) {
                Button(role: .destructive) {
                    model.takeItOut()
                } label: {
                    Text(verbatim: AddMachineCopy.takeItOut)
                }
                .buttonStyle(.borderless)
                Note(AddMachineCopy.takeItOutMeans)
            }
            .ownHeight()
        }
        .copiedByHand()
    }
}
