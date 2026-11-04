# B24 hermetic mode-pin batch: brief for the non-author verifier

Written by the author 2026-11-04 02:01 PST, BEFORE any of these ran. No VM, no lock, no
PROXENOS_LIVE_AVF_TESTS, no PROXENOS_AVF_FORMAT_PROBE; do not set or unset
PROXENOS_PREBUILT_MACOS_GUEST_IMAGE. The pins build attachments only (unsigned is fine).

| id | patch | selected test (nextest filter) | predicted |
|---|---|---|---|
| M0 | none (control) | `test(=pins::a_named_mode_reads_back) \| test(=pins::the_root_disk_attaches_read_only)` | VIOLATED: 2 run, 2 passed |
| M1 | `M1-modes-dropped.patch`: `disk_attachment` calls the no-mode `initWithURL:readOnly:error:`, dropping both modes | `test(=pins::a_named_mode_reads_back)` | MET: a non-product row (Fsync/Cached or None/Uncached) reads back `Full`/`Automatic` |
| M2 | `M2-root-read-write.patch`: `root_disk_attachment` passes `read_only = false` | `test(=pins::the_root_disk_attaches_read_only)` | MET: `isReadOnly()` is false |

Procedure per row, one at a time, tree clean between (`git status --short | grep -v '^??'` empty):
`git apply --check`, `git apply`, `panoptest run discriminate --root "$PWD" --print-run-id --param
filter='<filter>'`, `git apply -R`, check clean. Rule 14: copy each run dir to `.claude/runs/<id>/`.
Read the failing assertion with `panoptest output <id> --stream stderr`. Write `RESULT-mode.md`.
