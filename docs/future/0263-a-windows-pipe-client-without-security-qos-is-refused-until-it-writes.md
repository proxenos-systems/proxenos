# future/0263 — A Windows pipe client without security QoS is refused until it writes

> **Status:** Open
> **Kind:** defect
> **Severity:** minor
> **Blocking:** Not blocking. `proxenos_ipc`'s named-pipe listener reads a
> client's identity at accept, before any byte is read. A client that opened
> the pipe without `SECURITY_SQOS_PRESENT`, and has not written yet, cannot be
> impersonated (Win32 1368), so it is unattributed: the host agent door
> refuses it and the host IPC pipe drops it. It fails closed, and never
> attributes a client to the wrong account. Proxenos's own clients open with
> QoS and are unaffected; a client that opens without it is refused whenever
> its first write lands after the read.
> **Trigger:** the next change to `accept_pipe_server` or
> `read_named_pipe_client`, or a report of an intermittent "agent refused
> operation" from a Windows client that is not OpenSSH.
> **Note:** The first trigger was met on 2026-12-23, when the fix for
> `future/0262` changed `accept_pipe_server`. That change does not fix this item.
> **Related:** future/0262 (the same listener); the gortyn/phase-8 PRD's
> P8-18 close text, which states this as an observed narrowing; R39 (the
> host pipe's identity read, which the door shares).

## Where it came from

gortyn/8.3's live check (M8.3, 2026-10-15), leg C6o. The 0082 probe's owner
leg opened the host agent door with a plain `CreateFileW(name, GENERIC_READ |
GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL)`, with no QoS flags, and closed
it without writing. The door logged:

```
WARN agent: refusing a host agent door connection whose identity could not be
read (later connections from this process log at debug) peer_pid=Some(11628)
cause=peer credential check failed: Unable to impersonate using a named pipe
until data has been read from that pipe. (os error 1368) refused_peers=1
```

In the same window, both stock `ssh-add -l` opens (C1 and C3) were attributed
to the owner. The operator ruled to file this and close 8.3 as built.

## The mechanism

Measured: the read is at accept. `accept_pipe_server` calls
`read_named_pipe_client` (`crates/proxenos-ipc/src/peer.rs`) as soon as a
client connects, and that calls `ImpersonateNamedPipeClient` before the
listener has read anything. The probe's open, without QoS flags, failed it
with 1368.

Assumed, not measured here:
- `CreateFileW` without `SECURITY_SQOS_PRESENT` gives the default QoS:
  impersonation level, with dynamic context tracking. Under dynamic tracking
  the named-pipe file system records the client's security context when the
  client writes, not when it opens. Until the first write,
  `ImpersonateNamedPipeClient` fails with `ERROR_CANNOT_IMPERSONATE` (1368).
- With `SECURITY_SQOS_PRESENT`, tracking is static: the context is recorded
  at open, and the read at accept works. tokio's `ClientOptions` default is
  `SECURITY_IDENTIFICATION | SECURITY_SQOS_PRESENT`, so Proxenos's own
  clients are attributable at open.
- Which flags Win32-OpenSSH opens the agent pipe with is not established
  here. Two live opens were attributed, which a prompt write could also
  explain.

## Bounds

- The listener never admits the wrong principal: an unreadable identity is
  `RawPipeClient::Unattributed`, which the door can only refuse and the IPC
  pipe drops. Nothing reaches the queue, and no audit row is written.
- A client without QoS that writes at once races the listener's read. A
  client that opens early and writes later is refused every time.
- The door WARNs once per pid and then logs at debug, so a client that
  retries does not flood the log.
- This predates gortyn/8.3 on the host IPC pipe (R39), and the door
  inherited it.
- An anonymous-level open is a different case: it never yields a SID, and
  the door refuses it by design.

## Options, none chosen

1. **Read the identity after the first bytes, outside the accept.** On
   1368, return the client from the accept as pending and read its identity
   in the connection's own task once it is readable, with a deadline; when
   the deadline passes, refuse. Never wait inside the single-accepter lock
   (review F3): a client that never writes would stall every other client.
   It needs a measurement that the identity becomes readable once the
   client's bytes have arrived, before the listener consumes any of them.
2. **Document the requirement.** A client of either pipe opens with
   `SECURITY_SQOS_PRESENT`. Proxenos's own clients already do. This cannot
   change a third-party client.

Either way, a Windows rig pins it: a client that opens without QoS and waits
before writing, refused today and attributed after option 1.
