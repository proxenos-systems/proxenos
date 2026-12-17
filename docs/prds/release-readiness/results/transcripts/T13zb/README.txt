T13zb transcripts: the saved inputs and output of the one cited splice batch record T13zb cites,
2026-12-09 (PST), at eba288d0 on branch fix/fc-live-require-switch (PR #920). Half 1 ran on
odin (Linux, x86_64), half 2 on mac-dev (macOS 27.2.1, arm64). The batch replaces one made at
d22482d9, which had the same verdicts and counts. It was made again because eba288d0 changes the
live-tier step's comment in ci.yml, the file the gate-table splices edit. Nothing in the
d22482d9 batch is cited.

- prediction-eba288d0.md: the predictions for both halves, frozen before the batch ran and sent
  to the arbiter by its sha256. In lines 9, 11, 16, 17, 21, 23, 32, 62, 64, 73, 76, 94, 100,
  104, 106 and 107 the prefix of the worktree's git-ignored folder is replaced by
  `<git-ignored>/` by one substitution, and nothing else is changed:
  original sha256 c35867d6db5b765622c29a5c250abe28895dd929b2d82bea41bf26361113eeb5,
  copy sha256     fe15b02f40530513f1cc0cb7bcdb283fa204ec531c2da9bbfd581d444c81ac33.
- splices/: the fifteen splices, unchanged. S1-S4 edit
  crates/proxenos-sandbox/tests/integration/firecracker.rs; G1-G10 and C1 edit
  .github/workflows/ci.yml. Each was applied with git apply and checked with cmp, so none
  applied at an offset. G1-G10 and C1 are the d22482d9 batch's patches applied at eba288d0 and
  taken again with git diff: only their index lines differ (recut.txt). S1-S4 are unchanged
  since d22482d9, and so is the file they edit (s-remeasure.txt).
- recut.txt: that re-cut's log; unchanged.
- s-remeasure.txt: S1-S4's spliced-file sha256, measured again at eba288d0 before the freeze;
  unchanged.

Half 1, odin (panoptest discriminate, the live test live_boot_handshake_exec_and_mac_stack):

- fc-odin-run.sh.txt: the mac-dev driver. It checks the head and a clean tree, writes the
  splice specs, syncs the worktree to odin and runs the child under odin's fleet lock. In lines
  9 and 38 the home directory's prefix is shortened to `~/`, and in lines 7, 10, 11, 49, 59 and
  61 the git-ignored folder's prefix is replaced by `<git-ignored>/`, each by one
  substitution of that exact prefix, and nothing else is changed:
  original sha256 3ad69538fb5fe40df6a297e4201291c0325cc9d2ddd33b5ad3732e5423b7ceeb,
  copy sha256     40812c90ac24febcea0ad44f54edfc7071fad2005275e5c43b8a390d0fcf39ba.
  Renamed with a .txt suffix so that no build or licence check reads it as code.
- fc-remote.sh.txt: the child that runs on odin (the control, then each splice, the spliced
  file's sha256 checked before the apply, after it and after the reverse); renamed, unchanged
  (sha256 914897d44b4a284cf10baf7db931a52e6065e2349e89c6c3154dd1b50df0037d).
- run-odin.log: the driver's output. In lines 11-14, 17-19 and 121 odin's home directory
  prefix is shortened to `~/` by one substitution, and nothing else is changed:
  original sha256 1a6c3540c33f039d56a48b1be4f790fc4982c3500847c336c8bde5af51e88479,
  copy sha256     27b74073bcec49d156fed8c4562e27044d2cd9a1ec439e6d6350c5ef67dafe1a.
- S1-failure-excerpt.txt … S4-failure-excerpt.txt: the failing test's panic, as printed, from
  each splice run's stored output (stderr.log in the run's panoptest directory): the
  `panicked at` line and the message, lines 32-33 of each; unchanged.
  S1 (20261210-022146Z-2445331-000000): stderr.log sha256
  0a025e6a2c6a4061c09f604a34d85f8069a3843d99526a34a9533e5ff8cc3ee3, copy sha256
  95aabe21f4fc01bd3c099d6e7af3237aaf872bfa8cd1d3872dcdcbc55bc57bef.
  S2 (20261210-022150Z-2445896-000000): stderr.log sha256
  f9e62a2580cef6271512441d73c7966367004393902861c543695014cab7776a, copy sha256
  e0aa0f25b89acb83f48310ad00d97ac2689f390fb863e07ef12a5c4343a09d8d.
  S3 (20261210-022152Z-2446457-000000): stderr.log sha256
  a78a97d05656b8a2f55027ee667ec7f0229daacb07d2f92190cb32e17fc839c7, copy sha256
  f146fbd4b33b4f4079bff02326eb308c694a095ac230cd818d85f69bbe3b5ef3.
  S4 (20261210-022154Z-2447017-000000): stderr.log sha256
  5b2192c55c4cb48bf306908e500af414ed74c76a79a32279d7b3d5f43487c314, copy sha256
  26f07e407a6055e9176a52f27c8c642fd01ea0fbf924456fb4ed5c3c515ddcd1.

Half 2, mac-dev (panoptest ci-gate-table, the row linux-fc-live-step-exact):

- local-batch.sh.txt: the batch script (per splice: the head and a clean tree, ci.yml's sha256,
  the apply checked with cmp, one run, the reverse and ci.yml's sha256 again; then the
  control). In line 12 the home directory's prefix is shortened to `~/`, and in lines 4, 10,
  32, 39, 45, 50, 51, 54 and 55 the git-ignored folder's prefix is replaced by
  `<git-ignored>/`, each by one substitution of that exact prefix, and nothing else is changed:
  original sha256 ff56a6c38189c5b4edda81c188cfa2f8e5a23231a9453243670020097c9e6f7a,
  copy sha256     dd9897693d88932d8f0b3ec0a97ac8badd33d909ecd826b0b50427b704e1faed.
  Renamed with a .txt suffix so that no build or licence check reads it as code.
- run-local.log: the script's results file (one line per run, with its run id, verdict, row
  counts, spliced ci.yml sha256 and the run's recorded head and dirty flag); unchanged
  (sha256 79c25ebaaf489d7ec7472f30ad18ab6545bd593fa2eef065ce313c5f3e756ee1).
