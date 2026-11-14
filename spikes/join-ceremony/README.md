# join-ceremony spike (J1)

The host spike for the join ceremony (`docs/prds/join-ceremony/README.md`, session J1):
facts about how a machine joins today, run on one Mac, on loopback, with throwaway roots
and state directories. **Nothing here ships.** The record is [`RESULTS.md`](RESULTS.md).

A standalone crate: its own `[workspace]`, its own lock (seeded from the root lock; every
entry is the root lock's), not a workspace member, built by no gate and no CI job.

## Running it

```sh
# A proxd built from this tree, in a target dir of your own:
PROXENOS_PREBUILT_MACOS_GUEST_IMAGE=<a prebuilt proxenos-macos-guest.tar.zst> \
  CARGO_TARGET_DIR=<repo>/target cargo build --locked -p proxenos-daemon --bin proxd

cd spikes/join-ceremony
JOIN_SPIKE_PROXD=<repo>/target/debug/proxd CARGO_TARGET_DIR=$PWD/target \
  cargo test --locked -- --test-threads=1 --nocapture
```

The arms that run a real proxd fail, never skip, without `JOIN_SPIKE_PROXD`. A real proxd
binds its mesh UDP socket on all interfaces (it has no loopback key); everything else here
(in-process seats, the hosted relay and its coordinator, the HTTP stub) binds 127.0.0.1.
Each proxd gets its own state, runtime, temp and home directories and a cleared
environment, and is killed when its test ends. Nothing dials a public relay or a real
entitlement service.

`JOIN_SPIKE_WRITE_PAIR=1` makes case 4 write `vectors/join-pair.json` (the pair it made with
no root installed; public keys only), which the Swift test
`ios/ProxenosRoot/ProxenosRootTests/JoinCeremonySpikeTests.swift` reads through
`PROXENOS_VECTORS_DIR` (run by `ios/tools/simulator-tests.sh`).

## Files

| File | Case |
|---|---|
| `tests/case1_first_snapshot.rs` | 1: a fresh machine's first snapshot (in-process) |
| `tests/fact2_no_root.rs` | PRD fact 2: no identity before a root (real proxd) |
| `tests/case2_relay_admission.rs` | 2: the hosted relay's admission of a non-member |
| `tests/case3_relay_door.rs` | 3: a route on the relay vs a door on its own listener |
| `tests/case4_seat_made_keys.rs` | 4 and 5 (Rust): a pair made with no root; the words |
| `tests/case8_joining_config.rs` | 8, and case 1's real-proxd arm |
| `tests/common/` | the rigs: in-process seats, proxd, the hosted relay, the HTTP stub |
| `vectors/join-pair.json` | the case-4 pair, read by the Swift half of case 5 |

Cases 6 (Swift), 7, 9 and 10 ran in the simulator and in scratch copies of the app
project outside the tree; `RESULTS.md` has their commands.
