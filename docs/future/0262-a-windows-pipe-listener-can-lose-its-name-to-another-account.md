# future/0262 — A Windows pipe listener can lose its name to another account

> **Status:** Open
> **Kind:** defect
> **Severity:** minor
> **Blocking:** Not blocking. When `proxenos_ipc`'s named-pipe listener
> cannot stand up a pipe instance (resource exhaustion), it drops the
> instance in hand. With no other connection open, that frees the pipe's
> name until the listener's refill, and the refill creates without
> `FILE_FLAG_FIRST_PIPE_INSTANCE`. A process of another account that creates
> the name in that gap keeps it for the rest of proxd's run, and the owner's
> clients reach it. This holds for the host IPC pipe and, since gortyn/8.3,
> for the host agent door.
> **Trigger:** the next change to `accept_pipe_server`, or a Windows seat
> that another local account shares.
> **Related:** the gortyn/phase-8 PRD's Q-2 (the door's exists-only check,
> whose compensators this narrows); `docs/user/ssh-agent-forwarding.md`'s
> Windows section, which states the gap.

## Where it came from

gortyn/8.3's local review (2026-10-14). The round-1 fix made the host agent
door's accept loop retry a failed accept instead of ending. Its first wording
said another process could take the door's name "only while proxd is down,
or in the moment after proxd fails to stand up a successor instance, which it
then retries". The read-only pre-check, and a side agent on its own, showed
that a retry cannot take a name back, and that a client's failed connect
freed the name too.

The connect half is closed in the same PR, by the operator's ruling: on a
failed connect the listener now stands the replacement up while the failed
instance is still open, so the replacement joins the listener's own pipe and
the name is never free on that path
(`a_failed_connect_stands_the_replacement_up_before_dropping_the_instance`).
The next pre-check found a third path, also closed in that PR. The daemon's
IPC loop drops an in-flight accept whenever reaping a finished connection
wins its select, and that dropped the instance the accept had taken. A guard
now returns the instance to the slot
(`a_cancelled_pipe_accept_keeps_the_name_and_hands_its_client_to_the_next`).
This note holds the case that is left.

## The scenario

1. A Windows proxd's pipe listener holds one instance, and no other client
   connection is open: a door with no `.mesh` session in flight, or an IPC
   pipe with no other client.
2. Standing up the next instance fails: after a client connects, or after a
   client's connect fails. The `?` returns before the slot is refilled, and
   the instance in hand drops. No instance of the name is open, so the name
   is free.
3. A process of another account creates the name first, with its own DACL.
4. The listener's refill creates without `FILE_FLAG_FIRST_PIPE_INSTANCE`.
   Where the other DACL grants proxd's user `FILE_CREATE_PIPE_INSTANCE`,
   proxd's instance joins that pipe object, under that DACL; otherwise every
   refill fails (the door's loop WARNs once, then logs at debug). Either way
   the name stays the other process's until it exits, and the owner's
   clients that land on its instances talk to it. proxd's next start refuses
   while the name is held (the first-instance bind).

## Bounds

- Step 2 needs a failed `CreateNamedPipeW` for a further instance of
  proxd's own pipe: resource exhaustion. A foreign account cannot open the
  pipe (its DACL is owner + `LocalSystem`), so it can only wait for such a
  failure and win a short race with a loop of creates.
- proxd's own instances keep their gates. The door's SID gate refuses every
  client but the daemon's own user, on an instance that joined a foreign
  pipe too. What reaches the other process is outside proxd: at the door,
  this user's agent requests (the data to sign and the hosts it reaches; it
  holds none of the keys); at the IPC pipe, whatever the client sends,
  credential bytes on an enroll included.
- Unix has no equivalent: a Unix listener keeps its one listening socket,
  and so its path, for its whole life.
- Step 4's join follows Microsoft's documented access rule for creating an
  instance of an existing pipe (`FILE_CREATE_PIPE_INSTANCE`); it is not
  measured here.

## Options, none chosen

1. **Keep the instance in hand.** On a failed create, keep that instance
   open (disconnect its client with `DisconnectNamedPipe` and reuse it)
   until a create succeeds, so the listener never closes its last instance
   while it runs. Needs a measurement that tokio's `NamedPipeServer`
   connects again after `disconnect`, and a bound for a create that keeps
   failing.
2. **Re-claim, never join.** An empty slot creates with
   `FILE_FLAG_FIRST_PIPE_INSTANCE`. If that fails because the listener's own
   connections are still open, the refill joins only after
   `proxenos_ipc::pipe_owner_sid` (gortyn/8.1, P8-7a) shows the pipe's owner
   is the one the first instance had. Needs a measurement that a server
   handle can read its pipe's owner.
3. **Client-side, for proxd's own clients.** Check the server's owner before
   sending a byte, as the upstream agent dial does (P8-7a). This cannot
   change OpenSSH at the door.
