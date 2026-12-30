# future/0341 — A sandbox that ends while a command is stopped, at its time limit or by a signal, is reported as if it still ran

> **Status:** Open
> **Kind:** limitation
> **Blocking:** Not blocking. A recipe launch can report a sandbox as launched that has just ended.
> **Related:** [future/0214](0214-an-agent-learns-why-it-was-refused-only-when-its-repository-says-where-to-look.md) (the
> agent instructions, whose launch step showed it), `docs/architecture/harness-recipes.md`,
> `owed/release-readiness/t7/16` (Windows), `owed/release-readiness/t4/14` (macOS)

## The gap

A command that is not done at its time limit is stopped: SIGTERM, then SIGKILL, with a few seconds for each. If the
sandbox ends in those seconds, or its control channel is lost, `exec_in`
(`crates/proxenos-sandbox/src/backend/control_host.rs`) still answers `WallClockExceeded`, as for a command that was
stopped in a sandbox that runs on. Only the detail of the exec's audit row, `sandbox.exec_failed`, says "the control
channel closed during the stop". The caller is not told.

A recipe launch goes on when its install command for the agent instructions runs into the time limit, and ends when the sandbox has ended. So it
looks at the sandbox's row after the time limit (`place_agent_instructions` in `crates/proxenos-kernel/src/recipe_launch.rs`).
Mostly that look comes too early: the channel closes first, and the row only after the backend has seen the end and
cleaned up. The command then reads as `wall_clock`, and the launch goes on.

A command that a signal ended has the same gap. A sandbox that is ending can end the command by a signal first, and its
row closes only after that report. The launch looks at the row then too, mostly too early; the command reads as `failed`, and
the launch goes on.

Some ends proxd does not see at all. On macOS a guest reset leaves the VM hung, with the row and the channel open, and a
command that was running stays pending (`owed/release-readiness/t4/14`). So a reset at any time while the command runs
reads as the time limit. On Windows proxd does not see a VM that stops by itself either: the row stays open until a
destroy or the sandbox's own time limit, and after a guest reset the control channel still read as live for 40 seconds
(`owed/release-readiness/t7/16`). So the look at the row does not help there. Whether a command that is running then
ends at once is not recorded, so such a reset may read as the time limit too.

## Bounds

- At the time limit, the command must first use up its whole time, which is 60 seconds for this one. Where the end closes
  the channel, it must also fall in the few seconds after that: a channel that closes earlier ends the launch.
- After a signal, the command's report must arrive before the channel closes.
- Where the end closed the channel, the caller learns it at the next command, as with a sandbox that ends just after its
  launch. After a guest reset on macOS, and perhaps on Windows, the next command can run into its own time limit
  instead.
- A setup command at its time limit ends the launch in any case.

## Candidate fix

The exec's report says that the control channel closed during the stop, and each caller decides what that means for it.
The report goes to every caller of `exec_in`, so this is a change of its own. It does not help where the channel stays
open after the end, as after a guest reset on macOS and perhaps on Windows.
