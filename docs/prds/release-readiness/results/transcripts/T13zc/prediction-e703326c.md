# #921 ONE cited batch: predictions at e703326c (shared-base-image)

Tree under test: branch test/shared-base-image at e703326ce90763112af309ec3bac64c810b49c4f, the
delta-triage fix commit (rr-921-delta-triage-1, stage cleared rr-921-delta-stage-1), on
f5fb25d1. The /review delta medium (issuecomment-7573148727, returned as comment 7573211932) is
triaged and fixed in that commit, with no further review. e703326c is committed locally and not
yet pushed: the push word comes with the proof plan. CI at e703326c: none yet.
This batch SUPERSEDES the predictions at f5fb25d1 (pre-checked as rr-921-freeze-precheck-1, never
frozen, never run). They are kept in <git-ignored>/history-f5fb25d1/ with that head's patch.
The uncited odin runs at 36ac369c + staged d2db92d1 (20261210-014200Z-2232179-000000 control,
20261210-014302Z-2261181-000000 C2-1) stay uncited history in <git-ignored>/history-36ac369c/runs/.
Clean tree (`git status --porcelain` empty) at the start. The splice is a patch from
<git-ignored>/splices/, applied with `git apply`, checked to land as made
(`git diff -- <file> | cmp -s - <patch>`, so no offset), and reversed by `git apply -R`.
On odin, a trap also reverses it on any exit.

## The batch: odin, control + C2-1 (Linux-only pin; panoptest `discriminate`)

Driver: <git-ignored>/odin/sbi-odin-run.sh 818664924909491113e9fb7764228e590a70b58369c773f2dd4b1b1c326a1d2f
(unchanged). Its child is <git-ignored>/odin/sbi-remote.sh
1a64471d9a05dd56a9398e3d99e42a85641418bfeaad8a1bce927f9969aabc06 (unchanged since the
orchestrator re-cleared it for uncited run 3). The run command is
`MODE=cited HEAD_SHA=e703326ce90763112af309ec3bac64c810b49c4f DEADLINE_MIN=90 <git-ignored>/odin/sbi-odin-run.sh`.
It runs on the orchestrator's fresh run line only (operator words ow 1608/1620), under odin's
fleet-lock (`--name sbi-splices`), and touches nothing else on odin. Odin's synced dir is
fleet/proxenos-sbi.
Filter, every run: `test(/(^|::)a_test_daemon_links_the_shared_base_image_and_keeps_it_across_a_restart$/)`.
Env on odin: the child unsets PROXENOS_PREBUILT_FIRECRACKER_GUEST_IMAGE, PROXENOS_TEST_BASE_IMAGE_DIR
and PROXENOS_TEST_FC_GUEST_DIR, so the fixture's `<base>` is the temp dir and no guest is embedded.
No FC or live env is set. The pin needs a Linux proxd with its embedded base image, nothing else.

Pin: crates/proxenos-daemon/tests/integration/shared_base_image.rs, blob sha256
523f9e05031d26b26ba765fcac74d1ee1c0c9064b64681c8cb64282ac5f8ca5f. Since f5fb25d1 only its first
`ensure!` message changed (F8): it now names both causes. Its steps and assertions are unchanged.
The patched function, `link_shared_images` in common/mod.rs, is unchanged. e703326c changes
common/mod.rs elsewhere: `link_shared_base_image` returns early, with one stderr line, when the
state dir holds a real `base-image` directory (F3); the eviction loop drops its `.evicting-*` arm
(F4); comments. No `#[test]` was added or removed in crates/ since f5fb25d1.

Spliced file: crates/proxenos-daemon/tests/integration/common/mod.rs. Its unspliced sha256 at
e703326c (worktree file and `git show HEAD:<file>`) is
c98051a095df02cbc8b3627822a043cff60895b2b1a79c1e0b6e80826d5bf3f2.

Re-cut (<git-ignored>/freeze/recut-e703326c.txt 7774afa0b7bf15c975a74f2c020fc868799fc56a94e3971d1261e029fde5344b,
2026-12-09 19:10:21 PST): the f5fb25d1 patch 5796a261902cc647e42caeedfa8b8a79bd7363d47dd65e917c6f23b4e1176176
applied at e703326c, and `git diff` was taken and reversed. The new patch differs from it only in
its index line (`d79fb2f5d..38ccadb95` became `7531f89c1..3c2b9dd12`). The hunk header and the
-/+ lines are byte-identical to it and to the original c27c0313. The new patch lands as made
(cmp 0), and the file re-hashed unspliced after each reverse. Porcelain was empty before and after.

Rule-74 tie, per run (odin's meta.json has no head or dirty field: the synced dir has no .git):
1. Immediately before its rsync, the driver logs `HEAD: e703326c…` and an empty
   `git status --porcelain`. Cited mode refuses to start otherwise. It also refuses unless
   HEAD's blob of the spliced file equals the worktree's (c98051a0…). It also applies, checks
   and reverses the splice locally and writes the spec line (id, patch, file, unspliced, spliced).
2. On odin, before the control and before the splice, the file's sha256 equals c98051a0… (the
   head's blob). After `git apply` it equals the spliced sha256 below. After `git apply -R` it
   equals c98051a0… again ("restored: unspliced hash"). Any mismatch is a STOP in sbi-remote.sh.
3. Nothing else syncs or edits ~/fleet/proxenos-sbi between that sync and the last run. The
   fleet-lock is held for the whole child.
The stated gap: the tie covers the spliced file, not the whole tree.

| Id | Patch sha256 | Spliced file sha256 (after apply) | Predicted verdict | Predicted row |
|---|---|---|---|---|
| control | none | c98051a095df02cbc8b3627822a043cff60895b2b1a79c1e0b6e80826d5bf3f2 (unspliced) | VIOLATED (discriminate: the pin passes unspliced), strong; 1 run, 1 passed, 0 failed | nextest `PASS (1/1) proxenos-daemon::integration shared_base_image::a_test_daemon_links_the_shared_base_image_and_keeps_it_across_a_restart`; no Error line; no `link_shared_base_image:` stderr line (the first spawn links, and the restart returns at the matching `.hash`) |
| C2-1 no-shared-base-image | 92e8861e96a7b5f440f0739128b8103a54b48553b421e63be49cde5f829fb0ca | bcc53f33fc98a89a46090971e08e1d32322a78ff5f5f2d40b16d40a65f5f453b | MET, strong; 1 run, 0 passed, 1 failed (nextest summary "1 test run: 0 passed, 1 failed, 4421 skipped"; libtest "0 passed; 1 failed; 0 ignored; 0 measured; 85 filtered out") | the first `ensure!` in `assert_linked_to_the_shared_copy` (shared_base_image.rs:21-26) fails after the first spawn. stderr reads `Error: /tmp/<tmp>/<tmp>/base-image is not a symlink: the fixture fell back (its stderr line says why) or proxd unpacked its own base image` (the two temp-dir names vary per run). It is not a panic: the test returns the `anyhow` error, so no "panicked at" line. The splice skips `link_shared_base_image`, so no `link_shared_base_image:` stderr line. |

Where the predictions come from:
- The counts and the failure's form (a returned error, not a panic, after the first spawn) are
  those the uncited run 20261210-014302Z-2261181-000000 showed (stderr.log line 34) for the same
  pin steps and the same `link_shared_images`. The skip and filter counts come from the same test
  set: no test was added or removed since.
- The failure TEXT is new at e703326c (F8), so it is read from the code, not from a run: the
  string continuation in shared_base_image.rs:23-24 joins the two lines with one space.
- The control's PASS row is that of 20261210-014200Z-2232179-000000. Since that run, the control
  also passes through the round-2 sweep, the F4 eviction change and the F3 check. The F3 check is
  not reached: the first spawn finds no `base-image`, and the restart returns at the matching
  `.hash` before it. That is why the control is predicted, not assumed.
There is no uncited odin pre-run at e703326c (rr-921-proof-plan-1 (3)): the counts are
predictable, and the patch's -/+ lines are byte-identical to the run's.

## After the batch

The driver copies the two new runs out of odin's store into <git-ignored>/runs/, without artifacts/.
The cited ids alone are then copied into <git-ignored>/cited-921-e703326c/, and its manifest is taken
there: `cd <git-ignored>/cited-921-e703326c && find . -type f | sort | xargs shasum -a 256 | shasum -a 256`.
Then the ONE range at the final head. Results go into the results record and the final-head docs
commit (t13/144 Fixed), by run id and counts. That commit also carries the CI sampler's `/tmp`
peaks and quota numbers: at f5fb25d1 (run 48458314670), or at the final head if its run
replaces it. Then the body table and B.8.
