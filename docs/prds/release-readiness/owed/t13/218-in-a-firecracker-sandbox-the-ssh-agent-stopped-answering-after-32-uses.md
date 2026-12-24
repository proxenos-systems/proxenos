# owed/release-readiness/t13/218 — in a Firecracker sandbox the SSH agent stopped answering after 32 uses

> **Status:** Fixed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** later-phase
> **Blocking:** None: filed and closed in one PR (operator, 2026-12-23).
> **Filed:** 2026-12-23 — mesh-door, seen in the audit rows of a run for t13/217, then measured on a native-Linux machine and on macOS
> **Fixed:** PR #1054 (2026-12-23) — shipped crates/proxenos-sandbox/src/pieces.rs::PieceStream; deviation a destination that ends first still ends both directions; pin crates/proxenos-daemon/tests/integration/ssh_e2e/agent_uses.rs::a_firecracker_sandbox_uses_its_agent_more_often_than_the_door_serves_at_once; run 20261224-072854Z-3418842-000000 MET 0/1; applies when always

## The gap

In one Firecracker sandbox 32 uses of the SSH agent answered in about 0.1 s each. Use 33 and the two after it had no
answer in 20 s, and no place became free in the 65 s until the sandbox was destroyed. git over SSH or commit signing
would have worked 32 times and then hung without an error. In the container tier and on macOS 70 of 70 uses answered.

When a program in the guest ended its sending or left, the guest's relay shut one half of its vsock. Firecracker v1.16.2
passes a one-sided shutdown on to nobody, by reading, so proxd kept the connection until the VM ended. The agent door
serves 32 per sandbox at a time. An egress tunnel whose client had left was still open 15 s later and held its permit; a
client that ended its sending half and waited for the answer had none in 15 s. By reading, an inference request ran on
after its client had left.

## Bounds

- A destination that ends first ends both directions, also for a client that still sends. The tunnel closes at once only
  when the relay has read every byte by then (docs/architecture/sandboxing.md); 22 of 40 opened at once did not. main does
  the same, by reading.
- A client that uploads and leaves while its destination still sends can lose the end of that upload. A tunnel whose
  client has left can keep its egress permit, one of 256 for the whole daemon, while the destination is open and silent.
  main does the same in both, by reading.
- A client that sends one inference request and ends its input while it runs ends that request, as on every tier. A client
  that reset its connection counts as one that ended.
- A program can still hold its own agent door's places on purpose.
- Windows (HCS) was not measured. It has no agent door; egress and inference run the same relay there, without pieces.

## Candidate fix

Shipped. On the three data ports a Firecracker guest's relay sends its bytes in pieces: a 2-byte length and that many
bytes, first a greeting, an empty piece as the end. `pieces.rs` reads them in proxd; the rule is in invariants.md. The
relay's vsock is close-on-exec, and a guest without a free thread loses one connection or one exec, no longer the
relay's listener or the sandbox.

The close line's run is live: with a guest that sends no end, the uses stop after 32 again. The control passes both live
tests (20261224-072155Z-3338223-000000 VIOLATED 2/0). A tunnel that a program started meanwhile would keep is held by
`a_firecracker_clients_end_reaches_its_destination` (20261224-073038Z-3438296-000000 MET 0/1). All 36 runs of the
batch, at 8b8c24b3c63aa6a629e2f0293e4d13c63ed43647, are in a table in the PR's text.
