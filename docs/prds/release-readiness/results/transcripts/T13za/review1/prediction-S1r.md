# handshake-deadline — prediction 3 v2: S1 re-derived, and the batch's control (rr-arb227-answered-1)

Supersedes prediction-3.md (8da3184c…): only the head under proof changes, to the merge commit;
transport.rs there is blob dffdded298c04d9609e322faaa1d0b7511f77df0, as at 3d0b383f.

Pin and run command: as prediction 2 v3. Head under proof: f59471056c5b5bc757b640f369e5b2958ec62572.

Splice S1 (keeps its id; RE-DERIVED): `S1r-no-handshake-deadline.patch`
(sha256 c544d7e5a2df648eea68dab9ee9ecb97390bed359a440e1dd5824555916be5fd, made by `git diff` at
3d0b383f). It is the same mutation as the frozen S1 (`80e95342…`, made at e79c4000): the
`Early::Handshake` arm pushes the bare handshake future (`Ok(incoming.into_future().await)`)
instead of the `tokio::time::timeout` wrapper. Re-derived because the review-fix commit
restructured that arm (a block, with the test-only `handshakes_started` count before the push),
so the frozen bytes apply at no offset. The counter line stays, unspliced.

Prediction:
- S1: MET, 1 selected / 1 failed. The failing test is the pin. Its first issue is the panic at
  `crates/proxenos-ipc/src/transport.rs:2081` ("an honest dial is accepted while stalled
  handshakes hold every slot"): without the deadline the slots are still held when the honest
  dial's patience runs out. The new asserts are never reached.
- Control (one per batch, S1 + S2, the same filter) on the unspliced merge commit f5947105: VIOLATED,
  1 selected / 0 failed.
Order: S2, S1, then the control, each splice reversed and the tree checked clean before the
next. Any other outcome is a stop to the arbiter, not a re-run.
