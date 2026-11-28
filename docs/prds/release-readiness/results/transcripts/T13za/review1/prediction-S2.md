# handshake-deadline — prediction 2 v3: the slots-full assert fires (rr-887-review1-triage-1 A.1)

Supersedes prediction-2-v2.md (f4a779a5…): only the head under proof changes, to the merge of
origin/main ea028ff8 onto 3d0b383f, so the run is made on the final build graph. transport.rs at
the merge is blob dffdded298c04d9609e322faaa1d0b7511f77df0, as at 3d0b383f. Prediction 2 v2
superseded prediction-2.md (09551fe2…) per rr-arb227-answered-1: the first issue named by file
and line at the head, and the printed count left open between 1 and 2.

Pin: `proxenos-ipc` `transport::tests::a_handshake_that_never_completes_frees_its_slot_by_the_deadline`.
Head under proof: f59471056c5b5bc757b640f369e5b2958ec62572 (the merge commit), clean but
for the splice's patch, applied with `git apply` and checked with
`git diff -- crates/proxenos-ipc/src/transport.rs | cmp -s - <patch>`; no offset.

Splice S2: `S2-forwarder-passes-nothing-3d0b383f.patch`
(sha256 b0a3db68bbddba906fe48d4c2e8510a72acb49f752f200af419b631783b1bc27, made by `git diff` at
3d0b383f). Each forwarder still receives its dialer's first datagram and still signals
"passed", but forwards nothing (`forwarder.send_to(&buf[..n], a_v4).await.unwrap();` becomes
`let _ = (n, a_v4);`). The deadline wrapper is in place.

Run: `panoptest run discriminate-package --root "$PWD" --param package=proxenos-ipc --param
features=mesh --param filter='test(=transport::tests::a_handshake_that_never_completes_frees_its_slot_by_the_deadline)'`

Prediction:
- S2: MET, 1 selected / 1 failed. The failing test is the pin. Its first issue is the panic at
  `crates/proxenos-ipc/src/transport.rs:2091` (the `assert!` on `started`), with the message
  "every slot was taken before the honest handshake started: N started", where N is 1, or 2 if
  the honest dialer's Initial reaches the server on two sockets.
- The batch's one control is in prediction 3.
Any other outcome is a stop to the arbiter, not a re-run.
