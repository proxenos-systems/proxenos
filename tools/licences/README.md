<!-- SPDX-License-Identifier: AGPL-3.0-only
     Copyright 2026 Proxenos Systems PBC -->

# tools/licences: third-party licence texts

Every artifact that may go outside the PBC (the proxd bundles, the AppImage, the DMG and LLM
Root) carries the licence texts of the Rust crates and npm packages it ships, beside `NOTICE`
(owed release-readiness t13/59). `licences.mjs` generates them (rr-licence-texts-34).

    cargo install --locked cargo-about --version 0.9.3 --features cli
    node tools/licences/licences.mjs generate --artifact <name> --out <file> [--js-packages <file>]
    node tools/licences/licences.mjs check [--js-packages target/licences/app-js-packages.json]

The app's Vite build writes `target/licences/app-js-packages.json`, the npm packages it bundles.
CI's `licence-texts` job runs `check`, which generates every artifact and writes nothing.

**What ships.** For Rust crates, what cargo-about 0.9.3 finds, run with `--fail` over each
artifact's manifests and configured by `about.toml`: each crate's licence files, the licence
notices it extracts from source-file headers (ring's), and SPDX's generic text where a crate
carries no file it recognises. For npm packages, each bundled package's root licence files. The
three Tauri plugins carry only `LICENSE.spdx`, so they ship the generic Apache-2.0 text. MPL-2.0
crates get a line naming their source on crates.io.

**What does not ship.** COPYRIGHT and NOTICE-style files beside the licence. Eleven crates that
publish no licence file of their own ship SPDX's generic text, with its copyright line unfilled:
alloc-stdlib, block2, dlopen2, dlopen2_derive, objc2, objc2-encode, objc2-foundation, pcsc,
pcsc-sys, ts-rs and ts-rs-macros. ring 0.17.14's `third_party/fiat/LICENSE`
and `src/polyfill/once_cell/LICENSE-MIT` do not ship: a clarification would drop the notices
cargo-about extracts from ring's source headers, so ring has none (its own `LICENSE-BoringSSL`
ships). curve25519-dalek 4.1.4 ships its LICENSE without the Go Authors section at its end: its
clarification pins the part before it. 5.1.0, which also ships, does not match that pin and ships
its whole LICENSE unaided, so its lapse is expected (`about.toml`). A gap someone reports is fixed
when reported.

**What fails the build.** A crate whose licence cargo-about cannot determine, or that has none on
`about.toml`'s accepted list, and a bundled npm package whose `license` string names a licence
that is not on that list (however the string joins or brackets them). `check` also fails when a
runtime dependency in `app/package.json` is missing from the full build's bundled list, as a font-
or CSS-only package the Vite hook misses would be (CI checks the `VITE_PROXENOS_CRITIC=1` build,
which bundles them all). cargo-deny (`deny.toml`) separately gates every PR's Rust licences.

**Clarifications.** Where cargo-about would ship a generic text but the crate carries its own
licence file, `about.toml` names the file, pinned by sha256 (`shasum -a 256` it in
`~/.cargo/registry/src/*/<crate>-<version>/`). A clarification applies to every version of the
crate. When an update changes the file, cargo-about skips the clarification and ships what it
finds unaided. The build does not fail: CI annotates a warning and lists the crate under "Lapsed
licence clarifications" in the job summary, which the release procedure reads at every tag
(`docs/build/release.md`). Re-pin the file or drop the entry.

**The guest images.** `guest-licences.sh` records what a sandbox guest image carries: its Debian
packages, and the licence texts of its Debian packages and of the parts in `components.json` (owed
release-readiness t13/72). The npm packages that come with Node.js keep their own files inside the
image. The guests' `build.sh` scripts call it (`docs/build/base-image.md`, "Packages and licence
texts").
`components.json` lists what no Debian package carries, with its version. The files in `texts/` are
upstream's, unchanged: Bun's `LICENSE.md` at `bun-v1.4.4`; `COPYING`, `LICENSES/preferred/GPL-2.0`
and `LICENSES/exceptions/Linux-syscall-note` of Linux 6.18.70; musl 1.2.5's `COPYRIGHT`, the version
Rust 1.98.0 builds its musl targets with (`src/ci/docker/scripts/musl.sh` in rust-lang/rust). Node.js's
`LICENSE` is read from the pinned donor image.

**The AppImage's libraries.** `appimage-licences.py` records what tauri and linuxdeploy bundle from the
Ubuntu build host: `appimage-packages.jsonl` names each package with its files, and every package's
copyright file is under `usr/share/doc/` in the AppImage. `APPIMAGE-LICENSES.txt` holds the texts of the
parts no package carries, and the common licences that Ubuntu's copyright files point to. The parts are
the entries of `components.json` with an `appimage` list, the files each one accounts for; the AppImage
runtime and what is linked into it have none. A file that nothing accounts for fails the build. So does
a `sha256` that `scripts/appimage-tooling.sha256` does not name: when that tooling is bumped, read the
new file's licences and update its entry.
Upstream's texts, unchanged: type2-runtime's `LICENSE` at `20251108`; libfuse's `LICENSE` and
`LGPL2.txt` at `fuse-3.15.0` and squashfuse's `LICENSE` at `0.5.2`, the versions that release builds
with (`scripts/common/install-dependencies.sh`); zstd 1.5.6's, zlib 1.3.1's and mimalloc 2.1.7's
`LICENSE` ("The sources", below, says how we know these versions; musl's entry is the guests').
AppImageKit's `LICENSE` at `5735cc5b`; linuxdeploy's `LICENSE.txt` at `07333c6`; linuxdeploy-plugin-gtk's
`LICENSE.txt` at `87d45fbe`, and tauri's `LICENSE-MIT` at `tauri-cli-v2.12.3`, which changed that script
(2.13.1 has the same one).

**The sources.** `source-archive.sh` makes one archive of the third-party sources behind what we build,
and checks it. A release has four: `source-linux-guests`, `source-macos-guest`, `source-runtimes` and
`source-appimage`; one with Windows files has `source-windows-guest` too. A build made on demand has `source-windows-guest` for its Windows bundle, and no
`source-appimage`. From a build's package lists it fetches every source package at the version used, and
those that Debian's two Built-Using fields name, with `debsnap` from snapshot.debian.org or
`pull-lp-source` from Launchpad. Either the uploader's signature or Debian's signed source index proves
each Debian `.dsc`, which holds the sums of its files: the first says who sent it in, the second that
Debian published it. A source with neither stops the fetch, and at a release tag the release, until a
person decides. For Ubuntu each file is compared with the sum Launchpad gives, which shows that it is
Launchpad's file, not who signed it. The
`archive` and `sources` of an entry in `components.json` say where a part's source is, by sha256 or
commit, and which archive it goes into, or which ones (the kernel's); a new version there needs new ones. The
script stops when a `version` that is a number is missing from the first source's file name or address; it
does not see a git commit left behind. A commit's git submodules are not fetched.
linuxdeploy and AppImageKit have some, and none is part of what we ship from them: `AppRun`
is a script that linuxdeploy's own code writes, and `AppRun.wrapped` is AppImageKit's `src/AppRun.c`.
`licences.mjs generate --crates` lists the crates whose source goes along. That list may be empty, when a
build links no crate under the MPL-2.0; a package list may not.
The runtime's build used Alpine 3.21's packages, so its zstd, zlib, musl and mimalloc come with Alpine's
recipe and patches. Each entry holds the newest recipe on Alpine's `3.21-stable` branch on the day the
runtime was built; the runtime itself names zstd 1.5.6 and zlib 1.3.1, and its debug file musl 1.2.5.

`stage-guest-licences.sh` puts the guests' texts and package lists into what we ship: `GUEST-LICENSES.txt`
and `guest-packages/`, beside `THIRD-PARTY-LICENSES.txt`. `package-proxd-bundle.sh` and the DMG and
AppImage scripts call it, and refuse without them under the same rules as for the crates' texts.
