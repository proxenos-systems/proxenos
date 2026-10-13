# future/0236 — Hosts outside every provided group read as covered

> **Status:** Open
> **Kind:** deferred-refinement
> **Blocking:** **Track ux-desktop (T4)** of the release-readiness PRD — the
> UX PRD (docs/prds/release-readiness/ux.md, D6). The recipe editor's host
> groups (F3, #596) render full bars for the curated, semi-safe groups whose
> hosts are all allowed, so an operator reads the egress list as "covered";
> a row outside every provided group is unvetted and nothing says so. The
> operator asked (2026-10-12, the #596 visual check) that this be called out
> very clearly.
> **Trigger:** the T4 "panes" build (the UX PRD's D6 ruling: a per-row "not in
> any group" tag, a summary line, or both).
> **Related:** [`0093`](0093-seeded-egress-allowlist.md) (the groups),
> `docs/prds/release-readiness/README.md` §T4.

## What the operator meets

In the Recipes editor, the Host groups bars count the group's own hosts
allowed below and show full once every host of the group (and of the groups
it requires) is allowed. The Allowed hosts list below carries every row —
those a group vetted and those the operator typed. A row like
`mcp.exa.ai` or a `*.` wildcard outside every group sits among the covered
rows with the same protocol note, and the full bars above suggest the whole
list was vetted.

## Options (mocked in the UX PRD, `ux/panes.html#d6`)

- a. A per-row tag ("not in any group") in the row's reserved slot, beside
  the wildcard badge's slot; the "where" note names the group for covered
  rows instead of the protocol every row shares.
- b. A summary line under the bars ("N hosts below are in no provided group
  — nobody has vetted them; the bars above do not cover them").
- c. Both.

The presence read (`EgressGroupPresenceView`) already returns per-group
membership, so the tag is a derivation, not a new read.
