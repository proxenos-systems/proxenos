# Adding a machine to your mesh

This guide covers the machine's side of adding it to a mesh you manage from
the LLM Root app on your phone. You run three commands on the machine:

| Command | What it does |
| --- | --- |
| `proxd identity` | Makes the machine's two mesh keys if they don't exist yet, and shows what the phone needs to add it |
| `proxd join` | Checks the files the phone sends back, asks you to confirm the mesh's root key, installs the files, writes this mesh's settings and shows a join code |
| `proxd leave` | Removes what `proxd join` installed and proxd's own copies of the member list and of the grant set, and nothing else |

None of them starts the daemon. Their output and flags may still change
between releases, so don't build scripts around them yet.

**What the phone cannot do yet.**

- **Remove a machine.** LLM Root needs a request file for this, which a computer
  makes. If the machine still waits for its join code on the phone, no file is
  needed.
- **Add a relay other than the managed relay.** This needs a request file too.
  LLM Root Beta adds the managed relay itself (see
  [Add the managed relay first](#add-the-managed-relay-first)). It refuses a
  request file that adds a machine or a coordinator, or that changes the keys of
  a machine.
- **Give permissions.** With the default settings, SSH from one machine to
  another needs a permission that you sign on the phone. LLM Root signs it from
  a request file, which a computer makes.

After the relay is in your mesh, "Add a machine" keeps it.

## Before you start: stop the daemon

`proxd join` and `proxd leave` refuse to run while the daemon (or another
`join` or `leave`) is using the state directory. They say so, and change
nothing. Stop the daemon first, and keep it stopped until the command
finishes.

A daemon from an older Proxenos release doesn't take the lock these commands
check. Stop it before you run them, and don't start it again until they're
done.

The lock is a small empty file beside the state directory (for example
`~/Library/Application Support/.proxenos.proxd-lock` on a Mac), so your
account must be able to create files in the state directory's parent.

**Where `proxd` is, if you installed only the desktop app.** On a Mac it is
inside the app: `/Applications/Proxenos.app/Contents/MacOS/proxd`. On Linux
the app keeps a copy at `~/.local/share/proxenos/bin/proxd` once "Start the
daemon at login" has been on in its Settings, and the copy stays when the
switch is off. On both, turn that switch on once first (it also writes the
first `config.toml`), and type the full path wherever this guide says
`proxd`. `proxd identity` and `proxd join` need the daemon stopped: turn the
switch off before step 1, and on again at the end of step 3.

## Add the managed relay first

Proxenos Systems PBC operates this relay. Only LLM Root Beta offers it for now.
Do it before you add your first machine.
Each machine then gets the relay's settings when it joins.

1. Tap **Add the managed relay**. The app tells you what the relay gets and
   what it sees.
2. Tap **Review and sign**. The review shows the relay and its coordinator, and
   the coordinator's id. The app has both built in, so you do not need to compare
   them. Then sign.
3. Your mesh also needs access to the relay. In the beta, we add the access after
   you sign. Connect your machines after that.
4. Go on with step 1 below.

If your mesh had machines before the relay, the phone shows the steps for them.
You find these steps again under **Connect your machines** on the first screen.
A machine that still waits for its join code has its own steps. Tap it on the
first screen.

## 1. Show the machine's identity

```
proxd identity
```

It prints one line of text (the machine's identity), saves the same line as
`identity.proxid` in the state directory's `mesh` folder, and prints eight
words. Send the line or the file to your phone (mail, a message, a shared
folder or a nearby transfer all work: it holds only public keys and the
machine's name).

The name is the one the daemon pins on its first start: the `--node-name`
or `PROXENOS_NODE_NAME` that start is given, or else this machine's host
name, made into a valid name (lowercase, `local` if nothing usable is
left). `proxd identity` pins nothing, so until the daemon has started once,
give `proxd identity` the same `--node-name` or `PROXENOS_NODE_NAME` the
daemon's first start will have, or neither. Once the daemon has pinned a
name, `proxd identity` shows it, and refuses a different `--node-name` or
`PROXENOS_NODE_NAME`, as the daemon's start does.

The first run makes the keys, so the daemon must be stopped for it. Once the
keys exist, `proxd identity` shows them even while the daemon runs.

## 2. Add the machine on the phone

1. In LLM Root, tap **Add a machine**. Paste the line, or tap **Choose the
   file** and pick `identity.proxid`. Opening that file from a mail or a message
   can also bring you here.
2. Enter the eight words, in order. Read them on the machine itself, where
   `proxd identity` printed them, never in the message that brought the
   identity: only so do they show that the identity is that machine's. For each
   word, type its first letters and tap it. If the words don't match, nothing is
   added.
3. Change the name if you like. It stays on the phone.
4. Tap **Review and sign**. The review shows what changes in your mesh, with the
   new machine and its eight words. Then sign.
5. The phone now shows **Finish on** and the machine's name. It gives you the
   mesh's root key and the signed member list for the machine. In a mesh with the
   managed relay you get one join file. In any other mesh you get two files. In
   both cases you can also share one block of text. Go on with step 3 below.

You can leave that screen and come back: LLM Root's first screen lists each
machine that is "waiting for its join code". Before the next request it asks
what to do with such a machine. **Keep it** if it joined and you no longer have
its code. **Take it out** leaves it out of the next list you sign. If it did
join, it loses its place in the mesh with that list.

## 3. Join

With the join file, if your mesh has the managed relay:

```
proxd join mesh-join-2-20270104-0930.txt
```

The name holds the number of the member list and the date and time when you
signed it. Use the name of the file that the phone gave you. The file also names
the relay's coordinator, so you do not edit `config.toml`.

With the two files, in any other mesh:

```
proxd join root-pub.sec1 snapshot-1.bin
```

The phone names the member list by its number, which goes up with each list
it signs: `snapshot-1.bin` is a mesh's first. Use the name of the file the
phone gave you, here and wherever this guide says `snapshot-1.bin`.

Or paste the block (it starts with `proxenos-join v1`), then end the input
(Ctrl-D, or on Windows Enter and then Ctrl-Z):

```
proxd join -
```

`proxd join` first checks that the member list is signed by the root key it
came with, and that it names this machine's own keys. Then it asks you to
type 16 characters: the ones that the phone shows on its "Finish on" screen
(four groups of four). They are also the Fingerprint under "Show root key QR +
fingerprint", not the "Public key" line of its first screen.
It shows nothing of the key it received until what you
type matches: read the characters from the phone, never from the message
that carried the files.
For an unattended install, give them with `--root-fingerprint`.

When it has installed the files, it writes this mesh's settings to
`join.toml`, beside `config.toml` in the state directory, and shows a join
code. Type the join code into the phone's "Finish on" screen to finish: the
phone then says that the machine has joined. A machine that a request file
added has no such screen, and needs no code.
If the phone tells you to, copy the same member list over the one that one of
your other machines uses: the others take it from there. In a mesh with the
managed relay they get the list through the relay's coordinator. Then start the
daemon.

`proxd join` wrote `join.toml`, a next join replaces it, and `proxd leave`
removes it, with anything you add to it. Your own settings go in
`config.toml`, which wins over `join.toml`.

In three cases you also add lines to `config.toml` before you start the daemon:

- **Your mesh has a relay, and what the phone gave you doesn't name its
  coordinator.** The two files never do. `proxd join` then writes no
  `join.toml`. It says so and prints the lines to add, with two values to fill
  in: take them from what the relay's operator gives you. A managed relay is a
  relay that Proxenos Systems PBC operates. If the relay is a managed beta
  relay, `proxd join` also prints the lines for its entitlement address, already
  filled in. For a relay of another operator, take any subscription lines from
  that operator too. If this machine is itself the coordinator, the next point
  holds instead.
- **This machine is itself the coordinator.** The `[mesh]` table must have the
  line `serve_coordinator = true`, if it isn't there yet. `proxd join` then
  saves no entitlement address either: if your relays need the one you gave, set
  it under `[mesh.entitlement]`, as shown below. For a managed beta relay,
  `proxd join` prints those lines, already filled in. In the file, `[mesh]` with that
  line under it comes first and `[mesh.entitlement]` below it: a line belongs to
  the table that it stands under.
- **Your mesh has no relay.** See [A mesh with no relay](#a-mesh-with-no-relay).

**Do not use managed beta relays and managed production relays together on one
machine,** the coordinator's included: a machine can have only one entitlement
address. If your mesh has both kinds, name relays of only one of them in
`relay_selection`, as shown below, before you join. If your mesh has a
coordinator, its relay must be among the relays that you name. If the
coordinator is another machine and its relay is not a managed one, `proxd join`
writes `join.toml` only if this machine uses no managed relay.

**A relay of your own with its own entitlement service.** For managed
relays, beta and production, do not give these arguments: `proxd join` knows
their addresses. The entitlement service of a managed relay receives your mesh's
root public key and this machine's network address. For another service, give its
address and the host name that your relays' names end in:

```
proxd join --entitlement-url https://entitlement.example.org --managed-suffix relay.example.org -
```

That address receives your mesh's root public key and this machine's network
address, so `proxd join` shows it and asks you to type its host name. For an
unattended install, give the host name with `--confirm-entitlement-host`. A
`[mesh.entitlement]` table in `config.toml` that sets an address or suffixes
wins over both. It looks like this:

```
[mesh.entitlement]
url = "https://entitlement.example.org"
managed_suffixes = ["relay.example.org"]
```

**To use only some of your mesh's relays,** name them under `[mesh]` in
`config.toml`, for example `relay_selection = ["usw1-1"]`. Without this line, the
machine uses all of them.

**What the coordinator does, if your mesh has one.** Your phone signs the
list of machines in your mesh, but it isn't always on, and it sends the list
nowhere itself. Once a new list is on one of your machines, the coordinator
gets it from there, holds it and hands it to the others, and it helps them
find each other. When you remove a machine, that is how the others find out.
It can't change the list: only your phone can sign it, and every machine
checks the signature.

**Your machines also pass the list on themselves.** Once a new list is on one of
them, every other machine that is on and can reach it takes it, normally within
seconds, with or without a coordinator. Grant sets travel the same way.

### A mesh with no relay

`proxd join` prints lines to add to `config.toml`. They include a
`[[mesh.peers]]` entry for each machine already in the mesh, and this
machine's own entry, which you add to each of the other machines'
`config.toml`. Then restart the daemon there: it reads that file only when it
starts. Each of those machines' firewalls must also let this machine's address
through.
The printed lines also turn on LAN discovery (`lan_discovery = true`), which
a mesh with no relay needs to find its peers. On a Mac it is off by default,
because while proxd runs it can disrupt the Mac's own discovery of printers,
AirPlay devices and `.local` names; the line accepts that cost.
On a Mac, macOS also asks whether proxd may find devices on your local
network: choose Allow. Without that permission the Mac reaches no other
machine on your local network. If you chose "Don't Allow", turn proxd on in
System Settings → Privacy & Security → Local Network.

### What `proxd join` refuses

It installs nothing, and changes nothing, when:

- the member list doesn't verify under the root key, or doesn't name this
  machine's keys (it was made for another machine, or this machine's keys
  changed after `proxd identity`);
- the 16 characters don't match (it says only that they didn't match);
- another mesh's root key is already installed: a machine belongs to one mesh
  at a time. To move to another mesh, run `proxd leave`, then join. What you
  typed in `config.toml` stays in force, so if it has a `[mesh]` table, change
  that before you join: remove the old mesh's `[[mesh.peers]]` and
  `[[mesh.coordinators]]` entries, its `relay_urls`, and
  `lan_discovery = true` if it is there (`proxd join` prints that line again
  if the new mesh needs it). Keep `lan_discovery = false`, unless `proxd join`
  then prints `lan_discovery = true`: in that case, replace it with the
  printed line. Remove `relay_selection` unless it names relays of the new
  mesh. With only the old mesh's relay names in it, `proxd join` sets no
  coordinator, the machine uses no relay, and it doesn't learn of later
  membership changes. Check that `verifier_policy` and `[mesh.entitlement]`
  suit the new mesh too. If `ssh_agent_forward_seat`, at the top of the file,
  names a machine of the old mesh, change or remove it;
- this machine is in the mesh already, and the member list you give is older
  than the one it has, or is a newer one while `join.toml` is there (see
  [Joining the same mesh again](#joining-the-same-mesh-again));
- the host name you type for `--entitlement-url` is not that address's;
- `config.toml` sets `root_pub_path` or `snapshot_path` to anything other
  than the default under the state directory's `mesh` folder;
- a root key, a member list or a `join.toml` is already in place that
  `proxd join` didn't put there. It never adopts or overwrites a file you
  placed; move it away first.

It can also install the files and still write no settings, when the
coordinator or the entitlement address it was given doesn't fit the member list
or your relays, when this machine uses a relay and nothing named its
coordinator, or when it uses managed beta relays and managed production relays
together.
It then says why, and an earlier `join.toml` stays as it was. Put that right and
join again. If it says that this machine uses managed beta relays and managed
production relays, set `relay_selection` first, as [step 3](#3-join) says. If
this machine is itself the coordinator and uses a relay, a join that names this
machine, or no coordinator, writes no `join.toml`: the `[mesh]` table in
`config.toml` must have the line `serve_coordinator = true`. If an earlier
`join.toml` is on that machine, run `proxd leave` and join again first. If you
gave an entitlement address of your own at an earlier join, `proxd leave`
removes it too: note it first and give it again.

If a join stops part-way, run `proxd join` again. If it refuses, do what it
says: it may send you to `proxd leave` first.
If `proxd leave` refuses, it removes nothing and tells you what to do by hand.

### Joining the same mesh again

You can run `proxd join` again on a machine that is already in the mesh, for
example to write its settings again:

- with the member list the machine already has, it writes `join.toml` again,
  unless the settings do not fit (see
  [What `proxd join` refuses](#what-proxd-join-refuses));
- with a newer list, it takes the list if there is no `join.toml`. If there is
  one, run `proxd leave` first, then join;
- with an older list it refuses: that could bring back a machine you removed.

## Leaving a mesh

```
proxd leave
```

It removes the root key, the member list, `join.toml` and the join's own
record, if `proxd join` installed them, and `snapshot.kept.bin` and
`grant-set.kept.bin`, proxd's own copies of the newest member list and of
the newest grant set. It checks every file before deleting any, and
if one fails a check it deletes nothing: a root key whose bytes differ from
the one the join installed, a member list the join's root didn't sign, or
any file it can't tell is the join's stays where it is. Then `proxd leave`
names the files it has confirmed are the join's, for you to remove by hand
with the daemon stopped. Where it can't tell whether the join placed the
root key or the member list, it names that file separately, to remove only
if the join placed it. The machine's keys and `config.toml` stay.

It names no file at all when this machine has no join record, when the
record can't be read, is damaged or was written by an older proxd, when the
record is another machine's, or when it can't read this machine's transport
key (`transport.key` in the state directory's `mesh` folder). See
[When `proxd leave` names no file](#when-proxd-leave-names-no-file).

After leaving, the daemon starts with the mesh off. If `config.toml` has a
`[mesh]` table, it won't start until you remove the table (or join a mesh
again). `[grants] enforce` set to `"audit"` or `"on"`, and
`ssh_agent_forward_seat`, need the mesh too: turn them off, or the daemon
won't start.

### When `proxd leave` names no file

This can happen when an older proxd wrote the join's record, after this
machine's transport key was removed or replaced, or after files were copied in
from another machine. `proxd join` refuses too while the old join record is
there. To clean up by hand:

1. Stop the daemon.
2. In the state directory's `mesh` folder, look for the files a join
   installs: `root-pub.sec1` (the root key), `snapshot.bin` (the member
   list), `join-install.json` (the join's record), and any
   `root-pub.sec1.join-tmp`, `snapshot.bin.join-tmp` or
   `join-install.json.tmp` left by a join that stopped part-way. Beside
   `config.toml`, look for `join.toml` (this mesh's settings) and
   `join.toml.join-tmp`.
   `snapshot.kept.bin` and `grant-set.kept.bin` (and a `.tmp` beside either)
   are proxd's own copies of the member list and of the grant set: remove
   them too if you remove the member list.
3. Check each one before removing it, and remove only the files you know
   came from a join you ran on this machine: `proxd leave` couldn't confirm
   any of them. Keep `transport.key`, `capability.key` and
   `identity.proxid`; they are this machine's own.
4. If `config.toml` has a `[mesh]` table, remove it, or the daemon won't start.
   It won't start either while `join.toml` is there without the root key.

Then you can join again.

## The machine's keys

This machine has two mesh keys, in the state directory's `mesh` folder:
`transport.key`, which proves which machine this is to the rest of the
mesh, and `capability.key`, which signs what this machine asks other
machines to do. They are private keys: never send them anywhere (the
identity line and `identity.proxid` hold only their public halves).

They are protected the way SSH keys are: by file permissions that let only
your account open them (and, as with any file, the computer's
administrators), not by encryption. Proxenos refuses to use a key file that
other users can open. Anything running as your account can read them.
Backups, such as Time Machine, carry copies of them.

### If a copy of the keys may have leaked

Replace them:

1. Remove this machine from the mesh. If it still waits for its join code on
   the phone, tap **Renew certificates** there, choose **Take it out** and
   sign (if it is your only machine, leave it for now: the phone asks about it
   at step 5, choose **Take it out** there). Otherwise the phone needs a request
   file for that (see "What the phone cannot do yet" above). If the machine has
   joined, is your only one and your mesh has no relay, do steps 2 to 6 first and
   remove the old entry after them: a mesh needs at least one machine. The other
   machines stop trusting the old keys once they have the new member list.
   In a mesh with no relay, and no coordinator other than this machine, put the
   new member list on one of the other machines: the rest take it from there
   when they are on and can reach it. Until a machine has it, it keeps trusting
   the old keys, so check the app's Grants pane, "Other machines". To put a
   member list on a machine, copy the phone's new list over its
   `snapshot.bin` (in the state directory's `mesh` folder, unless its
   `[mesh]` table names another place). It must be newer than the list the machine
   last had: proxd does not go back to an older one, also after a restart.
   On Windows, copy it, do not move it: a moved file keeps its old
   permissions, so a running daemon ignores it and keeps the old list, and a
   daemon that starts with it refuses to start.
2. Stop the daemon and run `proxd leave` (see
   [Leaving a mesh](#leaving-a-mesh)). Run it before you delete the keys:
   it needs `transport.key` to tell which files the join installed.
3. With the daemon still stopped, delete `transport.key` and
   `capability.key` from the state directory's `mesh` folder.
4. Run `proxd identity`. It makes two new keys and saves a new
   `identity.proxid`.
5. Add the machine on the phone again with the new identity, as in
   [step 2](#2-add-the-machine-on-the-phone). It comes back as a new
   member, with a new device uuid, so grants for this machine and anything
   that names its old device uuid, such as `<device-uuid>.mesh` SSH names
   and `ssh_agent_forward_seat`, must be set up again.
6. Run `proxd join` with the files the phone gives you, and finish as in
   [step 3](#3-join). If `config.toml` has a `[mesh]` table, keep it, because
   `proxd join` reads its settings, and add only printed lines it doesn't
   already have. If your mesh has no relay, also replace this
   machine's old `[[mesh.peers]]` entry on each of the other machines with
   the new one `proxd join` prints, and restart the daemon there. They let it
   in only once each has the member list you gave `proxd join`: put that list on
   one of them, and the others take it from there. If this machine serves the
   mesh's coordinator (`serve_coordinator = true`), the other machines'
   coordinator entry still names its old `endpoint_id`, and they stop getting
   membership updates from it, so they keep trusting the old keys until they have
   the new member list: put it on one of them, and the others take it from
   there.
