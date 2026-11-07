<!-- SPDX-License-Identifier: AGPL-3.0-only
     Copyright 2026 Proxenos Systems PBC -->

# Publishing a desktop release

A `v*` tag starts `.github/workflows/release.yml`. Its two signing jobs (`release`, the macOS
DMG, and `appimage-linux`) run in the `desktop-release` environment. They wait for your
approval, and only they can read the nine signing secrets. The run ends with a **draft**
Release. No client sees anything until you publish it, because the updater endpoint
(`releases/latest/download/latest.json`) resolves only a published release.

Only you tag, approve the deployment and publish the draft. Agent sessions run as your GitHub
login, so `.claude/hooks/git-destructive-guard.py` refuses these steps from them: `v*` tags,
`gh release` writes, the deployment-approval API, and changes to the release's own settings (the
tag ruleset, the `desktop-release` environment, and Actions secrets and variables). It stops
mistakes, not attacks. A
separate agent identity is the real fix (`docs/release-engineering-followups.md`).

## Tags

- **Production, `vX.Y.Z`:** its commit must be on `main`. CI enforces this: the `tag-policy`
  job fails the run, before the review is requested and before any secret is read. Only a
  production tag is ever published.
- **Pre-release, `vX.Y.Z-rc.N`:** a rehearsal from a release branch (today
  `release-readiness/beta-2`). CI checks only the shape; its branch is your check in §1. Its
  draft is checked like any other (§2), then left unpublished.
- Any other shape (build metadata, a two-part version) fails `tag-policy`.
- Either kind must be exactly `v<the tagged tree's Cargo.toml version>`, or `tag-policy` fails
  it. So a pre-release tag needs that pre-release version (for example `0.32.0-rc.1`) committed
  on the tree first.

A later testing/production split adds a second environment and its own update feed (for example
`desktop-beta`, admitting pre-release tags, with its own `latest.json` endpoint); neither check
below changes.

## 0. Before the first tag: the hook in every checkout

Each agent session runs the hook from its own checkout (`$CLAUDE_PROJECT_DIR/.claude/hooks/`);
the user-scope `--global` copy runs from the checkout its settings line names. A checkout behind
the merge that added the release rules has none of them.
- Update every checkout agent sessions start from, the primary one and the `--global` copy's
  included.
- Then confirm a refusal in a fresh agent session: ask it to run
  `gh release delete v0.0.0-no-such-release --yes`. It must be refused with
  `RELEASE-PATH COMMAND REFUSED`. The probe is harmless if the hook is missing: there is no such
  release, so `gh` only reports that it wasn't found.

Also before the first tag, the secrets: none of the nine signing secrets may be a repository
secret or an organization secret shared with this repository.
- `gh secret list` (no `--env`) must name none of them. Delete any it does name with
  `gh secret delete <NAME>`.
- `gh api repos/proxenos-systems/proxenos/actions/organization-secrets --jq '.secrets[].name'`
  must name none of them either. Remove any it names from the organization, or stop sharing it
  with this repository.
- Why: every workflow on any pushed ref can read a repository or shared organization secret. A
  leftover one would let a tag on a commit older than the release-env merge (whose
  `release.yml` has no `tag-policy` and no environment) sign, and publish a non-draft Release.

## 1. Before approving the `desktop-release` deployment

`<sha>` is the run's commit: `gh run view <run-id> --json headSha --jq .headSha`.

    git fetch -q --force --tags origin
    git merge-base --is-ancestor <sha> origin/main && echo "on main"
    git merge-base --is-ancestor <sha> origin/release-readiness/beta-2 && echo "on beta-2"
    git merge-base --is-ancestor <release-env merge sha> <sha> && echo "has the release-env merge"
    [ "$(git rev-parse 'v<X.Y.Z>^{commit}')" = <sha> ] && echo "the tag points at it"

`<release-env merge sha>` is the merge of the PR that made releases drafts and bound the updater
signature to its version. A tag without it fails: its jobs name no environment, so they get no
signing secrets and stop before any upload.

Approve only if the last two lines print, and:
- for a production tag, `on main` prints (CI has already checked this; it's re-checked here);
- for a pre-release tag, `on main` or `on beta-2` prints.

Otherwise reject the deployment in the run's "Review deployments" panel.

## 2. Before publishing the draft

In a new, empty directory:

    gh release list --limit 1000 --json tagName,isDraft --jq '.[] | select(.tagName=="v<X.Y.Z>")'
    gh release download v<X.Y.Z> --dir .

The first line must print exactly one release, with `isDraft` true.

1. **The assets.** There are exactly these nine: `Proxenos.dmg`, `Proxenos.app.tar.gz`,
   `Proxenos.app.tar.gz.sig`, `Proxenos_<X.Y.Z>_amd64.AppImage`,
   `Proxenos_<X.Y.Z>_amd64.AppImage.tar.gz` and its `.sig`, the proxd bundle `.tar.zst` and its
   `.sha256`, and `latest.json`.
2. **`latest.json`.** Check three things:
   - its `version` is `<X.Y.Z>`;
   - each platform's `signature` equals the matching `.sig` file, byte for byte;
   - each `url` is this release's download URL for the matching tarball.
3. **The signatures.** Build verifier B once, from a checkout whose root is `$CHECKOUT` (the
   download directory above stays the working directory):

       updater-verify() { cargo run -q --release --offline --manifest-path "$CHECKOUT/tools/release/updater-verify/Cargo.toml" -- "$@"; }
       PUBKEY="$(jq -r .plugins.updater.pubkey "$CHECKOUT/app/src-tauri/tauri.conf.json")"

   Then, for each tarball `T` (`Proxenos.app.tar.gz` and the `.AppImage.tar.gz`):

       updater-verify --require-signed-version "$PUBKEY" T T.sig <X.Y.Z>   # must print OK
       updater-verify --require-signed-version "$PUBKEY" T T.sig 0.0.1     # must FAIL: SignedVersionMismatch

   The second line is the negative: it proves the signature carries the version, which the
   app requires (`requireSignedVersion`). Verifier B mirrors the `tauri-plugin-updater`
   version that `Cargo.lock` pins, named in its header. A bump of that plugin re-checks it
   against the plugin's verify code before the next publish.
4. **Step 1 again.** Re-run its checks: the tag must still point at `<sha>`.
5. **Production only.** Publish only a `vX.Y.Z` tag whose `<sha>` is on `main`. A pre-release
   draft stops here: it was the rehearsal.

Publish only if every check passes:

    gh release edit v<X.Y.Z> --draft=false --latest

If a check fails, leave the draft unpublished, find out why, and follow §3.

## 3. If the tag's run failed partway, or a check fails

Nobody has seen a draft, so it can be deleted and the tag's run re-run. Delete every draft for
the tag: repeat `! gh release delete v<X.Y.Z> --yes` until `gh release list --limit 1000 --json tagName,isDraft --jq '.[]|select(.tagName=="v<X.Y.Z>")'`
prints nothing, then Re-run jobs. The re-run waits for the `desktop-release` approval again:
repeat §1's checks before approving it. `release.yml` has no manual dispatch.
