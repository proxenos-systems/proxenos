---
description: Manage the self-hosted Proxenos dogfood daemon (status/update/rollback/promote/...).
argument-hint: [update | rollback | promote | status | start | stop | logs | install | uninstall]
---

Run the self-hosted Proxenos dogfood-daemon lifecycle command. This daemon powers
the offload tools (`/draft-commit`, `/draft-critic`, `/local-summarize`) — it serves
the inference endpoint on `127.0.0.1:8645`, routed to a local oMLX on `:8000`, and
is kept fully separate from the dev/test build tree.

Run exactly:

```
tools/selfhost/selfhost $ARGUMENTS
```

If `$ARGUMENTS` is empty, run `tools/selfhost/selfhost status`. Show the output
verbatim. Common verbs: `status` (health + sha's), `update` (rebuild from the
current tree and restart, with auto-rollback on failure), `rollback`, `promote`.
`update --from run:/branch:` installs an UNATTESTED branch bundle gated on
`--accept-unattested` — never add that flag yourself; surface the refusal to
the human. See the `selfhost` skill or `tools/selfhost/README.md` for the
full lifecycle.
