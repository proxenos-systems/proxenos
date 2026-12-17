| Id | Date | Decision |
|---|---|---|
| rr-w2-docs-4 | 2026-11-12 | Operator, on the arbiter's recommendation: the beta entitlement service's log rows (the PRD's inventory, the tester notice) say the log names no root and no client IP. The PRD row lists what each line holds, measured on the beta host or read from source where no purchase has run; the tester notice says it in brief, with no dated check. [§](#rr-w2-docs-4--the-beta-entitlement-logs-rows-match-the-logging-fix) |
| rr-w2-docs-3 | 2026-11-12 | Operator, on the arbiter's recommendation: the beta relay journal's rows (the PRD's inventory, the tester notice, the operator runbook) say what the journal holds at `info`: the relay's own lines and its network library's connection-failure errors, with no client IP, no seat's endpoint id and no root hash, measured on the beta relay; an unfiltered error message could carry an address or id. The beta relay keeps no events file. Retention unchanged. [§](#rr-w2-docs-3--the-beta-relay-journals-rows-match-the-logging-fix-and-the-live-relay) |
| rr-w2-plan-21 | 2026-11-11 | Arbiter (method), operator (time): the re-root runbook's D+1 read runs after each seat's next scheduled voucher refresh is due, not on the morning after; a read before then shows the same figure. No restart to force a mint. [§](#rr-w2-plan-21--the-d1-read-waits-for-each-seats-scheduled-refresh) |
| rr-w2-plan-20 | 2026-11-11 | Operator: W2 rehearses the re-root runbook's mint cutoff (§12) on the day after the switch. Arbiter: the runbook says plainly that the cutoff is a D+1 step, after the D+1 read shows the new root's comp row renewing on every seat. [§](#rr-w2-plan-20--the-mint-cutoff-is-a-d1-step) |
| rr-w2-plan-16 | 2026-11-11 | Operator: W2's signing 2 carries one hand-built test grant, and the test mesh keeps a standing grant-admission check: one test seat stays enforcing and serving ssh, one other seat may dial it under a grant that expires with the 90-day certs, and the dialing key on the target is restricted to one harmless command. [§](#rr-w2-plan-16--a-standing-grant-admission-check-on-the-test-mesh) |
| rr-w2-plan-6 | 2026-11-10 | Operator: the new beta entitlement host's journal is memory only, kept seven days, so the web proxy's error lines (a client IP) are bounded there as on the beta relay. [§](#rr-w2-plan-6--the-beta-entitlement-hosts-journal-is-memory-only-seven-days) |
| rr-w2-plan-12 | 2026-11-11 | Operator: where the beta relay runbook's Mac-side `shred -u` cannot run, the Mac's copies of the relay member's private key files are removed with a plain `rm` by exact name after the relay runs on the key, with a listing before and after; the record says deleted, not shredded, and why. [§](#rr-w2-plan-12--the-macs-copy-of-the-relay-members-keys-is-removed-not-shredded) |

### rr-w2-docs-4 — the beta entitlement log's rows match the logging fix

- **Date:** 2026-11-12
- **Decided by:** operator, on the arbiter's recommendation
- **Status:** in force
- **Question:** The PRD's data inventory and the tester notice said the beta entitlement service logs each root's fingerprint on every voucher mint and subscribe bind. What should those rows say?
- **Decision:** The PRD row says what each line holds: a mint line naming no root and no caller, each App Store notification's type, subtype and outcome without a transaction or row id, a bind line with its outcome only (a re-bind or a refused one logs a count or two signing times), retention-sweep counts, and the service's own startup lines; no root hash and no client IP. It says which lines were measured on the beta host and which are read from source, since no purchase has run there. The tester notice says it in brief: a note per daily pass and per Apple notification, naming neither the tester's root, machines nor purchase, and never their IP address; tester-facing rows carry no dated check.
- **Why:** The 2026-10-16 logging fix (`future/0189`, resolved by T8.1) removed every per-root identifier from lines at `info` and above, so the rows were untrue. A count-only read of the live beta service's log on 2026-11-12 found no root hash, address, row id or transaction id, with the mint count as its control.
- **Supersedes:** none

### rr-w2-docs-3 — the beta relay journal's rows match the logging fix and the live relay

- **Date:** 2026-11-12
- **Decided by:** operator, on the arbiter's recommendation
- **Status:** in force
- **Question:** The PRD's data inventory, the tester notice and the beta operator runbook said the beta relay's journal holds client IP addresses beside endpoint ids on every access line, and the notice and inventory listed a relay events file. What should those rows say?
- **Decision:** At `info` the journal holds the relay's own startup, snapshot and sweep lines and connection-failure error lines from its network library; no client IP, no seat's endpoint id and no root hash. An error line's message text is not filtered, so one could carry a client address or id; the notice row says so in a tester's words and stays; the notice carries no dated check (the PRD's row keeps the measured detail). The relay keeps no events file, so its row is removed. The inventory's proxy-errors row names the dedicated beta entitlement host's memory-only journal.
- **Why:** The 2026-10-16 logging fix (`future/0188`, resolved) made the old rows untrue: access events trace at `debug` and the journal prints only allow-listed fields. Four read-only reads of the live beta hosts on 2026-11-12 measured it, with controls that fired.
- **Supersedes:** none (the 2026-10-11 retention ruling is unchanged: memory only, about 8 days)

### rr-w2-plan-21 — the D+1 read waits for each seat's scheduled refresh

- **Date:** 2026-11-11
- **Decided by:** arbiter (the method); operator (the afternoon time, accepted 2026-11-12)
- **Status:** in force
- **Question:** The re-root runbook's §11 says "tomorrow's" tag 98 shows `tier_expiry` advanced about a day on every seat. Does a read the next morning count, or must it wait?
- **Decision:** It waits. A seat fetches a voucher at start and then every `refresh_secs` (default 86400), so its `tier_expiry` does not change until about a day after the mint its current voucher came from. The before-figure is each seat's `tier_expiry` read after its last restart of the sitting; the D+1 read runs after the last seat's refresh is due, and passes when each figure has moved about a day past its before-figure. The operator accepted the afternoon time on 2026-11-12. A seat that did not move is read for a refusal or an unreachable service first. Restarting a seat to force a mint is not the test.
- **Why:** The D+1 line exists to show the new root's comp row renewing vouchers unattended. A forced mint shows only that the root mints, which the switch already showed.
- **Supersedes:** none

### rr-w2-plan-20 — the mint cutoff is a D+1 step

- **Date:** 2026-11-11
- **Decided by:** operator (rehearse it, on the day after the switch); arbiter (the runbook states it as a D+1 step)
- **Status:** in force
- **Question:** Should W2 rehearse §12's cutoff (removing the old test root's comp row on the beta entitlement service, then checking an old-root voucher request is refused), and when?
- **Decision:** Yes, rehearse it, on the day after the switch, after the D+1 read. The runbook says plainly that the cutoff is a D+1 step.
- **Why:** The runbook's own order: §12 follows "§11 passes end to end", and §11's last check is the next day's read. That read, showing the new root's comp row renewing vouchers, is the check to have before old-root minting ends, and the removal is one-way. The D+1 placement was the arbiter's reading of §11, raised by the operator's question.
- **Supersedes:** none

### rr-w2-plan-16 — a standing grant-admission check on the test mesh

- **Date:** 2026-11-11
- **Decided by:** operator
- **Status:** in force
- **Question:** The test mesh had no grant set, so the re-root rehearsal would not exercise a grant set or an enforcing seat. Should signing 2 carry a grant, should a seat enforce, and should that stay after W2?
- **Decision:** Signing 2 carries one hand-built test record. One Linux test seat enforces grants and serves ssh, during and after W2; one other test seat may dial it under that record, which expires with the 90-day member certs. The dialing key on the target is restricted to one harmless forced command and stays so. `tools/fleet/test-mesh.md` is corrected to match. Designing an ongoing integration test around it is an input to the post-W3 infrastructure session.
- **Why:** No rehearsal had switched a seat with a grant set or an enforcing seat; and the operator expects automatic deployments to the test mesh in an integration-test pass, and judged a longer-lived grant worth having for a check that can run on an ongoing basis. The exposure is the key, not the grant, so the key is what is restricted.
- **Supersedes:** none

### rr-w2-plan-12 — the Mac's copy of the relay member's keys is removed, not shredded

- **Date:** 2026-11-11
- **Decided by:** operator
- **Status:** in force
- **Question:** The beta relay runbook's B4 ends with `shred -u` of the Mac's copy of the relay member's transport secret; the Mac has no `shred`, and B3's compose also writes a capability key the runbook never places. What removes them?
- **Decision:** After B6 shows the relay running on the key, list the folder, remove both files by exact name with `rm` (the operator's line), and list again; the as-built says deleted, not shredded, and why.
- **Why:** On a copy-on-write volume an overwrite lands in new blocks, so `shred` would not erase the old ones either; with FileVault on (`fdesetup status`), what a plain removal leaves is unreferenced blocks on an encrypted disk. Generating the key on the relay host instead, so no copy reaches the Mac, is a separate docs item.
- **Supersedes:** none

### rr-w2-plan-6 — the beta entitlement host's journal is memory only, seven days

- **Date:** 2026-11-10
- **Decided by:** operator
- **Status:** in force
- **Question:** The beta entitlement service moved to a new, dedicated host in W2. Its web proxy logs a client IP for a request that fails at the proxy, to the host's journal, which the PRD had left named but unbounded on the old shared host. How is the new host's journal kept?
- **Decision:** Memory only (`Storage=volatile`), with a seven-day retention, as on the beta relay.
- **Why:** The operator took the recommended option.
- **Supersedes:** none
