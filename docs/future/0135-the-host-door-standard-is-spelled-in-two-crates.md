# future/0135 — the host door's standard is spelled in two crates

> **Status:** Open
> **Kind:** deferred-refinement
> **Blocking:** Not blocking. The daemon binds the host agent door to one
> standard, and `proxenos-ssh enable --identity-agent` re-checks the same
> standard from outside before it points ssh at the socket, but each crate
> spells the check itself. They already differ in three small ways, all
> harmless today. Raised by the gortyn/4.6 whole-branch review (F-99,
> cleanup, verified) and filed rather than done in that fix batch by the
> operator's ruling of 2026-09-23.
> **Related:** [gortyn/phase-4 PRD](../prds/gortyn/phase-4-mesh-agent-forwarding.md)
> (decision 14's socket hygiene, P4-52), `crates/proxenos-daemon/src/agent/host_door.rs`
> (`verify_parent`, `chmod_and_verify`), `crates/proxenos-ssh/src/enable.rs`
> (`identity_agent_door_for`), `proxenos_ipc::agent_door_socket_path` (the one
> shared derivation).

## The two spellings

The standard is: the door is a socket owned by the daemon's uid at exactly
mode 0600, inside a real, non-symlink directory owned by that uid with no
group or other bits. Both crates share only the PATH derivation
(`proxenos_ipc::agent_door_socket_path`). The judgement is written twice:

- the daemon, at bind: `host_door::verify_parent` (the parent) and
  `chmod_and_verify` (the socket, against `DOOR_SOCKET_MODE`);
- `proxenos-ssh`, before writing a live `IdentityAgent` line:
  `enable::identity_agent_door_for`, which since the gortyn/4.6 review
  (`fbcd12ca`, F-73) calls two pure predicates of its own,
  `is_private_dir_of` (the parent) and `is_door_socket_of` (the socket, with
  its own `0o600` literal), tabled arm by arm in
  `door_standard_predicates_table`.

## Where they already differ (none of it harmful today)

- **A relative parent.** The daemon refuses a parent that is not absolute
  (an exported-but-empty `XDG_RUNTIME_DIR`). `enable` takes `door.parent()`
  as given and `lstat`s it relative to its own working directory.
- **Which uid.** The daemon compares against `getuid()` (`main.rs`), and
  `enable` against `geteuid()`. They agree unless either binary runs setuid,
  and neither does.
- **The mode.** 0600 is written three times: the daemon's
  `DOOR_SOCKET_MODE`, `enable`'s literal, and the prose in `enable`'s error.
  A change to one does not fail the others.

## Shape of a fix

Move the classification into ONE pure function in `proxenos_ipc`, beside
`agent_door_socket_path`, taking the two `lstat` results and the expected
uid and returning a typed verdict (ok, or which rule failed). Both crates
then call it and keep only their own remedy text. `proxenos_ipc` is already a
dependency of both, so this adds no dependency. `enable`'s two predicates are
the natural starting point: they already have that shape, and their table
moves with them and then covers the daemon's side too, which today has no
arm-by-arm table of its own.

## Triggers

- Any change to the door's standard: the mode, the parent rule, or the
  uid source.
- A second external checker, for example the app or a Windows named-pipe
  door.
