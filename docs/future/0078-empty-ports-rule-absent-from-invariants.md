# future/0078 — the empty-`ports` lattice rule lives only in the deep-dive, not in `invariants.md`

> **Status:** Open
> **Kind:** deferred-refinement
> **Blocking:** Nothing. The rule is implemented, enforced and tested; this is
> about where its normative statement lives.
> **First flagged:** repo-correctness hardening M4 (2026-08-19) — raised by
> Group G in its close and deliberately not taken there.
> **Owner:** founder

## The gap

M4 settled the empty-`ports` question (Direction A, full per-protocol): **empty
`ports` means the protocol's scheme default, on both sides of the lattice and at
enforcement** — `Https`→443, `Http`→80, `Ssh`→22, `Tcp`→nothing at all.
`is_subset_of` expands both sides to effective port sets per protocol.

That rule is now written in `docs/architecture/network-policy.md` (the subsystem
deep-dive) and pinned by tests and a mutation sweep. But
`docs/architecture/invariants.md` says **nothing** about empty `ports` on either
side, and CLAUDE.md's checklist carries only the generic "the `Attenuable`
partial order is canonical" line — which does not tell a reader that the empty
form has a defined meaning, let alone what it is.

## Why Group G stopped

Adding an `invariants.md` entry is a normative change beyond the M4 ruling and
the two doc edits that group was scoped to. Under the batch's hard-stop rule that
is raised, not taken. The text to hoist already exists: the "Empty `ports` in the
lattice" paragraph in the deep-dive.

## The judgement to make

`invariants.md` points at the subsystem deep-dives as the subsystem authority, so
"the full rule lives in `network-policy.md`" is a defensible resting place. What
argues for hoisting a line anyway is that this is a **lattice** rule — the
`Attenuable` partial order is already an invariant, and a reader checking whether
an attenuation is sound has no way to discover from `invariants.md` that one of
its inputs has a non-obvious default expansion. One line plus a pointer would
close it.
