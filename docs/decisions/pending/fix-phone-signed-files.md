| Id | Date | Decision |
|---|---|---|
| rr-operator-settle-error-shown-1 | 2026-12-26 | Partly superseded by rr-operator-settle-error-words-1. Operator: the phone app shows the two existing messages about files of an earlier signing also at a start and at an import, and step 4 of the re-root runbook takes them into account; no other words on a screen change. [§](#rr-operator-settle-error-shown-1--the-app-tells-at-once-that-signed-files-could-not-be-moved) |
| rr-operator-settle-error-words-1 | 2026-12-26 | Operator: the phone app tells at a start and at an import also that its list of signed artifacts cannot be read; two messages now open with "Nothing was signed now."; three runbooks and invariants.md follow. [§](#rr-operator-settle-error-words-1--the-app-also-tells-that-its-list-cannot-be-read-and-two-messages-say-now) |
| rr-operator-signed-files-guard-1 | 2026-12-26 | Operator: `SignedFiles.swift` joins the phone's guarded files as the tenth, so a later change to it needs an approval by name; invariants.md and the mesh rules name it and the new count. [§](#rr-operator-signed-files-guard-1--signedfilesswift-becomes-the-tenth-guarded-file) |

### rr-operator-settle-error-shown-1 — the app tells at once that signed files could not be moved

- **Date:** 2026-12-26
- **Decided by:** operator
- **Status:** partly superseded by rr-operator-settle-error-words-1
- **Question:** When files of an earlier signing cannot be moved to the list of signed artifacts, or cannot be removed, the app says so only at the next signing. Shall it show the same two messages also at a start and at an import? And shall step 4 of the re-root runbook, which says when to make a fresh request, first ask that the app does not say that its files could not be moved?
- **Decision:** Yes to both, with no new words on a screen.
- **Why:** The reason shown: at a start and at an import the app throws the error away today.
- **Supersedes:** none

### rr-operator-settle-error-words-1 — the app also tells that its list cannot be read, and two messages say "now"

- **Date:** 2026-12-26
- **Decided by:** operator
- **Status:** in force
- **Question:** The review of #1101 found three gaps. A list of signed artifacts that cannot be read is shown as an empty one at a start and at an import. At a start, "Nothing was signed." can stand there though the phone has recorded an epoch as signed. And the three runbooks that send the operator to a fresh request name only one of the app's messages. Shall the app show its message about the list at those two moments too, shall that message and the one about files that could not be removed say "Nothing was signed now.", which changes the guarded `SignedFiles.swift`, and shall the three runbooks and invariants.md follow?
- **Decision:** Yes to all of it.
- **Why:** The reason shown: the runbooks take the app's silence to mean that the files are gone.
- **Supersedes:** rr-operator-settle-error-shown-1 (in part: two messages at those moments, and no other words on a screen)

### rr-operator-signed-files-guard-1 — SignedFiles.swift becomes the tenth guarded file

- **Date:** 2026-12-26
- **Decided by:** operator
- **Status:** in force
- **Question:** The bounded-egress script lets the phone's ceremony and signing files change only as exact transitions that the operator approved by name. `SignedFiles.swift` came with #1093 and is not on its list, though `CeremonyEngine.sign` asks its `signers()` whether an epoch was signed before. Shall it join the list, and shall invariants.md and the mesh rules say so?
- **Decision:** Yes, in the next phone PR, and one line each in invariants.md and the mesh rules goes from nine to ten.
- **Why:** The reason shown: every later change to the file then needs an approval by name.
- **Supersedes:** none
