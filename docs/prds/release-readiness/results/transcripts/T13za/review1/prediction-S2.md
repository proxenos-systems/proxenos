# handshake-deadline — prediction 4: S2 at the reword commit (rr-887-assert-message-1)

Re-issues prediction-2-v3.md (f5cf6c0c…) at the reword commit 131a919f. That commit changes the
pin's messages and comments, not its statements: the `started` assert's message now reads
"more handshakes started than there are slots: {started} started". transport.rs at the head is
blob 0896443f80f2b80a925d8f5742fcb3724d3c84a4 (sha256
0553ddcca5c6287c0d0c4e2d0bd02f0441e4f7d71b949d7457d8530384fae2a5).

Pin: `proxenos-ipc` `transport::tests::a_handshake_that_never_completes_frees_its_slot_by_the_deadline`.
Head under proof: 131a919f33ce485b23c6dff18e7fcf0a6b02a002, clean but for the splice's patch,
applied with `git apply` and checked with
`git diff -- crates/proxenos-ipc/src/transport.rs | cmp -s - <patch>`; no offset.

Splice S2: `S2-forwarder-passes-nothing-131a919f.patch`
(sha256 a6960b6677cb5cd3463eca3acc549a5e4b882a63e1c99e3b73d17994c89a28ba). Re-derived from the
frozen `S2-forwarder-passes-nothing-3d0b383f.patch` (b0a3db68…) by applying it at 131a919f and
taking `git diff`. Two lines differ: the `index` line (the blobs) and the hunk header, `-2050`
→ `-2051`, because the reword commit adds one line to a comment above the hunk. The mutation is
the same: each forwarder still receives its dialer's first datagram and still signals "passed",
but forwards nothing (`forwarder.send_to(&buf[..n], a_v4).await.unwrap();` becomes
`let _ = (n, a_v4);`). The deadline wrapper is in place. Spliced file sha256
cc56c3c09e1b7dc64debdc9edf5f64fb4b7014c1c06e92c92b75f2101af5a925; a compile check
(`cargo check -p proxenos-ipc --features mesh --tests`) runs before the run.

Run: `panoptest run discriminate-package --root "$PWD" --param package=proxenos-ipc --param
features=mesh --param filter='test(=transport::tests::a_handshake_that_never_completes_frees_its_slot_by_the_deadline)'`

Prediction:
- S2: MET, 1 selected / 1 failed. The failing test is the pin. Its first issue is the panic at
  `crates/proxenos-ipc/src/transport.rs:2093` of the spliced file (the `assert!` on `started`;
  the splice keeps the line count, so it is line 2093 at the head too), with the message
  "more handshakes started than there are slots: N started", where N is 1, or 2 if the honest
  dialer's Initial reaches the server on two sockets.
- The batch's one control is in prediction 5.
Any other outcome is a stop to the arbiter, not a re-run.
