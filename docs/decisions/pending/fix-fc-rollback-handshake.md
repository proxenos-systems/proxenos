| Id | Date | Decision |
|---|---|---|
| rr-k3-t11-09-plan-1 | 2026-11-28 | Arbiter, with the operator's pick on the caller's error: Firecracker's future/0155 rollback forfeits all five pending handshake maps before its close, through one helper shared by the three Firecracker sites, and its caller's error names the sandbox as possibly still running while the entry survives, in the other three tiers' words. [§](#rr-k3-t11-09-plan-1--firecrackers-rollback-forfeits-the-handshake-first) |

### rr-k3-t11-09-plan-1 — Firecracker's rollback forfeits the handshake first

- **Date:** 2026-11-28
- **Decided by:** arbiter; the operator on the caller's error
- **Status:** in force
- **Question:** How does owed t11/09 close: which pending maps the failed create's rollback drops and when, whether the three Firecracker removal sites share one list, and whether the caller's error on a surviving sandbox gains the suffix the other three tiers return?
- **Decision:** The rollback drops all five pending maps (the item named four; the egress refusal-notice map was added after it was filed) before `close_vm` runs, through one `forfeit_pending_handshake` used by the rollback, `close_vm`'s claimed path and the pre-start rollback, with no other behaviour change. While the sandbox's entry survives the close, the caller's error adds the other three tiers' words; when the VM is confirmed gone it stays bare (the operator's pick, paraphrased). Provisional pending the pull request's review.
- **Why:** a sandbox whose create was reported failed must not complete its handshake in the close's observation window, and one list means a new pending map is added once.
- **Supersedes:** none
