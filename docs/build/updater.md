<!-- SPDX-License-Identifier: AGPL-3.0-only
     Copyright 2026 Proxenos Systems PBC -->

# In-app updates (v1.0/8.6)

The control-plane app updates itself with **`tauri-plugin-updater`**: a
zero-infra model — a **static `latest.json` manifest**, itself unsigned, that
names a **signed update file**, on a CDN (GitHub Releases), a **public key
pinned in the app**, and the download +
signature-verification done in the **Rust core** (never the WebView, so
the CSP stays no-remote-content). `tauri-plugin-process` relaunches into
the new version afterward. Because the bundled `proxd` ships inside the
`.app`, **the daemon's file updates with the app** — one bundle, one
version (the phase's piggyback rule). The daemon that runs is still the old
one: the app then offers to refresh it (Settings, with a dot on its nav item).

The **app side is wired** (the plugins, the `updater:default` +
`process:default` permissions, and the Settings ▸ *Software updates*
control). What remains is **keygen-bound and founder-in-the-loop** — the
steps below. Until they're done, *Check for updates* reports the
unconfigured state gracefully.

> The private updater key NEVER lands in the repo. The public key does
> (it's public, and pinning it is the whole trust model).

## 1. Generate the updater keypair (once)

```sh
cd app
# Writes the password-protected PRIVATE key to a path OUTSIDE the repo;
# prints (and writes <path>.pub) the PUBLIC key.
bun tauri signer generate -w "$HOME/.proxenos/updater.key"
```

Keep `~/.proxenos/updater.key` (and its password) safe and out of the
repo. The public key (`~/.proxenos/updater.key.pub`) is what gets pinned.

## 2. Pin the public key + endpoint in `tauri.conf.json`

Add the `plugins.updater` block (this is the one piece intentionally
left out of the committed config — it carries the real pubkey):

```jsonc
"plugins": {
  "updater": {
    "pubkey": "<contents of ~/.proxenos/updater.key.pub>",
    "endpoints": [
      "https://github.com/<org>/<repo>/releases/latest/download/latest.json"
    ]
  }
}
```

The GitHub Releases endpoint is **decided** (zero-infra): it 404s soft
until the repo is public, and the pinned pubkey carries the trust either
way. `{{target}}`/`{{arch}}`/`{{current_version}}` placeholders are
available if a richer endpoint is wanted later.

## 3. Build + sign the updater artifact

The updater downloads a `Proxenos.app.tar.gz` and verifies its `.sig`
against the pinned pubkey. It must be made from the **signed + notarized
+ stapled** `.app` (so the updated app is itself valid), then signed with
the **updater private key** (a separate key from the Developer ID
identity):

```sh
# After scripts/build-app-dmg-macos.sh has produced + notarized the .app, with
# PROXENOS_RELEASE_TIME="$(git log -1 --format=%ct)" set (docs/build/release.md).
# The updater extracts a gzip TAR (not a zip) — use tar, NOT `ditto -c -k`.
APP="target/release/bundle/macos/Proxenos.app"
COPYFILE_DISABLE=1 tar -czf Proxenos.app.tar.gz -C "$(dirname "$APP")" "Proxenos.app"
# Sign it with the updater key (-f = key FILE; -k is for a key STRING).
# Leave TAURI_SIGNING_PRIVATE_KEY unset here: the CLI refuses it beside -f.
# Prompts for the key password (or set TAURI_SIGNING_PRIVATE_KEY_PASSWORD).
# --app-version binds the signature to the version latest.json announces:
# the app sets requireSignedVersion, so a signature without it is refused.
VERSION="$(grep -m1 '^version = ' Cargo.toml | cut -d'"' -f2)"
cd app && bun tauri signer sign \
  -f "$HOME/.proxenos/updater.key" \
  --app-version "$VERSION" \
  "../Proxenos.app.tar.gz"          # writes Proxenos.app.tar.gz.sig
```

> **Local update e2e:** the updater hard-errors on a non-`https` endpoint
> in release builds. To test against a local manifest, build with
> `PROXENOS_RELEASE_TIME="$(git log -1 --format=%ct)" UPDATER_ENDPOINT=http://127.0.0.1:8000/latest.json scripts/build-app-dmg-macos.sh`
> — the script then also sets `dangerousInsecureTransportProtocol` in the
> build-time config override (test-only; the committed config stays
> https-only). Serve the manifest + artifact on the target's own
> `127.0.0.1:8000` (e.g. in a Tart VM). Proven at v1.0/8.6 (0.7.0 → 0.7.1).

## 4. The `latest.json` manifest

```json
{
  "version": "0.8.1",
  "notes": "What changed in this release.",
  "pub_date": "2026-06-20T00:00:00Z",
  "platforms": {
    "darwin-aarch64": {
      "signature": "<the entire contents of Proxenos.app.tar.gz.sig>",
      "url": "https://github.com/<org>/<repo>/releases/download/v0.8.1/Proxenos.app.tar.gz"
    }
  }
}
```

Upload `Proxenos.app.tar.gz`, `Proxenos.app.tar.gz.sig` (for the record),
and `latest.json` to the GitHub Release for the tag. (Apple Silicon only
in v1.0 → just `darwin-aarch64`.)

## 5. How `release.yml` does it (as built)

`release.yml` runs on a `v*` tag only. `build-app-macos` and `appimage-linux` build and
hold no secret. The two jobs that sign the app's files, `release` (the macOS DMG and `Proxenos.app.tar.gz`)
and `sign-appimage` (the `.AppImage.tar.gz` that `appimage-linux` packed), run in the
`desktop-release` environment, build nothing, sign with `--app-version`, and upload
their outputs as workflow ARTIFACTS only: neither can write the Release
(`contents: read`). The secret-less `updater-manifest` job builds `latest.json` and
makes the workflow's one Release write, a draft, with every asset. The operator checks the draft and publishes it
(`docs/build/release.md`). A new release asset is added to `updater-manifest`'s
`files:` list, never as an upload step in a signing job;
`scripts/ci-gate-table.py`'s release rows refuse the latter.

## 6. Acceptance #7 — the end-to-end (founder + Tart)

This is acceptance, not aspiration:

1. Install **vN** on a clean machine (the Tart VM — see
   `scripts/acceptance/`), enable launch-at-login, confirm the daemon is
   up.
2. Publish **vN+1** (a real or test build) + its `latest.json`.
3. In the app: *Settings ▸ Software updates ▸ Check for updates ▸
   Install*. The app downloads, verifies, installs, and relaunches.
4. Verify the **bundled `proxd` version changed**. The running daemon is
   still vN: connect to it, since the app starts unconnected and offers the
   refresh only once connected. Press **Refresh daemon** in Settings, and
   verify that the app **reconnects** to vN+1 (the version-skew callout clears).

Verify first against a **locally-served manifest** — the plugin accepts
any `endpoints` URL, so point it at `http://localhost:8000/latest.json`
(a `python3 -m http.server` over a dir holding the manifest + artifact)
to exercise the whole path without publishing. Then repeat against the
real GitHub Releases endpoint.
