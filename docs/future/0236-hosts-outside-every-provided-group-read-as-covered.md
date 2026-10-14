# future/0236 — Hosts outside every provided group read as covered

> **Status:** Resolved
> **Kind:** deferred-refinement
> **Resolved:** release-readiness T4 panes (2026-10-13) — per-row catalog membership tags and the outside-any-group summary, ruled (c); see the umbrella PRD's close text.
> **Blocking:** **Track ux-desktop (T4)** of the release-readiness PRD — the
> UX PRD (docs/prds/release-readiness/ux.md, D6). The recipe editor's host
> groups (F3, #596) render full bars for the curated, semi-safe groups whose
> hosts are all allowed, so an operator reads the egress list as "covered";
> a row outside every provided group is unvetted and nothing says so. The
> operator asked (2026-10-12, the #596 visual check) that this be called out
> very clearly.
> **Trigger:** the T4 "panes" build (the UX PRD's D6 ruling: both the per-row "not in
> any group" tag and the summary line, ruled (c) on 2026-10-13).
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
  rows. Keep each row's actual protocols and ports alongside membership;
  SSH and non-443 rows need not share the group's HTTPS:443 scope.
- b. A summary line under the bars ("N hosts below are in no provided group
  — nobody has vetted them; the bars above do not cover them").
- c. Both.

**Ruled: (c), both (2026-10-13).** Membership comes from the existing
`EgressGroupView.hosts` catalog read, not `EgressGroupPresenceView`: presence
has only per-group reachability counts. A wildcard can admit a group's hosts
without being one of its exact catalog entries. For example `*.npmjs.org`,
`registry.yarnpkg.com` and `repo.yarnpkg.com` fill the Node.js bar while the
wildcard still needs the outside tag. `api.anthropic.com` is also outside
all provided groups at the PRD anchor; there is no Anthropic group.

Compute the per-row tags and outside-row count from one current draft and
catalog generation. During typing, an invalid row says `check host`; missing
catalog data says membership unavailable. Neither may appear as covered.
Keep stale/pending group bars and wildcard notes visibly distinct from fresh
membership; ignore out-of-order presence replies, keyed to both destinations
and `allow_http`. A host's membership does not vet other ports/protocols.
No new daemon read is needed.
