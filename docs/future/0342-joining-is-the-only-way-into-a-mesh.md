# future/0342 — Joining is the only way into a mesh

> **Status:** Open
> **Kind:** deferred-feature
> **Blocking:** Not blocking. Planned for after the first testers. It is a breaking change for machines whose mesh is
> turned on by `config.toml` alone. A plan goes to the operator before any code.

## The gap

Two things turn the mesh on, and either is enough:

- `join.toml`, the settings file that `proxd join` writes and `proxd leave` removes;
- a `[mesh]` table in `config.toml`, which a person types.

So a machine can be in a mesh without a join, and `proxd leave` alone does not always end it: with a `[mesh]` table
still there, the daemon does not start until a person removes the table
([Leaving a mesh](../user/adding-a-machine.md#leaving-a-mesh)).

## What it would be

- `join.toml` is the one switch. The mesh is on when it is there, and off when it is not.
- `[mesh]` holds further settings only, and turns nothing on.
- There is one way in, `proxd join`, and one way out, `proxd leave`.

## What has to come first

`proxd join` has to write `join.toml` for every machine that may be in a mesh. In these cases it installs the root key
and the member list, but writes no `join.toml`, and prints lines for `config.toml` instead:

- **The machine that itself runs the mesh's coordinator,** on a mesh with a relay. The join refuses settings that name
  this machine as the coordinator. Today that machine is set up in `[mesh]`, with `serve_coordinator = true`.
- **A join that names no coordinator,** on a mesh with a relay that this machine uses. The two files from the phone never
  name one.
- **A pasted block that names a coordinator,** on a mesh with no relay.
- **A coordinator whose relay does not fit this machine's other relays:** `relay_selection` leaves that relay out, or it
  is not one of Proxenos's relays while another relay that this machine uses is.

Also without a `join.toml`: a machine that uses beta relays and production relays of Proxenos together, whether the join
names a coordinator or not. It can have only one entitlement address, so the join prints no such lines and asks for a
`relay_selection` that names relays of one kind. A join that names this machine itself as the coordinator gets the
first case's line, and is then told of the mix too; beside an earlier `join.toml` it is told to leave and join again
first.

In every other case where the join installs those two but refuses the settings, what it was given is wrong: it says
why, and a join with the right values writes the file. If only the writing of `join.toml` failed or was cut off, the
way on is the same join again. A join can also refuse before it installs anything, because of what is on the machine
already (see "How such a machine moves over" below).

## Whom it breaks

A machine with a `join.toml` keeps its mesh. A machine without one loses it until it joins again:

- a machine that was set up by hand;
- a machine whose join wrote no `join.toml`: one of the cases above, or a join by a `proxd` from before that file.

## What a plan has to settle

- **What the daemon does with a `[mesh]` table and no `join.toml`:** refuse to start and name the way on, or start with
  the mesh off and say so.
- **How such a machine moves over.** A join refuses a root key that no join installed, a join record from before
  `join.toml`, and a `[mesh]` table that names other paths for the root key or the member list. Each needs a step by
  hand today.
- **The rule texts.** `CLAUDE.md`, `.claude/rules/mesh.md` and `docs/architecture/invariants.md` describe today's two
  sources. They change only with the operator's approval.
