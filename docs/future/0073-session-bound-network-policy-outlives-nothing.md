# future/0073 — a CLI-launched sandbox loses egress when the launching process exits

> **Status:** Open
> **Kind:** defect
> **Severity:** moderate
> **Blocking:** After 1.0 (operator, 2026-12-23, rr-recheck-gates-2). It was **Gate RELEASE** of the
> release-readiness PRD (docs/prds/release-readiness/README.md, hoisted
> 2026-10-06). Was recorded as
> not blocking a release, but it blocks the plain `recipe launch` → `sandbox
> exec` workflow from being usable for any harness that needs the network, which
> is every seeded one. The sandbox survives the launching process; its
> `NetworkPolicy` capability does not, so the VM keeps running and keeps
> computing while every egress attempt is refused `capability_revoked`. Nothing
> warns at launch, nothing warns at exec, and the harness sees only a generic
> connection failure. Discharged under REL-9 by the accepted-risk line
> (operator, 2026-10-18; wording corrected 2026-10-19; §Accepted risk); the
> owed items t13/03 and t13/04 carry what it does not cover.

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

## Seen again, and the lifecycle half (Hermes demo, 2026-09-24)

The same session binding also strands the sandbox's **lifecycle**
capability, and that half is not merely inconvenient. A `proxenos-test-client`
whose tool call was cancelled mid-launch left sandbox `a4ba40c3` ACTIVE; its
`SandboxLifecycle` capability died with the client's session, so
`sandbox destroy` answers `code=revoked`, and nothing can stop it short of its
`wall_time` (24 h, `future/0143`) or a daemon restart. The app has the same
property on a larger scale: every capability a launch pre-issues is bound to
the app's main connection, so an app quit or reconnect leaves the VM running
with egress and the agent refused (the plan's "don't quit the app during the
demo" risk).

So the question in "Options" is wider than egress: a sandbox that outlives its
creator's session has no holder for ANY of its authority, including the
authority to end it. An owner-scoped destroy (the `UserBound` owner reaching
its own sandboxes, audited) would fix the orphan without widening what a
running sandbox may do. This is an input to ADR 0031, whose durable agent
principal is the other answer to "whose authority outlives the session".

## Option 3 shipped (gortyn/phase-5, 2026-09-28)

Option 3 is built. At rows 6 and 6a of the egress proxy, a
`capability_revoked` refusal WARNs once per capability per sandbox: once for
the `NetworkPolicy`, once for the `SshDial`. It fires for any egress, not only
`.mesh`, and names the sandbox, the grant, the refusal's scope and the stored
`revoke_reason`, with a conditional remedy (gortyn/5.3 P5-14, re-closed by
its security review's U1). So a silently offline sandbox is now a logged one.
The fork between options 1 and 2 remains, as does the lifecycle half above,
so this entry stays open. gortyn/5.4's live legs kept the grants alive
the way the runbook says: every leg ran `recipe launch --exec`, with ONE IPC
session open across every step (`results/M5.4-real-fleet.md`).

## Measured in daily use (hermes-daily S1b–S4, 2026-10-02/04)

Four shapes, all on the AVF tier, recorded in
`docs/prds/gortyn/results/hermes-daily.md`:

- **An app quit leaves an empty VM holding its full allocation** (§S4, event
  1). In an app launch the harness *is* the attached exec, so quitting the app
  ended Hermes and its tools the way a pane close does: nothing ran on, so
  nothing was refused. What was left was a VM with no process doing work,
  holding 16 vCPU and 32 GiB until the operator reopened the app and Destroyed
  it, about 2.5 minutes later. The recipe's 15-minute `wall_time`
  (future/0143) was the only bound. Audit rows: `hermes-daily-s4-events.txt`.
- **A killed client's session outlives it while an exec is in flight**
  (§S1b). The CLI was SIGKILLed during `recipe launch --exec 'sleep 900'`. Its
  session was not closed at the kill: the `sandbox.exec_failed`, the 10
  `capability.revoked` rows and the `session.closed` all landed 2 min 15 s
  later, when an app-side Destroy ended the `sleep`. Until then the
  session's egress and SSH grants stayed live with no client. So the grants
  do die with the session, but the session waits on the exec.
- **Killing the CLI between create and the first exec orphans the sandbox**
  (§S3). The session closed, egress was revoked, and the sandbox sat idle
  until the operator Destroyed it from the app.
- **The CLI cannot destroy a sandbox it did not launch in the same session**
  (§S1b). `sandbox destroy` needs that session's lifecycle capability, and
  the CLI cannot mint its own the way `sandbox attach` now mints an exec one.
  Every orphan above was ended from the app.
  *As built (release-readiness T13, 2026-10-19):* `sandbox destroy` and
  `sandbox signal` with no `--lifecycle-cap` now use the calling session's
  own owner lifecycle capability, so the CLI ends such an orphan from any
  owner session (`4c587e32`, `b934dd48`).

The owner-session destroy T13 shipped covers the last two from the CLI. The
first is a lifetime question: an attached harness that dies with its client
leaves a sandbox no one is using, and nothing notices. The second, a killed
client's session waiting on its in-flight exec, is
`owed/release-readiness/t13/03`.

## Accepted risk (operator, 2026-10-18; wording corrected 2026-10-19; t13/04 fix, 2026-10-25)

A sandbox's pre-issued grants stay bound to the session that launched it.
When that session closes, the sandbox runs on: every later egress CONNECT
and `.mesh` SSH dial is refused `capability_revoked`, and so is a new exec
with a launch capability. The first such egress refusal of its
`NetworkPolicy` and of its `SshDial` each WARNs once (option 3, gortyn/5.3
P5-14). It keeps what is not session-bound: its mounts, and, for a recipe
targeting `proxenos://broker`, its inference channel; an egress tunnel
already open at the close is cut when the cascade revokes its grants
(`owed/release-readiness/t13/04`).
`sandbox attach` mints its own exec capability. Its lifetime is bounded by
the recipe's `wall_time` and by any owner session's destroy, which the CLI
can now reach without a capability id (release-readiness T13). Options 1
and 2 stay held with the durable-sandbox track (hermes-daily §S5,
2026-10-04) until a measurement shows the cost in hours, not minutes. The
supported shape for a networked harness is launch and drive from ONE
session: `recipe launch --exec`, `sandbox attach`, or the app.
