# future/0166 — A target cannot tell which sandbox opened an ssh stream

> **Status:** Open
> **Kind:** deferred-feature
> **Blocking:** Not blocking; decided at gortyn/phase-5 (decision 1: seat
> scope). A target's `ssh-admission` verdict and its served
> `ssh.stream_closed` row carry only the DIALING seat's device uuid. The
> target cannot tell a sandbox's stream from the operator's own host dial,
> or one sandbox from another. The dialing seat can: its flow row carries
> `actor_sandbox` (P5-4). So one standing admission record admits the host
> door and every declaring sandbox alike. The phase's renewals name that
> widening in their ids (`…-incl-sandboxes-3`) because the bindings cannot.
> **Trigger:** ADR 0031's admission-v2 (a per-principal admission profile),
> or a target that must admit the operator but refuse the operator's
> sandboxes.
> **Related:** [ADR 0031](../decisions/0031-agent-durable-principal.md),
> `docs/prds/gortyn/phase-5-sandbox-mesh-ssh.md` (§Deferred: "an attestation
> field on `SshOpenFrame`, tag 2 later"), `docs/prds/gortyn/results/M5.4-real-fleet.md`.

## What gortyn/5.4 showed

The M5.4 validator could not pair a target's admission row with a particular
stream. It associates served flow rows with the dialer's by byte counts,
checking repeated-byte group counts and rejecting competing host traffic;
equal-byte sandbox streams are not uniquely paired. It then CLAIMS an
earlier admission for that dialer. In the 175 s gate stream's case
the claimed admission may be a host-door stream's, because both ride one
record. That is the design working, and it is also exactly the limit this
entry records.

## The shape it wants

The dialing seat attests the sandbox (and recipe) in `SshOpenFrame` (a new
tag). The target records it in-payload, as the agent tenant records a peer's
attested sandbox, and an admission-v2 profile may then judge it. Until a
profile judges it, it is attribution only.
