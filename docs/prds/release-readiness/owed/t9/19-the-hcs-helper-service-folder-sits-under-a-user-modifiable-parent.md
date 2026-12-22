# owed/release-readiness/t9/19 — the HCS helper service's folder sits under a user-modifiable parent
> **Status:** Owed
> **Kind:** hardening
> **Severity:** low
> **Owed-because:** later-phase
> **Blocking:** None: Nothing for a user or tester. The state is one house box (mjolnir), whose
> only interactive user is its administrator; there are no Windows testers (Gate BETA's "Not
> needed" paragraph, PRD `:175-176`). The reinstall rides t9/20's fix (rr-owed-bulk-1117-1).
> **Filed:** 2026-10-22 — gortyn/8.5, from the #733 review's question on `t9/05`'s Defender exclusions; measured on mjolnir read-only by the release-readiness arbiter, filed on the operator's ruling the same day

## The gap

On mjolnir the LocalSystem service `proxenos-hcs-helper` runs
`C:\Users\Public\proxenos-rr-hcs\svc\proxenos-hcs-helper.exe` (measured 2026-10-22). The `svc\`
folder itself is safe: its ACL is not inherited, SYSTEM and Administrators have full control, and
the seat user has read-and-execute only, which the exe inherits.

Its parent `C:\Users\Public\proxenos-rr-hcs` is not. It inherits `C:\Users\Public`'s grant of
Modify plus delete-subfolders-and-files to INTERACTIVE, and the whole parent is Defender-excluded
(`t9/05`). Delete-child on the parent lets a non-elevated interactive process rename `svc\` away
and create a new `svc\proxenos-hcs-helper.exe`, which LocalSystem then runs at the next service
start. The rename works only while the service is stopped, because an open handle under `svc\`
blocks it.

Who is in the state: mjolnir, whose HCS legs installed the helper under `C:\Users\Public\…`.
The product gap behind it, that `install-service` registers the exe wherever it sits, is
`owed/release-readiness/t9/20`.

Why low: on mjolnir the only interactive user is the box's administrator, so the step crossed is
UAC's split token (medium integrity to SYSTEM), not user to administrator, and its sandboxes are
Hyper-V guests, which reach host files only through the shares a launch declares.

## Fix

Reinstall mjolnir's helper with a build that holds `t9/20`'s fix: `uninstall-service`, then
`install-service` from the new build, run from a folder that no other account can change
(`owed/release-readiness/t9/156`). It puts the helper in `C:\Program Files\Proxenos`, where by
default only administrators can write; ProgramData is not used, because ordinary users may create
folders in it. The Defender exclusion follows the new path.
