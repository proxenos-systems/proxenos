| Id | Date | Decision |
|---|---|---|
| rr-operator-2693-1 | 2026-12-23 | Operator: three texts as shown: a new warning for a relay voucher that cannot be read; `proxd`, `proxenos-ssh`, `proxenos-test-client` and `proxenos-doctor` stop if Windows refuses to limit DLL loading; the invariants name all five Windows programs. [§](#rr-operator-2693-1--three-texts-for-the-windows-programs-and-the-relay-voucher) |
| rr-t9-168-headline-1 | 2026-12-23 | Operator: the short line on DLLs in the VM-backends rules names all five Windows programs, and the file is loaded for their `main.rs` and `build.rs`. [§](#rr-t9-168-headline-1--the-rules-short-line-names-all-five-windows-programs) |
| rr-1059-dll-sentence-2 | 2026-12-23 | Operator: the invariants' paragraph on DLLs also says what `proxd` needs besides the linker flag: `advapi32.dll` loaded late and `cryptbase.dll` by name. [§](#rr-1059-dll-sentence-2--what-proxd-needs-besides-the-linker-flag) |

### rr-operator-2693-1 — three texts for the Windows programs and the relay voucher

- **Date:** 2026-12-23
- **Decided by:** operator
- **Status:** in force
- **Question:** Three texts for `t9/168` and for what the last review of #1046 left, each asked on its own and in the words shown. A: may `proxd`
  warn, on every platform, that the cached relay voucher could not be read and is not used at this start? B: may `proxd`, `proxenos-ssh`,
  `proxenos-test-client` and `proxenos-doctor` stop with an error if Windows refuses to limit DLL loading to the system folder, as the helper
  does? C: may the paragraph of the invariants on the helper's DLLs and programs speak of all five Windows programs?
- **Decision:** Yes to each, as shown. The warnings approved before do not change. What the invariants say of the helper's install commands stays
  word for word.
- **Why:** The reasons shown: for A, until now nothing was logged on macOS and Linux, and on Windows the log did not say that the voucher is not
  used. For B, no program runs without the limit while we say that it has it; against it, on a Windows that refuses, the program does not start at
  all, and by Microsoft's documentation, which we have not measured, no supported Windows does. For C, the rule for the helper does not get weaker.
- **Supersedes:** none

### rr-t9-168-headline-1 — the rule's short line names all five Windows programs

- **Date:** 2026-12-23
- **Decided by:** operator
- **Status:** in force
- **Question:** The invariants' paragraph on DLLs now covers five programs, but its short line in `.claude/rules/vm-backends.md` named the helper alone,
  and that file was not loaded for a change to `proxenos-ssh`, `proxenos-test-client`, `proxenos-doctor` or `proxd`'s `build.rs`. May the line name
  all five, and may seven paths be added to the file's list, both as shown?
- **Decision:** Yes to both, as shown.
- **Why:** The reason shown: a session that edits one of those files saw no short line, or one that limits the rule to the helper.
- **Supersedes:** none

### rr-1059-dll-sentence-2 — what `proxd` needs besides the linker flag

- **Date:** 2026-12-23
- **Decided by:** operator
- **Status:** in force
- **Question:** The invariants' paragraph on DLLs names the linker flag, the manifest and the first call in `main` for all five Windows programs. The
  first Windows run of #1059 showed that `proxd` needs more: it is linked to `advapi32.dll`, which hands a function on to `cryptbase.dll`, and the
  flag does not cover that one. May the paragraph say so in one sentence, as shown?
- **Decision:** Yes, as shown.
- **Why:** The reason shown: without it a reader can take the three measures as enough for every program.
- **Supersedes:** none
