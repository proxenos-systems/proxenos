# proxenos-agent-entrypoint

PID 1 of every native sandbox. The daemon launches this static binary
inside the sandbox (the Linux container on the native-Linux backend, the
guest VM on the macOS AVF backend — both boot Linux), where it applies
in-guest confinement, connects back to the daemon over the per-sandbox
control channel, and either serves `exec_in` requests or one-shot-execs a
command. It is `#[cfg(target_os = "linux")]`: a sandbox-internal program
that never runs on the host (a stub `main` keeps `cargo build --workspace`
green on macOS).

> Defining property: **the entrypoint runs INSIDE the sandbox boundary
> with no daemon authority** — its only byte-path to the daemon is the
> per-sandbox control-channel listener (vsock on AVF, the bind-mounted UDS
> on Linux), never a daemon session; credentials reach it only
> post-handshake (never baked into env/cmdline at rest); and it applies
> confinement (mounts, then landlock) before any workload code runs.

The architecture deep-dive lives in
[`docs/architecture/sandboxing.md`](../../docs/architecture/sandboxing.md);
the normative PRD is
[`docs/foundation/phase-4-sandboxing-substrate.md`](../../docs/foundation/phase-4-sandboxing-substrate.md).
This README is the per-crate quickstart.

## What lives here

- `main.rs` — the `cfg`-dispatch: `linux::run()` on Linux, an exit-1 stub
  elsewhere (the binary is sandbox-internal and never runs on a macOS
  host; the stub exists only so the workspace builds).
- `egress_connect.rs` — the private CONNECT handshake and bounded HTTP reply
  reader; scripted byte-stream tests run on every host.
- `linux.rs` — the Linux runtime:
  - `run()` — the startup pipeline, in order:
    `mount_shares_from_cmdline()` → `apply_landlock_from_env()` →
    dispatch. The exception is an HCS guest with shared folders
    (`proxenos.mounts=after-ready` on its command line): it mounts in
    `--daemon`, after proxd's answer to its hello and before it serves
    anything (owed release-readiness/t6/03). Any setup failure aborts with
    exit 64 (never run a workload half-confined).
  - **Dispatch / run modes:** `--daemon` (connect + serve), a one-shot
    `<cmd> [args…]` (replace the process image), and a no-argv default
    that selects `--daemon` when `/proc/cmdline` carries
    `proxenos.transport=vsock` (the AVF kernel-`init=` path passes no
    argv). Three helper modes dispatch BEFORE the prelude because they
    run as ordinary children inside an already-set-up sandbox: the two
    data-plane self-tests, and `--egress-connect <host> <port>`
    (gortyn/3.2, ADR 0037) — the `ProxyCommand` named by the injected
    `/run/proxenos/ssh_config` stanza, a stdio↔CONNECT pump to the
    in-guest egress relay (`EGRESS_RELAY_ADDR`, lockstep with the
    daemon's constant). It adds no authority: the daemon's proxy admits
    or refuses the destination under the recipe's declared protocol. Any
    failure before the tunnel is ONE `proxenos-agent-entrypoint:` stderr
    line and exit `255` (the `proxenos-ssh` ProxyCommand contract);
    exit 0 once the tunnel was established, whichever side ends it.
  - **Two transports / identity sources:** the **Linux** path takes
    identity from env (`PROXENOS_SANDBOX_ID` / `_NONCE`) and connects to
    the bind-mounted UDS `/run/proxenos/daemon.sock`; the **macOS AVF**
    path takes identity from `/proc/cmdline` (`proxenos.sandbox_id=` /
    `proxenos.nonce=`) and connects over `AF_VSOCK` to `(CID=2,
    port=52000)`.
  - `run_daemon()` — the control handshake (`SandboxControlHello` →
    `…Ready`, then `EntrypointHello`) and the inbound frame loop:
    `ExecRequest` (spawn a child + stream output), `SignalRequest`,
    `ShutdownRequest`, `CredentialEnv` (tag 12 — credential env vars
    delivered post-handshake, applied via `setenv` for child execs), and
    `SshClientFiles` (tag 17, gortyn/3.3 — the VM tiers' `ssh_config`
    stanza + derived `known_hosts`, written under `/run/proxenos`:
    `known_hosts` FIRST, temp+rename at 0644, stop at the first failure).
    On the VM transports `start_relays` also runs the SSH-agent relay arm
    (`PROXENOS_AGENT_LISTEN=/run/proxenos/agent.sock` ↔ vsock 52007, the
    `AGENT_VSOCK_PORT` mirror of the daemon's `AGENT_PORT`) beside the
    egress and inference relays.
  - `apply_landlock_from_env()` — builds a landlock ruleset from
    `PROXENOS_LANDLOCK_RO_PATHS` / `_RW_PATHS` (colon-separated), after
    verifying `PR_GET_NO_NEW_PRIVS`. Empty/unset = opt out (dev runs and
    the AVF path, where the VM boundary + RO mounts are the isolation).
  - `mount_shares_from_cmdline()` — realizes the AVF backend's virtio-fs
    binds + tmpfs scratch from `proxenos.mount.<i>` / `proxenos.tmpfs.<i>`
    cmdline tokens, as PID 1, before any exec. Gated on
    `transport=vsock`, so it is a strict no-op on the Linux container
    path (libcontainer sets up that backend's mounts). In an HCS guest
    with shared folders it runs after the hello (see `run()`).

The binary is built **static-musl PIE** (`{x86_64,aarch64}-unknown-linux-musl`
+ `+crt-static`): no dynamic linker, runnable inside any kernel-3.2+ guest
regardless of host libc. The daemon embeds the compiled binary in its
guest images (`proxenos-sandbox`'s `build.rs`).

## Reviewer rules

1. **Every `unsafe` block carries a `// SAFETY:` comment.** This crate is
   on the workspace `unsafe`-allow list — it makes raw libc syscalls
   (`socket(AF_VSOCK)`, `connect`, `mount`, `prctl`, `kill`, `_exit`) and
   drives the pure-Rust `landlock` crate. Reviewers reject any block
   without a SAFETY note naming the invariant upheld.
2. **Fail closed on confinement.** `apply_landlock_from_env` refuses to
   proceed (returns `Err` → exit 64) if the ruleset is `NotEnforced` AND
   the rootfs is writable — a sandbox with neither layer would otherwise
   serve execs unconfined — or the daemon set `PROXENOS_LANDLOCK_REQUIRED=1`
   (a rootless container: its rootfs is read-only, docs/future/0277, but its
   writable mounts rest on landlock). A mount failure likewise aborts.
   Never widen the boundary by treating a setup error as best-effort.
3. **No credential bytes in env or cmdline at rest.** Credentials arrive
   ONLY via the post-handshake `CredentialEnv` control frame (tag 12),
   never through `PROXENOS_*` env or kernel cmdline. The
   `EnvValue::Credential` → `pending_credentials` → control-frame path is
   load-bearing (see the credential-ordering invariant); do not add a
   create-time credential resolution.
4. **Confinement before workload.** `run()` mounts, then applies
   landlock, then dispatches — never reorder a workload ahead of the
   confinement steps. The frame loop delivers `CredentialEnv` before any
   `ExecRequest` by construction.
5. **The binary stays statically linked + no-daemon-authority.** No
   dynamic-linker dependency (the static-musl build is load-bearing for
   "runs in any guest"), and no code path opens a daemon session — the
   control channel is the only daemon reach (ADR 0007).

## Spec pointers

- `docs/foundation/phase-4-sandboxing-substrate.md` — normative PRD.
- `docs/architecture/sandboxing.md` — backend + threat-model deep-dive
  (the "Filesystem mounts" section covers the AVF mount model this
  crate realizes guest-side).
- `docs/architecture/invariants.md` — the Sandboxing + Credentials
  invariants this crate enforces (control-channel-only reach,
  credential-ordering, the read-only rootfs with landlock beneath it).
- `proto/sandbox_control.proto` — the control-frame wire schema
  (`SandboxControlFrame.body`, including `credential_env = 12` and
  `ssh_client_files = 17`).
- Sibling crate `proxenos-sandbox` — the host side that launches this
  binary and drives the control channel.
