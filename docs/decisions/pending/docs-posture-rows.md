| Id | Date | Decision |
|---|---|---|
| rr-src2-delta-picks-1 | 2026-12-19 | Operator: the open security items that the sweep's re-run found before the source release are accepted and named in the security posture statement, none fixed first; the same change corrects seven of the changelog's Security entries. [§](#rr-src2-delta-picks-1--the-security-sweeps-re-run-before-the-source-release) |

### rr-src2-delta-picks-1 — the security sweep's re-run before the source release

- **Date:** 2026-12-19
- **Decided by:** operator (the acceptances, and that the text lands before the source release); arbiter (which items are security items, and the wording)
- **Status:** in force
- **Question:** The security posture statement says the sweep of the open trackers runs again at the head that goes public. That re-run, at `ed2c3463`, found eighteen open items whose worst effect is neither denial of service nor address disclosure and that had no acceptance: some were filed since the first sweep, and the others the first sweep had classed as not security although the statement already names items of the same kind. Three dependency advisories were accepted in the ledger but had no row. One reader also read every Security entry of the changelog against the code and found sentences that said more than the code does. Fix first, or accept and name, and before or after the source release?
- **Decision:** All eighteen are accepted and named, and none is fixed first: `future/0019`, `future/0106`, `future/0175`, `future/0209`, `future/0214`, `future/0240`, `future/0312`; owed `t7/01`, `t8/19`, `t9/35`, `t9/141`, `t10/02`, `t13/06`, `t13/16`, `t13/40`, `t13/44`, `t13/172`; and the part of coordinator roles part 1 that is not built yet. RUSTSEC-2026-0459, RUSTSEC-2026-0620 and RUSTSEC-2026-0387 get rows on their existing rulings. The statement's base moves to that head. Seven of the changelog's Security entries are corrected in place (#891, #790, #948, #946, #842, #709, #395). The pre-public reminder comment leaves `SECURITY.md`; private vulnerability reporting is turned on when the repository goes public. All of it lands in one docs change before the source release.
- **Why:** Each item is the same kind as one the statement already names, and none was judged to need its fix before the source is public. A public statement that claims to name every such item should name them on its first public day, and the changelog must not say more about a security boundary than the code does.
- **Supersedes:** none
