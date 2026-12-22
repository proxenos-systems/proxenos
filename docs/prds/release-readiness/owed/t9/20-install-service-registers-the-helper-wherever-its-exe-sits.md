# owed/release-readiness/t9/20 — `install-service` registers the HCS helper wherever its exe sits
> **Status:** Owed
> **Kind:** hardening
> **Severity:** medium
> **Owed-because:** later-phase
> **Blocking:** Gate RELEASE (T9; REL-9, beside t9/05); and **the first signed
> Windows binary** (rr-sweep-picks-1): fixed before it ships; accepted at the source gate
> (PRD SRC-2) and named in `docs/security-posture.md`: On a released Windows seat with a standard
> user, an administrator who runs `install-service` from a folder that user can modify gives the
> user a path to SYSTEM at the next service start. The item's own Gate section already says this;
> the header line only restates it (rr-owed-gates-1117-1).
> **Filed:** 2026-10-22 — gortyn/8.5, split from `t9/19` (the #733 review's question on `t9/05`'s Defender exclusions); filed by the release-readiness arbiter's ruling the same day

## Shipped so far (2026-12-22, PR #1010)

`install-service` copies the helper to `C:\Program Files\Proxenos` and registers that copy. The gap
below describes the code before it. The item stays Owed until that install has been run as
administrator on a Windows machine. What the fix leaves open is `t9/156`: the folder the install is
run from.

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
