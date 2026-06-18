> **Archived — historical document.** This is the project's original founding
> sketch, first committed **2026-04-21** under the working title *project-solenoid*
> (renamed to *Proxenos* on 2026-05-24). It predates the v1 product pivot and
> describes a nine-phase *agent operating system* — context manager, MCP host/server,
> A2A federation, trust-labeled context with taint propagation, and time-travel
> checkpoint/rewind — as the v1 deliverable.
>
> That scope was re-oriented by **[ADR-0004](../decisions/0004-v1-product-pivot-fleet-orchestration.md)**
> and **[Amendment 03](../architecture/amendments/03-fleet-product-v1.md)**: v1.0 ships
> the single-machine *harness broker / control plane*, and the agent-OS vision moves to
> the v3+ roadmap. For what Proxenos actually is today, see the current
> **[README](../../README.md)**. This file is preserved verbatim for provenance — it is
> not maintained, and its claims describe intent at the time of writing, not the shipped
> system. (Relative links in the body below were written for the repository root, this
> file's original location, and may not resolve from `docs/history/`.)

---

# Proxenos

> **Proxenos is not a proxy.** In Ancient Greece, a *proxenos* (πρόξενος) was a citizen of one polis who voluntarily hosted, represented, and advocated for visitors from another — a trusted broker between communities, vouching for character, mediating disputes, providing introduction to local institutions. The role was hereditary in many cities and (per Mackil & Pyzyk, *JEH* 2024) materially expanded inter-polis trade by reducing the cost of trust.
>
> The daemon makes the same structural commitment. It brokers credentials between long-term identities and the sandboxes that need them. It brokers inference traffic between harnesses and backends. It brokers network access between sandboxed agents and external services. It will broker context between trust domains. A proxenos is trusted by both parties and belongs to neither — the platform's first commitment is that the daemon is structurally that.

## What this is

Proxenos is a local daemon that orchestrates AI coding agents the way an operating system orchestrates processes. It treats each agent invocation as a supervised process, gives it a capability-restricted view of the world through a structured syscall interface, runs untrusted code inside OS-enforced sandboxes (containers on Linux/WSL, virtual machines on macOS, WebAssembly instances for tools), and records every consequential action in a tamper-evident audit log.

The v1 product is a developer tool that feels like a personal coding assistant but is structurally an orchestrator: a user authors task templates that decompose into DAGs of agent invocations, the daemon schedules and supervises them, and a TUI surfaces what's running, what needs approval, and what each agent has done.

The defining properties of the system:

1. **Capability-based security.** Every action an agent can take is mediated by an unforgeable, attenuable capability. Capabilities are held by tasks, checked by the syscall gateway, recorded in checkpoints, and enforced by a structural-defense token (`CapabilityCheckPass`) that makes forgetting the check impossible at compile time. The audit log records not just what happened but what authorized it.
2. **Structural isolation, not advisory guardrails.** Agents don't read `.env` and ambient credentials don't leak into agent context. The daemon is a separate process with OS-enforced boundaries, IPC is Unix-domain-socket-only (no TCP listeners exist), secrets live in the OS keychain, and code execution goes in either OCI containers (Linux/WSL via `youki`'s libcontainer) or Apple Virtualization Framework VMs (macOS). WebAssembly tools run inside Wasmtime with fuel metering, epoch interruption, and memory limits.
3. **Trust-labeled context with taint propagation.** Every piece of data in an agent's working state carries a trust level and a provenance chain. Data derived from untrusted inputs inherits that taint; trust never flows upward without explicit human attestation.
4. **Time-travel at the task level.** Tasks can be checkpointed, rewound, and forked. Rewind is refused when it would require un-doing irreversible external effects. Hydration creates independent forks that don't affect the source.
5. **Bidirectional MCP integration.** The daemon is both an MCP host (connecting to user-configured MCP servers as tool sources, which run inside Phase 4 sandboxes) and optionally an MCP server (exposing its own capabilities to external clients like Claude Desktop or Cursor). MCP tool calls flow through the same capability and trust machinery as native syscalls.
6. **A2A protocol support.** The daemon speaks Google's Agent-to-Agent protocol for federation across daemon instances. Attenuated capabilities can be transmitted to remote peers as signed tokens, enabling hierarchical orchestration across machines while preserving the trust and audit story.

## v1 scope constraints

These constraints exist to make v1 shippable. They will be relaxed in later versions but must be honored strictly during initial implementation.

- **Single harness: Claude Code.** The only harness recipe v1 seeds launches the `claude` CLI inside a sandbox, talking to the daemon's brokered inference endpoint (`proxenos://broker` — local oMLX pools and/or hosted providers, selected by routing policy; live-proven on both sandbox backends at v1.0/phase-7). API keys are brokered: enrolled into the OS keychain, attached daemon-side at dispatch, never present in the guest (subscription OAuth is the documented mount-pattern exception, never broker-stored). Other harnesses are operator-registered recipe config, not code.
- **Single user, single host.** The daemon binds to one OS user and refuses connections from other UIDs. Multi-user support is designed into the schema and types from day one but not exposed at runtime.
- **No network IPC.** All client-daemon communication is over Unix domain sockets (Linux, macOS, WSL) with virtio-vsock for macOS sandbox-to-daemon traffic. No local TCP listener exists, by structural enforcement. This eliminates the entire ClawJacked class of attack.
- **Linux and macOS are first-class platforms.** Windows is supported via WSL2; native Windows is deferred. Tier-one CI runs on Linux native, Linux-in-WSL2, and macOS.
- **Coding-task focus.** v1 task templates, adapter behavior, and tool manifests are tuned for coding workflows (read repo, edit files, run tests, commit, request review). Non-coding agent categories are out of scope until the foundation is solid.

## Project layout

A Rust workspace — the `proxd` daemon plus the in-guest, CLI, and diagnostic
binaries over the subsystem library crates. As-built through v1.0/phase-7 (the
founding sketch's context/MCP/A2A/checkpoint/memory crates arrive with their
phases):

```
proxenos/
├── Cargo.toml                       # workspace
├── crates/
│   ├── proxenos-daemon/             # binary: the daemon process (proxd)
│   ├── proxenos-kernel/             # core: wires all subsystems together
│   │
│   ├── proxenos-identity/           # users, sessions, auth           (foundation 1)
│   ├── proxenos-capabilities/       # capability engine + policies    (foundation 2)
│   ├── proxenos-credentials/        # credential broker + resolver    (foundation 3)
│   ├── proxenos-sandbox/            # containers, VMs, egress, channels (foundation 4)
│   │
│   ├── proxenos-pools/              # pool registry                   (v1.0 phase 1)
│   ├── proxenos-backends/           # backend adapters: oMLX + hosted (v1.0 phases 2, 5)
│   ├── proxenos-recipes/            # harness recipes                 (v1.0 phase 4)
│   ├── proxenos-routing/            # routing engine + aliases        (v1.0 phase 6)
│   ├── proxenos-endpoint/           # brokered inference endpoint     (v1.0 phase 7)
│   │
│   ├── proxenos-store/              # sqlx pool, migrations (shared)
│   ├── proxenos-ipc/                # UDS/vsock IPC (shared)
│   ├── proxenos-proto/              # protobuf definitions (shared)
│   ├── proxenos-audit/              # hash-chained audit log (shared)
│   ├── proxenos-types/              # cross-phase identifiers (shared)
│   ├── proxenos-prover/             # z3-backed policy prover
│   │
│   ├── proxenos-agent-entrypoint/   # binary: in-sandbox PID-1        (foundation 4)
│   ├── proxenos-doctor/             # environment diagnostics
│   └── proxenos-test-client/        # CLI test harness for the daemon
├── app/                             # control-plane app               (v1.0 phase 8)
│   ├── src-tauri/                   # workspace member: proxenos-app (Tauri core)
│   └── src/                         # Svelte 5 + TS frontend (Bun + Vite; see app/README.md)
└── proto/                           # .proto files
```

`proxenos-kernel` is the only crate that depends on all of the subsystem crates. Library crates depend only on `proxenos-store`, `proxenos-proto`, `proxenos-audit`, `proxenos-types`, and earlier-phase crates. No circular dependencies.

## Conventions

### Language and toolchain

- **Rust 2024 edition**, MSRV `1.85` (the edition-2024 floor) or current stable, whichever is higher.
- **Async runtime: `tokio`** with `full` features.
- **No `unsafe`** in any crate except the small set that genuinely needs it: `proxenos-ipc` (peer-credential checks), `proxenos-sandbox` (OCI-spec construction, vsock, AVF bindings), and `proxenos-agent-entrypoint` (the guest PID-1's raw libc syscalls — vsock, `mount`, `prctl`, landlock). Every `unsafe` block is individually justified with a `// SAFETY:` comment naming the invariant it upholds; `proxenos-ipc` additionally gates them behind `#![deny(unsafe_op_in_unsafe_fn)]`.
- **Errors**: `thiserror` for typed errors in libraries, `anyhow` only in the binary entry point.
- **Logging**: `tracing` + `tracing-subscriber`. Every span carries `task_id`, `session_id`, `user_id`, and `sandbox_id` where applicable.
- **Serialization**: `serde` for JSON in the control plane, `prost` for protobuf over IPC.
- **SQLite**: `sqlx` with `runtime-tokio-rustls`, `sqlite`, `macros`, `migrate` features. Migrations live in `crates/proxenos-store/migrations/`.
- **UUIDs**: `uuid` crate with `v4` and `v7` features. Use `v7` for anything inserted into a sorted index (audit entries, checkpoints, blocks, memory entries); `v4` for opaque identifiers (users, credentials, capabilities, sandboxes).
- **Time**: `time` crate, never `chrono`. All timestamps stored as TEXT in RFC 3339 via `time::OffsetDateTime`.
- **Crypto**: `sha2` for hashing, `hmac` for MACs, `ed25519-dalek` for Phase 7's signed capabilities, `zeroize` for secret hygiene.
- **Container runtime**: `libcontainer` from the `youki` project as a library. Pinned to a specific commit hash, not a semver range, given the project's pre-1.0 status.
- **WASM runtime**: `wasmtime` with fuel metering, epoch interruption, WASI Preview 1 and Preview 2 support.
- **macOS virtualization**: Apple Virtualization Framework via `vz` crate or direct `objc2` bindings.

### Repository hygiene

- `cargo fmt` and `cargo clippy --workspace --all-targets -- -D warnings` must pass on every commit.
- Tests must be runnable via `cargo test --workspace` with no external dependencies beyond the standard platform toolchain. Tests that need a real Claude Code binary, a real keychain, or specific kernel features use `#[ignore]` and a separate CI lane.
- Migrations are append-only. Never edit a committed migration file. Add a new one.
- Every public item in a library crate has a doc comment. `cargo doc --no-deps --workspace` must build clean.
- The CI matrix runs on Linux x86_64 (native), Linux x86_64 (WSL2), and macOS arm64. Tests gated behind `#[ignore]` are run in a secondary lane that can fail without blocking merges, but must pass before any tagged release.

### Testing

- Unit tests alongside code in `#[cfg(test)] mod tests`.
- Integration tests in `crates/<crate>/tests/`.
- Use `tempfile::TempDir` for any test that touches the filesystem.
- Use `rstest` for parameterized tests.
- Use `insta` for snapshot tests (audit log, context rendering, capability descriptions).
- Use rustdoc `compile_fail` doctests for structural invariants (e.g., `CapabilityCheckPass` has no public constructor — verified by an external struct-literal failing E0451). `trybuild` is an option for richer compile-fail scenarios when one accrues; Phase 2 ships with the simpler doctest approach.
- Property tests via `proptest` for the capability attenuation lattice (Phase 2), the trust propagation rules (Phase 5), the checkpoint/replay logic (Phase 8), and the memory taint chain (Phase 9).
- Avoid `tokio::time::sleep` in tests. Use `tokio::time::pause()` and explicit advancement.
- Every phase must ship a multi-user schema test that creates two users in the database and asserts per-user isolation on that phase's tables — even though v1 runtime has a single user.

### Documentation

- Each crate has a `README.md` that summarizes its purpose, key types, and how it fits into the kernel.
- Each crate has an `ARCHITECTURE.md` if its design is non-trivial (Phase 1 daemon, Phase 2 capabilities, Phase 4 sandbox, Phase 5 context manager, Phase 6 MCP, Phase 8 checkpointing all need one).
- Every PRD lives in `docs/phase-*.md` in the repo as the source of truth for design intent. Update the PRD before changing the design, not after.
- User-facing setup guides live in `docs/user/` (e.g., `credentials-wsl.md`, `wasm-tool-authors.md`).
- Architecture deep-dives live in `docs/architecture/` (one per major subsystem).

## Phase order and dependencies

The nine phases must be implemented in order. Each builds on the previous.

| Phase | Subsystem | Depends on | Estimated effort |
|-------|-----------|------------|------------------|
| 1 | Identity, sessions, daemon foundation | — | 3–4 weeks |
| 2 | Capability system | Phase 1 | 3–4 weeks |
| 3 | Credential broker | Phases 1, 2 | 2–3 weeks |
| 4 | Sandboxing substrate (containers + VMs + WASM) | Phases 1, 2, 3 | 4–6 weeks |
| 5 | Context manager and first agent adapter | Phases 1, 2, 3, 4 | 4–6 weeks |
| 6 | MCP integration (bidirectional) | Phases 1, 2, 3, 4, 5 | 3–4 weeks |
| 7 | A2A protocol (federation) | Phases 1, 2, 3, 4, 5 | 3–4 weeks |
| 8 | Checkpoint and rewind | Phases 1, 2, 5 | 2–3 weeks |
| 9 | Memory and taint propagation | Phases 1, 2, 5, 8 | 2 weeks |

**Total: 26–36 weeks (roughly 6–9 months) for one experienced Rust developer to land the security-critical core.** This does not include the full syscall gateway, a scheduler, git worktree management, task templates, or the TUI. Those are subsequent work items with their own PRDs.

A realistic calendar estimate is **10–13 months** once cross-platform testing (Linux native + WSL2 + macOS), Apple Virtualization Framework integration quirks, macOS code signing, and release engineering are factored in.

After Phase 9, plan an **integration phase** of 2–3 weeks dedicated to cross-subsystem tests, performance profiling of the hot paths (capability checks, audit appends, context rendering, sandbox spawn), and documentation of the v1 threat model as verified by the test suite.

## How to use these PRDs with an AI coding agent

Each PRD is a self-contained specification that an agent can implement against. The recommended workflow:

1. Read this README first to set context.
2. Read `docs/Architecture.md` to understand cross-phase invariants (types that span multiple phases, naming conventions, concurrency model, extension points).
3. Read the target phase PRD in full.
4. Read the previous phase's PRD if you haven't already; types from earlier phases are referenced throughout.
5. Implement the phase milestone-by-milestone. Each PRD lists milestones in dependency order.
6. Run the acceptance criteria as you go. Do not advance to the next milestone until the previous one's acceptance criteria pass.
7. Open questions in each PRD must be resolved by asking the human before making implementation choices that affect persisted data.

The implementing agent should treat the SQL schemas, Rust type signatures, and protobuf definitions in these documents as **normative**. Implementation details (how a function is structured internally, what auxiliary types are needed) are at the agent's discretion, but anything that affects the persistence format, the IPC wire format, or the public API of a crate must match the PRD.

## What these nine PRDs deliberately leave out

The following are referenced but not specified in detail and will get their own PRDs in follow-on work:

- **The full syscall catalog and gateway.** Phase 5 ships the minimum syscalls needed to validate the trust model (`ReadFile`, `WriteFile`, `ContextPin`, stub `HttpRequest`); Phase 6 adds MCP-sourced syscalls; Phase 7 adds A2A delegation syscalls; Phase 9 adds memory syscalls. The complete catalog (full HTTP with redirect handling and TLS validation, Git operations, mediated shell execution) is subsequent work.
- **The scheduler.** v1 runs one task at a time, started via IPC. Multi-task scheduling with priorities, resource limits, and preemption is subsequent work.
- **Hierarchical multi-model orchestration.** The capability attenuation primitives (Phase 2) and sandbox substrate (Phase 4) are designed to support a planner-model-delegates-to-executor-models pattern; the orchestration design itself — dynamic sub-sandbox spawning, per-agent model routing, cost-aware delegation — is v2.
- **Git worktree management.** Task workspaces are plain directories mounted into sandboxes in v1. Worktree-per-task with branch protection is subsequent work.
- **The frontend gRPC server and TUI.** The test client (`proxenos-test-client`) is sufficient for v1 validation.
- **Task templates and the package manager.** Tasks are constructed directly via the IPC API in v1; the template DSL and registry come later.
- **Policy DSL and approval routing UI.** Phase 2 specifies capability checks structurally; a richer policy language for composing capabilities and an approval routing UI are later work.
- **Native Windows support.** WSL2 is the Windows path in v1. Native Windows (AppContainer, possibly Hyper-V Containers for the sandbox substrate) is v2.
- **Mobile clients, browser extensions, or any remote access.** Local-daemon-only in v1.

These exist in the architecture but are deliberately deferred. The nine phases here are the security and identity core that everything else is built on.

## Getting started

If you are starting implementation:

1. Read `docs/foundation/phase-1-identity-and-foundation.md`.
2. Verify the prerequisites on your development platform; see [Building from source](#building-from-source) for system-level deps. `cargo install cargo-nextest` recommended.
3. Begin with Milestone 1.1 (Cargo workspace skeleton). Each milestone's acceptance criteria is stated explicitly in the PRD.
4. When in doubt about a design choice not covered in the PRD, ask before implementing. Persisted-data decisions especially: schema, IPC wire format, file layouts.

## Building from source

`cargo build --workspace` works once two build-time prerequisites are present:

- **`protoc`** for the `proxenos-proto` build script.
- **`libdbus-1` development headers + `pkg-config`** for `proxenos-credentials`'s keyring backend on Linux. (Not needed on macOS; the keyring crate uses the `Security` framework directly.)

| Distro | Install command |
| --- | --- |
| Debian / Ubuntu | `sudo apt install protobuf-compiler libdbus-1-dev pkg-config` |
| Fedora | `sudo dnf install protobuf-compiler dbus-devel pkgconf-pkg-config` |
| Arch / Manjaro | `sudo pacman -S protobuf dbus pkgconf` |
| openSUSE | `sudo zypper install protobuf-devel dbus-1-devel pkg-config` |
| Alpine | `sudo apk add protoc dbus-dev pkgconf` |
| macOS | `brew install protobuf` |

### rpm-ostree (Aurora, Bluefin, Bazzite, Silverblue, Kinoite)

Atomic Fedora variants don't expose `dnf` on the host filesystem. Use Homebrew and point `pkg-config` at the brew prefix:

```sh
brew install protobuf dbus
export PKG_CONFIG_PATH=/home/linuxbrew/.linuxbrew/opt/dbus/lib/pkgconfig
cargo build --workspace
```

The `rpm-ostree install dbus-devel pkgconf-pkg-config` route also works but overlays the package onto the base image and requires a reboot — overkill for a build dep. See `docs/architecture/credentials.md` "Verified on Linux" for the broader Aurora/KDE Plasma setup notes and a documented binary-safety limitation in KDE's Secret Service shim.

## The control-plane app (macOS)

v1.0 ships a desktop **control-plane app** (`app/` — the `proxenos-app` Tauri core + a Svelte 5 frontend), macOS-only in v1.0 (the Linux fast-follow flips the cfg gates). It is an ordinary daemon IPC client carrying no authority of its own; the daemon (`proxd`) ships inside the app bundle and runs as a per-user launchd login item, so installing the app brings up the node. Distribution is a signed + notarized **DMG** with in-app updates (`tauri-plugin-updater`) and a pending-public Homebrew Cask. The bundled daemon reads its launch defaults from `<state_dir>/config.toml` (precedence flag ▸ env ▸ file ▸ default), so the signed plist runs a bare `proxd`.

- Dev loop + frontend conventions: [`app/README.md`](app/README.md).
- Architecture: [`docs/architecture/app.md`](docs/architecture/app.md).
- Build a DMG: [`scripts/build-app-dmg-macos.sh`](scripts/build-app-dmg-macos.sh) (ad-hoc by default; `SIGN_IDENTITY=… NOTARIZE=1` for a release build). See [`docs/build/updater.md`](docs/build/updater.md) and [`docs/build/clean-machine-acceptance.md`](docs/build/clean-machine-acceptance.md).

## License

Proxenos (this repository — the **core**) is licensed under the [GNU Affero General Public License v3.0 only](./LICENSE) (`AGPL-3.0-only`). You may use, modify, and self-host it freely, including commercially; AGPL's network-use clause means that if you run a modified version as a network service, you must offer that service's users the corresponding source of your version.

**Open core.** This repository is the open core. The proprietary mesh / root-of-trust control plane is a separate offering that communicates with the core only over its IPC boundary — it is not part of this repository.

**Commercial license.** Organizations that cannot meet AGPL's terms (e.g. embedding the core in a proprietary product, or running a closed modified service) can obtain a commercial license — see [`COMMERCIAL-LICENSE.md`](./COMMERCIAL-LICENSE.md).

**Contributing** requires signing the project CLA — see [`CONTRIBUTING.md`](./CONTRIBUTING.md). Third-party components retain their own licenses — see [`NOTICE`](./NOTICE).
