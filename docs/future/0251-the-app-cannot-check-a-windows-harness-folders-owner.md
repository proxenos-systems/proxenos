# future/0251 — The app cannot check a Windows harness folder's owner

> **Status:** Open
> **Kind:** limitation
> **Blocking:** Not blocking.
> **Trigger:** either of two, whichever comes first. (1) A more critical
> reason to allow `unsafe` in `proxenos-app` (or a Windows-specific crate it
> depends on) is accepted: add this owner check in the same change. (2) More
> places turn up where `unsafe` would simplify the app: weigh allowing it in
> `proxenos-app`, or carving out a smaller Windows-specific `unsafe` crate,
> and fold this check into that decision. (Operator ruling, 2026-10-13.)
> **Related:** `future/0141` (the harness home; B owns its lifecycle);
> `future/0250` (cross-daemon exclusivity); PRD
> `docs/prds/release-readiness/ux.md` D6; CLAUDE.md §Code conventions (the
> crates allowed `unsafe`).

Filed by the release-readiness T4 panes builder (2026-10-13), on the
operator's ruling.

## What happens today

The app core supplies a recipe's harness home (D6, 0141 A+) and checks each
managed level before it binds one: `recipes`, `<name>` and `harness`.

- **Unix:** each level is opened with `O_NOFOLLOW | O_DIRECTORY` relative to
  its parent and must be owned by this account (`st_uid == geteuid`).
- **Windows** (`%LOCALAPPDATA%\proxenos-recipes\<name>\harness`): each level
  is refused when it is a symlink or reparse point, or not a directory. Its
  **owner is not checked**. A level that already exists but belongs to
  another account is used.

## Why

An owner check on Windows needs the security APIs (`GetSecurityInfo` and a
SID comparison against the process token). Those are `unsafe` FFI calls.
CLAUDE.md allows `unsafe` only in `proxenos-ipc`, `proxenos-sandbox`,
`proxenos-agent-entrypoint` and `proxenos-hcs`, and the app is none of them.

## Exposure

Narrow. Under the standard per-account profile permissions, only the
account itself, SYSTEM and Administrators can create entries under
`%LOCALAPPDATA%` (assumed from the Windows defaults, not measured here). So
only an attacker who already has admin rights can plant a foreign-owned
level. Links and junctions, the realistic substitution, are refused.

## Options

1. **Win32 owner check in the app** behind a newly allowed `unsafe`
   boundary (the Trigger's case 1 or 2).
2. **A small Windows-only crate** that wraps the owner query with a safe
   API and is added to the `unsafe` allow-list.
3. **Daemon-side check** when B's full lifecycle lands (`future/0141`,
   `future/0250`), since the daemon adopts the conventional path.
