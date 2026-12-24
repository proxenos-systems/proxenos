| Id | Date | Decision |
|---|---|---|
| rr-operator-2693-1 | 2026-12-23 | Operator: three texts as shown: a new warning for a relay voucher that cannot be read; `proxd`, `proxenos-ssh`, `proxenos-test-client` and `proxenos-doctor` stop if Windows refuses to limit DLL loading; the invariants name all five Windows programs. [§](#rr-operator-2693-1--three-texts-for-the-windows-programs-and-the-relay-voucher) |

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
