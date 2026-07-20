# future/0048 — Decompose daemon `main()` and split `supervisor.rs`

> **Status:** Open
> **Kind:** deferred-refinement
> **Severity:** low
> **Blocking:** Not blocking; the 0.18.1 adversarial review's F9 grooming —
> decompose the ~1,086-line daemon `main()` (compose_storage /
> compose_sandbox_registries / spawn_listeners) and split
> `mesh/supervisor.rs`'s 3.9k-line test module into a sibling `#[cfg(test)]`
> file (staying in the lib test binary — never a new `tests/*.rs` binary).
> Trigger: the next phase that grows either file, as that phase's first
> commit.
> **Note:** Recorded grooming — raised by the 0.18.1 adversarial
> code-quality review (F9 notes) and deliberately deferred out of the
> patch (pure-churn size refactors belong at the top of a phase branch,
> not in a fix batch). (Original Severity:) Low (readability/review
> ergonomics; no behavior change).
> **Date:** 2026-07-12.

## 1. `crates/proxenos-daemon/src/main.rs` — the ~1,086-line `main()`

A linear, richly-annotated composition root that now contains inline
seeding sentinels, three per-OS sandbox-registry `match` blocks (~:509
macOS / ~:588 Windows carry visibly parallel shapes), and listener wiring.
Extractions that drop it under ~300 lines with zero behavior change:

- `compose_storage()` — store/audit/identity/capability wiring.
- `compose_sandbox_registries()` — the per-OS registry blocks (one
  function, cfg-gated arms) plus the seeding sentinels.
- `spawn_listeners()` — host socket + optional HTTP listener + mesh
  supervisor startup.

Keep the composition ORDER and the load-bearing comments exactly; this is
a cut-and-name pass, not a redesign.

## 2. `crates/proxenos-mesh/src/supervisor.rs` — 6.7k lines

~2.8k production + ~3.9k in-file `#[cfg(test)] mod tests` (the split is at
the `mod tests` around line 2807). Two independent moves:

- **Move the test module to a sibling file** (`supervisor/tests.rs` or a
  `#[path]`-mounted file) while KEEPING it a `#[cfg(test)]` child module —
  it must stay in the lib test binary. Do NOT move it to `tests/*.rs`:
  that adds a new integration-test binary, against the macOS
  test-binary-count consolidation (the matklad direction).
- **Optionally split production** into `core.rs` / `install.rs` /
  `status.rs` if the phase that touches it next needs the room (the one
  ~1,370-line `impl SupervisorCore` is the seam).

## Trigger

The next phase that grows either file. Do the split as that phase's FIRST
commit (before feature work), so the phase's review diff stays readable.
