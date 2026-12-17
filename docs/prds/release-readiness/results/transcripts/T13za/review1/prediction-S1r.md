# handshake-deadline — prediction 5: S1r and the batch's control at the reword commit (rr-887-assert-message-1)

Re-issues prediction-3-v2.md (6bc0d334…) at the reword commit 131a919f. That commit changes the
pin's messages and comments, not its statements: the honest dial's patience expect now reads
"an honest dial is accepted after a stalled handshake started for each slot". transport.rs at
the head is blob 0896443f80f2b80a925d8f5742fcb3724d3c84a4.

Pin and run command: as prediction 4. Head under proof: 131a919f33ce485b23c6dff18e7fcf0a6b02a002.

Splice S1r: `S1r-no-handshake-deadline-131a919f.patch`
(sha256 cf3f982f73ab6e4cfe913db43aadc35c0184f5a021f3db623120aa444bd42588). Re-derived from the
frozen `S1r-no-handshake-deadline.patch` (c544d7e5…) by applying it at 131a919f and taking
`git diff`. Two lines differ: the `index` line (the blobs) and the hunk header, `-971` → `-972`,
because the reword commit adds one line to a comment above the hunk. The mutation is the same:
the `Early::Handshake` arm pushes the bare handshake future (`Ok(incoming.into_future().await)`)
instead of the `tokio::time::timeout` wrapper; the counter line stays, unspliced. The patch
removes one line, so every line below line 980 is one lower in the spliced file. Spliced file
sha256 c38845fab60a8eceadeb7eb1092cb78208d2e73b7483177d24b55316cb216b40; a compile check runs
before the run.

Prediction:
- S1r: MET, 1 selected / 1 failed. The failing test is the pin. Its first issue is the panic at
  `crates/proxenos-ipc/src/transport.rs:2081` of the spliced file (line 2082 at 131a919f), with
  the message "an honest dial is accepted after a stalled handshake started for each slot":
  without the deadline the slots are still held when the honest dial's patience runs out. The
  asserts on the counts are never reached.
- Control (one per batch, S2 + S1r, the same filter) on the unspliced 131a919f: VIOLATED,
  1 selected / 0 failed.
Order: S2, S1r, then the control, each splice reversed and the tree checked clean before the
next. Any other outcome is a stop to the arbiter, not a re-run.
