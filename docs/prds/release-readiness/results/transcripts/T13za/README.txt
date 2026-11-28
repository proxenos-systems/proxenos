T13za transcripts: the saved inputs and output of the two splice batches record T13za cites, from
mac-dev (arm64, macOS 27.2.1).

The first batch, 2026-11-27 (CST), at e79c4000:

- prediction-S1.md: the prediction for S1 and its control, frozen before the batch ran and sent
  to the arbiter by its sha256. In line 7 the prefix of the patch's path (the worktree's
  git-ignored splice folder) is removed by one substitution, and nothing else is changed:
  original sha256 6588aa4468d0b7cf6d42ea0acc6186e37f49128dd2bc5407101389400a407adb,
  copy sha256     c257b3026d237545634956b6f87fbcaec65d53b2646b7cff5baf33007489cc5d.
- S1-no-handshake-deadline.patch: splice S1, applied with git apply and checked with cmp;
  unchanged.
- run-S1.sh.txt: the batch script (the splice, then the control on the reversed tree). In line 3
  the home directory's prefix is shortened to `~`, and in line 4 the splice-folder prefix is
  removed, each by one substitution of that exact prefix, and nothing else is changed:
  original sha256 10811ea80d2f065380b07ec4cce33bd13ab561d9a8e74a4e788cb80fa417d2b1,
  copy sha256     89dae1922824e1ba846989510fd9197ab789521fd7717ccb1bf16b2fb890f507.
  Renamed with a .txt suffix so that no build or licence check reads it as code.
- run-S1.log: the batch's output, unchanged.

review1/: the second batch, for PR #887's first review, 2026-11-28 (CST), at f5947105, the merge
of main ea028ff8 onto the review's fix commit 3d0b383f (crates/proxenos-ipc/src/transport.rs is
the same blob at both).

- prediction-S2.md, prediction-S1r.md: the predictions for S2, S1r and their control, frozen
  before the batch ran and sent to the arbiter by their sha256. In line 14 of the first and
  line 8 of the second the splice-folder prefix is removed by one substitution, and nothing
  else is changed:
  prediction-S2.md original sha256 f5cf6c0c0945dd60caa01a3cfa2c6b1ee682ce25a9d39d25b426560d8c4e2d37,
  copy sha256 2f8e96e2b66c7a3ecb827f1b0867d20bdb8515d7a6085db26a2d8bbe259f5435;
  prediction-S1r.md original sha256 6bc0d334591ddad92e4dcfc7bc9cad28f43392b5db9c610cb6e2e8b0d8e1e7eb,
  copy sha256 24ae778a13785fa63dd122270f6ce6b15baeaa2388eaf2f3612c0ba8975df577.
- S2-forwarder-passes-nothing-3d0b383f.patch, S1r-no-handshake-deadline.patch: the two splices, applied
  with git apply and checked with cmp; unchanged. S1r is S1's mutation written again for the
  pin's arm as 3d0b383f restructured it, where S1's bytes no longer apply.
- run-S2-S1r.sh.txt: the batch script (each splice's spliced-file sha256 and a compile check
  before its run, then the control). In line 4 the home directory's prefix is shortened to `~`,
  and in lines 30 and 31 the splice-folder prefix is removed from the patch paths, each by one
  substitution of that exact prefix, and nothing else is changed:
  original sha256 e8814963045145323e098ceab0e0b6079a39182c8186894102999a42390f6b95,
  copy sha256     e97772692aeefeec6c34d2be3b0a2539a431043b449deea053a2b1a5b0d83b2d.
- run-S2-S1r.log: the batch's output. In lines 10, 19, 48 and 60 the worktree's path prefix is
  shortened to `<worktree>/` by one substitution, and nothing else is changed:
  original sha256 13d7e523e1f4abfe1179000d607e4af87ae9c819e1ade89821cf99a4b1841b20,
  copy sha256     073a9e34ad52338f0ef4daa4686650c1f275c8272075c659f89e17a44edb4ce0.
- S2-failure-excerpt.txt, S1r-failure-excerpt.txt: the failing test's panic, as printed, from
  each splice run's stored output (`stderr.log` in the run's panoptest directory): the
  `panicked at` line and the message; unchanged.
  S2 (20261128-065540Z-78610-000000): stderr.log sha256
  2101711bd00b91540ec3552d9d2a75ea5fa43206a032af031d1eb5d36dc6430c; lines 22-23, copy sha256
  5b072b1f6abf07e193a49999713ede6b56d4869909571dfe5577f437be363c77.
  S1r (20261128-065545Z-78787-000000): stderr.log sha256
  a45fa879c44c8407cb7ea7f1d9e3c88aee6a836134126fcb294e3b15be9a0b39; lines 45-46, copy sha256
  54299f6804ac5a7d3aa055b613ef5d9d25bd30c35faab8bfcc3fba2efe1df802. Its line, 2080, is in
  the spliced file; the same statement is line 2081 at f5947105, the patch removing one line
  above it.
