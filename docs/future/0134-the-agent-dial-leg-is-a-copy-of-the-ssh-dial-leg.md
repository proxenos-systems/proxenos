# future/0134 — the agent dial leg is a copy of the ssh dial leg

> **Status:** Open
> **Kind:** deferred-refinement
> **Blocking:** Not blocking. The two legs behave the same today, and each
> has its own pins for the behaviour that matters (register before first
> use, reuse, stale fall-through, revoked-at-register: P4-44 for the agent
> leg). The cost is maintenance: a fix to one leg that misses the other
> leaves two dial disciplines that claim to be one. Raised by the gortyn/4.6
> whole-branch review (F-95, cleanup, verified) and filed rather than done
> in that fix batch by the operator's ruling of 2026-09-23.
> **Related:** [gortyn/phase-4 PRD](../prds/gortyn/phase-4-mesh-agent-forwarding.md)
> (decision 2, P4-44), [gortyn/phase-2 PRD](../prds/gortyn/phase-2-ssh-stream-bridge.md)
> (the dial-leg discipline), `crates/proxenos-mesh/src/agent.rs`,
> `crates/proxenos-mesh/src/ssh.rs`, `crates/proxenos-mesh/src/supervisor.rs`.

## What is duplicated

gortyn/4.3 built the `proxenos/agent/1` dial leg by copying the
`proxenos/ssh/1` one. Its own comments say so ("the `proxenos/ssh/1`
discipline, verbatim"; "the `SshDial` discipline verbatim, minus the mint").
Five pairs of sites mirror each other:

| agent (`agent.rs`) | ssh (`ssh.rs`) |
|---|---|
| `handshake` | `handshake` |
| `dial` (cache reuse, stale fall-through, fresh dial) | `dial` |
| `open_registered_stream` (register before first use, coalescing) | `open_registered_stream` |
| `AgentClient` / `EnqueuedAgentDial` | `SshClient` / `EnqueuedSshDial` |
| supervisor `Event::AgentDial` / `Event::AgentOutbound` arms | `Event::SshDial` / `Event::SshOutbound` arms |

They differ in the ALPN, the `ConnKind`, the open frame and its reply type,
and in the agent arm's lack of a mint.

## Why it matters

The review found two defects that live in exactly this code, and each would
need two coordinated edits: the agent twins of the ssh leg's
shutdown-while-queued and exact-canonical-replacement pins do not exist
(F-57), and cold agent dials have no single-flight (F-25). A future change
to the dial discipline (a relay-selection rule, a new close reason, a
registration-order fix) has to be made twice, and nothing fails if it is
made once.

## Shape of a fix

Parametrize the leg by `ConnKind` (and the per-kind open/handshake) rather
than by copy: one `dial` / `open_registered_stream` generic over a small
per-tenant trait or enum carrying the ALPN, the handshake and the reply
type. The supervisor's two event pairs collapse into one pair that carries
the kind. The house rule against premature abstraction is met: this is the
second implementer. The existing pins for both legs must stay green
unchanged, and the ssh pins that have no agent twin (F-57) then cover both.

## Triggers

- The next change to either dial leg's discipline, or F-25's single-flight.
- A third ALPN tenant that needs a dial leg.
