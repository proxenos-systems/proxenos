# future/0096 — Grant legibility: why was this authority absent?

> **Status:** Open
> **Kind:** deferred-feature
> **Blocking:** Not blocking. The capability model is the strongest thing in
> the codebase and the least visible from any shipped surface: an egress denial
> reaches the workload as `HTTP/1.1 403 Forbidden\r\n\r\n` with no body and no
> reason, the Grants pane is a read-only view over the tag-99 read, and
> diagnosing a denial means `proxenos-test-client query-audit`. The typed
> reason already exists and is already written to the audit chain — it is
> simply never shown to anyone at the moment they need it. This is a surface
> gap, not a model gap, which is what makes it cheap.
> **Note:** Recorded 2026-08-18 from the Proxenos × nono assessment. The panel
> scored authorization 9/10 unanimously, and the harness-operator judge still
> wrote that "a denial is a bodiless 403 I have to reconstruct from
> `query-audit`" — the model is at its least visible exactly where an operator
> meets it. nono ships `nono why` plus typed diagnostic codes with remediation
> hints — a weaker model with a much better answer to the same question.
> **Trigger:** the first operator who is not the author, or the first
> enforcement arming (`grant.*` enforcement is off everywhere today, so nobody
> has yet hit a *grant-plane* denial in anger).

## The data exists; the surface does not

`crates/proxenos-sandbox/src/egress/proxy.rs` computes a precise reason and
throws it away at the boundary. The policy-miss path emits
`destination_not_in_policy` to the audit chain and then writes:

```rust
let _ = client.write_all(b"HTTP/1.1 403 Forbidden\r\n\r\n").await;
```

The per-connection capability re-check does the same, having first classified
the error through `denial_reason`:

```rust
CapabilityError::Revoked          => "capability_revoked",
CapabilityError::Expired          => "capability_expired",
CapabilityError::NotFound
  | CapabilityError::GrantExceeded
  | CapabilityError::BindingMismatch => "policy_disagrees_with_capability",
_                                 => "internal",
```

So the workload learns "no" and the chain learns "no, because the capability
was revoked" — and the human, who needs the second, gets the first. The same
holds for `capability.denied`, whose reason strings are append-only and
therefore already a stable vocabulary safe to render.

Three distinct audiences are failed by one gap: the **agent**, which could
often recover if it knew (a different registry, a narrower request); the
**operator**, who wants the answer without a query tool; and the **author**,
who wants to know which recipe declaration was too narrow.

## What nono ships against the same problem

- **`nono why`** — a first-class command, described as *"Check why filesystem,
  network, scope, or command access would be allowed or denied"*, with an
  operation enum (read / write / …). It answers the counterfactual *before* a
  run, not only after a failure.
- **Typed diagnostics** — `NonoDiagnosticCode` with variants including
  `SandboxDeniedPath`, `SandboxDeniedNetwork`, `SandboxDeniedUnixSocket`,
  `CommandFailedLikelySandbox`, `CwdAccessRequired`, carried with remediation
  hints.
- **Stderr observation** — heuristics that watch a child's output and classify
  a failure that *looks* sandbox-shaped, so an opaque `EACCES` from a tool that
  never heard of the sandbox still produces a useful message.

The third is the interesting one and the least obvious: most denials reach a
user as some tool's own confusing error, not as the sandbox's.

## The shape it would take here

Three pieces, ordered by cost:

1. **Surface the typed reason at the point of failure.** The 403 gains a short
   body carrying the existing reason discriminant, and the daemon logs it at a
   level an operator sees. The reason strings are append-only, so rendering
   them commits to nothing new. This is the cheapest real improvement in the
   entry and touches one function per denial site.

2. **A `why` query.** Given a principal and a proposed operation, answer: what
   authority would this need, what does this principal hold, and which
   attenuation axis is the one that fails. The capability engine already
   computes exactly this on every check — the ask is a read-only door onto the
   same evaluation rather than new logic. Note it must not be a *back door*:
   the answer describes authority, it never mints a `CapabilityCheckPass`.

3. **A grant-plane counterfactual.** With enforcement off everywhere today,
   the interesting question during arming is "what *would* be refused if I
   armed this?" — which is `audit` mode's job, but reading its output currently
   means the audit chain. A `why` that spans both the capability engine and the
   grant plane is the version worth building; a capability-only one is the
   version worth building first.

**Discharged for the ssh plane (2026-08-24, gortyn/2.2):** the fleet-SSH
dial door (IPC tag 102) relays the target's `DenyReason` string byte-exact
in its `permission_denied` message when it is one of the twelve registered
reasons, and `proxenos-ssh dial` prints it on stderr — which OpenSSH
inherits from a `ProxyCommand`, so the operator reads
`proxenos-ssh: permission_denied: target <uuid> refused the ssh dial:
no_matching_grant` directly above ssh's own "Connection closed". Piece 1
above, for one plane; an unregistered (peer-authored) string is replaced by
`unregistered_refusal_reason`, never printed.

## Bounds worth stating up front

- **A reason is not a capability.** Telling a sandbox why it was denied leaks a
  little about the policy shape to a workload that may be hostile. For the
  egress case that is nearly free — the workload already learns the allow-list
  by probing it — but the principle should be decided rather than assumed, and
  a `why` answer to an *in-sandbox* caller should be coarser than one to the
  operator.
- **`capability.checked` grows.** The Grants pane already appends a
  `capability.checked` row per read; a `why` surface that is polled would add
  volume to an append-only chain. Rate or batch it.
- **No new kinds.** Both ADR 0013 and ADR 0023 landed with zero new audit
  kinds, and this should too — everything here renders existing rows.

## References

- `crates/proxenos-sandbox/src/egress/proxy.rs` — the bodiless 403 and
  `denial_reason`.
- `app/src/lib/panes/GrantsPane.svelte` — the read-only tag-99 surface.
- `crates/proxenos-test-client/src/cli.rs` — `query-audit`, the current answer.
- In `~/workspace/nono` @ `11fc2446`: `crates/nono-cli/src/cli.rs` (`why`,
  `WhyOp`), `crates/nono/src/diagnostic/codes.rs` (`NonoDiagnosticCode`).
- `future/0093` — the seeded three-host allow-list, which is the denial an
  operator is most likely to hit first.

## gortyn/phase-6 (2026-10-07): piece 1, for the brokered SSH agent

A sign the brokered agent refuses now reaches the sandbox with its reason. A key whose uses may
need approval, or may not be available to the sandbox, carries a comment pointing at
`/run/proxenos/agent-refusal`; that file holds the door's latest refusal as one line of
registered strings (reason, key, `at=` time) and a fixed per-reason gloss (gortyn/6.2; the
container's control dir, the VM tiers' latest-value slot). The gortyn/6.5 flagship read it in the
guest after every refused arm (P6-26's predicate, `results/M6.5-real-fleet.md`). The egress 403
and the rest of this entry are unchanged. The day also found `query-audit` printing two kinds as
a length: [`0207`](0207-query-audit-shows-route-decided-and-capability-checked-as-a-length.md).
(2026-12-27, `future/0214`: the file now holds one such line per key and reason, the newest first.)

## 0214 (2026-10-08): piece 1 for egress, discovery, and the tie to piece 2

The demo takes found the SSH notice only because the staged repository's
agent notes said where to look; nothing an agent meets at the failure says so,
and egress still answers the bodiless 403 above.
[`0214`](0214-an-agent-learns-why-it-was-refused-only-when-its-repository-says-where-to-look.md)
(Gate RELEASE) carries piece 1 for egress: an egress file keyed by host group
(it names no host) by default, the in-band reason on the refused connection
for the clients that print it, never the SSH notice's file, and a
recipe-declared briefing for discovery. It also ties to piece 2:
- the notice is the push half (the last refusal), and piece 2 is the pull
  half (the counterfactual);
- an in-sandbox piece 2 answers in the notice's grammar, which is the
  coarser in-sandbox form this entry's bounds ask for;
- once piece 2 has an in-sandbox surface, the briefing and the glosses name
  it;
- it rides the per-sandbox control channel, never a new door.
