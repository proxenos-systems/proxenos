# T13l splices — the grant-plane verifier batches

These are the patches that fresh non-author verifiers applied, byte for byte, in the runs T13l's
close texts cite. Every batch froze its predictions before its first run. Each patch was applied
with `git apply` to a clean tree at its batch's head and checked with `cmp` against the file. It
was run once under panoptest `discriminate-spike`, or under `discriminate` for S1 and S2, then
reversed from an EXIT trap. All runs were on mac-dev, panoptest 0.6.0-dev `804cc6b`. The run ids,
verdicts and controls are in the close-text block, and each run's verdict object is in
`../evidence/verdicts.jsonl`.

The close text cites each patch by the first 16 hex digits of its sha256. Four patches back proofs
that are not discriminate runs:
- `b2-B6-hosted-text-then-reload.patch` also backs the gate-step proof, where `scripts/gate.sh
  fast` read `FAIL  spike pins (ceremony tools)` with it applied.
- `b5-E3-hosted-text-then-reload.patch` backs batch 5's gate-step proof. The close text names it
  E3 with no hash.
- `b7-H3-undeclared-bin-dir.patch` and `b7-H3c-undeclared-bin-dir-autobins-on.patch` are build
  proofs, not panoptest runs: H3 leaves the spike-pins step green, and H3c fails the build.

The close text marks batch 1's S3, S7, S8A, S8B and S9, and batch 6's G1, as superseded, because
their pins' bodies changed. The block cites no run of S3, S7, S8A, S8B or S9, so their patches are
not here. G1's run is still cited, so its patch is.

| Patch | Head | sha256 |
|---|---|---|
| `S1-empty-slot-refuses-every-publisher.patch` | 330cbc45 | `2b5c5a12f8252d7516903b381bf8b7982179aa69dd070f647474b8d0ecc2b429` |
| `S2-fetch-ahead-answers-not-newer.patch` | 330cbc45 | `a3686faf14cadf50cdf8ca8709fc0d52933879b2777a1ab66c03b646d06fadb9` |
| `S4-adopt-falls-back-to-mint.patch` | 330cbc45 | `ab16f0c45df02af925f947431757bdf4fd269a5731d0b758d9cbf66189edca53` |
| `S5-unstated-new-defaults-to-mint.patch` | 330cbc45 | `17eb645d044e8f4518c0d7a12205790ad9aa1af9ace6235460ad3bed66d5ca39` |
| `S6-mint-written-inside-the-new-loop.patch` | 330cbc45 | `00099dfaa8179e9bd0c8696b23724f6c5d15d69b4461c336bcdd99d7cb2b9e2e` |
| `b2-B1-mint-before-claiming-out.patch` | 0b06b7f1 | `a3d431494544a75dd27a0e1488ad89616e0c6e6d3cd23e134446a153bcdf4a72` |
| `b2-B2-adopt-skips-public-file-check.patch` | 0b06b7f1 | `42e600d8255e63c2137d2c79ed8e4ef70ba58705ba1151aa04fa4789a0db7190` |
| `b2-B3-created-pushed-before-write.patch` | 0b06b7f1 | `cf933421d1555f4d19034e92a6dc0c14d6f202567e54fa0404b652365f2d5702` |
| `b2-B4-mint-accepts-present-keys.patch` | 0b06b7f1 | `4f4f000d9295eb66fe92843348eca51561e817222603076a4a96cc4e966472ed` |
| `b2-B6-hosted-text-then-reload.patch` | 0b06b7f1 | `967ae8673e111e4ad452a07e62ee61ade7648cbc655e528c85f6aded3b857d0d` |
| `b2-B7-diff-ignores-capability.patch` | 0b06b7f1 | `2ad741de55402ccb6dab0dca544fa74001757accab2b84b527ad0f7c7793e2df` |
| `b2-B8-no-target-check.patch` | 0b06b7f1 | `77e37b4077ff47f0469b5536cf4bd2c19b7ebeb2d0dd2ef373a6db3465ebbc3e` |
| `b2-B9-no-previous-newer-not-refused.patch` | 0b06b7f1 | `4d16571fd59722c8b3978536e39751ad3fc08078f62907f52b065c3330d42a58` |
| `b2-B9b-refusal-only-for-identical-bytes.patch` | 0b06b7f1 | `a3349a82757375e4f898000b5d2e533b8974574bb92eb63b12277d45f04dfc94` |
| `b2-B10-served-epoch-refusal.patch` | 0b06b7f1 | `d5934f27d253ea4e4ad146f5b84136d93aed2f9140d3e982b2cbeec5ad96e0ba` |
| `b2-B10b-diff-against-served.patch` | 0b06b7f1 | `2eddd95cae8d30dd991047312ec204a9807d106ac99303230fdb66ace0ce603e` |
| `b2-B12-no-prefetch.patch` | 0b06b7f1 | `320d834dae7f14f87659226a644176d84ef81006a61cefe27c895fc53153d00c` |
| `b2-B14-no-identical-bytes-branch.patch` | 0b06b7f1 | `3e23dc9523ea1e3d5ffb2c091a6f88e2c2c7f162b813f3b63433f78482af9198` |
| `b3-C1-relay-config-drops-token.patch` | e85deef4 | `d3637ba63a2586c2521b4cbff15b16af8f0c7b844590cb8c03a866c9abe4aa6e` |
| `b3-C2-decode-drops-capability.patch` | e85deef4 | `a5588fd11ef2cb832544caafaf7e4945ea453f961cd6799ea45aec23f331e29d` |
| `b3-C3-no-new-guard-deleted.patch` | e85deef4 | `f792b885152cad067acb14c1e1a09b96b126bd9b4f1898c6ad87c3e0d0e958bf` |
| `b3-C4-unconfirmed-revocation-exits-0.patch` | e85deef4 | `a0eee5a776fbd16555b627fbc8fd624c61d6135e9c98ace1600aa7fd179a6b03` |
| `b4-D1A-not-older-exits-1.patch` | 95e513c1 | `69511103f537b1b5d713759ffdbe7d8a79bb0810421ffa1740a6ce2ed4b93bbd` |
| `b4-D1B-fetch-guard-allows-target.patch` | 95e513c1 | `8f8194d5fb2daeda588af2ff5d3d66f59e2b111a3ae45903d0d05002eaa37987` |
| `b4-D2-adopt-never-backfills.patch` | 95e513c1 | `4636941a142beea47c1eae272da3a772269915829c4375073f9e58dddaffc299` |
| `b5-E1A-garbled-previous-exits-1.patch` | e426d72a | `b270467744626eef3a46a8d75cd779e4f73fde34657c3c36d79652d88efa9e43` |
| `b5-E1B-fetch-guard-message-deleted.patch` | e426d72a | `e31e3c26831d382af8433f067526ae08985399a5e3cbb2c31cc3a8689593bb21` |
| `b6-G1-m15-required-features-removed.patch` | 29f168ac | `2be71164c1e2f2853057ae551b59c664320eac3677cb45b991dc56d6afaf86a7` |
| `b6-G2-write-public-overwrites.patch` | 29f168ac | `62f9e694afbc8a249a8f2d00495de47e805b1a3d8903f3fd3352357a42e50cc7` |
| `b7-H1-autobins-removed.patch` | c2ebb0fe | `23c45c33aa7350e764fbbb9c0f2f8126c803afaa4c14c57cc96c1a4dbe7c319a` |
| `b7-H2-m22-required-features-removed.patch` | c2ebb0fe | `986f622f20a3d48516b1413569af5759e4e19f3926b33fd534416edb0868f58b` |
| `b7-H3-undeclared-bin-dir.patch` | c2ebb0fe | `ccbb93d327fe1c58f19162abce15a144e633f78d47cd928800e48bee2a75a2ee` |
| `b7-H3c-undeclared-bin-dir-autobins-on.patch` | c2ebb0fe | `e7687889ac34388fbd5204038304c64c121e877a0509c287ec81af611f73b7df` |
| `b5-E3-hosted-text-then-reload.patch` | e426d72a | `94be2d44279cc2b17b9630c52c76be3b0584518487a5bca14bb26cb1f25f3c2f` |
