# future/0114 — an egress or ssh-admission audit row can be lost to a cancelled caller after a durable spend

> **Status:** Open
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

Predates gortyn/3.2 (the egress producer is gortyn/2's, the ssh
admission gortyn/2's dial door); the door's signing producer is the
model to copy.
