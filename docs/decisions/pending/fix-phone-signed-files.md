| Id | Date | Decision |
|---|---|---|
| rr-operator-signed-files-guard-1 | 2026-12-26 | Operator: `SignedFiles.swift` joins the phone's guarded files as the tenth, so a later change to it needs an approval by name; invariants.md and the mesh rules name it and the new count. [§](#rr-operator-signed-files-guard-1--signedfilesswift-becomes-the-tenth-guarded-file) |

### rr-operator-signed-files-guard-1 — SignedFiles.swift becomes the tenth guarded file

- **Date:** 2026-12-26
- **Decided by:** operator
- **Status:** in force
- **Question:** The bounded-egress script lets the phone's ceremony and signing files change only as exact transitions that the operator approved by name. `SignedFiles.swift` came with #1093 and is not on its list, though `CeremonyEngine.sign` asks its `signers()` whether an epoch was signed before. Shall it join the list, and shall invariants.md and the mesh rules say so?
- **Decision:** Yes, in the next phone PR, and one line each in invariants.md and the mesh rules goes from nine to ten.
- **Why:** The reason shown: every later change to the file then needs an approval by name.
- **Supersedes:** none
