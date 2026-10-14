# future/0262 — A Windows pipe listener can lose its name to another account

> **Status:** Open
> **Kind:** defect
> **Severity:** minor
> **Blocking:** Not blocking. `proxenos_ipc`'s named-pipe listener drops the
> instance in hand when a client's connect fails, or when it cannot stand up
> the next instance. With no other connection open, that frees the pipe's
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
that a retry cannot take a name back. The wording was corrected in the same
PR; this note holds the defect.

## The scenario

1. A Windows proxd's pipe listener holds one idle instance, and no client
   connection is open: a door with no `.mesh` session in flight, or an IPC
   pipe with no client.
2. Either a client's connect fails (a client that opens and closes before
   `ConnectNamedPipe` runs), or standing up the next instance fails after a
   connect (resource exhaustion). The listener drops the instance it holds.
   No instance of the name is open, so the name is free.
3. A process of another account creates the name first, with its own DACL.
4. The listener's refill creates without `FILE_FLAG_FIRST_PIPE_INSTANCE`.
   Where the other DACL grants proxd's user `FILE_CREATE_PIPE_INSTANCE`,
   proxd's instance joins that pipe object, under that DACL; otherwise every
   refill fails (the door's loop WARNs once, then logs at debug). Either way
   the name stays the other process's until it exits, and the owner's
   clients that land on its instances talk to it. proxd's next start refuses
   while the name is held (the first-instance bind).

## Bounds

- A foreign account cannot cause step 2: the pipe's DACL (owner +
  `LocalSystem`) refuses its open. It must wait for a failure and win a
  short race with a loop of creates.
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

1. **Keep an instance through both failures.** Disconnect the failed client
   (`DisconnectNamedPipe`) and reuse the instance, so the listener never
   closes its last one while it runs. Needs a measurement that tokio's
   `NamedPipeServer` connects again after `disconnect`, and a bound for an
   instance that keeps failing.
2. **Re-claim, never join.** An empty slot creates with
   `FILE_FLAG_FIRST_PIPE_INSTANCE`. If that fails because the listener's own
   connections are still open, the refill joins only after
   `proxenos_ipc::pipe_owner_sid` (gortyn/8.1, P8-7a) shows the pipe's owner
   is the one the first instance had. Needs a measurement that a server
   handle can read its pipe's owner.
3. **Client-side, for proxd's own clients.** Check the server's owner before
   sending a byte, as the upstream agent dial does (P8-7a). This cannot
   change OpenSSH at the door.
