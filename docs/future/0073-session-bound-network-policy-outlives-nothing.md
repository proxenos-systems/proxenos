# future/0073 — a CLI-launched sandbox loses egress when the launching process exits

> **Status:** Open
> **Kind:** defect
> **Severity:** moderate
> **Blocking:** Not blocking a release, but it blocks the plain
> `recipe launch` → `sandbox exec` workflow from being usable for any harness
> that needs the network, which is every seeded one. The sandbox survives the
> launching process; its `NetworkPolicy` capability does not, so the VM keeps
> running and keeps computing while every egress attempt is refused
> `capability_revoked`. Nothing warns at launch, nothing warns at exec, and the
> harness sees only a generic connection failure.

## What happens

`recipe_launch` pre-issues the recipe's grants — `SandboxLifecycle`,
`NetworkPolicy`, `SandboxExec` — bound to the **calling session** (the
`--binding session` default). `proxenos-test-client` opens a session per
invocation and closes it on exit, so a one-shot `recipe launch` revokes all
three the moment it returns. The sandbox itself is unaffected: it is
`Lifetime::Session` in the recipe sense but is not torn down by the CLI's
session close, so it stays up, reachable by a freshly-minted `SandboxExec`, and
permanently offline.

Observed on `mac-dev` 2026-08-16 against the seeded `pi` recipe (AVF), from the
sandbox's own `network events`:

```
allowed  registry.npmjs.org  -                          08:36:50-51   (x15, during launch)
denied   registry.npmjs.org  capability_revoked         09:10:23
denied   github.com          capability_revoked         09:10:23
denied   crates.io           destination_not_in_policy  09:10:23
denied   pypi.org            destination_not_in_policy  09:10:23
```

The npm install inside `setup_command` succeeds because it runs *during* the
launch, inside the live session. Everything after the CLI exits is
`capability_revoked`. Note the two reasons are genuinely different and only one
is a defect: `destination_not_in_policy` is `harness_egress_policy` working as
designed (npm + github only); `capability_revoked` is this issue.

The same session-binding also revokes the returned `SandboxExec`, so driving a
launched sandbox at all requires re-minting a capability by hand — that half is
merely inconvenient, because the operator notices immediately (`code=revoked`).
The network half is the defect, because it fails *silently and much later*, in a
subprocess, as a connection error the harness attributes to the network.

## Why it is not simply "hold the session open"

The app does hold one, which is why this never surfaced there — the Recipes
pane launches and the Terminal pane attaches on the same long-lived connection,
so the grants stay valid for the working session. `sandbox attach` from the CLI
has the same property for as long as the attach lasts. So the workflows that
were actually exercised (app, and launch+attach in one process) hide it, and
the one that is documented in the harness-recipes runbook as two separate
commands does not work.

Note the runbook already carries a parenthetical — "the returned caps are
session-bound — drive launch + exec from ONE session, the e2e-harness shape" —
so the constraint was known at the API level. What was not recognized is that
it silently disables *egress* for the surviving sandbox, which reads as a
harness bug rather than a capability lifetime.

## Options, none chosen

1. **Bind the sandbox's own grants to the sandbox, not the session.** The
   sandbox outlives the session by construction, so the authority that scopes
   its behaviour arguably should too — `--binding task:<sandbox-uuid>` already
   exists as a shape. Needs care: it widens the window in which a
   `NetworkPolicy` is live, and the whole point of session binding is that
   authority dies with the caller.
2. **Refuse the mismatch instead of allowing it.** If a sandbox would outlive
   the capabilities that govern it, either tear the sandbox down with the
   session or refuse the launch — make the invariant explicit rather than
   letting the two lifetimes silently diverge.
3. **Fail loudly at the egress gate.** Keep the semantics, but have the proxy's
   `capability_revoked` refusal surface once at the sandbox level (a log line, a
   `sandbox get` field) so the operator sees "this sandbox's network authority
   is gone" instead of a bare CONNECT failure inside a harness.
4. **Document only** — teach the runbook to always `launch --async` + attach, or
   to use the app. Cheapest, and the least honest: it leaves a working sandbox
   that is silently offline.

(1) and (2) are the real fork: it is a question about whether a sandbox's
authority is scoped to its creator or to itself, which is an ADR-level call, not
a bug fix.

## How it was found

Assessing whether the seeded `pi` recipe is usable for real development work
(PR #217). Pi could edit the host workspace fine but could not reach the network;
the egress event log distinguished `capability_revoked` from
`destination_not_in_policy` and separated the defect from the intended
allow-list.
