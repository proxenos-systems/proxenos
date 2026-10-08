# future/0204 — CI runs none of the iroh-mesh spike's tests

> **Status:** Open
> **Kind:** limitation
> **Blocking:** Not blocking. Partially resolved: the phone's tests run in CI since 2026-10-08
> (ci.yml's `ios` lane). CI `cargo check`s `spikes/iroh-mesh`, the ceremony tools, but runs none of
> its tests, and one of them sat red for nine days unseen.
> **Note:** The phone half is resolved (below); this item was "CI runs neither the phone's tests nor
> the iroh-mesh spike's" until then. Its slug keeps the old title.
> **Trigger:** the next change to a tag the spike pins.
> **Related:** [`0130`](0130-member-cert-validity-is-an-unexamined-constant-in-the-signer.md) (its
> "no iOS CI lane" cost, now the device half only); [`0041`](0041-phone-app-packaging-and-third-party-surfacing.md);
> [`0203`](0203-the-reissued-pairing-rule-lives-only-in-swift.md) (its vectors needed this item's iOS
> lane).

## What is not run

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

## Options (for the spike, none chosen)

1. **Spike tests in the `linux` lane.** `cargo nextest run --manifest-path
   spikes/iroh-mesh/Cargo.toml` beside the existing check. The spike already compiles there; the
   cost is its test build.
2. ~~**A hosted macOS job for the phone.**~~ Taken, as the `ios` lane below.

## The phone half (resolved 2026-10-08)

Until then `ios/ProxenosRoot/ProxenosRootTests/` (grant decode, FFI, rendering, vectors, reissue,
ceremony and subscription suites) ran only by hand: gortyn/6.3 ran them on the iPhone 17 simulator
with the vector directory injected, and hand-spliced its discrimination proofs there
(`docs/prds/gortyn/results/transcripts/M6.3-hand-runs.txt`); the Codex round's fix `232d77ae` was
re-run the same way.

ci.yml's `ios` job now runs them, behind a change filter (`scripts/ci-change-filter.sh`):

- **Tier 1, the FFI** (`ios/mesh-cert-ffi`, which no other lane built): rustfmt, clippy and its tests,
  then the device and simulator release builds, all `--locked`. `build-ios.sh` builds `--locked`
  too, so it can no longer restamp a stale lock.
- **Tier 2, the app's unit tests**: `ios/tools/simulator-tests.sh` on a fresh simulator at the
  deployment target, with every environment-gated test armed (the vectors directory, and temp
  directories for the snapshot and fixture writers). It fails unless every `@Test` function in the
  sources passed, with none skipped. Proved discriminating three ways: with the injection spliced
  out, `xcodebuild` reported success with 15 skipped and the script failed naming all 15; with the
  Swift wrapper's validity arguments swapped (a Swift/Rust drift Tier 1 cannot see), it failed
  naming the vector test; with one suite skipped, the count fell short and it failed.

Deviations from option 2: it runs on fulla, routed by its own lever (`vars.IOS_RUNNER`), with hosted
`macos-26` as the fallback, since `macos-15` has no iOS 26.5 simulator SDK. Not covered: the UI
tests (`ProxenosRootUITests`); the C header against the Rust exports, except where an output is
byte-compared against the vectors; Swift-to-Rust beyond the committed fixture; and the device
build, deploy and ceremony checks, which stay manual
([`0130`](0130-member-cert-validity-is-an-unexamined-constant-in-the-signer.md)).
