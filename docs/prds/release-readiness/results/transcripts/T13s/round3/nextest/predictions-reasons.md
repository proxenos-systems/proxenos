# t13/11 round 3: the "under the same lock" clause, splices G, H, I at c8bb1532

Clause: each mint path refuses a sealed session under the same lock hold as its store insert and audit row.
The three mint paths with their own hold are issue, issue_from_template and attenuate. Each holds `self.sealed.read()`
from its seal check to after its audit row. instantiate_session_capabilities holds no lock of its own: it mints through
issue_from_template.

Each splice swaps two lines in crates/proxenos-capabilities/src/engine.rs, so the read guard is dropped after the store
insert and before the audit row. That is the latest point at which a release still leaves the row outside the hold. A
release anywhere earlier also leaves the hold released at the row.
- G, issue: `drop(sealed);` moves above `self.emit_issued(&cap).await?;` (engine.rs:327-328 at HEAD).
- H, issue_from_template: the same swap at engine.rs:362-363.
- I, attenuate: `drop(sealed);` moves above `self.emit_attenuated(&cap).await?;` (engine.rs:404-405).

Tests: session_seal_table.rs's four `*_holds_the_seal_off_until_its_row` tests, each run alone per arm.
Each test runs `assert_mint_holds_the_seal_off`:
1. It parks the mint inside its audit append (ParkingAuditLog parks the first armed `capability.issued` or
   `capability.attenuated` append before it reaches the inner log).
2. It spawns `revoke_session_capabilities`, sleeps 200 ms, and asserts `!revoking.is_finished()` at
   session_seal_table.rs:358, with the message "<Path>: the seal waited for the parked mint".

Why each splice fails at :358:
- With the guard dropped before the row, the revoke's `self.sealed.write().await` is not blocked.
- Nothing else it does waits on the parked mint:
  - the insert has already finished;
  - the park sits before the inner append, so no audit-log state is held;
  - the revoke's own `capability.revoked` append is not the parked kind, and the arm has already been consumed.
- So the revoke finishes well inside 200 ms, `is_finished()` is true, and the assert panics at :358. The test then
  panics, and the parked mint task is dropped with the runtime: a FAIL, not a timeout.
- H fails both its tests, because instantiate mints through issue_from_template.
- G and I each fail only their own path's test.

Why the control passes: unspliced, the read guard is held across the parked append. The write side waits until the
release, so :358 holds. Then the mint lands, and the revoke snapshots and revokes it: 1, with live 0.

Timing: a splice's MET needs the revoke to finish inside 200 ms. Under heavy load it could still be running at :358
and read as a survivor. So the whole batch runs in the mac-dev lock's QUIET class. Any survivor is a stop, not re-run.

Platform: proxenos-capabilities, an in-process SQLite engine, no cfg gate on the module or the tests. All four run on
the Mac; nothing runs on a remote box.

Runner: run_batch-v2.py, unchanged, 089949dfafe190232bb202ab4617475bec331aefb472e15e4e16e12be683a1ee (cleared before).
Its usage: python3 -I <cleared runner> <clean tree at c8bb1532> <this dir> nextest c8bb153241b4148bb2af4f469866ede7bd72d001
Checker afterwards: proof_table_check v6.3 (74aff04a), the whole table and per target with --base-file, as in round 2.
