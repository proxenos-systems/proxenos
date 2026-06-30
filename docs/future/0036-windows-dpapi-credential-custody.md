# 0036 — Windows DPAPI / Credential-Manager custody (the per-user thesis's credential half)

**Severity:** Deferred feature — a hard gate for the production Windows posture.

**Status:** **Deferred** out of v1.0/phase-12 M12.5b (the privilege split) per the
owner decision. The privilege *split* landed (the per-user daemon delegates the
elevated HCS lifecycle to a narrow helper and never runs as SYSTEM); this stub
tracks the **credential half** that completes the "per-user daemon" thesis.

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

1. Enable `keyring`'s `windows-native` feature on the workspace dep (a NEW feature
   on the existing crate, not a new crate) — or add a small `wincred` `StorageBackend`
   if the `keyring` surface doesn't give per-user DPAPI custody cleanly.
2. Verify on Mjolnir that the Windows daemon's `KeyringBackend` reads/writes
   per-user (not machine-scope) and that the backend doctor passes — then drop the
   e2e's `PROXENOS_SKIP_BACKEND_DOCTOR`.
3. Confirm a credential enrolled by the per-user daemon is **not** readable by
   another user / by SYSTEM (the user-scoping the thesis depends on).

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
