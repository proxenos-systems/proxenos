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
