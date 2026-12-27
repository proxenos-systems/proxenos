| Id | Date | Decision |
|---|---|---|
| rr-operator-3109 | 2026-12-27 | Operator: the real-money refund proof is due before relay access is sold, not at the first public release. [§](#rr-operator-3109--the-refund-proof-is-due-before-the-first-sale) |
| rr-operator-3099 | 2026-12-27 | Operator: selling relay access does not gate the first public release, free registration has no gate, and the free relays stay free for as long as they can be sustained. ADR 0028 gets decision 21. [§](#rr-operator-3099--the-free-relays-stay-free) |

### rr-operator-3109 — the refund proof is due before the first sale

- **Date:** 2026-12-27
- **Decided by:** operator
- **Status:** in force
- **Question:** The release plan's T12 demands one proof with a real purchase: a refund taken before the first use must give no paid access. A first public release that sells nothing cannot make it. May the proof be due before relay access is sold instead?
- **Decision:** Yes. The proof is due before relay access is sold, like the production rail; a first release that sells nothing does not wait for it. If relay access is sold with the first release, the proof is due before that release. It stays a go-live gate for selling in `docs/release-engineering-followups.md`, which does not change.
- **Why:** What was shown: the proof needs a real sale, so a first release that sells nothing could never close T12. The requirement itself is kept.
- **Supersedes:** none

### rr-operator-3099 — the free relays stay free

- **Date:** 2026-12-27
- **Decided by:** operator
- **Status:** in force
- **Question:** ADR 0028's decision 17 left the public release's sign-up gate open: none, a device registration, or a one-time purchase. Which one, and does the first public release wait for paid relay access?
- **Decision:** No gate, and the release does not wait for paid access. A mesh registers with its root's proof alone, as in the test period. The free relays stay free for as long as they can be sustained, and end only with a notice period. Paid access can be added at any time, before the release or as part of it too, if there is demand or the free relays cost too much; beside the free tier it needs no notice period. The conditions for selling in decisions 5 and 15 stay. ADR 0028's decision 21 has the full text; the older decisions, the T8 plan, future/0190 and the release-readiness README point at it.
- **Why:** What was shown: a device registration leaves new traces at Apple and Google, and there is no Android app yet; a purchase as a gate would end free registration. Without a gate, abuse is limited by each connection's speed limit and by each relay machine's traffic budget, once that is enforced (T8.7, before the first free relay). The price: one person can register many meshes and use up a machine's budget, and honest users then get slow or full relays. Bad-faith usage is the trigger to add a gate. Paid access depends on demand, and what testers say weighs in, so the release does not wait for it.
- **Supersedes:** none
