<!-- SPDX-License-Identifier: AGPL-3.0-only
     Copyright 2026 Proxenos Systems PBC -->

# v1.0/8.6 close checklist (founder-in-the-loop)

> **Status (2026-06-13): phase-8 CLOSED at `0.8.0`.** Steps 1–3, 5, 6 are
> DONE — real Developer ID signing, a notarized DMG, the updater
> keygen+config (pubkey pinned), the acceptance-#7 update e2e (0.7.0→0.7.1
> on a Tart VM), and the #8 onboarding walk (~40 s). Step 7 (the `0.8.0`
> stamp) landed with this close. **What's left is NOT phase-8** — it's the
> separate soft-public-availability gate: step 4 (CI signing secrets +
> running `release.yml`, once GitHub Actions budget returns) and step 8
> housekeeping (revoke the throwaway Anthropic credential; push + PR +
> merge/delete the branch), plus the ADR-0009 go-public items in
> `docs/release-engineering-followups.md`. The steps below are kept as the
> runbook (now mostly a record of what was done + how to redo it).
>
> **Note (2026-10-30):** the recorded run (0.7.0→0.7.1) used the updater of its day. `tauri-plugin-updater`
> 2.14.1, `tauri-plugin-process` 2.4.0 and `tauri` 2.12 (#791) have not run this; that re-run is
> `owed/release-readiness/t9/26`.
>
> **Note (2026-12-25):** the recorded run shows that the bundled `proxd` file changed, not that the
> running daemon did ([phase-8-control-plane.md](phase-8-control-plane.md), status block). A re-run also
> presses Refresh daemon, as the runbook of step 5 now says.

The distribution **plumbing** landed autonomously (see the 8.6 commits +
[`phase-8-control-plane.md`](phase-8-control-plane.md) as-built). The steps
need the founder's Apple account / keys / a clean-machine run, plus the
`0.8.0` stamp. Order:

## 1. Real Developer ID signing (local) — also ends the keychain dance

```sh
security find-identity -v -p codesigning      # note the "Developer ID Application: …" line
SIGN_IDENTITY="Developer ID Application: NAME (TEAMID)" scripts/build-app-dmg-macos.sh
```

An identity-based signature gives `proxd` a stable designated requirement,
so macOS's keychain "Always Allow" **persists across rebuilds** — the
per-rebuild SecurityAgent prompt that blocks daemon boot in dev goes away.
(The codesign self-probe also then suppresses the startup advisory.)

## 2. Notarized DMG (local, for the acceptance run)

Create an app-specific password (appleid.apple.com) + note the team id, then:

```sh
SIGN_IDENTITY="Developer ID Application: NAME (TEAMID)" \
NOTARIZE=1 APPLE_ID="you@example.com" APPLE_PASSWORD="app-specific-pw" APPLE_TEAM_ID="TEAMID" \
  scripts/build-app-dmg-macos.sh
```

Produces `target/dmg/Proxenos.dmg`, signed + notarized + stapled.

## 3. Updater keygen + config + manifest

Full how-to: [`docs/build/updater.md`](../../build/updater.md). In short:

```sh
cd app && bun tauri signer generate -w "$HOME/.proxenos/updater.key"   # private key OUT of the repo
```

Add the `plugins.updater` block (pinned pubkey + the GitHub Releases
`latest.json` endpoint) to `app/src-tauri/tauri.conf.json`; build the
updater artifact from the notarized `.app` + sign it; write `latest.json`.

## 4. CI secrets (when GitHub Actions minutes are available)

`release.yml` is authored but unrun. Set the secrets from its header:

```sh
gh secret set APPLE_CERTIFICATE_P12_BASE64 < <(base64 -i DeveloperID.p12)
gh secret set APPLE_CERTIFICATE_PASSWORD
gh secret set KEYCHAIN_PASSWORD
gh secret set APPLE_SIGNING_IDENTITY        # "Developer ID Application: NAME (TEAMID)"
gh secret set APPLE_ID
gh secret set APPLE_APP_SPECIFIC_PASSWORD
gh secret set APPLE_TEAM_ID
# + TAURI_SIGNING_PRIVATE_KEY[_PASSWORD] once the updater steps are added to release.yml
```

*(2026-11-06: superseded for the secrets' scope. The nine signing secrets are
`desktop-release` ENVIRONMENT secrets (`gh secret set --env desktop-release <NAME>`),
never repository secrets (rr-w1-2). The procedure is `docs/build/release.md`.)*

## 5. Acceptance #7 — clean-machine update e2e (Tart)

Runbook: [`docs/build/clean-machine-acceptance.md`](../../build/clean-machine-acceptance.md).
Verify against a **locally-served manifest** first, then GitHub Releases:
install vN → enable launch-at-login → publish vN+1 + `latest.json` →
Settings ▸ Software updates ▸ Install → confirm the bundled `proxd`
version changed and the daemon reconnects.

## 6. Acceptance #8 — onboarding under 10 minutes (this Mac)

On this Mac (oMLX present), fresh state dir → launch → onboarding detects
+ registers oMLX → optional hosted → seeded `claude-code` ready → launch +
attach. Time it; goal < 10 min.

## 7. Stamp `0.8.0` + flip status to closed

- `Cargo.toml` `[workspace.package] version = "0.8.0"` (+ extend the
  versioning-progression comment: `0.8.0` = v1.0/phase-8 close).
- `app/package.json` `"version": "0.8.0"`.
- **`CLAUDE.md`: change `workspace version **0.7.0**` → `**0.8.0**`** —
  the `docs_cite_current_workspace_version` test reads `CARGO_PKG_VERSION`
  and requires the doc to match (it'll fail the gate otherwise). Kinds
  stay **43** (no change). Flip the status snapshot's 8.6 line to closed.
- `phase-8-control-plane.md` status header → closed.
- `cargo test -p proxenos-audit --lib docs_cite` to confirm; then the full
  gate; commit as the `0.8.0` close (the version bump + status flip is its
  own commit, like prior phase closes).

> `0.8.0` is **feature-complete**, NOT v1.0 ship — the soft-public-
> availability gate (product-brief metrics, the public-go / ADR-0009
> licensing items) is a separate checklist
> ([`release-engineering-followups.md`](../../release-engineering-followups.md)).

## 8. Housekeeping

- **Revoke the throwaway credential** `anthropic/app-pane-throwaway` from
  the real keychain (used for app-pane demos this phase).
- Merge the branch and delete it (local + remote), e.g.
  `gh pr merge --delete-branch`.
- **DONE (2026-06-14, x86_64 Aurora devbox).** The youki PTY live twin
  (`live_linux_pty_attach_interactive_session`) is live-proven PASS — but
  only after fixing a real **two-layer bug the deferral had masked**
  (acceptance #1's "both platforms" was in fact false on Linux): the youki
  container had no `/dev/pts` devpts mount (so libcontainer's unconditional
  `/dev/ptmx → pts/ptmx` symlink dangled → `open` ENOENT), and even with the
  mount the agent's landlock ruleset denied file-RW + device-ioctl on the PTY
  devices (`open` EACCES, then `ioctl` EPERM — landlock ABI 5 on the 7.0.x
  kernel gates device ioctls). Fix: devpts OCI mount (`oci_spec.rs`, + pinned
  unit test) + landlock file-RW/`IoctlDev` on `/dev/pts`
  (`DEFAULT_WRITABLE_DEVICES`, `linux.rs`). The base-image SHA was recaptured
  to the PTY-attach baseline `a2a26622…` (byte-reproducible; see
  `docs/build/base-image.md`). The AVF (macOS) half was already proven at 8.1,
  so acceptance #1 is now honestly met on both platforms.

## Explicitly out of scope (not part of the 8.6 close)

The soft-public-availability gate itself; the ADR-0009 go-public/licensing
legal items (CLA arming, trademark, entity assignment, SECURITY.md,
commercial license); Linux app packaging (fast-follow); the full audit
browser; Homebrew Cask activation (needs the public download URL).
