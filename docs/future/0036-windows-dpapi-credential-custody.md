# 0036 — Windows DPAPI / Credential-Manager custody (the per-user thesis's credential half)

**Severity:** Deferred feature — a hard gate for the production Windows posture.

**Status:** **Half a DONE (byzantion/7.2, 2026-07-13); half b OPEN (byzantion/7.3).**
Deferred out of v1.0/phase-12 M12.5b (the privilege split) per the owner decision.
The privilege *split* landed (the per-user daemon delegates the elevated HCS
lifecycle to a narrow helper and never runs as SYSTEM); this stub tracks the
**credential half** that completes the "per-user daemon" thesis. There are two
halves and phase-7 splits them across two milestones:

- **Half a — the broker-secret vault (keyring): DONE at byzantion/7.2.** `keyring`'s
  `windows-native` feature is on; the Windows daemon boots doctor-enabled against
  the real Credential Manager; per-user custody is proven (see "What to do" items
  1–3 below, all discharged). Evidence + the DPAPI session-type matrix: the
  byzantion/phase-7 PRD 7.2 close.
- **Half b — the mesh-identity keyfiles (owner-scoped ACLs): OPEN, byzantion/7.3.**
  `crates/proxenos-mesh/src/keyfile.rs`'s `cfg(not(unix))` silent `Ok(())` becomes
  a real owner-scoped-DACL refusal (the unix `0600` twin), with the Win32 ACL
  helper in `proxenos-ipc`. This stub closes in full when half b lands.

## The gap

The argument for keeping the whole broker daemon **per-user** (never SYSTEM) rests
on **user-scoped credential custody**: SYSTEM custody would force machine-scope
secrets or impersonation (the IMDSv1 trap). On Windows that custody is the
**Credential Manager / DPAPI** (user-scoped by default) — but it is **not wired**.
The `keyring` workspace dep enables `apple-native` + `sync-secret-service` only;
the `windows-native` feature (Credential Manager, DPAPI-backed) is **off**, so the
production `KeyringBackend` has no real OS store on Windows. The M12.5b Windows
daemon e2e dodges this with `PROXENOS_SKIP_BACKEND_DOCTOR=1` (it isolates "the
daemon boots + drives the split" from "wincred works").

## What to do

1. ~~Enable `keyring`'s `windows-native` feature on the workspace dep~~ **DONE
   (byzantion/7.2)** — the feature is on; keyring's Credential Manager store gives
   per-user DPAPI custody cleanly, so the `wincred` `StorageBackend` fallback did
   not fire and no `proxenos-credentials` code changed.
2. ~~Verify on Mjolnir that the daemon's `KeyringBackend` is per-user and the doctor
   passes — then drop the e2e's `PROXENOS_SKIP_BACKEND_DOCTOR`~~ **DONE
   (byzantion/7.2)** — the doctor passes against the real vault in a DPAPI-capable
   (interactive/console) session; the `windows_daemon_e2e` spawn dropped the skip
   and runs doctor-enabled (3/3).
3. ~~Confirm a daemon-enrolled credential is **not** readable by another user / by
   SYSTEM~~ **DONE (byzantion/7.2)** — owner reads back (blob-hash match); a second
   local user and SYSTEM both get `ERROR_NOT_FOUND` (1168).
4. **(half b, byzantion/7.3)** Enforce owner-scoped ACLs on the mesh keyfiles
   (`keyfile.rs`'s Windows arm), the unix-`0600` twin. This is the remaining item.

## Trigger / revisit

Before the native-Windows tier is offered as a production posture (the v1.0
public-release Windows story). Until then the privilege split is the structural
least-authority win; this completes it for credentials.

## References

- `docs/prds/v1.0/phase-12-windows-native-sandbox-prd.md` — M12.5b as-built (the
  honest-descope naming this deferral).
- `crates/proxenos-credentials/src/backend/keyring.rs` + the workspace `Cargo.toml`
  `keyring` dep.
- ADR `docs/decisions/0013-windows-native-hcs-uvm-backend.md` (the per-user-daemon
  model); `docs/future/0032-windows-native-phase2-deferrals.md` (the VBS/VSM
  trustlet custody is a *further*, separate deferral above this one).
