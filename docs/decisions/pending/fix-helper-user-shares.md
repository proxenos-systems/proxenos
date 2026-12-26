| Id | Date | Decision |
|---|---|---|
| rr-operator-t6-03-texts-1 | 2026-12-25 | Operator: on Windows a shared folder is served with the rights of the user who runs proxd; what is refused before a start, a small path function of our own, and the texts that say so, in the words shown. [§](#rr-operator-t6-03-texts-1--with-whose-rights-windows-serves-a-shared-folder) |

### rr-operator-t6-03-texts-1 — with whose rights Windows serves a shared folder

- **Date:** 2026-12-25
- **Decided by:** operator
- **Status:** in force
- **Question:** The Windows helper now adds a sandbox's shared folders with the rights of the user who runs proxd, without admin rights (owed t6/03). Four questions and the texts. (1) May a create fail when that user may not open a shared folder, while a folder that they may read but not change can still be shared as writable, with Windows refusing the writes? (2) May the kernel file and the boot disk be checked the same way, and a VM be refused when the user may not open one of them, when its path leads elsewhere, when the user's rights cannot be checked or when proxd does not find the file? (3) May shared folders be refused when proxd itself runs as LocalSystem? (4) proxd has to name the two boot files by their real paths, which Windows gives with a fixed text in front: keep our small function that takes that text off before a drive letter, use the library `dunce`, or do nothing? And may the invariants, the architecture pages, the dated notes, the READMEs, the public pages, the changelog and the app's help text say what was shown for each?
- **Decision:** Yes to the first three; for the fourth, our own function stays; and the texts in the words shown.
- **Why:** The reasons shown. For the function: it handles one fixed text and interprets nothing, and the helper opens the file and compares its path afterwards, so a wrong result is refused and never used. The library knows more special names, but is a new direct dependency and a change to code that is already tested. Doing nothing would hand Windows' VM service a path in a form that no test has shown it takes. For the refusals, the sheet named who meets each one and the way out.
- **Supersedes:** none
