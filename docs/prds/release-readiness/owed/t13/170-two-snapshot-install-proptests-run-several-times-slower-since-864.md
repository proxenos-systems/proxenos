# owed/release-readiness/t13/170 — two snapshot-install proptests run several times slower since #864

> **Status:** Fixed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** cost
> **Blocking:** None
> **Filed:** 2026-12-17 — install-slowdown, from CI's timings of #864's runs
> **Fixed:** PR #963 (2026-12-17) — shipped Cargo.toml::profile.dev.package.curve25519-dalek; deviation the evidence is timing only, an A/B by local nextest on an aarch64 Mac at ce468b3e with no run id and one CI run, 50154878228, whose Windows times sit at the top of their old range, and that curve25519-dalek's x86_64 backend explains CI's larger rise is a hypothesis, not measured; pin none a build setting changes how long the two proptests take, not their verdict, so no test discriminates it; run none; applies when a dev or test build verifies a cert with a non-empty capability key slot

## The gap

Since #864's commit b4ce569b, `install_gate_proptest::install_gate_is_monotone_and_classifies_exactly`
(`proxenos-agora`, `coord`) and `supervisor::tests::source_arbitration_proptest::the_gate_is_monotone_and_classifies_exactly`
(`proxenos-mesh`) ran about 1.5x their old time on an aarch64 Mac, and in CI went from 11-29 s to
110-176 s in the Linux jobs and from 40-61 s to 337-360 s in the Windows jobs, where they reached
nextest's 360 s ceiling. b4ce569b gave both rigs' member certs a capability
key, and the verifier checks every non-empty slot for exactly prime order (`is_valid_capability_pubkey`,
a full scalar multiplication) in curve25519-dalek, which the dev profile built unoptimized. Emptying the
keys, or skipping only that call, brought back the old time on the Mac. The tests' bodies and case counts
did not change.

## Bounds

- Dev and test builds only: release builds optimize every crate, and the verifier code is unchanged
  since 2026-08-10, so production is not expected to have slowed (not measured).
- The check stays: `.claude/rules/mesh.md` requires it at mint and at `verify_cert`.
- On x86_64, curve25519-dalek 4 picks its `simd` backend and on aarch64 its `serial` one (its
  `build.rs`). That this explains the larger rise in CI is a hypothesis, not measured.

## Candidate fix

The cause, measured on an aarch64 Mac (256 cases, a fixed seed, two runs each, nextest's times; #963's
Proof): at `b4ce569b`'s parent the two tests took about 1.31 and 1.36 s, and at `b4ce569b` about 1.95
and 2.0 s. Shipped in #963: `[profile.dev.package.curve25519-dalek]` at opt-level 2 in `Cargo.toml`. At
`ce468b3e7f06e0ab9a4cf84353a7b4a51afb1605` on an aarch64 Mac (256 cases, seed 170170170, nextest's
times): with it, agora 1.363 and 1.369 s and mesh 1.409 and 1.400 s; with it removed, agora 1.942 and
1.935 s and mesh 1.975 and 1.990 s. CI run 50154878228 at the same head: linux job 154665442215, agora
14.487 s and mesh 16.616 s; windows job 154662149646, agora 57.752 s and mesh 60.547 s. Before #864,
11-29 s on linux and 40-61 s on windows.
