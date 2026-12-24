# owed/release-readiness/t7/33 — a captured exec has no limit on its output

> **Status:** Fixed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** second-opinion
> **Blocking:** **Gate BETA, outside distribution**: before the first distribution outside the
> PBC (the operator's pick of 2026-12-23).
> **Filed:** 2026-12-23 — found by reading, beside work on the guest console; number assigned by the orchestrator
> **Fixed:** 2f9ebe34 and b91af447 (2026-12-23) — shipped crates/proxenos-sandbox/src/backend/kept_output.rs::KeptOutput; deviation very long start commands can still make the job list too large (owed t7/34), and the pins play the guest and start no VM; pin proxenos-sandbox::a_flood_of_output_is_cut_at_its_start_and_the_report_says_so; run 20261223-222232Z-64234-000000 MET 0/1; applies when always

## The gap

`ControlHost::exec_in` (`crates/proxenos-sandbox/src/backend/control_host.rs`), the one exec path of every tier,
collected all that a captured command printed until the command ended, with no limit. So a program in a sandbox decided
how much memory proxd held. The limit of one IPC frame, 16 MiB, came only at the send: over it there was no answer, and
the caller's connection ended.

A recipe launch always captures its setup command. `job_list` sends every job that a session keeps, 256 at most, with
its result in one frame, so two launches with 9 MiB of setup output each were enough for a list that could not be sent.

## Bounds

- Who can ask for a captured exec: a client with a `SandboxExec` capability for that sandbox, and a recipe launch.
- An exec's wall time, when it has one, ends the growth. A setup command has 600 s.
- The closed connection on a list that is too long is shown by a test; for a single exec it is read in the code.
- Left after the fix: a recipe whose own start command is very long can still make the list too large (`owed/release-readiness/t7/34`).
- The limit is for one exec. Many at once have none together (`owed/release-readiness/t7/35`).
- Not measured: how much setup commands print in practice.

## Candidate fix

One budget for both streams, under the frame limit, the end of each stream kept, and the count of what was left out told
to the caller. A second, small limit for the setup reports that a session keeps.

What pins it, each run at 11086bfe with one splice in the tree, 1 run and 1 failed; the controls on the clean tree passed (`20261223-222028Z-10361-000000`, `20261223-222128Z-63981-000000`, `20261223-222200Z-13941-000000`: 7, 1 and 1 passed). The review's three runs are at 8d26cf8b, with controls of their own (`20261223-231852Z-76152-000000`, `20261223-231909Z-89445-000000`: 2 and 1 passed):
- `the_longer_stream_gives_way_table`, for no budget, the start kept, a drop not counted, no half for the shorter stream: `20261223-222223Z-47873-000000`, `20261223-222233Z-65664-000000`, `20261223-222244Z-87257-000000`, `20261223-222254Z-8539-000000`
- `the_end_of_each_stream_is_kept_and_the_rest_is_counted`, same four: `20261223-222231Z-62612-000000`, `20261223-222241Z-81653-000000`, `20261223-222253Z-6859-000000`, `20261223-222301Z-20167-000000`; red where the kept total is not the budget, at "the end stays", where kept and left out do not add up, and at the kept total again. No run shows its line on the shorter stream red; the table holds that claim.
- `a_flood_of_output_is_cut_at_its_start_and_the_report_says_so`, for no budget, the start kept, a reader that stops at the limit, no counts: `20261223-222232Z-64234-000000`, `20261223-222242Z-83924-000000`, `20261223-222302Z-21913-000000`, `20261223-222345Z-89608-000000`
- `output_under_the_limit_is_whole_and_an_uncaptured_stream_has_no_count`, for no counts: `20261223-222358Z-5990-000000`
- `the_largest_exec_answer_fits_one_frame`, for no room left for the envelope: `20261223-222359Z-7054-000000`
- `a_full_list_of_launches_with_long_setup_output_still_fits_one_frame`, for a setup report not cut: `20261223-222409Z-21432-000000`
- `a_report_without_the_left_out_counts_decodes_as_unknown`, for absent read as 0: `20261223-222431Z-37516-000000`; `output_lost_with_its_collector_is_an_error_only_when_captured`, for lost output called whole, at 8d26cf8b: `20261223-231944Z-28744-000000`. It drives the helper `collected_output`; that `exec_in` returns its error, after the audit row, is read in the code
- `exec_step_record_carries_argv_report_and_timestamps`, for each key of the client's JSON gone: `20261223-222445Z-44436-000000`, `20261223-222454Z-49955-000000`; for a failed step's record without the keys, at 8d26cf8b: `20261223-231931Z-14149-000000`
- `a_second_cut_adds_to_the_counts`, for a second cut that forgets the first: `20261223-222457Z-51572-000000`; `a_second_cut_leaves_an_unknown_count_unknown`, for unknown made 0, at 8d26cf8b: `20261223-231920Z-99854-000000`
