T13u transcripts: the saved output of every run record T13u cites that is not a panoptest run, and
the splice patches its panoptest runs applied, from mac-dev (arm64, macOS 27.2.1), 2026-11-26
(delta2/: 2026-11-27). In eight files, hostif-run.log (lines 3-8), measure-ignore-timeout-150.log
(line 2), probe-ignore-150.log (line 2), probe-ignore-150-attempt1-wrongpath.log (lines 2-3),
run-p1p3-30.sh.txt (line 4), probe-ignore-150-build.log (lines 18-20, 25-27 and 128),
delta1/batch-92d306ed.log (lines 2-9) and delta2/batch-18401efd.log (lines 2-15), the home
directory's prefix is shortened to `~` by one scripted substitution of that exact prefix, and
nothing else is changed. For each of the eight,
the original's sha256 and the copy's are given
below; the originals are kept outside the repository with those hashes. A source file is renamed
with a .txt suffix so that no build or licence check reads it as code. Nothing here was committed
to a branch before this record.

The eight shortened copies, original sha256 then committed copy's:
- hostif-run.log: 739b0d5fc0a5c61b15d1d4cbb6b7285968dcd80efa15580f252561133c3e3deb,
  d3bfcc7eddbdbd0c4780db451489c4194a46cb1a708a41e9ce44ef6e8dd7c180
- measure-ignore-timeout-150.log: 1284bbe6d761f16589912c910cdd092edc92b35b895673f97699befeaa2b1de6,
  93371fac0dd2107b49959d1eb0f0f11971cd4016dc6eb43429d00b16a5570cc1
- probe-ignore-150.log: 44482acfcaee7d7fb8e515660245c841bfa568af0fec476059204c4eaf1eefc7,
  9a3f76b5edaa32d13b536ce495c8a839f57218a9c098e562312aa2385339fd3b
- probe-ignore-150-attempt1-wrongpath.log:
  266d1d55e78ae26399a215f92a9fd965c94545e2849da7d62bfc7a27eba3a33a,
  87cb087382974c4fc1fa73f6eccc6948d0d31367a7da35c03876ce79d483a60f
- run-p1p3-30.sh.txt: f838c501316ec7faa31b97f9c0ea7deae057b801a31eed84c5c594256b2369ad,
  51ff1e9a728444ed9ea7fbf97e1a2d2c75fd700b6afc996807c5f12e09f30e7c
- probe-ignore-150-build.log: 00ac3153b33c9a9c2908758ec85987e907ec93514a081ca7526a6fadcf32795d,
  5ce002da16b21ae18b6d92dc4d9dc27020ff3d8ca86c5f40e47ddeaacf0ec08b
- delta1/batch-92d306ed.log: 0c83b85efd7274ba6515f0baeb3955a29d80ecbbadad92af77a3931c8669d0cf,
  f617fe2fed8c83a2c9b0760888dc70634338899b10b1db1fd49120db8a1223a3
- delta2/batch-18401efd.log: c27dc808065754bbebf175d42d19d7d6957bb3b09b840329fbbb4dfb4acddcd1,
  abd50ae1f6287822732dbf2fd6f78b676638fc6388b4a5abb40733ea3924fd5d

The hashes a log's own header names (an instrument's, a patch's, a binary's) are of the
originals, which those lines' paths named.

The uncommitted runs that owed t8/13, t8/15 and t8/17 quote:

- hostif-run.log (original 739b0d5f…): t8/13's host-interface run. The committed direct-dial test
  `a_direct_dialer_the_seat_refuses_counts_the_seats_candidate_frames`, once, in the detached
  worktree seat-refusal-hostif at fedcaf82 (tree 961aec94; it differs from e414e9e1's only in a
  doc comment of nonmember_candidates.rs) with hostif-instrument.patch applied. Its predictions
  were frozen first (sha256 f4cac385…, named in the log's header; not copied here).
- hostif-instrument.patch (fb0153e5…): the run's two throwaway edits: the seat bound to the
  host's interfaces (`loopback_only` false, the dialer still on 127.0.0.1), and iroh's
  portmapper disabled in that worktree's `IrohTransport` build.
- probe-ignore-150.log (original 44482acf…): t8/15's throwaway probe, a standalone crate at iroh,
  iroh-relay and iroh-base 1.5.0 (probe-ignore-150-main.rs.txt 19acbf3f…,
  probe-ignore-150-Cargo.toml.txt fad89795…, the two hashes the log's header names). The crate's
  Cargo.lock (sha256 048a5fd6…, in the log's header) is copied byte for byte as
  probe-ignore-150-Cargo.lock.txt; it lists iroh, iroh-relay, noq and noq-proto at 1.5.0. The
  binary the log's header names (95a8c8d1…, built 10:44:15) was built into the worktree's shared
  target directory, which is why the first attempt found none in the crate's own; its build output
  is probe-ignore-150-build.log (original 00ac3153…): two cargo builds, their command lines not
  kept, the first a test build in seat-refusal-m150, the second compiling probe-ignore v0.0.0 from
  the probe crate's folder against iroh, iroh-relay, noq and noq-proto 1.5.0 and finishing at
  10:44:15. The second line of probe-ignore-150-main.rs.txt, "iroh 1.4.1 / iroh-relay 1.4.1 / noq
  1.4.0", is a comment carried over from the 1.4.1 copy; the copy is not edited. It ran on mac-dev
  (the header: arm64, macOS 27.2.1), from a throwaway crate in the seat-refusal worktree's ignored
  .claude/ folder (the header's main.rs path, home prefix shortened). Lines C7: four crafted
  packets to a raw iroh seat that ignores every incoming dial, three runs. Lines C8: a dialer
  added to the seat's set mid-dial is admitted by a later retransmit, five runs.
- probe-ignore-150-attempt1-wrongpath.log (original 266d1d55…): the probe's first attempt, which looked
  for the binary under the wrong target directory and ran nothing. Kept as the error it is.
- diag-public-pm-off.log (cafca981…) and diag-bound-sockets.log (1410de2d…): t8/17's two
  diagnostic runs, the committed direct-dial test once each, in the throwaway worktree
  seat-refusal-m150 at 11:24 and 11:26 CST with HEAD 0656bc33 and this lane's change uncommitted
  in the tree (it was committed there at 11:32 as 737dbf55, tree 961aec94). The first ran with
  iroh's portmapper disabled and a print of each advertised non-loopback address's family and
  whether its port is one the seat bound; the second added a print of each bound socket's
  family and whether it is on the unspecified or the loopback address. Each log keeps only the
  lines a grep selected, and the trees' exact bytes were not recorded; the edits were made with
  a script, not a patch file.

The measurement the plan's section 3 re-ran (the dialer's wait), quoted by owed t8/14:

- measure-ignore-timeout-150.log (original 1284bbe6…): in seat-refusal-m150 at 0656bc33 with the
  throwaway test scratch_ignore_timeout.rs.txt (5b0371b9…) added under
  crates/proxenos-agora/tests/: proxd's relay dial to a seat that ignores every incoming dial,
  against a dial to an id that is not on the relay, three runs each.

The repeat runs:

- p1p3-30-runs.log (b9429348…): 30 runs of the committed tests
  `a_relay_dialer_the_seat_does_not_admit_is_left_unanswered` (P1) and
  `a_direct_dialer_the_seat_refuses_counts_the_seats_candidate_frames` (P3) at 5242e402 on a
  clean tree, cargo nextest with `--no-capture` and one test thread, each run's output filtered
  to the tests' own lines and nextest's PASS, FAIL and Summary lines.
  run-p1p3-30.sh.txt (original f838c501…) is the script that ran them.

The prose sweep:

- prose-sweep-hits.txt: each scripts/prose-grep.sh command the block's sweep ran, then its hits,
  over 5242e402's tree of the PR's text files (exported with git archive), the PR's three commit
  messages and its draft description.

The splices (panoptest discriminate-package, features mesh; verdicts under evidence/):

- splice-Sa-check-reverted.patch, splice-Sb-ignore-every-ip.patch, splice-Sc-poison-admits.patch,
  splice-Se-refuse-not-ignore.patch, splice-Sg-probe-version-1-v2.patch: applied with git apply
  at daaca000, a measurement commit of e414e9e1's tree 1aed0534, in seat-refusal-m150, each
  checked to land as made and reversed with its file's sha256 checked back.
  splice-batch-e414e9e1.log is that batch's output.
- splice-Sf-backoff-zero.patch: the same, at 11f2ae35, a measurement commit of 0e1571d1's tree
  2adc82a9. splice-batch-0e1571d1.log is that batch's output.
- splice-failures.txt: the failing excerpt of each of the eight MET splice runs, verbatim from
  its stderr.log after cargo's Finished line, with the whole log's sha256.

The first review round (in review1/, added after the record's first review; every file a byte
copy):
- batch-5c6246df.log: the round's proof batch at 5c6246df, on a clean tree: the re-cuts, then each
  splice's landing check (the spliced file's sha256 against strict_apply.py's, and git apply's
  remark), each panoptest run's verdict and id, the control, and P3's nextest print run. Its first
  lines record a move of four earlier re-cut files out of the way, nothing deleted. Its re-cut
  heading names rr-880-recut-splices-2, which rr-880-recut-splices-4 superseded; the script that
  printed it, run-batch-final-v2.sh, runs recut-v3.py (its line 22), and the log's re-cut lines
  ("@@ numbers shifted") are recut-v3.py's.
- splice-Sj1-relay-not-served.patch, splice-Sh1-stream-ends.patch, splice-Sh2-stream-errs.patch,
  splice-Si1-v4-arm-dropped.patch and splice-Si2-v6-arm-dropped.patch: the round's frozen splices,
  made with Python's difflib against the fixes on 5642255b.
- each -at-5c6246df.patch: that frozen patch re-cut for 5c6246df, the frozen bytes with only its
  @@ numbers shifted by the offset git apply reported;
  splice-Sg-probe-version-1-v2-at-5c6246df.patch is this folder's parent's
  splice-Sg-probe-version-1-v2.patch re-cut the same way.
- strict_apply.py.txt (81cb353f…) and recut-v3.py.txt (72fa3fd3…): the landing check's applier and
  the re-cut tool. The two shell scripts that drove them, run-splice-v2.sh (26f2a376…) and
  run-batch-final-v2.sh (b0223f34…), name this machine's paths and are kept outside the repository
  with those hashes. strict_apply.py splits lines with Python's str.splitlines, which also splits
  at \x0b, \x0c, \x1c to \x1e, \x85, U+2028 and U+2029, where git splits at \n only. No file a
  splice here, in delta1/ or in delta2/ changed holds any of those characters at the commit it was
  spliced at (nonmember_candidates.rs and transport.rs at 5c6246df, nonmember_candidates.rs at
  92d306ed and at 18401efd): in each, the splitlines count equals the \n count.

The delta review (in delta1/, added after the record's third build):
- batch-92d306ed.log (original 0c83b85e…, shortened above): the review's proof batch at 92d306ed,
  on a clean tree: the hash check of its frozen predictions and splices, each splice's landing
  check (the spliced file's sha256 against strict_apply.py's, and git apply's remark), each
  panoptest run's verdict and id, the control, and P3's nextest print run.
- splice-Sk1-v4-6a44-arm-dropped.patch to splice-Sk7-v6-srv6-arm-dropped.patch: one splice per
  arm that 92d306ed added to class_of, each that arm removed, made against 92d306ed's file. The
  script that ran them, run-d7-batch.sh (0c27ecf0…), names this machine's paths and is kept
  outside the repository with that hash; it called review1/'s strict_apply.py (the same 81cb353f…)
  through run-splice-v2.sh (26f2a376…).

The second delta review (in delta2/, added after the record's fourth build):
- batch-18401efd.log (original c27dc808…, shortened above): the review's proof batch at 18401efd,
  on a clean tree: the hash check of its frozen predictions and splices, each splice's landing
  check (the spliced file's sha256 against strict_apply.py's, and git apply's remark), each
  panoptest run's verdict and id, the control, and P3's nextest print run.
- splice-Sl1-v4-this-network-widened.patch to splice-Sl13-v6-doc-db8-widened.patch: one splice
  per hand-written range of class_of that had no public row just outside it, each that range
  widened to take the row, and one (Sl4) narrowing 192.88.99.0/24 back to 192.88.99.2/32, made
  against 18401efd's file. The script that made them, make-splices-v2.py (75311e8e…), and the one
  that ran them, run-d2-batch.sh (d4e86b5b…), name this machine's paths and are kept outside the
  repository with those hashes; it called review1/'s strict_apply.py (the same 81cb353f…) through
  run-splice-v2.sh (26f2a376…).
- splice-failures.txt: each splice run's failing assertion (the row, then left and right), from
  `panoptest output <id> --stream stderr`, one line per run.
