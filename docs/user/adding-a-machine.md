# Adding a machine to your mesh

This guide covers the machine's side of adding it to a mesh you manage from
the Proxenos Root app on your phone. You run three commands on the machine:

| Command | What it does |
| --- | --- |
| `proxd identity` | Makes the machine's two mesh keys if they don't exist yet, and shows what the phone needs to add it |
| `proxd join` | Checks the files the phone sends back, asks you to confirm the mesh's root key, installs the files and shows a join code |
| `proxd leave` | Removes what `proxd join` installed, and nothing else |

None of them starts the daemon. Their output and flags may still change
between releases, so don't build scripts around them yet.

**What the phone does today.** Proxenos Root does not yet have the steps
this guide's step 2 describes: an "Add a machine" screen that takes the
identity, the join block, and a place to type the join code. Until it does:

- add the machine at a ceremony as you do now, with the two keys from the
  identity line (`endpoint_id` and `capability_pubkey`);
- give `proxd join` the two files the phone shares after the ceremony
  (`root-pub.sec1` and `snapshot.bin`); the pasted block needs a phone app
  that makes it;
- `proxd join` still shows a join code at the end; there is nowhere to type
  it yet, and nothing waits for it.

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

## 1. Show the machine's identity

```
proxd identity
```

It prints one line of text (the machine's identity), saves the same line as
`identity.proxid` in the state directory's `mesh` folder, and prints eight
words. Send the line or the file to your phone (mail, a message, a shared
folder or a nearby transfer all work: it holds only public keys and the
machine's name). The `.proxid` extension is provisional.

The first run makes the keys, so the daemon must be stopped for it. Once the
keys exist, `proxd identity` shows them even while the daemon runs.

## 2. Add the machine on the phone

(Not in Proxenos Root yet: see "What the phone does today" above.)
In Proxenos Root, add the machine with the identity you sent. The phone asks
for the eight words: check they match what `proxd identity` printed. When the
phone has signed the new membership, it gives you the files for the machine:
the mesh's root key and the signed member list, as two files or as one block
of text.

## 3. Join

With the files:

```
proxd join root-pub.sec1 snapshot.bin
```

Or paste the block (it starts with `proxenos-join v1`), then end the input
(Ctrl-D, or Ctrl-Z then Enter on Windows):

```
proxd join -
```

`proxd join` first checks that the member list is signed by the root key it
came with, and that it names this machine's own keys. Then it asks you to
type the 16 characters the phone shows under the mesh's root key. It shows
nothing of the key it received until what you type matches: read the
characters from the phone, never from the message that carried the files.
For an unattended install, give them with `--root-fingerprint`.

When it has installed the files, it prints the lines to add to
`config.toml`, then a join code. Type the join code into the phone to finish
(once the phone has the step; see "What the phone does today").
Add the printed lines to `config.toml` in the state directory, then start
the daemon.

If your mesh has no relay, the printed lines include a `[[mesh.peers]]`
entry for each machine already in the mesh, and this machine's own entry,
which you add to each of the other machines' `config.toml`. Each of those
machines' firewalls must also let this machine's address through.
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
- a root key is already installed: a machine belongs to one mesh at a time.
  To move to another mesh, run `proxd leave`, then join. Joining the same
  mesh again also needs a `proxd leave` first, for now;
- `config.toml` sets `root_pub_path` or `snapshot_path` to anything other
  than the default under the state directory's `mesh` folder;
- a root key or member list is already in place that `proxd join` didn't
  put there. It never adopts or overwrites a file you placed; move it away
  first.

If a join stops part-way, run `proxd leave` to clean up, then join again.

## Leaving a mesh

```
proxd leave
```

It removes the root key, the member list and the join's own record, if
`proxd join` installed them. It checks every file before deleting any: a
root key whose bytes differ from the one the join installed, or a member
list the join's root didn't sign, stays where it is, and `proxd leave` tells
you what to remove by hand. The machine's keys and `config.toml` stay.

After leaving, the daemon won't start until you remove the `[mesh]` table
from `config.toml` (or join a mesh again).
