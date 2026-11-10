| Id | Date | Decision |
|---|---|---|
| rr-w2-rehearsal-region-1 | 2026-11-10 | Operator: W2 builds the beta relay and the beta entitlement host in a US region, and no beta host is built in fsn1; this replaces the 2026-11-08 choice to build the beta ring in fsn1 first and move it later. [§](#rr-w2-rehearsal-region-1--w2-builds-the-beta-ring-in-a-us-region) |
| rr-dial-leak-fix-6 | 2026-11-10 | Operator: the Windows dial race measured for #843's review (a dial whose driver closes both pipes can end with a `stdout:` line and exit 255) is filed as owed t13/82 at severity low and gates nothing. Arbiter: no fix is scheduled, and the item states the measured counts and what was not measured. [§](#rr-dial-leak-fix-6--the-windows-dial-race-is-filed-as-owed-t1382-low-with-no-gate) |

### rr-w2-rehearsal-region-1 — W2 builds the beta ring in a US region

- **Date:** 2026-11-10
- **Decided by:** operator
- **Status:** in force
- **Question:** On 2026-11-08 the operator chose to stand the beta ring up in fsn1 during W2 and move it to US regions later under owed t13/64; no entry recorded that choice. Since then owed t13/64 and DIST-2 require every beta relay to run in a US region before the first external TestFlight build, and the fsn1 beta hosts had not been built. Should W2 still build the beta ring in fsn1, or build it in the US at once?
- **Decision:** W2's stand-up builds the beta relay and the beta entitlement host in a US region. No beta host is built in fsn1, which stays the production relay until production's own move under t13/64 and serves development and internal work. The main-to-beta-2 sync that carries the t13/66 and t13/67 fixes comes before the hosts are built. This ruling does not change owed t13/64's text or DIST-2.
- **Why:** The operator raised the question and picked the option the coordinator and the arbiter recommended; the operator gave no reason of their own. The coordinator's and the arbiter's reason: with every beta relay due in the US anyway, an fsn1 beta ring would have been rebuilt whole within days, with a second issuer key and the relays re-pinned; and the two policy fixes that the outside-facing hosts need are now on main.
- **Supersedes:** none (the 2026-11-08 choice has no entry; the Question states it)

### rr-dial-leak-fix-6 — the Windows dial race is filed as owed t13/82, low, with no gate

- **Date:** 2026-11-10
- **Decided by:** operator (filed, low, no gate); arbiter (no fix is scheduled; what the item states)
- **Status:** in force
- **Question:** #843's review found that on Windows a dial whose driver closes both its pipes can print a `stdout:` error line and exit 255 where it otherwise exits 0 in silence; rr-dial-leak-fix-5 left that race, which predates #843, as it was. A stub measurement on a Windows seat then printed the line in 31 of 600 trials, with no hang, and did not measure Win32-OpenSSH's own close order. Should the race be filed as an owed item, and does it gate anything?
- **Decision:** It is filed as owed t13/82 at severity low, and it gates no bundle and no release. The arbiter added: no fix is scheduled, and the item states the measured counts and what was not measured.
- **Why:** The operator picked the option the arbiter recommended and gave no reason of their own. The arbiter's reason: at worst a session that has already ended prints one stray line and reports a failure status; nothing leaks or lingers, no real Win32-OpenSSH session has been shown to print it, and the fix is small enough to make when someone next works in the Windows dial or a user reports it, so a gate or a scheduled fix would cost more than the defect.
- **Supersedes:** none
