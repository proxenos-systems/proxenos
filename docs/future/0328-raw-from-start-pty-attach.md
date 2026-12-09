# future/0328 — A raw-from-start mode on PTY attach (wire option)

> **Status:** Open
> **Kind:** deferred-feature
> **Blocking:** Not blocking. Today the test-client's `sandbox attach --raw` sets the guest terminal
> raw through an `sh`/`stty` handshake, client-side. Trigger: (a) an integration that uses attach as
> a program-to-program transport is shipped or documented, or (b) a second program-to-program
> consumer of attach appears (an IPC client other than the test-client, or a guest without
> `sh`/`stty`).

## What

A PTY attach (`SandboxAttach`, IPC tag 91) starts the guest child on a terminal in the kernel's
default cooked mode. Bytes that reach it before the child sets its own mode are echoed, edited, or
turned into signals (`0x03` → SIGINT).

On 2026-12-08 a macOS AVF sandbox was measured through `test-client sandbox attach --raw-output`,
with the guest command running `stty raw -echo` first:
- an immediate write of the bytes 0x00..0x3F came back as 40 echoed bytes, and the command never
  received its input;
- an immediate 1 MiB write was killed.

The same writes sent after a one-second delay, and 1 MiB in each direction, came through intact. A
transport that speaks as soon as the attach starts therefore cannot use a plain attach.

The test-client's `--raw` works around this client-side. It wraps the program in an `sh -c` line
(`attach_raw::WRAP` in `proxenos-test-client`) that checks for `stty`, sets the terminal raw, prints
a per-run marker and `exec`s the program; a missing `stty` and a failing one each print their own
refusal marker instead. Stdin is held until the ready marker arrives. Only the test-client gets
that, and only on guests with `sh` and `stty`.

## The design sketch

- `SandboxAttachRequest.raw = 9` and `ExecRequest.raw = 9`, plus a `SandboxAttachResponse.raw = 1`
  echo, so an older daemon reads false and the client refuses.
- The entrypoint applies `cfmakeraw` to the slave right after `open_pty_pair` and before the PTY
  registry entry exists, so no `PtyInput` can meet cooked mode.
- The one builder, `LiveControlChannel::start_attach`, serves all four backends, Windows HCS
  included, on the same Linux entrypoint.
- The invariants.md PTY bullet keeps its three properties (no new authority, refusals before the
  mode switch, no reattach). Its "`0x03` … raises SIGINT" clause becomes cooked-mode only.

The field numbers were read at `ff58dbc627a4d3671c6f55a34a2b5d3d0ab92550`; re-read them at the head
before building.

## Why deferred

It is permanent wire surface (three append-only fields, T1) for one internal consumer. The operator
chose the client-side option, which covers that consumer with no permanent mechanism.
