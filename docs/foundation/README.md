# docs/foundation/

The shipped foundation. These PRDs describe what's in the code at HEAD (~30,646 LOC, 14 crates) and serve as authoritative reference for anyone reading the implementation.

## Numbering aligned with the code

The code uses Phase 1 → Phase 4 numbering (visible in commit messages and CLAUDE.md). The docs workspace mirrors that numbering:

| Phase | Subsystem | Crate(s) | Status | PRD |
|---|---|---|---|---|
| 1 | Identity, sessions, daemon, audit, IPC, store | `solenoid-types`, `solenoid-store`, `solenoid-audit`, `solenoid-ipc`, `solenoid-identity`, `solenoid-kernel`, `solenoid-proto` | Shipped (close 1.8) | `phase-1-identity-and-foundation.md` |
| 2 | Capability system | `solenoid-capabilities` | Shipped (close 2.9) | `phase-2-capability-system.md` |
| 3 | Credential broker | `solenoid-credentials`, `solenoid-doctor` | Shipped (close 3.12) | `phase-3-credential-broker.md` |
| 4 | Sandboxing substrate | `solenoid-sandbox`, `solenoid-agent-entrypoint` | Substantially shipped (4.1–4.5e at HEAD); Wasmtime backend (4.6) and integration glue (4.7–4.10) remain | `phase-4-sandboxing-substrate.md` |

The PRDs themselves live alongside this README at `docs/foundation/phase-N-*.md` — they are the source of truth for what was built. The summaries (`phase-N-summary.md`) link to the in-repo PRDs and summarize the current implementation state for cross-track readers.

## What's documented here vs. in the code repo

The full PRDs live in `docs/foundation/phase-*-*.md`. The summaries here:

1. Restate the phase's purpose at a high level.
2. List the crates and key types the phase introduced.
3. Note any divergences between the PRD and the implementation (with reference to commit SHAs).
4. Link to architecture deep-dives in the code repo (`docs/architecture/*.md`).

The summaries are reference material for the docs workspace audience (product strategy, market, future-phase planning). The in-repo PRDs are authoritative for implementation.

## Why the foundation matters

The foundation is what makes the v1.0 product possible. Every piece of it is consumed:

- **Identity + sessions + audit (Phase 1)** — every operation in v1.0 carries identity attribution; every consequential action is hash-chained in the audit log; the daemon's IPC surface uses peer-credential verification with no TCP listener.
- **Capability system (Phase 2)** — every credential use, every sandbox lifecycle event, every inference routing decision (when the v1.0 routing engine ships) is gated by an unforgeable, attenuable capability. `CapabilityCheckPass` is the structural defense that makes "forgetting to check" compile-time impossible.
- **Credential broker (Phase 3)** — the v1.0 product's credential-brokerage value prop *is* this subsystem. LLM provider keys, GitHub tokens, SSH keys, AWS credentials all live in the OS keychain with opaque handles to consumers. `use_handle_from_sandbox` is the path harnesses use when running in v1.0 sandboxes.
- **Sandboxing substrate (Phase 4)** — the v1.0 product's sandboxed-harness-execution value prop. Linux libcontainer with allow-list seccomp + landlock + cgroup v2; macOS Apple Virtualization Framework VM with vsock control channel. v1.0 extends the base images with Node.js so Claude Code, OpenCode, and Open WebUI can run inside.

The v1.0 product (`docs/prds/v1.0/`) is the inference-routing and Mac-app-and-distribution work that sits on top. The v3+ agent-task work (deferred; original PRDs drafted in conversation but not committed to this repo) is the planner/leaf/context/checkpoint/memory layer that will sit on top of v1.0 / v2.0 when that work resumes.

## Cross-references

- Code repo: `docs/foundation/phase-1-identity-and-foundation.md` (32k)
- Code repo: `docs/foundation/phase-2-capability-system.md` (46k)
- Code repo: `docs/architecture/amendments/01-worker-tiering-and-provider-boundary.md` (20k) — orchestration-layer addendum
- Code repo: `docs/foundation/phase-3-credential-broker.md` (40k)
- Code repo: `docs/foundation/phase-4-sandboxing-substrate.md` (58k)
- Code repo: `docs/architecture/{identity,capabilities,credentials}.md`
- Code repo: `CLAUDE.md` — agent-facing operational guide with normative invariants
