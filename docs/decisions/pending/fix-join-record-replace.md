| Id | Date | Decision |
|---|---|---|
| rr-join-record-place-1 | 2026-12-21 | Operator: on Windows, a join's first install record is placed by a rename that refuses a taken name, made by a small helper of our own; trust files are still placed by a hard link and nothing else. The Windows lane's temp-file mask ends with it. [§](#rr-join-record-place-1--on-windows-the-joins-first-record-is-placed-by-a-rename) |

### rr-join-record-place-1 — on Windows the join's first record is placed by a rename

- **Date:** 2026-12-21
- **Decided by:** operator
- **Status:** in force
- **Question:** On Windows, a join could stop part-way because Windows refused to replace its install record (owed t13/156). In probes on the Windows runner this followed placing the record by a hard link while antivirus scanned the folder; placing it by a rename that refuses a taken name was never followed by a refusal. The join's written rule said that the first record and the trust files both go in by a hard link, and that a file system without hard links refuses the join before anything is installed. Should the rule change for the record on Windows, and should the rename be our own helper or the `tempfile` crate's?
- **Decision:** The rule changes for the first record on Windows only. A file that appears after the checks is still never replaced, and a trust file is still placed by a hard link, never by a rename or a copy. On Windows a file system without hard links is then refused one step later, at the root key, with the join's own record and the root key's temp file left for `proxd leave` to remove. The rename is a helper in `proxenos-ipc` with one short `unsafe` block, not a new dependency. The Windows lane's tests go back to a temp folder that is scanned. By reading, not measured: FAT and exFAT are refused earlier on Windows, when the join checks the state directory's owner and access list.
- **Why:** The operator approved it as recommended and gave no further reason. The recommendation's reasons: a retry would hide the cause; the crate's rename does not take long paths and would be new in the shipped Windows daemon.
- **Supersedes:** rr-windows-test-temp-1 (in part: the folder inside the build folder, a mask until this fix; the lane keeps a temp folder of its own, emptied before each run); rr-join-j2-plan-2 (in part: on Windows, the first record's hard link and the refusal at it)
