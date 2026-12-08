# future/0114 — an egress or ssh-admission audit row can be lost to a cancelled caller after a durable spend

> **Status:** Resolved
> **Kind:** limitation
> **Blocking:** Not blocking. `crates/proxenos-daemon/src/grants/egress.rs`
> detaches only the grant VERIFICATION (the spend lands in the detached
> task, durably) and appends the audit row after the outer `await`
> returns; `crates/proxenos-daemon/src/ssh.rs`'s admission does the same.
> If the outer caller is aborted between the ledger spend and its return
> (a client gone mid-connect, a cancelled admission), the verifier
> completes but the future that owns the audit append is gone: one spent
> use, no row — against egress.rs's own promise that the row is always
> written. The signing producer
> (`crates/proxenos-daemon/src/grants/signing.rs`) already keeps
> verification AND `record_signing` together inside the detached task,
> which is the ownership boundary the other two lack. Surfaced by the
> gortyn/3.2 door review's follow-up (2026-09-08) as a source-ownership
> analysis — NOT probed at runtime, and independent of `future/0111`'s
> counted-flag race (a metadata wrapper alone does not fix this). Remedy:
> move each producer's append inside its detached task beside the spend,
> pinned by a paused-ledger + caller-abort regression; never detach
> service acceptance or delivery merely to keep its audit. Its own patch
> PR, with 0111's.
> **Resolved:** gortyn/phase-6 security review (2026-09-30) — ec1c1c69: both producers' audit rows were moved, with their append awaits, into the detached task that owns the verdict and the ledger spend (`GrantEgressAuthorizer::verdict` in `grants/egress.rs`, `KernelSshHandler::admit` in `ssh.rs`), the remedy above, pinned by `a_cancelled_egress_caller_keeps_the_completed_spends_row` and `a_cancelled_admission_caller_keeps_the_completed_spends_row`; this item's text was not updated then. Re-proved on 2026-11-28 against the current tree: splice S5 (`e45a46b4f9eedf91`, the egress row appended on the caller after the outer await) at 4d818649: discriminate `20261129-054753Z-66980-000000` MET, 1 selected / 1 failed (the row list read `[]`, `grants/egress.rs:749` in the spliced file); splice S6 (`306b3b1f3b52f848`, the same move at ssh admission) at 4d818649: discriminate `20261129-054804Z-67510-000000` MET, 1 selected / 1 failed (`ssh.rs:1657` in the spliced file); control `20261129-054814Z-67927-000000` VIOLATED, 5 selected / 0 failed.

Predates gortyn/3.2 (the egress producer is gortyn/2's, the ssh
admission gortyn/2's dial door); the door's signing producer is the
model to copy.
