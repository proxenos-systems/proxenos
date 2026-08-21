# future/0099 — nono as a sandbox backend, and the standalone-proxy sidecar

> **Status:** Open
> **Kind:** design-input
> **Blocking:** Not blocking. An evaluated-once record, not a plan. Three
> distinct consumption surfaces were assessed against the five axes of
> `future/0031`'s build-vs-adopt spike (extractability · license · fidelity ·
> maturity/supply-chain · removability). **Verdict: DECLINE the sandbox
> library; DECLINE the backend; KEEP the standalone `nono proxy` sidecar
> open as the one live candidate, gated on a demand trigger.** Recorded so a
> future session does not re-derive the dependency arithmetic or re-open the
> tier question from the marketing copy.
> **Note:** Recorded 2026-08-18 from a read of `nolabs-ai/nono` @ `11fc2446`
> (v0.73.0) against Proxenos `main @ f67d672` (0.23.0). Full comparison and the
> measured figures: the Proxenos × nono assessment.

## What nono is

nono (`nolabs-ai/nono`, **Apache-2.0**, Luke Hinds / ex-Sigstore) is a
capability-based agent sandbox: Landlock + seccomp-BPF on Linux, Seatbelt on
macOS, WSL2-only on Windows. Six months old, 1,640 commits, 107 tagged releases,
a signed profile registry, and a credential proxy with L7 method+path filtering.
Its own framing is "no daemon, no container, no VM, and no disk space usage."

It is a genuinely strong project and it is **ahead of Proxenos on recipe
coverage, distribution, and embeddability**. This entry is about whether any of
it should be consumed, not about whether it is good.

## The three surfaces, assessed separately

Treating "adopt nono?" as one question is the error. There are three.

### 1. `cargo add nono` — the sandbox library. **Decline.**

**Fidelity — it lands below the floor, not beside it.** `IsolationTier`
(`crates/proxenos-capabilities/src/grant.rs`) has exactly two rungs,
`Container` and `SeparateKernel`. nono is process-level: no namespaces, no
rootfs, no separate kernel. Adopting it means adding a **third, weaker rung**
beneath the current floor — which moves the capability lattice
(`IsolationTier::all()` plus the codec's two tier maps must change in
lockstep), contradicts Amendment 06's sandbox-by-default posture, and inverts
the direction `future/0050` contemplates (gVisor sits *between* the existing
tiers; nono sits under both).

A second fidelity gap: Landlock is strictly allow-list and cannot express
deny-within-allow, so nono's `deny.access` / `deny.unlink` sensitive-path
protections are **macOS-only guarantees** (its own `AGENTS.md` says so). A tier
whose advertised protection holds on one platform of three does not clear the
bar the existing four backends meet.

**Supply-chain — the dependency hypothesis measures out backwards.** This was the
motivating question and the answer is no. Every figure in this section was
measured once, at the assessment pin (nono `11fc2446`, Proxenos `f67d672` /
0.23.0), and is a snapshot rather than a live count. Measured with
`cargo tree -p nono --edges normal,build`, the library alone was **192 unique
crates**, of which **54 were not already in Proxenos's tree**. What those 54
contain matters more than the count:

- the full **Sigstore verification stack** (9 crates) — `sigstore-verify` and
  `sigstore-trust-root` are **unconditional** dependencies of the sandbox
  library, with no feature flag to disable them (nono's `crates/nono/Cargo.toml`;
  the only knob is `system-keyring`);
- **`aws-lc-rs` + `aws-lc-sys` + `cmake`** — a second C crypto provider and a
  new build-time C/C++ toolchain requirement, in a security daemon that
  deliberately runs one crypto stack;
- a PKI stack (`x509-cert`, `cms`, `crmf`, `cmpv2`, `tls_codec`, `x509-tsp`),
  the ICU/zerovec family (~17), and the `typify` build-time codegen chain.

It also forces an **MSRV bump** past our floor — 1.95 against the `rust-version
= "1.91"` the workspace still declares at HEAD — and duplicates majors Proxenos
pins deliberately (ours `nix` `=0.29.0`, `sha2` 0.10, `base64` 0.22; theirs
0.31.3, 0.11, 0.23). Against that, retiring the youki tier would shed
`libcontainer`, `libcgroups`, `oci-spec`, `nix`, the two youki-pinned RUSTSEC
ignores, and — the one genuinely valuable item — the **`libseccomp.so.2`
dynamic-linker requirement that today binds the whole daemon**. Net: a wash at
best on count, clearly negative on character, and it buys a weaker boundary.

**License is clean** — Apache-2.0 inbound → AGPL-3.0-only outbound is exactly
the allowed direction, and it is on `deny.toml`'s allow-list. License was never
the obstacle.

### 2. nono as a fifth `SandboxRegistry` backend. **Decline — and note it is worse than (1).**

Beyond everything above, ADR 0007 D1 is the structural gate. Every current
backend serves a **per-sandbox, control-channel-only listener**; the shared host
socket is never bind-mounted in, and `proxenos-agent-entrypoint` runs as PID 1
in all four. nono has its own supervisor, its own Unix-socket protocol
(`SupervisorMessage`/`SupervisorResponse` with `SCM_RIGHTS` fd passing), and its
own approval model — an impedance mismatch, not a binding swap. Both ADR 0013
and ADR 0023 could argue "this is fundamentally a VMM-binding swap"; that
argument is unavailable here. It would also fire the registry's recorded revisit
trigger (a third same-target backend on Linux → promote the marker trait to a
`dyn` operations trait), pricing in a refactor for a tier we would not want as a
default.

### 3. `nono proxy` as a standalone sidecar. **Keep open — the one live candidate.**

nono documents a mode where the filtering/credential-injection proxy runs with
**no sandboxed child**, explicitly for pointing "containers, microVMs" at it.
That is a **process** boundary: zero crates added, nothing in the registry,
nothing in the capability lattice, and trivially removable — the
`future/0053` "component-granularity consumption" posture exactly.

What it would supply is the one capability Proxenos genuinely lacks: **L7
method+path credential scoping** (`{"method": "GET", "path":
"/repos/…/issues/**"}`), so a brokered `gh` token is bounded to specific API
routes rather than to a hostname. Today Proxenos's ceiling is the hostname,
because the egress proxy is CONNECT-passthrough-only and `mitm_enabled` is
refused at sandbox-create.

**Why it is not simply adopted now.** Taking it means terminating TLS in the
credential path, which is the thing `future/0013` (MITM deep-audit mode) parks
and which the CONNECT-passthrough invariant exists to prevent. nono makes that
opt-in and fail-closed, which is the right shape — but the decision is
Proxenos's invariant to change, not a dependency to add. It would also introduce
an out-of-tree process into the credential path, and the broker's custody
discipline (`Secret`, the `CredentialEnv` control frame, compile-fail guards) is
the asset that path most needs to preserve.

## The divergence worth recording

Both projects default to a CONNECT tunnel with hostname allow-listing; neither
intercepts by default. **The fork is what happens when finer policy is wanted.**
nono makes TLS interception an opt-in, per-route, fail-closed capability
(ephemeral session CA via `rcgen`, trust bundle handed to the child through
`SSL_CERT_FILE`) and buys method+path authority with it. Proxenos refuses
`mitm_enabled` at sandbox-create and accepts hostname granularity as the
ceiling. nono buys per-endpoint authority at the cost of standing inside the
session; Proxenos keeps the session opaque at the cost of coarser policy.

This is the first shipped, credible instance of the other side of `future/0013`,
which is what makes nono useful to us regardless of whether anything is adopted.

## Trigger / revisit condition

Three, independent:

1. **L7 credential scoping becomes a real requirement** — a brokered recipe
   needs a token bounded to API routes rather than a host. Then evaluate the
   `nono proxy` sidecar against building it, and settle `future/0013` first.
2. **A KVM-less / VM-less deployment needs *any* confinement on Linux** — the
   constituency `future/0050` also names. If a below-container rung is ever
   wanted, nono is the strongest off-the-shelf candidate for it and this entry
   is the starting point. Adding a tier remains a lattice change.
3. **nono unbundles Sigstore behind a feature flag** and reaches 1.0 with a
   stable API. That removes the single largest supply-chain objection to the
   library and makes surface (1) worth re-measuring. Watch their
   `crates/nono/Cargo.toml` for `sigstore-verify` becoming `optional = true`.

Until one fires, the standing posture holds: **component-granularity
consumption, at a process boundary, or nothing.**

## References

- `future/0031` — the Lemonade build-vs-adopt spike; the five axes reused here.
- `future/0053` — VMM convergence; the "component-granularity consumption" and
  reversibility-asymmetry posture.
- `future/0050` — gVisor as a middle tier; the KVM-less constituency.
- `future/0013` — MITM deep-audit mode; the invariant surface (3) would touch.
- ADR 0007 D1 (per-sandbox control-channel-only listener), ADR 0013 and ADR 0023
  (the two binding-swap precedents), Amendment 06 (sandboxed by default).
- `invariants.md` §Sandboxing — the constraint set any new backend must satisfy.
