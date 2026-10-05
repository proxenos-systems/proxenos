# future/0149 — There is no setup-only egress: install hosts stay reachable at run time

> **Status:** Open
> **Kind:** deferred-feature
> **Blocking:** Not blocking. A recipe declares one `NetworkPolicy` for the
> sandbox's whole life, so every host its `setup_command` needs to install
> the harness stays reachable while the agent runs. Demonstrated live twice:
> in the Hermes demo (beat 2) and in S2's app session, Hermes's web-search
> backends were refused at CONNECT and it then answered from
> `api.github.com`, which the recipe allows because the install clones from
> GitHub. The allow-list contains the agent; it does not stop an agent using
> an install host for something else.
> **Trigger:** a recipe whose install hosts are broader than its run-time
> needs in a way that matters (a package registry an agent could publish to,
> a code host it could push to), or the operator asking for tighter run-time
> egress than install allows.
> **Related:** [future/0015](0015-recipe-base-image-layering.md) §1 (a
> pre-baked harness removes the install, and with it most install hosts),
> [future/0093](0093-seeded-egress-allowlist.md),
> `docs/prds/gortyn/results/hermes-demo.md` beat 2.

## Options, none chosen

1. **A setup phase in the policy**: destinations marked setup-only are
   admitted while `setup_command` runs and refused after it exits. The daemon
   runs setup itself (`recipe_launch` → `exec_in`), so it knows both edges.
   A new field on the recipe's policy (additive), a re-check the proxy already
   does per connection, and a `network.*` denial reason for "setup-only host
   after setup" (append-only).
2. **Remove the install**: future/0015's pre-baked harness layer. Removes the
   need rather than scoping it; only for harnesses Proxenos bakes.
3. **Document it**: the harness-recipes runbook says install hosts are
   run-time hosts too. Already true of the Hermes section; the cheapest and
   the least useful.

Caveat for (1): harnesses that self-update at run time (Claude Code checks
npm) would lose that, which may be the point.

## 2026-10-02/04: for a dev toolchain, the install hosts are run-time hosts (hermes-daily)

In a sandbox that builds code, the registries are needed while the agent
runs, not only during setup: the first crate fetch inside a panoptest run
reached `index.crates.io` 34 ms after the run began, and every target repo
fetched its crates at run time
(`docs/prds/gortyn/results/hermes-daily.md` §S2 MCP, §S3). Option 1 would
not have narrowed that recipe's list at all. The demo's case recurred
differently: with its search backends refused, Hermes ran 11 GitHub search
API queries through `curl` against `api.github.com`, an install host
(§S3 step 1).
