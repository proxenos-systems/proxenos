# future/0082 — R39's second-local-account test: the one M12 acceptance clause never executed

> **Status:** Open
> **Kind:** deferred-refinement
> **Blocking:** **Track windows-parity (T6, gortyn/phase-8)** of the
> release-readiness PRD (docs/prds/release-readiness/README.md, hoisted
> 2026-10-06). Nothing ships on it. R39's fix is in and evidenced from both
> ends; this is the acceptance clause that turns "the DACL excludes Everyone"
> into "another account is actually refused".
> **First flagged:** repo-correctness hardening M12 (2026-08-19) — named in
> Group D's own deferral list and in the PRD close.
> **Owner:** founder

## What shipped, and what it proves

R39 was fixed in both halves: `bind_pipe` resolves the process's own user SID and
binds through `bind_pipe_scoped` with `D:P(A;;FA;;;SY)(A;;FA;;;<own-sid>)`, and
`read_named_pipe_client` reads the client's real SID via
`ImpersonateNamedPipeClient` → `OpenThreadToken` → `GetTokenInformation(TokenUser)`
→ `ConvertSidToStringSidW`. Neither half works alone.

The evidence is genuine and machine-checked:
`windows_seam::host_pipe_dacl_names_only_the_daemon_user_and_system` reads the
DACL back off the **live pipe object**, and `peer::shape_tests::carries_a_sid`
plus the extended `named_pipe_roundtrip_attributes_client_pid` cover the SID
plumbing.

## What was not executed

M12's stated acceptance is: *"on Windows, a second local account cannot open the
host pipe, and `uid_or_sid` carries a real SID; on Unix, starting a second daemon
with a different state dir neither steals nor deletes the first's socket."*

The second and third clauses are proven. The **first** is not: it needs a second
local account on Mjolnir, and none exists. Reading a restrictive DACL off the
object is strong evidence that the boundary is constructed; it is not the same
statement as a different principal being refused by the OS. The distinction is
exactly the one the house rule cares about — the fix is proven by construction,
not by observing the refusal.

## What it needs

A second local account provisioned on the Windows fleet box, then an open attempt
against the running daemon's pipe from that account — the same shape
`tools/fleet/win-custody-probe.ps1` already uses for the per-user Credential
Manager custody proof (`-Mode read` under `schtasks` as another user), which is
the closest existing precedent and the reason this is cheap once the account
exists.
