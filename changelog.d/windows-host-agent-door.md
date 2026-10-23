section: Added

- **On Windows, `ssh_agent_forward_seat` opens the host agent door, and
  `proxenos-ssh enable --identity-agent` points OpenSSH at it.** The door is
  the pipe `\\.\pipe\proxenos-agent`; `enable` writes it as
  `IdentityAgent "//./pipe/proxenos-agent"`.
  `enable` says on success that the pipe was found by name only, its owner
  not checked. A non-default `--pipe` goes into both hooks as
  `//./pipe/<name>` too (OpenSSH's KnownHostsCommand parser folds `\\`), and
  a `--pipe` that is not a local pipe path is refused by `enable` and by both
  hooks. So is a pipe name Windows would open under another name: a `/` in
  it (with its `.` and `..` segments) or a trailing dot or space; every
  client that dials proxd or the HCS helper refuses such a name before
  opening anything. A proxd started with `ssh_agent_forward_seat` unset WARNs when
  another process holds the door's pipe name, since a leftover
  `IdentityAgent` line would send it your `.mesh` agent requests.
  ([#619](https://github.com/proxenos-systems/proxenos/pull/619))
