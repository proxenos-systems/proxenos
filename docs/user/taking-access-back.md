# Removing a machine or a permission from your mesh

You remove a machine, or end a permission, on your phone. For both, the phone
needs a request file that a computer makes. Only a machine that still waits for
its join code on the phone can be taken out without one. The phone signs a new
member list or a new grant set. Nothing changes on your machines until they have
it.

1. Put the new files on **one** machine that is on: the member list first, then
   the grant set.
2. Every other machine that is on and can reach it takes them by itself,
   normally within seconds. A removed machine is cut off. SSH sessions that lost
   only their permission are closed too, but not on a machine whose enforcement
   is set to `audit`.

   **The relay can lag behind.** Your phone does not send the new member list to
   the relay. The relay gets it from one of your machines that is on, has the new
   list and is connected to the relay. Until then, the removed machine can still
   use the relay and can see there which of your machines use it. It cannot reach
   a machine that has the new list. This ends at the latest when its certificate
   ends, about 90 days after you last signed for it. If the relay restarts, the
   removed machine can connect again until one of your other machines that was in
   the old list and has the new one connects to the relay. On a machine that has
   the new list, **Fleet** shows when the relay has it too. If **Fleet** shows no
   line about it, that does not mean that the relay is behind.
3. On that machine, open the app and check that it took the new files. **Fleet**
   shows the number of its member list ("Installed epoch"). **Grants** shows the
   number of its grant set ("Sequence"); press **Refresh** first. They must be the
   numbers that the phone showed on its button when you signed. If the phone
   showed no grant set number, the grant set did not change. If a number is
   lower, copy that file again. If it stays lower, proxd's log says why. If the
   log says nothing, the file there is still the old one, or it is not where
   proxd reads it.
4. Then look at **Grants**, **Other machines**. It shows who has the same files
   as this machine. A machine that is off gets them when it is back and another
   one is on. Until then the old permission can still work **there**.

## What the app says, and what to do

The table has one word for the member list and one for the grant set:

| Answer | What to do |
|---|---|
| Synced | Nothing. If the word is amber, the grant set is too old or dated in the future: check the clock on that machine and on the phone, and set a wrong one right. If the word stays amber, sign a new grant set |
| Pending | Wait. If both machines are on and it stays so, copy the files to that machine. Until then, it may block everything that needs a grant |
| Newer | That machine has a newer one than this machine. Wait: this machine takes it by itself. If both machines are on and it stays so, copy the newer files to this machine. Do not copy older files to that machine. That machine may block everything that needs a grant meanwhile |
| Problem | Do what the note under the table says. The steps are below. If every machine says this, look at this one first |
| Unknown | It may be off, or run another version of Proxenos. A machine that can only coordinate always says this |

### The notes under the table

For a "Problem", the note says what to do. After it, in grey, stands proxd's own
reason.

- **Sign a new member list** or **Sign a new grant set:** do it on the phone. The
  two machines have different ones with the same number. For a new grant set the
  phone needs a request file, as said at the top.
- **Copy the files to that machine:** if the note stays, sign new ones on the
  phone.
- **Check the clocks on both machines:** set the clock that is wrong.
- **Remove that machine, then add it again:** do both on the phone. To remove it,
  the phone needs a request file, as said at the top.
- **Check the disk on that machine:** it has the new one, but may lose it at a
  restart.
- **Put both machines on the same mesh:** let that machine leave its mesh and join
  this one. If this machine is on the wrong mesh, do it here.
- **Update Proxenos on both machines:** their versions do not understand each
  other.
- **Check the machine you are on:** not the other one. Look at its clock, its key,
  and whether the member list names it.
- **Check that machine:** normally, a machine in order does not cause this. Update
  Proxenos there. If the note stays, or if somebody else may have used that
  machine, remove it from the mesh, as said at the top.

Another note does not need a "Problem":

- **Possibly an older Proxenos version:** if so, update Proxenos there. Until
  then, copy the files to that machine.

### Enforcement

This column shows the setting of each machine. A machine at `audit` or `off` does
not block everything that the grant set leaves out. Is a grant needed?

| Use | off | audit | on |
|---|---|---|---|
| Use of hosted models | Not needed | Recorded only | Needed |
| SSH logins from other machines | Needed | Recorded only | Needed |
| SSH signing for sandboxes on the machine | Not needed | Recorded only | Needed |
| SSH signing for other machines | Needed | Needed | Needed |

"Recorded only" means that the decision is recorded and nothing is blocked.

## What every machine can read

Every machine of your mesh gets the whole grant set. It holds no key and no
password, but it shows which machine may reach which, and until when. If a
machine should not see that, do not keep it in the mesh.

To stop one machine from handing the files on, set `serve_signed_state = false`
under `[mesh]` in its `config.toml` and restart proxd. The others still do.
On the others, the app shows "Sharing off" in the notes for that machine.
If it is your coordinator, it still gives out the member list.
