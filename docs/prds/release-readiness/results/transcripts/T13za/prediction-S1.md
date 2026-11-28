# handshake-deadline — the proof's prediction (frozen before any cited run)

Pin: `proxenos-ipc` `transport::tests::a_handshake_that_never_completes_frees_its_slot_by_the_deadline`
Head under proof: commit 2 of fix/ipc-handshake-deadline (the fix + test commit), clean tree
but for the splice's patch.

Splice S1: `S1-no-handshake-deadline.patch`, made against commit 2's
`crates/proxenos-ipc/src/transport.rs`: the push at the `Early::Handshake` arm pushes the bare
handshake future (`Ok(incoming.into_future().await)`) instead of the `tokio::time::timeout`
wrapper. Nothing else changes (the test, its patience and its short deadline are as committed).

Runs (mac-dev, panoptest, `--root` absolute, under the mac-dev lock):
- S1: `panoptest run discriminate-package --root "$PWD" --param package=proxenos-ipc
  --param features=mesh --param filter='test(=transport::tests::a_handshake_that_never_completes_frees_its_slot_by_the_deadline)'`
- control: the same command on the unspliced head.

Prediction:
- S1: MET, 1 selected / 1 failed; the failing test is the pin; its first issue is the panic
  "an honest dial is accepted while stalled handshakes hold every slot" (the honest dial's
  patience expires).
- control: VIOLATED, 1 selected / 0 failed.
Any other outcome (zero selected, a build failure, a different first issue, a pass under S1)
is a stop to the arbiter, not a re-run.
