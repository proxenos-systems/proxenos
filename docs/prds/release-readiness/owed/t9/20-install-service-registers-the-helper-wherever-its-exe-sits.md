# owed/release-readiness/t9/20 — `install-service` registers the HCS helper wherever its exe sits
> **Status:** Fixed
> **Kind:** hardening
> **Severity:** medium
> **Owed-because:** later-phase
> **Blocking:** Gate RELEASE (T9; REL-9, beside t9/05); and **the first signed
> Windows binary** (rr-sweep-picks-1): fixed before it ships; accepted at the source gate
> (PRD SRC-2) and named in `docs/security-posture.md` until its fix (the row now names `t9/156`,
> rr-posture-install-source-1): On a released Windows seat with a standard
> user, an administrator who runs `install-service` from a folder that user can modify gives the
> user a path to SYSTEM at the next service start. The item's own Gate section already says this;
> the header line only restates it (rr-owed-gates-1117-1).
> **Filed:** 2026-10-22 — gortyn/8.5, split from `t9/19` (the #733 review's question on `t9/05`'s Defender exclusions); filed by the release-readiness arbiter's ruling the same day
> **Fixed:** PR #1010 (2026-12-22) — shipped crates/proxenos-hcs-helper/src/service.rs::place_helper; deviation the copy goes to Program Files and not ProgramData, where ordinary users may create folders, no access list is set or read because the new folder and the new copy take what Program Files hands down, the guard of fix 2 was not built and the folder that install-service is run from is still unchecked (owed t9/156), an install folder that is already there is refused and an administrator deletes it by hand before each later install, an older install keeps its old path until it is installed again, and the pin runs without admin rights in a test folder, so the real install is shown only by the elevated test, run once by hand; pin proxenos-hcs-helper::the_service_runs_a_new_copy_in_a_new_folder; run 20261222-082313Z-30848-000000 MET 0/1; applies when an administrator runs install-service on Windows

Since 2026-12-23 `install-service` looks at the folder it is run from, and refuses when another account can change the helper, that folder or one above it (`owed/release-readiness/t9/156`).

The sections below describe the code before PR #1010.

## The gap

`proxenos-hcs-helper install-service` registers a LocalSystem service whose ImagePath is the
helper's own path, `std::env::current_exe()`, wherever the exe sits
(`crates/proxenos-hcs-helper/src/service.rs:283`, `install_service`). Nothing checks the ACLs of
that path or of any folder above it. If the exe, its folder or any ancestor grants a non-admin
write, delete-child or ownership change, a non-admin can replace the exe, or rename its folder
and plant a new one, and LocalSystem runs it at the next service start. mjolnir's install is one
instance (`t9/19`).

Who is in the state: any seat whose administrator runs `install-service` from a folder non-admins
can modify, such as a download or a shared folder. That includes released seats with a standard
user.

Why medium: on a seat with a standard user this is a step from that user to SYSTEM, across a
real security boundary. It is low only where every interactive user is already an administrator
(UAC's split token is not a boundary).

## Gate

RELEASE (the public release), as for `t9/05`.

## Candidate fixes (unverified), in order

1. A fixed admin-only install root (ProgramData-class), with its ACL set at the root so that
   nothing above the exe is user-modifiable; `install-service` copies the exe there and registers
   that path. Correct by construction.
2. As a guard, `install-service` refuses an exe whose folder or any ancestor grants a non-admin
   write, delete-child or ownership change.

## Proof

**The cited batch (2026-12-22, PR #1010).** On a Windows 11 box, without admin rights, suite `discriminate-package`, with the
code of `48918c54ef4f1f447c53a191ce85257220798379`, predictions frozen before the run. The control of each test passed: 1 run,
1 passed. Each splice is MET, 1 run, 1 failed, on its predicted line:

- the source is registered, not the copy: `20261222-082313Z-30848-000000` (its control: `20261222-082305Z-21876-000000`);
- the exe is moved, not copied, so it keeps its access list: `20261222-082321Z-7304-000000`;
- a folder that is there is used: `20261222-082310Z-21000-000000`;
- the installed copy is not told apart: `20261222-082318Z-11960-000000`;
- the copy's own error is swallowed: `20261222-082308Z-924-000000`;
- any failure before the service is described is ignored: `20261222-082316Z-31072-000000`.

**The real install (2026-12-22).** `an_installed_service_runs_a_copy_in_program_files`, ignored by default because it needs admin
rights, was run once by hand on the same box, from a program built from the same code: 1 passed, 0 failed. It registered a service
under a test name with a copy in a test folder in Program Files, checked the registered path and who the access lists let in, and
removed both. In the lists it printed, ordinary users may read and run the copy and not write it. It did not start the service.
The installed helper service and vmcompute read the same before and after.
