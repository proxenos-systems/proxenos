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
- S2-failure-excerpt.txt, S3-failure-excerpt.txt: the failing test's panic, as printed, from
  each splice run's stored output (`stderr.log` in the run's panoptest directory), lines 36-39:
  the `panicked at` line, the assertion message, the one offender line and the closing bracket.
  In line 3 of each the worktree's path prefix is shortened to `<worktree>/` by one
  substitution, and nothing else is changed:
  S2 (20261128-003712Z-85607-000000): stderr.log sha256
  2b51458beb1f6aaa33b4d74f417cd383a96de5c34a3168cb3ba4472e7a378c83; lines 36-39 sha256
  0f5d93cf21b751be11dc612b467e1fe89e4b2ff4da6e5321a6a0eb5e6609c52d; copy sha256
  e955415a20630f607644bfcb991fca526175762af81ed2f517a3741ce46cd32f.
  S3 (20261128-003730Z-86599-000000): stderr.log sha256
  2d10050655926edb36e3a632de003f9de6aee52a361518d5e949e2c9be795c58; lines 36-39 sha256
  b379ee0150abe178aa66123b4876fdc993bf1837a6d1e34d478a2ff6d1f233b0; copy sha256
  ef834fd0df0dfb6d4d111dc18b62b3bc0bfb1494bb186becd636039dc664cd48.

delta1/: the pin on `append_or_log`'s REFUSED line, for #885's delta review
(rr-885-delta1-triage-1), from mac-dev (arm64, macOS 27.2.1), 2026-11-27, at b9712689.

- prediction-S4.md: the prediction for S4 and its control, frozen before the batch ran and sent
  by its sha256 at 20:18 CST; unchanged.
- S4-fold-refused-arm.patch: the splice, applied with git apply and checked with cmp; unchanged.
- run-S4.sh.txt: the batch script. In line 3 the home directory's prefix is shortened to `~`,
  and in line 6 the splice-folder prefix is removed from the patch path, each by one
  substitution of that exact prefix, and nothing else is changed:
  original sha256 16d19b088a1129e9bfc408403a3a1c02cc0241d0aa91b608c9aa1064c9e87ae1,
  copy sha256     9b324cac0f7582d3c835f9312be8134b1982e8c928016f69444a29bf9d11d9b5.
- run-S4.log: the batch's output. In line 3 the splice-folder prefix is removed from the patch
  path by one substitution, and nothing else is changed:
  original sha256 65cc058e3d85a0dfdef1fcf71637dbe4629a361115aeda12f45e5026b4b3ed97,
  copy sha256     071f871280a261d6028b536287ef331602db07bc86e71cb60ac73b3d5b2a3fda.
- S4-failure-excerpt.txt: the failing test's panic, as printed, from the splice run's stored
  output (`stderr.log` in run 20261128-021836Z-81855-000000's panoptest directory, sha256
  ac3c75759a87f9bdbec924426eaf6a8a202dadb5f984e4214e8138ada81c822b), lines 36-40: the
  `panicked at` line, the assertion text, the two captured lines and the closing bracket;
  unchanged, sha256 7f8893e735c4dc25eac3d5b931d44150860d9e3b77239f6f6cae6d4051bda0a5.
