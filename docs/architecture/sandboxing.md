# Sandboxing architecture

How Proxenos runs untrusted agentic harnesses, and — the focus of this
document — how a sandbox reaches the daemon without being able to escalate
to the daemon's own authority. The threat model and the daemon-access
containment model below were established by
[ADR 0007](../decisions/0007-sandbox-session-authority-hardening.md); the
backend internals (seccomp, landlock, cgroups, AVF) are summarized here and
expanded as the phase-4 documentation pass lands.

## Backends

A sandbox is a unit of isolated execution with a host-OS-native implementation,
composed behind the [`SandboxRegistry`](capabilities.md) trait
([`registry_impl.rs`](../../crates/proxenos-sandbox/src/registry_impl.rs)):

- **Linux / WSL** — a `libcontainer`-managed container: cgroup v2 resource
  limits, an allow-list seccomp profile, landlock RO/RW path partitioning, and
  a user namespace that maps the container's `uid 0` to the daemon's host UID
  ("root inside, daemon outside").
- **macOS** — an Apple Virtualization Framework VM (`arcbox-vz`), reached over
  a per-VM virtio-vsock listener.
- **WASM** — a Wasmtime instance (deferred to milestone 4.6).

The two native backends are `cfg`-mutually-exclusive; the registry holds the
single host-OS backend behind a per-target type alias.

## The daemon socket is the harness's only outbound surface

Per [Amendment 06](amendments/06-platform-with-sandboxed-harnesses.md), a
sandboxed harness has no ambient network, filesystem, keychain, or host-process
access. Everything it obtains from the platform arrives over **one** channel —
the daemon socket, bind-mounted into the sandbox (Linux) or reached over vsock
(macOS):

- **Credentials** arrive as environment variables, resolved by the daemon via
  `Broker::use_handle_from_sandbox` and pushed over the control channel as a
  `CredentialEnv` frame (`sandbox_control.proto` tag 12). The harness never
  calls a credential RPC and never sees a handle.
- **Inference** (v1.0 phases 6–7) is a daemon-served, origin-attributed
  OpenAI-compatible HTTP proxy — not a capability-gated session.
- **Audit** of a harness's operations is emitted by the daemon, attributed to
  the sandbox.

A v1.0 sandboxed harness therefore needs **no** capability-gated daemon session
of its own.

## Threat model: why a sandbox cannot open a daemon session

The capability framework, seccomp, and landlock all assume the daemon does not
hand a sandboxed process the *daemon's own* authority. A latent path that broke
that assumption motivated ADR 0007:

1. **Session authority is UID-only.** The daemon resolves a connecting peer to a
   Proxenos user from its `SO_PEERCRED` UID and instantiates that user's
   role-bound capabilities. There is no sandbox-aware reduction.
2. **A Linux sandbox process presents the daemon's UID.** The user-namespace
   mapping (`oci_spec` `single_id_mapping(0, host_uid, 1)`) maps container-uid-0
   to the daemon's host UID, and `exec`'d children inherit it.
3. **The daemon trusts that UID.** The shared host listener admits any peer
   whose UID equals the daemon's.

Composed, any code inside a Linux sandbox that opened an `OpenSessionRequest`
over a bind-mounted *shared* daemon socket would resolve to the **owner** and
receive the full owner capability set — including `CapabilityIssue` and
`CredentialManage`. Combined with the (separately hardened — see below)
unconstrained issuance primitive, that is a complete escape of daemon-mediated
containment, in the stated threat model ("a compromised agent should not be able
to escalate privileges"). The path was latent (no shipped component opened an
in-sandbox session) but reachable, and Linux-specific (macOS vsock peers carry a
`uid = 0` placeholder that does not resolve to the owner).

### The structural closure: per-sandbox, control-channel-only listeners

The daemon never bind-mounts the **shared** host socket into a sandbox. Instead,
each sandbox gets its **own** daemon socket whose listener speaks **only** the
control-channel handshake protocol:

- **Linux** — the backend binds a per-sandbox Unix socket at
  `${state_dir}/sandbox-sockets/<sandbox_id>.sock`, owns its accept loop, and
  bind-mounts *that* socket into the one sandbox at `/run/proxenos/daemon.sock`.
  The accept loop hands a first-frame `SandboxControlHello` to the supervisor
  handshake and **rejects every other first frame** (notably `OpenSession`).
- **macOS** — the per-VM virtio-vsock listener (`run_vsock_listener_loop`) is
  the same shape: control-channel-only, owned by the backend. macOS is the
  reference model the Linux listener mirrors.

So a sandbox's only daemon byte-path is a listener that *cannot* yield a session:
the property is structural (by construction the sandbox can never reach an
`OpenSession`-speaking listener), not a runtime check that must be remembered at
every entry point. The shared host listener stays host-client-only and rejects a
`SandboxControlHello`. The control handshake itself remains doubly
authenticated: an in-memory per-sandbox nonce plus a `SO_PEERCRED` peer-PID
attribution check.

## Issuance is delegation-bounded

The companion hardening (ADR 0007 D2): the IPC `IssueCapability` RPC may only
mint a grant that is at-most-as-permissive-as a capability the caller already
holds (other than `CapabilityIssue` itself). Holding `CapabilityIssue`
authorizes the *act* of issuing; *what* may be issued is bounded by held
authority — the same no-amplification rule the `Attenuable` lattice enforces for
`attenuate`. The unbounded `engine.issue` primitive stays internal/admin-only
and is never reachable over any sandbox-facing socket. See
[capabilities.md](capabilities.md) for the lattice and the IPC mapping.

## Deferred

- **Attenuated sandbox sessions (v2).** v1 forbids sandbox-originated sessions
  outright; there is no v1 harness flow that needs one. A future
  inference-over-control-channel path, or hierarchical orchestration (a planner
  sandbox delegating an attenuated subset to an executor sandbox), would
  introduce *reduced-authority* sandbox sessions — designed deliberately when
  that need is real, not back-doored through the shared socket.
- **Engine-level issuance bound.** The delegation bound lives at the dispatch
  boundary (where untrusted wire input enters); moving it into `engine.issue`
  itself is a future hardening if a second caller of that primitive appears.
