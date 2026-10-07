# future/0204 — CI runs neither the phone's tests nor the iroh-mesh spike's

> **Status:** Open
> **Kind:** limitation
> **Blocking:** Not blocking. No CI lane runs the phone app's XCTest suites (167 tests at
> `232d77ae`, the REISSUED pairing pins among them); they run by hand on the iOS simulator. CI
> `cargo check`s `spikes/iroh-mesh`, the ceremony tools, but runs none of its tests, and one of them
> sat red for nine days unseen.
> **Trigger:** the next change to `ios/` or to a tag the spike pins; before
> [`0203`](0203-the-reissued-pairing-rule-lives-only-in-swift.md)'s shared vectors are relied on.
> **Related:** [`0130`](0130-member-cert-validity-is-an-unexamined-constant-in-the-signer.md) (its
> "no iOS CI lane" cost); [`0041`](0041-phone-app-packaging-and-third-party-surfacing.md);
> [`0203`](0203-the-reissued-pairing-rule-lives-only-in-swift.md).

## What is not run

- **The phone.** `ios/ProxenosRoot/ProxenosRootTests/` (grant decode, FFI, rendering, vectors,
  reissue, ceremony and subscription suites). gortyn/6.3 ran them by hand on the iPhone 17 simulator
  with the vector directory injected, and hand-spliced its discrimination proofs there
  (`docs/prds/gortyn/results/transcripts/M6.3-hand-runs.txt`). The Codex round's fix
  `232d77ae` was re-run the same way: 167 passed, 0 failed.
- **The spike.** `.github/workflows/ci.yml`'s `spike check (the ceremony tools build)` step is
  `cargo check --manifest-path spikes/iroh-mesh/Cargo.toml`. The spike's unit tests, including
  `m65::tests::live_proto_matches_the_reviewed_pin` (tag 98's wire surface against its reviewed
  pin), never run.

## What it cost

`491cb3bc` (2026-09-26, #405) added `last_host_resume` to `QueryMeshStatusResponse`. The pin went
red at that commit and stayed red until the gortyn/phase-6 post-merge docs PR re-pinned it, nine
days later; the m65 binary runs the same schema check, so its live run would have failed too. It is
the second time: the gortyn/2.4 close re-pinned `bound_addrs` after the same pin had sat red since
`90b58b1`.

## Options, none chosen

1. **Spike tests in the `linux` lane.** `cargo nextest run --manifest-path
   spikes/iroh-mesh/Cargo.toml` beside the existing check. The spike already compiles there; the
   cost is its test build.
2. **A hosted macOS job for the phone.** `xcodebuild test` on a simulator destination, after
   `ios/mesh-cert-ffi/build-ios.sh` builds the FFI, with the vector directory injected as the hand
   runs do.
