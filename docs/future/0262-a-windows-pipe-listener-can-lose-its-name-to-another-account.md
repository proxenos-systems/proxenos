# future/0262 — A Windows pipe listener can lose its name to another account

> **Status:** Resolved
> **Kind:** defect
> **Severity:** minor
> **Resolved:** release-readiness owed wave (2026-12-23) — the listener keeps
> its last instance open until the next one stands, and an empty slot claims
> the name as a first instance (rr-pipe-name-1). See "What closed it".
> **Blocking:** **The first signed Windows binary** (rr-sweep-picks-1): fixed
> before it ships; accepted at the source gate (PRD SRC-2) and named in
> `docs/security-posture.md` until its fix. When `proxenos_ipc`'s named-pipe listener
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
> Windows section, which stated the gap.

## What closed it

`next_pipe_client` in `crates/proxenos-ipc/src/listener.rs`, for the host IPC
pipe, the host agent door and the HCS helper's pipe:

- **The instance in hand stays open** while creating the next one fails, its
  client connected or its connect failed. The client waits and is then served;
  before, it was dropped. A cancelled accept puts the instance back, and an
  instance that has had its connect never takes another client.
- **A failed connect is retried after a pause**, on the next instance. Before, a
  connect that kept failing at once would have been a loop without a pause.
- **An empty slot claims, never joins** (option 2 below, without its owner
  check): it creates with `FILE_FLAG_FIRST_PIPE_INSTANCE` and waits while the
  name is held.
- **The empty store** (§Bounds) is closed apart from this: only proxd's own
  account can become the owner (`future/0301`).

Pinned by `next_pipe_client_tests` on every platform and by `pipe_refill_tests`
over real pipes on Windows; the runs are under "Proof".

What stays:

- proxd gives both names up when its shutdown begins, not when its process ends.
- While creates fail, a client waits instead of being dropped. A call to the HCS
  helper waits too: a stop gives up after 120 s (rr-operator-vm-stop-deadline-1), a
  create or a start waits until the helper's creates work again (`future/0090`).
- Not measured: another account trying to take the name (the tests claim it from
  proxd's own account, which has more rights on the pipe), and a real connect
  that fails.

## Proof (2026-12-23, #1051)

One batch at `155e4ff62e21a481cda1ed3c924e7db2dfbc8c57` on a Windows 11 box, without
administrator rights, with its predictions frozen before the run. Each splice takes one
rule away and fails its test with the predicted message; each control is the same test
without a splice. One test per run.

| Taken away | Test | Splice (MET, 1 failed) | Control (VIOLATED, 1 passed) |
|---|---|---|---|
| The instance in hand stays open while creates fail | `the_instance_in_hand_outlives_a_failing_create_table` | `20261224-022209Z-4040-000000` | `20261224-022156Z-2320-000000` |
| The same, over a real pipe | `a_failing_refill_never_frees_the_name_and_then_serves_the_client` | `20261224-022233Z-26672-000000` | `20261224-022202Z-22992-000000` |
| The same, its client gone | `a_client_that_leaves_during_a_failing_refill_does_not_free_the_name` | `20261224-022238Z-12876-000000` | `20261224-022159Z-26708-000000` |
| A cancelled accept puts the instance back | `a_cancelled_refill_puts_the_held_instance_back_table` | `20261224-022213Z-31544-000000` | `20261224-022150Z-11348-000000` |
| The same, over a real pipe | `a_cancelled_failing_refill_hands_its_client_to_the_next_accept` | `20261224-022242Z-8316-000000` | `20261224-022157Z-860-000000` |
| A connected instance keeps its stage | `an_instance_past_its_connect_is_never_connected_again_table` | `20261224-022217Z-13616-000000` | `20261224-022154Z-12032-000000` |
| An instance whose connect failed keeps its stage | `an_instance_past_its_connect_is_never_connected_again_table` | `20261224-022221Z-22292-000000` | `20261224-022154Z-12032-000000` |
| The pause after a failed connect | `a_connect_that_keeps_failing_is_a_slow_retry` | `20261224-022229Z-30688-000000` | `20261224-022152Z-7304-000000` |
| An empty slot claims the name | `an_empty_slot_claims_the_name_as_a_first_instance` | `20261224-022225Z-17992-000000` | `20261224-022153Z-30948-000000` |
| The same, over a real pipe | `an_empty_slot_never_joins_a_pipe_that_is_already_there` | `20261224-022247Z-26544-000000` | `20261224-022205Z-13824-000000` |
| A waiting client is in the slot when the accepts end | `a_listener_dropped_with_a_waiting_client_closes_it_and_frees_the_name` | `20261224-022251Z-13772-000000` | `20261224-022203Z-15572-000000` |
| That client is counted | `a_listener_dropped_with_a_waiting_client_closes_it_and_frees_the_name` | `20261224-022256Z-9720-000000` | `20261224-022203Z-15572-000000` |
| That client is let go with the listener | `a_listener_dropped_with_a_waiting_client_closes_it_and_frees_the_name` | `20261224-022259Z-24960-000000` | `20261224-022203Z-15572-000000` |
| A stop has a deadline | `only_a_stop_gives_up_on_a_helper_that_never_answers` | `20261224-022358Z-2892-000000` | `20261224-022139Z-31344-000000` |
| The same, behind the wall clock and `destroy()` | `a_stop_that_gets_no_answer_ends_and_keeps_the_sandbox_active` | `20261224-022416Z-13200-000000` | `20261224-022134Z-12304-000000` |
| Only a stop has it | `only_a_stop_gives_up_on_a_helper_that_never_answers` | `20261224-022412Z-9232-000000` | `20261224-022139Z-31344-000000` |

The rest of this note is as it was filed.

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
   clients that land on its instances talk to it (proxd's own clients now
   refuse it: option 3). proxd's next start refuses
   while the name is held (the first-instance bind).

## Bounds

- Step 2 needs a failed `CreateNamedPipeW` for a further instance of
  proxd's own pipe: resource exhaustion. A foreign account cannot open the
  pipe (its DACL is owner + `LocalSystem`), so it can only wait for such a
  failure and win a short race with a loop of creates.
- proxd's own instances keep their gates. The door's SID gate refuses every
  client but the daemon's own user, on an instance that joined a foreign
  pipe too. The IPC pipe has no transport SID gate; its real gate is the
  identity store's owner check. Dispatch keys the session by the connecting
  SID, so on a store that has an owner a foreign SID is refused
  (`AutoCreateRefused`, `unauthenticated`) before any session: a second
  account on a joined instance gets no owner authority (gortyn/phase-8
  review W6, refuted as stated).
- The residual is an EMPTY store. In step 2 the client whose connect
  triggered the failed refill is dropped before it is attributed, so if it
  was the first client the store ever saw, the users table stays empty. A
  second account that then reaches proxd's joined instance would be created
  the owner, and the real owner is refused from then on. The "owner =
  first connection" rule is kept (operator, 2026-10-16); W6 sharpened this
  bullet rather than changing it.
- What reaches the other process is outside proxd: at the door, this
  user's agent requests (the data to sign and the hosts it reaches; it
  holds none of the keys); at the IPC pipe, whatever a client that does not
  check the server's owner sends. proxd's own clients now check it (option
  3, below).
- Unix has no equivalent: a Unix listener keeps its one listening socket,
  and so its path, for its whole life.
- Step 4's join follows Microsoft's documented access rule for creating an
  instance of an existing pipe (`FILE_CREATE_PIPE_INSTANCE`); it is not
  measured here.

## Options (as filed: 3 done; the listener-side fix not chosen)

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
3. **Client-side, for proxd's own clients. Done** by gortyn/phase-8 review
   W1: `proxenos_ipc`'s `Connection::connect_pipe` reads the server's owner
   before sending a byte, as the upstream agent dial does (P8-7a), and
   admits only `LocalSystem` and the caller's own SID. A pipe object a
   foreign account created is owned by that account, so proxd's own
   clients (`proxenos-ssh`'s `dial` and `known-hosts`, the test client, the
   HCS helper client) refuse it, a joined instance of proxd's included.
   This cannot change OpenSSH at the door, nor the empty-store residual
   above, where the foreign account is the client.
