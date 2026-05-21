# Future 0001 — `oci_spec` env zeroization gap

> **Status:** Open, minor.
> **Severity:** Minor. Not blocking v1, v2, or v3+. Documented compromise per CLAUDE.md.
> **First flagged:** Phase 3 close-out (May 2026); revisited during May 2026 code review.
> **Owner:** founder
> **Tracking:** addressed by `prds/v1-prelim-housekeeping.md` for v1.0; this note is the durable record if the housekeeping fix doesn't fully close it.

## Summary

`oci_spec::Spec.process.env` is a `Vec<String>` rather than a `Zeroizing<Vec<String>>`. Credential material flows through this field at sandbox-create time, with the path:

1. Daemon resolves `EnvValue::Credential { handle_id, operation }` from the sandbox spec.
2. `Broker::use_handle_from_sandbox` returns `Zeroizing<String>` containing `KEY=VALUE`.
3. Daemon copies into the `Vec<String>` that libcontainer's OCI spec expects (because libcontainer requires it; the upstream type is not Zeroizing).
4. libcontainer serializes the spec to `config.json` on tmpfs.
5. libcontainer starts the container.
6. Daemon best-effort removes `config.json` post-start.

Steps 3 (heap copy in oci-spec's internal `Vec<String>`) and 4 (serde_json's intermediate String, also not Zeroizing) leave heap copies of the credential bytes that survive until their owning frames drop. Step 6 shrinks the on-tmpfs window from sandbox-lifetime to microseconds, but heap copies are not addressed.

## Why this is minor

- **Local-only threat model.** The exposed credential bytes are only readable by a process with the same UID as the daemon (which already has access to the daemon's SQLite state and the OS keychain via daemon-mediated requests). An attacker with that level of access has many easier paths to credentials.
- **Microsecond window on disk.** `config.json` exists on tmpfs only for the duration of `create()` and is removed immediately after `start()` returns. Forensic recovery requires precise timing.
- **Heap copies are bounded.** The heap copies persist only until the relevant frames drop — bounded by sandbox lifetime, not daemon lifetime.

## Why this is worth fixing eventually

- **Defense in depth.** The credential broker's *entire purpose* is structural defense; an unzeroized copy violates the principle even if it's not practically exploitable.
- **The fix is local.** Doesn't require rearchitecting anything; just plumbing.
- **Audit comfort.** Security review of the credential broker should not have to explain a known gap.

## Three options for the fix

(See `prds/v1-prelim-housekeeping.md` §"Zeroization gap fix" for the full version of this analysis with task structure. Brief summary here so this note stands alone.)

**Option A — fork `oci_spec` to make sensitive fields `Zeroizing`.** Apply via `[patch.crates-io]` in `Cargo.toml`. Real fix; some maintenance burden tracking upstream.

**Option B — best-effort heap scrub.** Memset-equivalent over the heap regions known to contain credential bytes after they're consumed. Brittle — compiler optimizations can elide; relies on knowing precise memory layout. `secure_zero_memory`-style crates exist but their guarantees are weak.

**Option C — bypass the OCI spec env path entirely.** Don't put credentials in `Spec.process.env`. Instead, pass them to the container after `create()` via libcontainer's environment-injection API (if it exists and is Zeroizing-friendly), or via a separate channel the entrypoint reads (control-channel frame, mounted secret tmpfs that's unmounted post-read, etc.).

Recommended investigation order: **C → A → B.** C is structurally cleanest if it works; A is the safety net if C doesn't; B is the fallback if both fail.

## What "fixed" looks like

- No credential bytes appear in any `Vec<String>` or `String` allocation that lacks Zeroizing semantics for any path under the broker's `use_handle_from_sandbox` codepath.
- The heap-scrub test from PRD line 833 (`phase-3-credential-broker.md` in the code repo) passes — i.e., a test that examines process memory after sandbox-create and confirms no credential bytes are present.
- The compromise note in CLAUDE.md ("Documented v1 zeroization gap") is updated to "Closed in v1.0/prelim-housekeeping" or similar.

## Cross-references

- CLAUDE.md — "Documented v1 zeroization gap"
- `docs/foundation/phase-3-credential-broker.md` line 833 — heap-scrub test deferred
- `docs/foundation/phase-4-sandboxing-substrate.md` — credential injection at sandbox spawn time
- `prds/v1-prelim-housekeeping.md` (forthcoming) — addresses this for v1.0
