# B24 live batch: the clean-tree control (arbiter, rr-avf-harness-image-27)

Written by the author 2026-11-04 02:02 PST, BEFORE it ran. Same window and procedure as
`BRIEF.md` (the author holds mac-dev's lock again from 02:02), with NO patch applied: build
`--no-run` with the filter, sign both proxenos-sandbox binaries, then `discriminate`.

| id | patch | selected test (nextest filter) | predicted |
|---|---|---|---|
| L0 | none (unspliced, d6855a91) | `test(=native_macos_vm::vm_harness_image_persists_unsynced_writes_and_holds_its_lock) \| test(=native_macos_vm::vm_harness_image_is_flushed_before_the_daemon_exits)` | VIOLATED: 2 run, 2 passed |

Added 2026-11-04 02:02 PST, before either control ran:

| id | patch | selected test (nextest filter) | predicted |
|---|---|---|---|
| L1 | none (unspliced, d6855a91) | `test(=native_macos_vm::vm_guest_reset_reboots_in_place_without_a_reformat)` | VIOLATED: 1 run, 1 passed (D18 (b)'s leg, cited as a measurement; it has no splice) |
