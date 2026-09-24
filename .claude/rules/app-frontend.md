---
paths: ["app/**"]
---

# App frontend conventions (`app/`, v1.0/8.3+)

Path-scoped rule: loads when working under `app/` (including `app/src-tauri/`,
the Rust half of the DTO bindings). Moved out of CLAUDE.md in the 2026-08
compaction pass. App + distribution invariant headlines: `app-distribution.md`.

- **Svelte 5 runes ONLY — no stores, no `$:`, no legacy reactivity**;
  `svelte-check` is in the gate beside the ts-rs codegen drift check — the CI
  `app` job AND, since gortyn/4.3, `scripts/gate.sh app` (which the full tier
  runs): the `desktop` feature means a change to any type the app consumes can
  be red there with every other local tier green.
- **Bun is package manager + script runner only** (pinned `.bun-version`;
  `bun.lock` committed); Vite stays the bundler; nothing shipped executes
  under Bun.
- **Frontend types are generated, never hand-written**: `cargo test -p
  proxenos-app --lib` regenerates `app/src/lib/bindings/`; commit the output
  (CI fails on drift). `app/src/lib/ipc.ts` is the only file naming
  invoke-command strings.
- Tauri hardening: CSP pinned, no remote content, permissions `core:default` +
  `dialog:default` only.
