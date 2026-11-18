# owed/release-readiness/t7/07 — a long runtime directory fails sandbox create as an untyped error
> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** cost
> **Blocking:** after 1.0: A container-tier create on a seat whose runtime directory is long
> (about 46 characters measured) fails as a raw `internal`, with the cause only in proxd's log;
> default runtime directories are short. The item's filing line says no gate of its own
> (rr-owed-bulk-1117-1).
> **Filed:** 2026-10-19 — release-readiness coordinator, on the operator's ruling the same day (paraphrased: file it and fold it into the refusal-legibility batch, future/0214; no gate of its own)

## The gap

The per-sandbox control socket is bound under the runtime directory
(`crates/proxenos-sandbox/src/backend/native_linux.rs`, `bind_control_socket`, ~:1595-1602). When
that path exceeds the platform's `sockaddr_un.sun_path` limit, the bind fails and create returns a
raw `internal` (`bind control socket: path must be shorter than SUN_LEN`); the cause shows only in
the daemon log. Seen on odin on 2026-10-18 (the NativeVm harness-home measurement): a proxd whose
runtime directory was about 46 characters failed a container create; 32 characters worked.

The sandboxing invariant asks for the opposite: a host missing a prerequisite is reported at startup
and create refuses typed (`unavailable` plus the fix).

## Bounds

- Default runtime directories (`/run/user/<uid>`) are short, so this mostly bites custom or test
  setups. Whether the AVF, Firecracker and HCS listeners have the same exposure is unmeasured.

## Candidate fix (unverified)

The host agent door's precedent: an early check of the longest socket path the daemon will bind
against `SUN_PATH_LEN` (`crates/proxenos-daemon/src/config.rs:510-530`, `:779`), refused before any
state is touched with a message naming the fix (a shorter runtime directory). It was to ride the
refusal-legibility batch (future/0214) when that dispatched; the batch dispatched as #812 (merge
`9d8b8770`) and did not carry it: `crates/proxenos-sandbox/src/backend/native_linux.rs:1826-1827`
still maps the bind failure to `SandboxError::Backend("bind control socket: …")`, and future/0214
is still Open (corrected 2026-11-17 by the owed triage).
