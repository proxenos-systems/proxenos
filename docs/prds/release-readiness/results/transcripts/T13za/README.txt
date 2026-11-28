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

review1/: the second batch, for PR #887's review rounds, 2026-11-28 (CST), at 131a919f, the
commit that rewords the pin's failure messages, its doc and the counts' comment and does not
change what the test asserts. It replaces the batch made at f5947105 (the merge of main ea028ff8
onto 3d0b383f), which had the same verdicts and counts and was made again after the messages
were reworded; that batch's files are in this folder at 194eb3e2.

- prediction-S2.md, prediction-S1r.md: the predictions for S2, S1r and their control, frozen
  before the batch ran and sent to the arbiter by their sha256. In line 14 of the first and
  line 10 of the second the splice-folder prefix is removed by one substitution, and nothing
  else is changed:
  prediction-S2.md original sha256 51ab74063e6b70cac91687f9a56ff6016e09dc630c2794d69a591c5f5c0931db,
  copy sha256 0dc2af17fded895344fdd1df6117494b7551982d9c2d990eaa712fe1378a7030;
  prediction-S1r.md original sha256 f47e82ae33b62eb1180a7b6b67e0cb5c84db9c749821bfdb86420a47181e7625,
  copy sha256 63d11f943d81befa365b22a9ec5084553feb0cea011a491abdb1297bdaca551f.
- S2-forwarder-passes-nothing-131a919f.patch, S1r-no-handshake-deadline-131a919f.patch: the two
  splices, applied with git apply and checked with cmp; unchanged. Each is the f5947105 batch's
  patch applied at 131a919f and taken again with git diff: only its index line and its hunk
  header differ, since 131a919f adds one comment line above both hunks. S1r is S1's mutation
  written again for the pin's arm as 3d0b383f restructured it, where S1's bytes no longer apply.
- run-S2-S1r.sh.txt: the batch script (each splice's spliced-file sha256 and a compile check
  before its run, then the control). In line 4 the home directory's prefix is shortened to `~`,
  and in lines 30 and 31 the splice-folder prefix is removed from the patch paths, each by one
  substitution of that exact prefix, and nothing else is changed:
  original sha256 80a739975ffed23057758cb09a66b9cd587331de40714af7f4354b34decf8a17,
  copy sha256     45e75075732c485dedc1dc42bcd3efc145c4d04745c2b0934d572bad4be4d360.
- run-S2-S1r.log: the batch's output. In lines 6 and 18 the worktree's path prefix is shortened
  to `<worktree>/` by one substitution, and nothing else is changed:
  original sha256 ea601bd79445bbd539d72bd4dd7f5058ade26753a2d86ea3fe91f0d294619f07,
  copy sha256     061b8516c6522f85fecd4563c02fa52cea9dec11af4cb42b3cb3dae7023f308d.
- S2-failure-excerpt.txt, S1r-failure-excerpt.txt: the failing test's panic, as printed, from
  each splice run's stored output (`stderr.log` in the run's panoptest directory): the
  `panicked at` line and the message; unchanged.
  S2 (20261128-162525Z-52933-000000): stderr.log sha256
  44429236c987be168f7877b8e5bc8c3a66330a031603adb962eaaab2257cc003; lines 21-22, copy sha256
  a1a1bbc4b50a7b3890016aa2d1655726babd17d32042ea6d8a220461466e09f1.
  S1r (20261128-162531Z-53076-000000): stderr.log sha256
  dbcba38a13f8ebab2a30035e828d8112957dd855e5e94ff5beeb218da7365bfc; lines 45-46, copy sha256
  23dd04a1700714c1af832a691da9e23732a8fa74a0bae0564d15c93c5313c588. Its line, 2081, is in
  the spliced file; the same statement is line 2082 at 131a919f, the patch removing one line
  above it.
