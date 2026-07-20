# future/0036 — Windows DPAPI / Credential-Manager custody (the per-user thesis's credential half)

> **Status:** Resolved
> **Kind:** deferred-feature
> **Resolved:** byzantion/7.3 (2026-07-15) — CLOSED IN FULL, both halves
> (keyring `windows-native` custody + the owner-only-DACL keyfile arm).
> **Blocking:** A hard gate for the production Windows posture, deferred out of
> v1.0/phase-12 M12.5b (the privilege split landed; this is its credential
> half). The per-user-daemon thesis rests on user-scoped DPAPI /
> Credential-Manager custody, which is unwired (`keyring` has no
> `windows-native` feature; the Windows daemon runs with
> `PROXENOS_SKIP_BACKEND_DOCTOR`). Enable + verify per-user custody before
> offering the native-Windows tier as production.
> **Note:** Deferred feature — a hard gate for the production Windows posture.
> **CLOSED IN FULL (byzantion/7.3, 2026-07-15 — both halves).** Deferred out of
> v1.0/phase-12 M12.5b (the privilege split) per the owner decision. The
> privilege *split* landed (the per-user daemon delegates the elevated HCS
> lifecycle to a narrow helper and never runs as SYSTEM); this stub tracked the
> **credential half** that completes the "per-user daemon" thesis. Two halves,
> split across two phase-7 milestones, both discharged:

- **Half a — the broker-secret vault (keyring): DONE at byzantion/7.2.** `keyring`'s
  `windows-native` feature is on; the Windows daemon boots doctor-enabled against
  the real Credential Manager; per-user custody is proven (see "What to do" items
  1–3 below, all discharged). Evidence + the DPAPI session-type matrix: the
  byzantion/phase-7 PRD 7.2 close.
- **Half b — the mesh-identity keyfiles (owner-scoped ACLs): DONE at byzantion/7.3.**
  `keyfile.rs`'s `cfg(not(unix))` silent `Ok(())` is GONE: `check_permissions`
  refuses any DACL grant beyond owner/SYSTEM/Administrators (the unix `0600`
  twin, the error naming the offending principal) and `create` writes through
  `proxenos_ipc::create_owner_only_file` — a share-nothing handle whose
  protected owner-only DACL is set before anyone else can open the file (the
  mode-at-`open(2)` twin). The Win32 ACL helper lives in `proxenos-ipc`
  (`file_acl.rs`); proxenos-mesh stays `unsafe`-free. Both `transport.key` and
  `capability.key` ride the same functions. Evidence: the byzantion/phase-7
  PRD 7.3 close (the live loose-ACL refusal recorded on Mjolnir).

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
4. ~~**(half b, byzantion/7.3)** Enforce owner-scoped ACLs on the mesh keyfiles
   (`keyfile.rs`'s Windows arm), the unix-`0600` twin~~ **DONE
   (byzantion/7.3)** — see the half-b status entry above. Nothing remains.

## Trigger / revisit

Discharged — the per-user thesis is complete for credentials (privilege split
at M12.5b, vault custody at 7.2, keyfile custody at 7.3). The recorded tier
ABOVE this posture (VBS/VSM trustlet custody) remains `future/0032`, on its
own demand-driven trigger; DPAPI-wrapping the keyfile contents was DECLINED
(phase-7 ledger entry 2 — parity beats asymmetric strength), revisited only on
a cross-platform at-rest-wrap decision or 0032 going live.

## References

- `docs/prds/v1.0/phase-12-windows-native-sandbox-prd.md` — M12.5b as-built (the
  honest-descope naming this deferral).
- `crates/proxenos-credentials/src/backend/keyring.rs` + the workspace `Cargo.toml`
  `keyring` dep.
- ADR `docs/decisions/0013-windows-native-hcs-uvm-backend.md` (the per-user-daemon
  model); `docs/future/0032-windows-native-phase2-deferrals.md` (the VBS/VSM
  trustlet custody is a *further*, separate deferral above this one).
