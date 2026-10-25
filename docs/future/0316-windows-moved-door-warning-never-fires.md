# future/0316 — The moved-door warning never fires on Windows

> **Status:** Open
> **Kind:** defect
> **Severity:** low
> **Blocking:** Not blocking. A missed warning on Windows only: a production daemon's pipe is fixed, so the door moves only between dev builds.
> **Origin:** owed/gortyn/phase-8/01

## The gap

`docs/future/0129` (Resolved on main) made `proxenos-ssh dial` warn when the include's frozen
`IdentityAgent` door differs from the door the daemon's current socket path derives
(`enable::moved_door_warning`, and the `--force` it adds to the stale-template line through
`stale_include_warning`'s `plain_update`). It was built while Windows refused `--identity-agent`,
so it skips Windows: `dial` passes `current_door = None` there
(`crates/proxenos-ssh/src/main.rs`, the `Dial` arm's `#[cfg(windows)] let door = None`).

gortyn/8.3 (`df5cb740`) made the Windows door work: `enable --identity-agent` writes
`IdentityAgent "//./pipe/<name>-agent"` (`identity_agent_pipe_form`), the `-agent` twin of the
daemon's pipe (`proxenos_ipc::agent_door_pipe_name`). On the merged gortyn/phase-8 tree, an include
written against one daemon pipe and dialled against another (a different `--pipe`) names a door
nothing serves, and `dial` says nothing; the stale-template line's command also lacks the
`--force` a plain `enable` would need to rewrite the door.

Bounds: a missed warning only. No authority changes: the door is still gated by the daemon's own
checks, and ssh fails to offer `.mesh` keys exactly as on Unix before 0129. A production daemon
always serves the fixed `default_pipe_name()` (`\\.\pipe\proxenos`; `host_pipe_name`'s doc:
"the name is fixed and nothing can move it", `crates/proxenos-ipc/src/listener.rs`), so the door
moves only between builds that serve another pipe (the dev-only `test-seams` override,
`PROXENOS_TEST_PIPE_NAME`); there is no runtime-directory analogue of the Unix case. What a
production seat sees today is the stale wording below, not a silent loss.

## Text this makes stale

- `crates/proxenos-ssh/src/enable.rs`, `moved_door_warning`'s doc: "or Windows, which has no
  socket path and refuses `--identity-agent`."
- `docs/future/0129-a-moved-door-leaves-the-frozen-identityagent-line-pointing-at-nothing.md`,
  the close text: "Windows has no socket path and refuses `--identity-agent`, so it compares
  nothing."
- `crates/proxenos-ssh/README.md:129-131`, the stale-include line: `--identity-agent` is added
  "(not on Windows)", and "a door line on Windows" is listed as a reason for `--force`. Both are
  untrue since df5cb740 (`stale_include_warning` adds `--identity-agent` on every platform and no
  longer forces a Windows door line). Pre-existing on 3ae3318c, not brought by the main refresh;
  same root (Windows-door wording that df5cb740 made false), found by its merge reader.

## The fix this would take (candidate, unverified)

- In `dial` on Windows, derive the current door from the resolved daemon pipe
  (`resolve_pipe_name`) through `proxenos_ipc::agent_door_pipe_name` and render it with
  `identity_agent_pipe_form`, WITHOUT `identity_agent_door_pipe`'s existence check (0129's
  ruling: the door is derived, never observed, so "would now be at"). Pass it as `current_door`.
- `moved_door` already admits the `//./pipe/…` spelling (it starts with `/`) and compares
  without resolving; a table row per lane pins a moved and an unmoved Windows door.
- Correct the three passages above in the same change.
