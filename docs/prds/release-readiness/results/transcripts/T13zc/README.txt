T13zc transcripts: the saved inputs and output of the one cited splice batch record T13zc cites,
2026-12-09 (PST), at e703326c on branch test/shared-base-image (PR #921). It ran on odin (Linux,
x86_64): the control and splice C2-1, panoptest discriminate, the test
a_test_daemon_links_the_shared_base_image_and_keeps_it_across_a_restart. Earlier runs at
36ac369c (with the shared base-image commit staged) were uncited pre-runs; nothing in them is
cited.

- prediction-e703326c.md: the predictions, frozen before the batch ran and sent to the arbiter
  by their sha256. In lines 9, 11, 13, 19, 20, 23, 44, 84, 85 and 86 the prefix of the
  worktree's git-ignored folder is replaced by `<git-ignored>/` by one substitution, and nothing
  else is changed:
  original sha256 963ea9ccabe47e35288650492a15a92b36d99ca2d63ccaea2c1aeb6fe4d55e75,
  copy sha256     a4b51cf0f3e5fc29522302b2cbf6506f0ac98f3516b5c8ebbe6bf11dddb16986.
- splices/C2-1-no-shared-base-image.patch: the splice, unchanged. It edits
  crates/proxenos-daemon/tests/integration/common/mod.rs so that `link_shared_images` no longer
  links the shared base image. It was applied with git apply and checked with cmp, so it did not
  apply at an offset. It is an earlier head's patch applied at e703326c and taken again with
  git diff: only its index line differs (recut.txt).
- recut.txt: that re-cut's log. In line 2 the git-ignored folder's prefix is replaced by
  `<git-ignored>/` by one substitution, and nothing else is changed:
  original sha256 7774afa0b7bf15c975a74f2c020fc868799fc56a94e3971d1261e029fde5344b,
  copy sha256     148b99ca979ee9b870b77ce3bf8fae520a844e8390bece69884e7c9c82c9384f.
- sbi-odin-run.sh.txt: the mac-dev driver. It checks the head, a clean tree and that the head's
  blob of the spliced file is the worktree's, writes the splice's spec line, syncs the worktree
  to odin and runs the child under odin's fleet lock. In lines 10 and 38 the home directory's
  prefix is shortened to `~/`, and in lines 6, 8, 11, 12, 48, 56 and 58 the git-ignored
  folder's prefix is replaced by `<git-ignored>/`, each by one substitution of that exact
  prefix, and nothing else is changed:
  original sha256 818664924909491113e9fb7764228e590a70b58369c773f2dd4b1b1c326a1d2f,
  copy sha256     3f5589057f79d1a5947d1542629ad1be95ec5d2f615c1fcaa6a1100b239c87ee.
  Renamed with a .txt suffix so that no build or licence check reads it as code.
- sbi-remote.sh.txt: the child that runs on odin (the control, then the splice, the spliced
  file's sha256 checked before the apply, after it and after the reverse); renamed, unchanged
  (sha256 1a64471d9a05dd56a9398e3d99e42a85641418bfeaad8a1bce927f9969aabc06).
- run-odin.log: the driver's output. In line 42 odin's home directory prefix is shortened to
  `~/` by one substitution, and nothing else is changed:
  original sha256 fe289a766d61e0f295db866e8225945ca3ff204d5a26dde4f26a5ad46c9c9543,
  copy sha256     23446b2a02629d2460d33ec7170f41a0992788001f9bd7b591caad6caede3f29.
- C2-1-failure-excerpt.txt: the failing test's error, as printed, from the splice run's stored
  output (stderr.log in the run's panoptest directory, line 34); unchanged. The test returns the
  error, so there is no `panicked at` line.
  C2-1 (20261210-032057Z-2710770-000000): stderr.log sha256
  371d0a1ef78d0e6bbf04ab6207a6b381ec6e611e0e95644d6cef0333381c03d7, copy sha256
  a1bd0642808bfdea0122fe1fd4604ed81f64efdbdc3f8ad4db1bd7912cabb74d.
