# #929 freeze sheet 1 — the cited batch and the live legs at 69d76a047e3c94ff2f7b51d7a31ff169e21be65b

Rule 80 step 6. The PR's last review round closed at rr-929-delta3-posted-2 (round 48846890282, 5 of 5 answered; no
code finding open). The final head is the merge of origin/main (rr-929-merge-main-1), pushed and confirmed by
`git ls-remote`. CI at this head is running; the batch's accept waits for it to go green.

## 1. The five re-cut splices against their originals' mutation

Five stored splices did not apply at the final head: the relay was rewritten after they were cut (d4e43e51 moved every
hang-up after both loops, as a `bool` the loops return). Each was re-cut with the SAME mutation, on a copy outside
the tree, and each `git apply --check`s clean at 69d76a04. None changes a test.

| id | pin | original sha256 / mutation | re-cut sha256 / mutation |
|---|---|---|---|
| F5a | `attach_relay_hangs_up_when_the_client_goes` | 127c94be… deletes `input.close().await` in the client-gone arm | 3a50b0e840e1bb7c8489cf7b8532175208eab175d90902c58b0fcc71ff07d3ab: that arm returns `false` (no hang-up) instead of `true` |
| F5b | `attach_relay_hangs_up_when_an_output_send_fails` | 06d437ae… deletes `input.close().await` on a failed send | c52d999c585ac99675c781f16b8a073062994408883c23954c8ef2f970158316: the failed-send `return true` becomes `return false` |
| F5c | `attach_relay_hangs_up_on_shutdown` | bf64b5e1…: the shutdown arm `=> input.close().await` becomes `=> {}` | b2e56ce569a884353e6633125d3810ffdfdff7290d44baf22282b5877ca2f806: `shutdown.cancelled() => true` becomes `=> false` |
| F5d | `attach_relay_ends_when_the_control_channel_dies` | 54a0c053…: `None => return` becomes `None => std::future::pending().await` | e4fe7893d3b537cedd084cd91f1f2b09ad0aeb6bc99e43377169edef94e5a22b: `None => return false` becomes `None => std::future::pending().await` |
| P2 | `attach_relay_reads_output_while_input_waits` | 721543f9…: the one-loop relay restored, the owner split kept | b8becfd55f224ed8d6c838b46b24b0c903859c7a847917b3a0f07f6f5ae5e763: the same. With it applied, `run_attach_relay`'s body is IDENTICAL to the base 41fe01b7's, comments aside (diff empty); its `AttachRelayStep` enum differs only in naming `proxenos_ipc::IpcError` by path (the base had it in scope) |

F5a-c each remove the one hang-up its pin observes, as the originals did; the hang-up's place moved, the mutation did
not. F5d is the original's mutation on the arm's new return type.

## 2. The uncited pre-run at the final head (rule 80 step 6; none of these runs is cited)

Runner `splices/run-uncited-final.sh` de5cdd4f2b3a195b24d8de2cf751af33221ab3ae89e823058e72509167567e70, under the
mac-dev lock (shared), log `splices/run-uncited-final.log` 4cd6232b8b3c919b1f7ae35c8fd06c912ec514a9da6314aab54858daaf9d2d98.
One splice in the tree at a time; the two files restored from copies (`*.finalwork`) and checked by `cmp` and
`git status` after each; tree clean at the end (porcelain 0). Every splice: MET, 1 run, 1 failed. Control: VIOLATED,
12 run, 12 passed (20261211-191347Z-94955-000000).

## 3. Predictions for the cited batch (suite `discriminate`, mac-dev, at 69d76a04)

Each run: `git rev-parse HEAD` = the final head, the spliced diff's sha256 as below (`git diff --full-index -- crates`),
one test selected. Predicted MET, 1 run, 0 passed, 1 failed, failing at the step and with the message below (the
uncited pre-run's). A red at another line or with another message is a **miss**. Control: VIOLATED, 12 run, 12 passed.

| id | splice | diff sha256 | pin | predicted failure (file:line, message) |
|---|---|---|---|---|
| P1 | p1-one-loop-owner | 0f6f25277987edb7a3d2c7e7a4b14cb9cf56b211f8ac2625e65fb36af6c57bd8 | owner_reads_the_guest_while_a_send_to_it_waits | attach_channel.rs:512 `the attach stalled: the owner stopped routing the guest's output while it waited to send the guest input: Elapsed(())` |
| P2 | p2-one-loop-relay-final | f116c62593b66dbccc2000145bd9c3a7fa8deea59ef7e5bd47c24cfc19998883 | attach_relay_reads_output_while_input_waits | dispatch/sandbox.rs:1177 `the attach stalled: the relay stopped reading output while it waited to queue input: Elapsed(())` |
| P3 | p3-join-both-loops | 86dcb5d98514e79662fe536a6505bc246952541bbba5abf2938be8388284b065 | owner_ends_on_a_receive_error_while_a_send_waits | attach_channel.rs:569 `the owner must end on the receive error and close the attach, got Err(Elapsed(()))` |
| P5 | p5-writer-first-skips-cleanup | f41c010a877b12094abb08fb8331c88a567b3994879ffea515b35d9e15b69b65 | owner_ends_when_its_writer_ends_first | attach_channel.rs:610 `the owner must end on the writer's send error and close the attach, got Err(Elapsed(()))` |
| P4 | p4-no-zeroize | 3f863483ceac2c720a65375693594e7ba6cb54d41dc756456cd5280e77ea19a6 | credential_env_is_zeroized_after_its_send | control_channel.rs:813 `API_KEY's value must be zeroized after a successful send` |
| S1 | f3-clear | 17f8abeab1bbd1564ff87567a045714615ae2847fe3abd560dd7b6f46d1ff465 | credential_env_is_zeroized_after_its_send | control_channel.rs:842 `API_KEY's value bytes must read as zero after a successful send` |
| S2 | f3-take | dc72900132aea91c178f1c70f01f368cd1ac7c0407f2041117e15bd4cd8885ad | credential_env_is_zeroized_after_its_send | control_channel.rs:829 `API_KEY's value must keep its buffer: a replaced one leaves the old bytes unscrubbed` |
| F2 | d1-f2-upstream-returns | 07c097d27112f419b5e60c82e77d6896c728da6bfe960a3fb4143f94bdfaf22f | attach_relay_delivers_queued_output_after_input_meets_a_dead_channel | dispatch/sandbox.rs:1466 `assertion \`left == right\` failed: the queued output and the exit must reach the client`, left `(0, None)` |
| F5a | f5-eof-no-close-final | 0c7d1bdb1e9b9995a7681faf2f7e58f783020b26010c40b9d7b626db621f66dd | attach_relay_hangs_up_when_the_client_goes | dispatch/sandbox.rs:1312 `a client that goes must hang the PTY up, got Err(Elapsed(()))` |
| F5b | f5-send-fail-no-close-final | fe2a44c0c63e7dbc126257c0a83e0cf37ea21e7d33c26ea4bc657ce085d00fe6 | attach_relay_hangs_up_when_an_output_send_fails | dispatch/sandbox.rs:1344 `a failed send to the client must hang the PTY up, got Err(Elapsed(()))` |
| F5c | f5-shutdown-no-close-final | fd77cc2ed835917c1dd29152b276dd8719ac4229b96acdd45bb59c1e65ed29d6 | attach_relay_hangs_up_on_shutdown | dispatch/sandbox.rs:1359 `shutdown must hang the PTY up, got Err(Elapsed(()))` |
| F5d | f5-none-waits-final | 2a60beeed80adee3ea91f4eadaa96ffcc242a65f6db4e44978f908a692196341 | attach_relay_ends_when_the_control_channel_dies | dispatch/sandbox.rs:1375 `the relay must end when the control channel dies, got Err(Elapsed(()))` |
| T1 | t155p1-session-held | fff6cc3fc5dc0345bfa113f7f26bf6af44fbc0d82390b349052a8dfa00169aeb | attach_relay_hangs_up_a_full_fifo_when_the_client_goes | dispatch/sandbox.rs:1561 `a client that goes with the FIFO full must still hang the PTY up, got Err(Elapsed(()))` (not the new guest-sending check) |
| T2 | t155p1-session-held | fff6cc3fc5dc0345bfa113f7f26bf6af44fbc0d82390b349052a8dfa00169aeb | attach_relay_hangs_up_a_full_fifo_on_shutdown | dispatch/sandbox.rs:1583 `shutdown with the FIFO full must still hang the PTY up, got Err(Elapsed(()))` (not the new guest-sending check) |

The cited runner is `splices/run-cited-final.sh` (sha256 in the message): the uncited runner with its header changed and
a `head`/`porcelain` line printed before each splice; it runs the same 14 splices and the same control, in that order,
under the mac-dev lock. The runs are copied out of `.panoptest/runs/` after, and the folder's manifest hash comes with
the results.

## 4. The uncited offset-only re-check of earlier cited splices

None is due: no splice of this PR has been cited before (every earlier run was uncited, per rule 80's "a push never
waits for a cited batch"). The cited batch above is the PR's first and ONE. The pins this PR re-touched outside its own
pins (M6.2's comment line, Re-verified mechanical; the R21/N5 pins' doc comments, unchanged assertions) carry no
splice of this PR. Your call if you read rule 80's tail as covering those records' own cited splices.

## 5. The live legs at 69d76a04 (driver `driver-final.sh`, sha256 in the message)

Matrix on each tier: plain and `--raw` at 16384, 65536, 262144, 1048576 and 4194304 bytes, 3 runs each (30 runs), a
fresh sandbox per run, `head -c N` in the guest echoing N bytes sent at once, each killed at 60 s; then one `probe`
item: a 4 MiB `--raw` attach and, 5 s in, a **second attach** (`echo probe-ok`, killed at 20 s) into the same sandbox.
The second attach queues an ExecRequest on the same control channel while the first attach's data flows. Unpatched
binaries built at the final head. A1's throwaway daemon; the disk floor on `$OUT` (20 GiB).

Predictions, the same on every tier that runs:
- every one of the 30 matrix runs: rc 0 within 60 s; under `--raw`, out equal to in (`raw_out_equals_in=yes`);
- the probe: the second attach answers (`probe=answered`, its output holds `probe-ok`) within 20 s, and the 4 MiB
  attach ends rc 0 with out equal to in;
- `daemon.log control-channel lines: 0` (the 2026-12-09 stall's WARN does not appear);
- the A1 check: no IP socket, no path under the real HOME outside the run dir, the socket under the fresh runtime dir;
  the daemon stopped by its own pid.
Any STOP or a nonzero control-channel count is a miss, read as a result, not re-run.

Per tier:
- **AVF (mac-dev, mine):** `build-final.sh` (sha256 in the message) builds and signs into `<scratch>/bin-final/`;
  the leg runs `TIER=avf BIN=<scratch>/bin-final OUT=<scratch>` under `macdev-lock-v2.sh --class
  quiet`, after rule 6's floor.
- **Firecracker (odin, the orchestrator's, detached, under fleet-lock):** `TIER=fc`, `PROXENOS_FIRECRACKER_BINARY` =
  ~/fc-spike/bin/firecracker (v1.16.2, as the orchestrator read), the build with
  `PROXENOS_PREBUILT_FIRECRACKER_GUEST_IMAGE=~/fc-guest-out/proxenos-firecracker-guest.tar.zst`.
- **The Linux container tier (odin, the orchestrator's, same terms):** `TIER=container`; config.toml holds only
  `[sandbox] allow_container = true`; a pi recipe registered with `--tier container`.
- **HCS (mjolnir): NOT RUNNABLE, not counted** (rr-929-legs-1): the test client's Attach is `#[cfg(unix)]`
  (crates/proxenos-test-client/src/cli.rs:444). The record and t13/151's close name it as a deviation.

**Beside odin's seat (the operator's pick, ow 1686, rr-929-odin-beside-1):** the odin legs run while
proxenos-dogfood.service runs. The driver records the seat and every holder of /run/user/<uid>/proxenos-vm-<uid>.lock in
summary.txt and refuses only another proxd of this uid (a second throwaway). **Known, unmeasured risk:** the throwaway
daemon's slice lock is in its own XDG_RUNTIME_DIR, so its startup slice sweep is not serialized with the seat's slice
placement; a seat Firecracker launch at the throwaway's startup instant can fail. No seat launch is intended during
the window. This risk is named in the record.
