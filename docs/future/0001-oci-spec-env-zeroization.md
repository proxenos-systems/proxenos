# future/0001 — `oci_spec` env zeroization gap

> **Status:** Resolved
> **Kind:** defect
> **Severity:** minor
> **Resolved:** v1.0 prelim-housekeeping H.3 (2026-05-21) — Option C,
> control-channel-first-frame credential delivery.
> **Blocking:** Not blocking any release; addressed by v1.0/prelim-housekeeping
> if Claude Code can land it cleanly
> **Note:** Minor (when open). The closure work landed in
> `prds/v1-prelim-housekeeping.md` H.3.
> **First flagged:** Phase 3 close-out (May 2026); revisited during May 2026
> code review.
> **Owner:** founder

## Summary (historical)

`oci_spec::Spec.process.env` is a `Vec<String>` rather than a
`Zeroizing<Vec<String>>`. Credential material flowed through this field at
sandbox-create time, with the path:

1. Daemon resolves `EnvValue::Credential { handle_id, operation }` from the
   sandbox spec.
2. `Broker::use_handle_from_sandbox` returns `Zeroizing<Vec<u8>>` containing
   the credential bytes.
3. Daemon formats into `Zeroizing<String>` (`KEY=VALUE`), then copies into
   the `Vec<String>` that libcontainer's OCI spec expects (because
   libcontainer requires it; the upstream type is not Zeroizing).
4. libcontainer serializes the spec to `config.json` on tmpfs.
5. libcontainer starts the container.
6. Daemon best-effort removes `config.json` post-start.

Steps 3 (heap copy in oci-spec's internal `Vec<String>`) and 4
(`serde_json`'s intermediate String, also not Zeroizing) left heap copies of
the credential bytes that survived until their owning frames dropped. Step 6
shrunk the on-tmpfs window from sandbox-lifetime to microseconds, but heap
copies were not addressed.

The macOS AVF backend had a structurally similar problem: credentials
flowed through the kernel cmdline string passed to
`LinuxBootLoader::set_command_line`, which Apple's Virtualization framework
copied into its own Objective-C memory pools — out of Rust's control and
unscrubbable.

## Resolution

H.3 of `prds/v1-prelim-housekeeping.md` adopted **Option C** (bypass the OCI
spec / kernel cmdline path entirely). Credentials are now resolved
**after** the entrypoint completes its handshake and delivered via a
`CredentialEnv` control-channel frame, defined as `tag 12` in
`proto/sandbox_control.proto::SandboxControlFrame.body`.

The flow:

1. `backend.create()` walks `spec.env` and splits into two lists:
   - `Literal` entries → flow into the OCI spec env (Linux) or kernel
     cmdline (macOS AVF), unchanged.
   - `Credential` entries → stashed in a per-sandbox
     `pending_credentials: HashMap<SandboxId, PendingCredentials>` map
     keyed by `SandboxId`. Only `(name, handle_id, operation)` triples
     are stored; the credential bytes themselves are NOT resolved at
     this point.
2. libcontainer / AVF starts the sandbox. The OCI spec and config.json
   contain only literal env vars. The kernel cmdline (macOS) contains
   only literal env vars plus the `proxenos.{sandbox_id,nonce,transport}`
   tokens.
3. The entrypoint inside the sandbox completes the
   `SandboxControlHello` handshake (IPC tag 50). The daemon installs a
   `LiveControlChannel`.
4. The daemon pops the pending `PendingCredentials` for this sandbox,
   resolves each entry via `Broker::use_handle_from_sandbox` (returning
   `Zeroizing<Vec<u8>>`), packs the resolved bytes into a `CredentialEnv`
   frame, and pushes the frame onto the LiveControlChannel's outgoing
   mpsc.
5. The control-channel owner task
   (`crates/proxenos-sandbox/src/backend/control_channel.rs::owner_task`)
   calls `conn.send(&frame)`, then `String::zeroize()` on each entry's
   `value` field. Volatile-write zeroization that the optimizer cannot
   elide.
6. The entrypoint receives `CredentialEnv` and calls `std::env::set_var`
   per entry; children spawned via subsequent `ExecRequest` frames
   inherit the credentials.

## Why Option C

The three options the housekeeping PRD enumerated, with the trade-offs
that drove the decision:

- **Option A (fork oci-spec).** Adds long-term `[patch.crates-io]`
  maintenance tied to the existing `libcontainer = "=0.6.0"` pin. Each
  youki minor bump requires re-validating the patch. Crucially, the
  fork only addresses the Linux backend — macOS AVF's kernel cmdline
  goes through Apple's framework which we cannot patch. Forking
  oci-spec would close half the problem.
- **Option B (best-effort scrub).** PRD acknowledged this is heuristic;
  compiler optimizations risk eliding the writes even with
  `volatile_write` + `#[inline(never)]` mitigations.
- **Option C (this resolution).** Eliminates the dominant leak surface
  by structural change. The control-channel approach was already
  Zeroizing-friendly from `Broker::use_handle_from_sandbox` outward
  (4.4c shipped this for `EnvValue::Credential` resolution; H.3 just
  reused the same delivery path post-handshake). Symmetric across
  Linux and macOS backends.

## Residual narrow window

**Correction (2026-12-10, owed/release-readiness/t13/151):** the window
below is the only one after a SUCCESSFUL send. A `CredentialEnv` frame
dropped unsent (a failed send, the owner's writer dropped mid-send when
its reader ends first, or a frame still queued when the owner ends) is
not zeroized: owed/release-readiness/t13/154. The owner's send is now
its writer's `send_then_scrub` over the connection's write half; the
`conn.send` named above and below is that send.

The only remaining non-Zeroizing daemon-side heap window is the
encoded frame inside tokio's `Framed<UnixStream, LengthDelimitedCodec>`
write buffer chain: `BytesMut` -> `Bytes` -> kernel write buffer ->
freed. The bytes exist briefly inside tokio's internal write buffer
between encode and flush. Closing this window would require either:

- Bypassing the `Framed` codec for `CredentialEnv` frames specifically
  (writing length-prefixed bytes from a `Zeroizing<Vec<u8>>` directly
  to the underlying `UnixStream`), which complicates the connection
  abstraction.
- A custom tracking allocator that zeroes freed-but-not-reused
  allocations, which is heavyweight.

The window is microseconds (typical tokio flush latency) versus the
prior window of seconds (until `create()` returned) plus libcontainer's
internal `Vec<String>` lifetime. A 1000x reduction in the leak window
is the load-bearing improvement; the residual is documented and
accepted.

## What "closed" looks like (post-resolution checklist)

- ✅ `backend.create()` no longer calls `Broker::use_handle_from_sandbox`
  for `EnvValue::Credential` entries. They are stashed in
  `pending_credentials` and resolved post-handshake.
- ✅ Linux backend: credentials no longer enter `oci_spec::Spec.process.env`
  or `config.json` on tmpfs.
- ✅ macOS AVF backend: credentials no longer enter the kernel cmdline
  string passed to `LinuxBootLoader::set_command_line`.
- ✅ `CredentialEnv` frame at tag 12 in
  `proto/sandbox_control.proto::SandboxControlFrame.body`.
- ✅ Control-channel owner task scrubs in-frame strings via
  `String::zeroize()` after `conn.send` returns.
- ✅ Heap-scrub test
  `credential_bytes_not_added_to_daemon_heap_by_create` in
  `crates/proxenos-sandbox/tests/native_linux.rs` enforces the
  create-time differential invariant.
- ✅ CLAUDE.md's credential-zeroization invariant rewritten to describe
  the closure (was: "documented, not fixed"; now: "do not flow through
  the OCI spec / kernel cmdline").

## Cross-references

- CLAUDE.md — credential-zeroization invariant (post-H.3 wording).
- `proto/sandbox_control.proto` — `CredentialEnv credential_env = 12`.
- `crates/proxenos-sandbox/src/backend/native_linux.rs` — Linux backend's
  `send_credential_env` helper + pending-credentials wiring.
- `crates/proxenos-sandbox/src/backend/native_macos_vm.rs` — macOS AVF
  backend's symmetric path.
- `crates/proxenos-sandbox/src/backend/control_channel.rs` — the
  scrub-after-send hook in the owner task.
- `crates/proxenos-agent-entrypoint/src/linux.rs` — entrypoint-side
  `CredentialEnv` handler.
- `docs/foundation/phase-3-credential-broker.md` line 833 — original
  heap-scrub test reference; now implemented in `tests/native_linux.rs`.
