# owed/release-readiness/t9/80 — a non-administrator account on mjolnir for unelevated HCS runs

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** None (the arbiter's default; not an operator ruling, and the operator may set it)
> **Filed:** 2026-11-26 — the tooling lane, from docs-lane-g's draft, the t9/80 assignment
> (rr-t980-assigned-1) and the #869 mjolnir runs recorded in owed/release-readiness/t9/79; number
> assigned by the orchestrator

## The gap

The two #869 mjolnir runs of `ad9a6a9a` both ran under a token the custody check refused
(owed/release-readiness/t9/79, "The gap"):

- **From an elevated ssh session:** `native_windows_vm` failed 9 of 9, each "it is owned by
  BUILTIN\Administrators (S-1-5-32-544)" (`results/transcripts/BunBump/mjolnir/diag-hcs-err.txt`).
  The session's token carries `BUILTIN\Administrators` with the "Group owner" attribute
  (`diag-acl.txt:4-5`).
- **From the console script's run, as the account itself:** the script refuses a High-integrity token
  and the run went on (`method/mjolnir-bunbump-console-v5.ps1:9-10`). It created its folder as the
  account, and `whoami /groups` showed Hyper-V Administrators present
  (`console-run-excerpt.log:22-24`). The owner check passed; the custody check then refused the
  DACL: "its DACL grants BUILTIN\Administrators (S-1-5-32-544)" (`console-run-excerpt.log`,
  `diag-acl-console.txt`).

The console script's header says unelevated HCS access depends on Hyper-V Administrators membership
(`method/mjolnir-bunbump-console-v5.ps1:9-10`).

## What is owed

A local account on mjolnir that is not an administrator, a member of Hyper-V Administrators, with its
own ssh key, so a session can run the HCS tests as that account with no `BUILTIN\Administrators`
group-owner attribute on its token (rr-t980-assigned-1).

Creating the account, the group membership and the `authorized_keys` entry are the operator's act
(rr-t980-assigned-1). Nothing here asks a session to do them.

## What the account does not fix

The account removes the OWNER refusal only. The DACL refusal in the console run above stays until the
tests create a state directory with a protected DACL (the owner plus SYSTEM): the folder inherits
`BUILTIN\Administrators Allow FullControl` from its parent (`diag-acl-console.txt:5`).
owed/release-readiness/t9/79 records the cause as INFERRED, not tested: `native_windows_vm` takes
its state directory from a plain `TempDir`
(`crates/proxenos-sandbox/tests/integration/native_windows_vm.rs:115-140`). That is t9/79's close.

**2026-12-26:** since PR #996 the live tests create their state directory in custody, and they pass
with admin rights (owed/release-readiness/t9/79), so they no longer need this account to pass the
custody check. This item's own run, without admin rights, is still owed.

## What closes it

The account exists with its own ssh key, and one unelevated run as that account reaches the tests:
the token shows no `BUILTIN\Administrators` group-owner attribute and the owner refusal is gone. The
release-head boot on HCS stays t9/79's.
