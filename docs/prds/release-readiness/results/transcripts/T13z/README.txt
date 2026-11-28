T13z transcripts: the saved inputs and output of the one splice batch record T13z cites, from
mac-dev (arm64, macOS 27.2.1), 2026-11-27, at a12f81f4.

- prediction-S1.md: the one prediction, frozen before the batch ran and sent to the
  orchestrator by its sha256 at 17:05 CST. In line 3 the prefix of the patch's path (the
  worktree's git-ignored splice folder) is removed by one substitution, so the line names the
  patch beside it here, and nothing else is changed:
  original sha256 f1b2c33cb5a4f310ff724bbbba3a4d919491d9940dc37e50ab2548d0b34a8ca0,
  copy sha256     343e9e0924cc5829a8d835fa4b0d8af86008e868a434eed319f48bf79fba5262.
- S1-drop-retired-refusal.patch: splice S1, applied with git apply and checked with cmp;
  unchanged.
- run-S1.sh.txt: the batch script (splice, then the control on the reversed tree). In line 3
  the home directory's prefix is shortened to `~`, and in line 4 the same splice-folder
  prefix is removed, each by one substitution of that exact prefix, and nothing else is
  changed:
  original sha256 3a798e9139c80db2e88296f1abfb3a126a65dbf275676c22b496871604c2a4b7,
  copy sha256     38e60dd19ac613556c41f62ae0985df7d79d27354a60fb0ee9ff9217b58a9895.
  Renamed with a .txt suffix so that no build or licence check reads it as code.
- run-S1.log: the batch's output, unchanged.

review1/: the scan's re-verification for #885's review round 1 (rr-885-review1-triage-1), from
mac-dev (arm64, macOS 27.2.1), 2026-11-27, at 7c116dcf.

- prediction-S2-S3.md: the predictions for S2, S3 and their control, frozen before the batch ran
  and sent by their sha256 at 18:36 CST; unchanged.
- S2-type-named-in-sqlite.patch, S3-kind-quoted-in-sqlite.patch: the two splices, applied with
  git apply and checked with cmp; unchanged.
- run-S2-S3.sh.txt: the batch script. In line 3 the home directory's prefix is shortened to
  `~`, and in line 9 the splice-folder prefix is removed from both patch paths, each by one
  substitution of that exact prefix, and nothing else is changed:
  original sha256 e03062114eef0efdd9e4d3fc4597d07e4208ae9887bfb033e801f3fcde75afe2,
  copy sha256     95ceebe764664f8a7b4ce49934f5772b2dd170a35db754e7e8e0476eded70d42.
- run-S2-S3.log: the batch's output. In lines 3 and 9 the splice-folder prefix is removed from
  the patch path by one substitution, and nothing else is changed:
  original sha256 86fef4edf6f69e0958ff69f4a3f243675a1f6f013489b5b206697d8ffcdfc7bc,
  copy sha256     79aff46693ef6bc232f22eeff4f82194fa5fff5c1603ee78ed4821cd27fa3d54.
