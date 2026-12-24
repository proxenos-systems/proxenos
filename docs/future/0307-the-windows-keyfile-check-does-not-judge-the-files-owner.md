# future/0307 — The Windows keyfile check does not judge the file's owner

> **Status:** Resolved
> **Kind:** hardening
> **Blocking:** **The first signed Windows binary** (rr-sweep-picks-1): fixed
> before it ships; accepted at the source gate (PRD SRC-2) and named in
> `docs/security-posture.md` until its fix.
> **Resolved:** PR #1036 (2026-12-23) — with
> `owed/release-readiness/t9/111`, by option 2 below, in the code since
> PR #948 (rr-windows-owner-1): the keyfile loaders refuse a keyfile owned by
> anyone but the daemon's account, SYSTEM or Administrators, before the DACL
> check, and the DACL tolerance stays. Its two tests have run on a Windows
> seat, each shown to fail with its part of the rule taken out. Option 3 was
> not built.
> **Trigger:** keyfile custody work, a Windows seat whose proxd runs
> elevated, or a keyfile found owned by another account.
> **Related:** the gortyn/phase-8 code security review record (§The Astra
> pass, A8-02; §Administrators); `docs/future/0036` (the owner-only-DACL
> keyfile arm, resolved).

## What is there today

`crates/proxenos-mesh/src/keyfile.rs` `check_permissions` calls
`proxenos_ipc::acl_grants_beyond_owner`, which refuses any allow entry for
a principal outside {the file's owner, SYSTEM, Administrators}. The check
reads the file by path and then opens it again. That is the same
check-then-read shape as the Unix `mode & 0o077` arm, kept the same on
purpose.

## The gap

Another account that OWNS a keyfile holds implicit `WRITE_DAC` on it, so it
can grant itself read access at any time. A file whose DACL grants only that
owner and Administrators passes the check, and an elevated proxd reads it
through the Administrators entry. A non-elevated proxd cannot read such a
file, because a grant to proxd's own account would itself count as
"beyond the owner". So on today's seats, which run unelevated, the gap needs
an elevated proxd. Either way, another account needs to have created or
taken ownership of a file in `mesh\`, and since A8-02 that directory must
grant only the daemon's account and SYSTEM.

## What a fix decides

- **Option 1:** apply the state-dir file rule as it stands (owner in
  {account, SYSTEM, Administrators}; allow entries for the account and
  SYSTEM only). This is not neutral. A key that an elevated proxd created
  holds an Administrators entry, and the rule refuses it.
- **Option 2:** add only the owner check and keep the DACL tolerance. This
  is neutral wherever the keys are owned by the seat's account, but the
  owners on mjolnir and saga were not measured on 2026-10-16. Saga's re-root
  steps set them with `icacls /setowner` (`tools/fleet/test-mesh.md`).
- **Option 3:** read through one handle, as A8-01 and A8-02 now do, to close
  the check-then-read window as well.
