| Id | Date | Decision |
|---|---|---|
| rr-exec-capture-7 | 2026-12-23 | Operator: what proxd keeps of a captured exec's output is limited, the report says in two new fields how much was left out, and a finished setup command's report keeps 48 KiB. [§](#rr-exec-capture-7--a-limit-on-captured-output) |

### rr-exec-capture-7 — a limit on captured output

- **Date:** 2026-12-23
- **Decided by:** operator
- **Status:** in force
- **Question:** proxd kept all that a captured command printed, and an answer over one IPC frame ended the caller's connection. May the exec
  report gain two permanent fields, `stdout_left_out_bytes = 10` and `stderr_left_out_bytes = 11`, for what a limit leaves out? May a finished
  setup command's report be cut to 48 KiB, where up to 16 MiB came whole before? And may `CLAUDE.md` and `docs/architecture/invariants.md` state
  the rule, in the words shown?
- **Decision:** Yes to the two fields with their comment, to the 48 KiB, and to both texts as written.
- **Why:** The reasons shown: without a limit the command decides how much memory proxd holds, and a long output costs the caller the whole
  answer; the two fields tell a client that knows them what is missing (an older one takes a cut output for a whole one); and `job_list` sends
  all jobs that a session keeps, 256 at most, in one frame, which 256 reports of 48 KiB fit.
- **Supersedes:** none
