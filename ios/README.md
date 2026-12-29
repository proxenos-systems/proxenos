<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<!-- Copyright 2026 Proxenos Systems PBC -->

# `ios/` — LLM Root (the phone-held root of trust) and its Rust FFI

Three pieces, one build order:

- `mesh-cert-ffi/` — the Rust crate the app links: mesh-cert marshaling and
  the grant-record FFI (`pxm_*`), its OWN cargo workspace (the spike-quarantine
  pattern — never a member of the root workspace, so `scripts/gate.sh` never
  builds it; CI's `ios` lane does). Its README covers the crate.
- `ProxenosRoot/` — the Xcode project (app, tests, UI tests). It holds the
  Secure Enclave root key and signs ceremonies; it makes one bounded network
  call (the entitlement client), only in a build that offers the subscription,
  and its only system URL hand-offs are the relay page's two pinned policy
  links (Terms of Service, Privacy Policy), which open in Safari. Until the
  phone holds a root, it also asks Apple whether the law requires an age check,
  and if it does, for the person's age range (`AgeCheck.swift`).
- `tools/assert-bounded-egress.sh` — the tripwire for that bound, runbook-
  invoked before any change under `ios/`; CI's `agent-hooks` job also runs
  it on the real tree against the change's base. Its output belongs in the
  commit body.
- `tools/test-assert-bounded-egress.sh` — the mutation harness proving that
  tripwire's checks 3 to 7 still fire; CI's `agent-hooks` job runs it.
- `tools/test-archive-licences.sh` — the table over the licence page and the
  archive check (licence texts, age capability, SDK), against fakes; macOS
  only, not in CI.
- `tools/simulator-tests.sh` — the app's unit tests on an iOS simulator with
  every environment-gated test armed. CI's `ios` lane runs it; so can you.

## Builds and rings

The app ships as two separate builds, never one build with a switch: a
runtime-settable entitlement origin is a phishing primitive
(`docs/future/0057`), so the ring is chosen at compile time.

| Configuration | Bundle id | Ring | Shared scheme |
|---|---|---|---|
| Debug, Release | `systems.proxenos.Root` | production | `ProxenosRoot` (tests and run: Debug; archive: Release) |
| Beta (a copy of Release) | `systems.proxenos.Root.beta` | beta | `ProxenosRoot Beta` (run, profile, archive: Beta) |

Beta alone sets `PROXENOS_RING_BETA`. That flag selects the beta arm of the
one `#if` block in `EntitlementClient.swift` (the origin) and the one in
`Subscription.swift` (the product id), turns the relay subscription's offer on
(`RelaySales.swift`; off in Debug and Release), selects the `AppIconBeta` set, and
shows the beta ring banner on every screen and sheet, the system file picker
excepted (`RingBanner.swift`). The Beta configuration names the app "LLM
Root Beta" on the home screen (Debug and Release: "LLM Root"); its icon and
the banner tell it apart as well. The icon is the symbolon mark in the
ring's colour: production blue `#007BA7` (`AppIcon`),
beta purple `#8A5BC7` (`AppIconBeta`), each with the asset catalog's three
iOS appearances (light on white with no alpha, dark and tinted on a
transparent background). `ios/tools/make-app-icons.py` writes all six PNGs;
never edit them by hand. Run `ios/tools/make-app-icons.py --check` before
committing an icon change (it compares decoded pixels); CI does not run it. The test
targets have Beta configurations too, with their usual bundle ids and no
flag; the Beta
scheme runs no tests (a Release-derived configuration cannot build
`@testable` imports), so the suite runs through `ProxenosRoot`.

Product ids are yearly only: `systems.proxenos.relay.yearly` (production)
and `systems.proxenos.beta.relay.yearly` (beta). The monthly plan is retired
and its id is never registered. `Proxenos.storekit` is the production
product for Xcode's local StoreKit testing; Beta runs against the App Store
Connect sandbox. The shared schemes carry no StoreKit configuration, by design:
for a local run set the production arm of `RelaySales.offered` to `true` and pick
`Proxenos.storekit` in Edit Scheme ▸ Run ▸ Options, and keep both edits out of
your commits. To switch rings, build the other scheme;
never hand-edit the origin or the product ids in the `#if` arms (checks 4 and 5 fail). The ids must also match each ring's entitlementd
(`ee/crates/proxenos-entitlementd/compose.yaml`, `compose.beta.yaml`); check
5 of the egress script asserts that.

**Entitlement hosts are permanent.** Never move or rename an entitlement
host (production `entitlement.proxenos.systems` or beta
`entitlement.beta.proxenos.systems`) without keeping the old address serving
real responses for as long as builds that call it are installed. The app
refuses redirects by design (`RefuseRedirects` in `EntitlementClient.swift`),
so a redirect cannot move an installed build: the call fails with
`Failure.redirectRefused`. Moving the server behind a name through DNS is
fine; changing the name is not.

**Signing team.** App IDs never move between Apple teams, and automatic
signing registers one on whatever team a device build uses. So every
configuration names the Proxenos Systems PBC team, never the personal one.
The project records that team's id, `UFJ6SAQ6QR`, on every configuration,
so a device build signs on the PBC team; W1
(`docs/prds/release-readiness/README.md`, Appendix A) registered both App IDs
on it. The id is not a secret: it ships in every signed build. A simulator
build still needs `CODE_SIGNING_ALLOWED=NO` and `ARCHS=arm64` (the
xcframework has no x86_64 simulator slice).

**The age capability.** `ProxenosRoot.entitlements` gives every configuration of
the app Apple's Declared Age Range capability, which the age check needs. Both
App IDs must have it in Apple's developer portal. A signed build with automatic
signing may switch it on there by itself, `ios/tools/archive.sh` included, so the
first one is a step in the portal too. In the iOS 26.5 simulator Apple gave a
build without it no answer, and the app then opens for everybody.

Never install a build from this layout on a device that holds the old
personal-team app outside the cutover windows (W2/W3): iOS refuses a
same-id upgrade across teams, and the fix it invites (deleting the old app)
is a one-way step.

## Archive and export

```
ios/tools/archive.sh <production|beta> [--build-number N] [--out DIR] [--print]
```

One ring per run: `production` archives the `ProxenosRoot` scheme's Release
configuration, `beta` the `ProxenosRoot Beta` scheme's Beta configuration.
The script reads the resolved bundle id and compilation conditions back from
`xcodebuild` and refuses a mismatch with the ring, a dirty tree, and any team
other than the PBC team's id, `UFJ6SAQ6QR`, on every configuration (so it
refuses a placeholder, any value that is not a team id, and the personal team
or any other team). It builds the xcframework, archives, and exports an
`.ipa` for App Store Connect (`destination export`: it never uploads),
then writes `archive-record.txt` beside it (ring, scheme, configuration,
commit, version and build number, bundle id, Xcode, the `.ipa`'s SHA-256; no
signing material). Before the export it refuses an archive whose app is not
signed with the Declared Age Range capability, is not built with the SDK of
iOS 27 or newer (an older one does not know two of Apple's errors), or does not
carry `NOTICE` and the licence texts this build generated, as files and in its
Settings page, and it refuses the exported `.ipa` the same way, before the
record. `ios/tools/archive.sh --check-archive PATH` makes only that check, on an
`.xcarchive` or an `.ipa`, against what `ios/mesh-cert-ffi/target/` holds now.
An archive made in Xcode itself is not checked: run that on it. (The code itself
refuses a Beta or Release build by an Xcode older than 27.) `--print`
resolves and checks everything and prints the commands without building; it
reports a team that is not the PBC team's id instead of refusing, so it still
runs on such a project.

The build number defaults to `git rev-list --count HEAD`, passed on the
command line as `CURRENT_PROJECT_VERSION` (no file is rewritten). It only
grows along descendants of a commit: archive one line of history in order,
and pass `--build-number` for anything else (a commit off that line, or a
rebuild App Store Connect already holds a number for). A shallow clone
refuses, because its count is not the commit's.

Uploading waits for H6: `ITSAppUsesNonExemptEncryption` stays out of the
project until counsel confirms it (release-readiness PRD, RR-Q02), and the
upload is W2's.

## Build the xcframework BEFORE opening the Xcode project

```
ios/mesh-cert-ffi/build-ios.sh    # → ios/mesh-cert-ffi/target/ProxenosMeshCertFFI.xcframework
```

It also writes `target/THIRD-PARTY-LICENSES.txt`, the licence texts Root ships, and the page
that shows them after `NOTICE` in the phone's Settings (three files in the app's
`Settings.bundle`, which git ignores). It refuses before building without cargo-about and node
to generate them (`cargo install --locked cargo-about --version 0.9.3 --features cli`).
`PROXENOS_ALLOW_NO_LICENCES=1` lets a build that stays inside the PBC skip them
(rr-licence-texts-36). A build made that way may have no texts and an empty page (it still
generates them when cargo-about and node are present); `ios/tools/archive.sh` refuses an archive
without them.
Settings reads the page's text as Markdown and drops its marks, and no check sees what that
loses: on 2026-12-21 `NOTICE` showed without its four backticks. The exact files ship in the app
beside the page. `archive.sh` compares those and the page's own text, not what Settings draws.

The project links a **static file reference** —
`../mesh-cert-ffi/target/ProxenosMeshCertFFI.xcframework` in
`ProxenosRoot.xcodeproj/project.pbxproj` — into a gitignored `target/`. No
build phase regenerates it: Xcode links whatever binary is sitting there, and
on a fresh checkout nothing is. Run the script first, and again after any
change to `mesh-cert-ffi/` or to the crates it depends on.

**The stale-build signature:** the app target fails to link with undefined
`pxm_*` symbols (`pxm_assemble_grant_record_v1`, `pxm_grant_set_signing_bytes_v1`, …). That is an old
xcframework, not a Swift problem — at the gortyn/2.4 seq-3 ceremony the
Aug-10 build lacked 17 grant symbols and cost 35 minutes of the ceremony's
wall clock before the cause was found (`docs/prds/gortyn/results/transcripts/M2.4-e21-ceremony.txt`).

`build-ios.sh` builds `--locked`, so a stale `ios/mesh-cert-ffi/Cargo.lock`
refuses rather than being quietly restamped. On main the lock is always
current: `scripts/check-lockfiles.sh` (first in the gate and in CI's `license`
job) refuses one cargo would rewrite. A change that moves it — a version bump,
a new dependency of `proxenos-mesh-cert` or `proxenos-grants` — re-resolves it
(`cargo metadata --format-version 1 --manifest-path
ios/mesh-cert-ffi/Cargo.toml >/dev/null`) and commits it in the same change;
until then `build-ios.sh` refuses.

## Run the tests

```
ios/tools/simulator-tests.sh [work-dir]
```

It builds the xcframework, builds the test bundle for a fresh simulator at the
project's deployment target, wires the vector directory (and two throwaway
output directories) into the `.xctestrun`, runs `ProxenosRootTests`, and
fails unless every `@Test` function in the sources passed — none failed, none
SKIPPED. Read its header before running the suite another way: the vector
tests skip, not fail, when their directory is not wired in, and `xcodebuild`
still prints `TEST SUCCEEDED`. A new environment-gated test fails the run
until the script arms it.

What a green run does not prove:

- **The UI tests** (`ProxenosRootUITests`) are not run, here or in CI.
- **The C header against the Rust exports.** Nothing compares
  `include/proxenos_mesh_cert_ffi.h` with `src/lib.rs` mechanically; the
  suite catches a drift only where it byte-compares an output against the
  committed vectors (the cert, grant-record and grant-set builders).
- **Swift-to-Rust beyond the committed fixture.** The fixture this run
  produces is thrown away; the Rust tests check the committed `swift-*` files.
  To regenerate those, copy `<work-dir>/fixture/*` into
  `crates/proxenos-mesh-cert/tests/vectors/` (that directory's README).
- **The device**: build, deploy and ceremony checks stay manual.

## Egress bound

Before committing anything under `ios/`:

```
ios/tools/assert-bounded-egress.sh [base-ref]    # default: main
```

It asserts that exactly one Swift file speaks the network, that no App
Transport Security exception exists, that the ceremony/signing files are
byte-unchanged against the base (apart from listed, approved
transitions) and stay regular files in the base's mode, in the commit,
the index and the work tree, that the entitlement origin is one
immutable constant per ring (check 4), that the product ids are pinned
per ring and agree with the compose files and `Proxenos.storekit` (check 5),
that the app hands a URL to the system only through the two pinned
policy links in `SubscriptionView.swift` (check 6), and that only
`AgeCheck.swift` asks Apple for an age range (check 7, which does not see an
import that names one type of the framework alone). Paste its output into the
commit body.

The base ref is the script's **first argument**. A branch that lands in an
integration branch passes that branch (`ios/tools/assert-bounded-egress.sh
origin/release-readiness/beta-2`); an environment variable named `BASE_REF` is
ignored, and the run silently compares against `main`.

Any edit to checks 3 to 7 runs the harness too:

```
ios/tools/test-assert-bounded-egress.sh
```

It copies the files those checks read into throwaway git repositories and
runs the full script there: the clean copy must pass, and each injected
violation (a third origin, a `static var`, the flag on Release, a beta
product id in the production arm, a missing `compose.beta.yaml`, …) must
fail with its own reason. It then disables checks 3 to 7 in turn, in
a copy of the script, and requires its own run to fail each time, which
proves the harness can catch a check that no longer fires.
