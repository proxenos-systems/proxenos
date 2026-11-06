# ADR 0001 — Language choice: Rust

> **Status:** Accepted
> **Date:** 2026-05-21
> **Original decision:** ~May 2026 (before the project had a name); backfilled 2026-05-21 from conversation history
> **Related:** [architecture/principles.md](../architecture/principles.md), [decisions/0002-no-local-tcp-boundary.md](./0002-no-local-tcp-boundary.md)
> **Owner:** founder
> **Note (2026-11-02):** the `arcbox-vz` pin this ADR names below is gone: #796 replaced the vendor with
> `objc2-virtualization` `=0.3.2` behind `proxenos-avf` (`future/0324`; `invariants.md` §Sandboxing). A bump
> stays a security-sensitive review.

## Context

At project inception, the language choice was open. The system's requirements pulled in several directions and the canonical alternatives — Rust, Go, Python, TypeScript on Node, even WebAssembly as a host — each had legitimate arguments. The decision was load-bearing because it constrains every subsequent technical choice: PTY handling on Windows, cross-platform single-binary distribution, the ceiling on local-inference integration sophistication, the ergonomics of the DAG executor's state-machine code, and the long-term maintenance posture.

The hard requirements at the time the decision was made:

1. **Long-running orchestrator daemon** that supervises child processes (CLI agents), survives them, restarts them, schedules them.
2. **Heavy subprocess management** including PTY handling — some CLI agents detect TTY and behave differently — signal forwarding, timeouts.
3. **Git plumbing** (worktrees, branches, refs) either via libgit2 bindings or shelling out.
4. **DAG execution engine** with rewind/hydrate semantics, checkpointing, state machines.
5. **IPC / pluggable UI API** with a stable wire protocol independent of language choice.
6. **Cross-platform file watching, process trees, PTYs** — the part that punishes you on Windows specifically.
7. **Eventually: local model inference orchestration** — loading/unloading models, routing between them, managing VRAM and unified memory across heterogeneous backends.
8. **TUI** as the default v1 UX surface.
9. **Plugin extensibility** so third-party UIs (custom TUIs, web-based dashboards, even gamified simulation frontends) can attach.

## Decision

**Rust for the orchestrator core.** Everything in the daemon — the kernel, scheduler, DAG executor, git/worktree manager, subprocess supervisor, PTY handling, IPC server, default TUI (originally planned as `ratatui`), and any in-process WASM plugin sandbox — is written in Rust.

Inference backends are external processes the daemon talks to over OpenAI-compatible HTTP, not in-process Rust code. This boundary preserves the option to use Python or C++ inference engines (vLLM, oMLX, Lemonade) without polluting the orchestrator's language story. See [ADR-0003](./0003-inference-backends.md) and [architecture/amendments/02-inference-backends.md](../architecture/amendments/02-inference-backends.md).

## Rationale

**Rust wins on the requirements that punish other languages.** PTY support is meaningfully better than Go's (the `portable-pty` crate handles ConPTY on Windows cleanly); single-binary distribution requires no runtime; the `enum` + exhaustive `match` discipline catches the entire class of DAG-state bugs at compile time; `Zeroizing<Vec<u8>>` and similar primitives make memory-hygiene story for secret material structural rather than aspirational; the libcontainer/youki ecosystem (used by Phase 4's sandbox substrate) is mature in Rust and absent in most other languages.

**Go was the credible alternative.** Goroutines would have made the supervisor logic pleasant, Bubbletea is good enough for the TUI, and the development velocity is genuinely higher for someone less familiar with Rust. The reasons it was rejected:

1. **Windows PTY behavior.** Go's PTY story on Windows is rough; the cross-platform CLI capture is core to the value prop, and Windows users matter (the eventual harness audience includes WSL-based development).
2. **No sum types.** The DAG executor's state machine is exactly the kind of code where Rust's `enum` + exhaustive `match` pays for itself many times over. Go's error handling and lack of variant types would have meant defensive programming throughout.
3. **Local inference ceiling.** Go has no real equivalent to `candle`, `tch-rs`, or MLX bindings. v1.0's external-process approach (per ADR-0003) sidesteps this in the near term, but Rust preserves the option to bring inference in-process later if that becomes the right architecture.

**Python was rejected** as the host language despite being the fastest to prototype. The reasons: distribution on Windows to non-technical users is a nightmare (PyInstaller / Nuitka / bundled runtimes), the GIL becomes a real constraint with many concurrent subprocesses, long-running Python daemons have historically had memory and reliability issues, and the type system (even with strict mypy/pyright) won't catch DAG-state bugs. The likelihood of needing to rewrite within 18 months was high enough to make the Rust learning curve a better up-front investment.

**WebAssembly as the host was rejected.** WASI is improving but subprocess management, PTYs, filesystem watching, and native git are all either missing or awkward in WASM. WASM remains attractive as a *plugin* sandbox — Wasmtime is the planned Phase 4.6 backend for third-party tool adapters — but not as the host process.

## Consequences

**Accepted costs.**

- **Learning-curve tax.** Async Rust with `tokio` has a real ramp; the DAG executor with rewind/hydrate semantics is exactly the kind of code where the borrow checker has the strongest opinions. Mitigation considered but ultimately not used: building a Python prototype first to nail down the domain model and wire protocol, then porting to Rust. In retrospect, going straight to Rust was the right call — the type system caught dozens of bugs that would have shipped in a Python prototype.
- **Slower initial velocity vs Go or Python.** Accepted because the ceiling matters more than the floor for a project this is intended to ship for years.
- **Talent pool.** Rust is less broadly known than Go or Python; a future hire would have a steeper ramp. Accepted because the founder is the only engineer for the foreseeable future.

**Realized benefits.**

- **Type-driven correctness.** The `CapabilityCheckPass` structural defense (Amendment 05) is a Rust-specific pattern that compiles to E0451 errors when violated. Equivalent enforcement in Go or Python would be runtime-only.
- **Memory hygiene as structural property.** `Zeroizing<Vec<u8>>` and the `Secret` type's compile-fail doctests against `Display`/`Serialize`/`PartialEq` make secret leakage prevention enforceable at compile time. Foundational to the credential broker's threat model.
- **Single-binary distribution.** The `proxenos-daemon` and `proxenos-agent-entrypoint` binaries ship as static-pie musl builds; the agent entrypoint specifically benefits from being a 873KB statically-linked binary that drops into any Linux container or AVF VM with no runtime dependencies.
- **libcontainer/youki ecosystem maturity.** Phase 4's sandbox substrate is built on `libcontainer = "=0.6.0"` and `libcgroups`, both first-class Rust crates. Equivalent integrations in other languages would have required FFI or shell-out, neither of which is appropriate for security-critical container lifecycle management.

**Constraints this creates downstream.**

- **All future workspace crates use the `proxenos-*` prefix.** Some older docs reference `aios-*` — see naming note in [architecture/principles.md](../architecture/principles.md).
- **Cargo workspace is the unit of distribution.** Multi-language repositories (e.g. a Python sidecar for early inference experimentation) are kept in separate repos with HTTP IPC, never as cargo workspace members.
- **MSRV discipline.** Per CLAUDE.md, the project pins specific versions of security-sensitive dependencies (`libcontainer = "=0.6.0"`, `arcbox-vz = "=0.1.6"`) and treats bumps as security-sensitive review events.

## Alternatives considered

| Language | Why rejected |
|---|---|
| **Go** | Windows PTY rough; no sum types; local-inference ceiling. Would have shipped v1 faster but accumulated significant tech debt. |
| **Python** | Distribution on Windows is a nightmare; GIL is a real constraint for concurrent subprocesses; type system won't catch DAG-state bugs; long-running daemons have historical reliability issues. |
| **TypeScript on Node** | Native module story for PTYs and process trees is brittle; single-binary distribution requires `pkg` or `nexe`, both unreliable; not seriously considered. |
| **WebAssembly as host** | WASI missing subprocess management, PTYs, filesystem watching, native git. Wrong tool for the host process. |
| **Hybrid (Rust orchestrator + Python inference sidecar)** | Considered as a fallback if Rust-native inference integration proved infeasible. v1.0 takes a strictly external-backend approach (ADR-0003) which makes the in-process question moot for the near term. Preserved as an option for v2+ if needed. |

## Related decisions

- **No `127.0.0.1` IPC** ([ADR-0002](./0002-no-local-tcp-boundary.md)) — the Rust IPC layer enforces this structurally by not accepting a TCP bind address.
- **Inference backends are external processes over OpenAI-compatible HTTP** ([ADR-0003](./0003-inference-backends.md)) — preserves the Rust orchestrator's language story while sidestepping the Rust-native inference ecosystem gap.
- **`Zeroizing<Vec<u8>>` and `Secret` with compile-fail doctests** — Rust-specific patterns load-bearing for the credential broker; see [foundation/phase-3-summary.md](../foundation/phase-3-summary.md).
- **`CapabilityCheckPass` structural defense** — Rust-specific pattern using `pub(crate)` field visibility; see [architecture/amendments/05-capability-framework-as-foundation.md](../architecture/amendments/05-capability-framework-as-foundation.md).
