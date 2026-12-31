| Id | Date | Decision |
|---|---|---|
| rr-operator-threat-model-1 | 2026-12-24 | Operator: one page, `docs/threat-model.md`, says what Proxenos protects and what it does not, in the words shown. [§](#rr-operator-threat-model-1--one-page-says-what-proxenos-protects-and-what-it-does-not) |

### rr-operator-threat-model-1 — one page says what Proxenos protects and what it does not

- **Date:** 2026-12-24
- **Decided by:** operator
- **Status:** partly superseded by rr-operator-3685
- **Question:** The security posture page lists open items, and the architecture pages hold the promises, but no page says for a user what Proxenos
  protects, what it does not protect yet, and what lies outside its design. May `docs/threat-model.md` say that, in the words shown, and may
  `README.md` (two places) and `SECURITY.md` link to it, also in the words shown?
- **Decision:** Yes to both, in those words. The page replaces no row of the security posture page and changes no gate. It says that the first releases
  are for a computer that one person uses, so other accounts on that computer are under "not yet". A change to who can use the local model port
  changes the page in the same PR.
- **Why:** The operator gave no reason for the page itself. For the other accounts: most first users run a computer of their own.
- **Supersedes:** none
