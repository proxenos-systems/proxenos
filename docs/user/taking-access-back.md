# Taking access back

You remove a machine, or end a permission, on your phone. The phone signs a new
member list or a new grant set. Nothing changes on your machines until they have
it.

1. Put the new files on **one** machine that is on: the member list first, then
   the grant set.
2. Every other machine that is on and can reach it takes them by itself,
   normally within seconds. A removed machine is cut off. SSH sessions that lost
   only their permission are closed too, but not on a machine whose enforcement
   is set to `audit`.
3. On that machine, open the app: **Grants**, **Other machines**. It shows who
   has the new ones. A machine that is off gets them when it is back and another
   one is on. Until then the old permission can still work **there**.

## What the app says, and what to do

| Answer | What to do |
|---|---|
| Has it | Nothing, unless it also says "enforces: off" or "enforces: audit" (that machine does not refuse everything the set leaves out) or "refuses everything" (check its clock; otherwise sign a new set) |
| Not yet | Wait. If both machines are on and it stays so, copy the files to that machine. If the small type says `newer`, that machine is ahead: do not copy older files there |
| Needs you | Look up the small type below. If every machine says this, look at this one first |
| Not known | It may be off, or run another version of Proxenos. A machine that can only coordinate always says this |

For "Needs you", the small type says which of these to do:

- **Sign a new one on the phone:** `conflict`.
- **Copy the files to that machine:** `too_large`, or `refused` with any reason. If
  `refused` stays, sign a new one.
- **Set the clock that is wrong:** `proof_refused: expired`,
  `proof_refused: not_yet_valid`.
- **Remove the machine on the phone and add it again:**
  `proof_refused: bad_signature`.
- **Check that machine's disk:** `not_saved`.
- **Let that machine leave its mesh and join this one:** `other_root`.
- **Check this machine, not the other one:** `not_confirmed` with any reason. Look
  at its clock, its key, and whether the member list names it.

## What every machine can read

Every machine of your mesh gets the whole grant set. It holds no key and no
password, but it shows which machine may reach which, and until when. If a
machine should not see that, do not keep it in the mesh.

To stop one machine from handing the files on, set `serve_signed_state = false`
under `[mesh]` in its `config.toml` and restart proxd. The others still do.
If it is your coordinator, it still gives out the member list.
