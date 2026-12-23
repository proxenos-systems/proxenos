| Id | Date | Decision |
|---|---|---|
| rr-windows-crt-1 | 2026-12-23 | Operator: we ship no file of Microsoft's with the Windows programs; the documentation tells Windows users to install Microsoft's Visual C++ package. [§](#rr-windows-crt-1--windows-users-install-microsofts-visual-c-package-themselves) |

### rr-windows-crt-1 — Windows users install Microsoft's Visual C++ package themselves

- **Date:** 2026-12-23
- **Decided by:** operator
- **Status:** in force
- **Question:** The Windows programs do not start without `VCRUNTIME140.dll`, a file of Microsoft's Visual C++ package that Windows does not seem to
  bring (t9/167). Do we build that part into our programs, ship Microsoft's file or its installer, or tell users to install the package?
- **Decision:** We ship nothing of Microsoft's. README's "Getting started" tells Windows users to install the package. t9/167 stays open, with its gate,
  until the first published Windows build says the same on its page and in its bundle, and one check on a clean Windows has passed.
- **Why:** No Windows build is published yet, so the words are enough for now.
- **Supersedes:** none
