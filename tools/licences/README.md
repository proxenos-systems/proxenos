<!-- SPDX-License-Identifier: AGPL-3.0-only
     Copyright 2026 Proxenos Systems PBC -->

# tools/licences: third-party licence texts

Every artifact that may go outside the PBC (the proxd bundles, the AppImage, the DMG and LLM
Root) carries the licence texts of the Rust crates and npm packages it ships, beside `NOTICE`
(owed release-readiness t13/59). `licences.mjs` generates them. It runs a pinned cargo-about
(0.9.3, configured by the repository's `about.toml`) and fails the build on the cases cargo-about
passes silently. Its header lists the findings.

    cargo install --locked cargo-about --version 0.9.3 --features cli
    node tools/licences/licences.mjs check [--js-packages target/licences/app-js-packages.json]
    node tools/licences/licences.mjs generate --artifact <name> --out <file> [--js-packages <file>]

The app's Vite build writes `target/licences/app-js-packages.json`, the npm packages it bundles.
CI's `licence-texts` job runs `check` on every pull request. `node --test
tools/licences/*.test.mjs` runs the rules' table tests.

## When `cargo update` moves a crate

- **Its licence files are byte-identical:** nothing to do. An entry is keyed by the package's
  name, so it carries over to the new version.
- **A pinned file changed, or a new crate has a finding:** `check` fails, names the finding, and
  prints the entry to review and paste into `exceptions.json`, with every licence file's current
  sha256. Read the files, decide, then drop the `files_now` and `todo` fields before pasting.
- **The crate has a checked-in upstream text (`texts`):** the entry is tied to its exact
  `version`. A bump fails until someone reads the new release's files: the release may now ship
  its own licence file, or the checked-in text may need a newer source.

## Who may add an entry

The maintainers' rule (rulings rr-licence-texts-8, -6). A maintainer adds or updates an entry
without a ruling when it:

- ships a licence file the package itself carries;
- waives a file that holds no licence text (a pointer to other files), or an alternative of an
  OR that the package's own files offer and whose other branch ships;
- checks in the upstream licence file for the exact version, with its URL;
- adds a COPYRIGHT file's sha256 to `copyright_reviewed` after reading the file
  (rr-licence-texts-26).

These go to the operator first:

- accepting a licence that is not on `about.toml`'s accepted list (as for the netlink crates'
  MITNFA);
- shipping text from another version or another source (as for prctl and the objc2 crates);
- waiving licence text because the code it covers is not compiled (a `features_off` guard, or a
  file-scope fact like crossbeam-channel's).
- waiving a `foreign-terms` finding: a COPYRIGHT file naming terms outside the package's
  expression (rr-licence-texts-19, an interim rule).

## `exceptions.json`

    "<name>" | "<name>@<version>" | "npm:<name>": {
      "licence": "<what the package's files actually show, in words>",
      "version": "<exact version; required with texts>",
      "ship":  [{ "id": "<SPDX id>", "path": "<file in the package>", "sha256": "<hex>", "replaces": "<id>"? }],
      "texts": [{ "id": "<SPDX id>", "path": "tools/licences/texts/...", "sha256": "<hex>", "source": "<URL or how it was made>" }],
      "waive": { "<rule>": { "<file>": { "why": "<fact>", "sha256": "<hex>" }, "<licence id or *>": "<fact>" } },
      "features_off": ["<cargo feature that must stay off>"]
    }
    "npm_not_bundled": { "<npm name>": "<why app/package.json lists it but the build bundles none of it>" }
    "copyright_reviewed": { "<sha256>": "<the packages and paths whose COPYRIGHT file has these bytes>" }

- An exact `name@version` key overrides the name key. Use it only when two versions of one crate
  ship together and differ.
- `ship` and `texts` replace the text cargo-about chose for the same id. `replaces` names another
  id that the reviewed file stands in for.
- A waiver clears one finding for one subject, never a whole rule.
- A reason states a fact about the files, never a licence argument.
- A package's COPYRIGHT files always ship (rulings rr-licence-texts-17), and each one has been
  read: its sha256 is listed under `copyright_reviewed` (rr-licence-texts-26). A new or changed
  file fails as `copyright-unread`, printing the line to add once someone has read it; a listed
  hash no shipped file has fails as stale. Keyed by hash, an unchanged file survives a version
  bump. A file that also names a licence outside the package's expression, or grants terms the
  tool cannot classify, is a `foreign-terms` finding; its waiver is a file waiver, pinned by
  sha256.
- A file at any depth whose name contains "copyright" but which the tool does not read as a
  notice (only COPYRIGHT or COPYRIGHTS, with no extension or a text one) is a
  `copyright-unclassified` finding: read it, then ship it through a `ship` entry, which clears
  the finding, or waive it (rr-licence-texts-29, -31).
- An AND conjunct "X WITH Y" needs the exception's text too. cargo-about emits only X's text,
  so such a crate fails `no-text` until an entry checks in the full text under the id
  "X WITH Y" (`texts`), or ships a file of the package whose `replaces` names it. Either way
  the text must carry the exception, read by its name ("LLVM exception"); a plain X text
  under the WITH id covers nothing.
- What ships for each package: its own licence and notice files, as it carries them, and the
  notices the generator extracts from its sources (cargo-about reads some source-file headers,
  ring's ISC notices among them). A text the generator emits counts as the package's own when it
  occurs verbatim in one of the package's files. A notice in a source file the generator does
  not extract does not ship (rr-licence-texts-34).
- What the check judges is our own handling, not the content of a package's own licence
  files: those ship as the package carries them (rr-licence-texts-31). So getset 0.1.7's own
  LICENSE, GitHub's MIT template with its copyright line unfilled, ships as carried (and is
  on owed t13/75's upstream asks). The tool supplies a generic text only for Apache-2.0 and
  MPL-2.0, whose texts name no copyright holder. For any other licence, a text that is none
  of the package's own files is a `canonical-text` finding no waiver can clear: ship the
  package's own file, or check in its upstream text (`texts`).
- Every runtime dependency in `app/package.json` is either in the build's bundled list or named
  under `npm_not_bundled` (rr-licence-texts-18). A CSS- or font-only package the build hook
  misses fails the check, as `unbundled-dependency`; a name the app no longer depends on fails
  as stale.
