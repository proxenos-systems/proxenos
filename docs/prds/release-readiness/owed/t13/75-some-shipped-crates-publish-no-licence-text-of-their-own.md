# owed/release-readiness/t13/75 — some shipped crates publish no licence text of their own

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** later-phase
> **Blocking:** none. The artifacts already ship the closest available text for each crate
> (`owed/release-readiness/t13/59`'s `tools/licences/exceptions.json`). Nobody contacts an
> upstream project without the operator's go.
> **Filed:** 2026-11-09 — the rr-licence-texts builder, from rr-licence-texts-8 (the operator's ruling, and the arbiter's reading on the crates with no licence text of their own); number assigned by proxenos-cf

## The gap

Some crates in the shipped graphs publish no licence text of their own, or only one that is not
for the released version. For each of them, `tools/licences/exceptions.json` checks in the
closest real text, tied to the exact version:

- **block2, objc2, objc2-encode, objc2-foundation** (repository madsmtm/objc2; the macOS bundle
  and the DMG). The crates' metadata says MIT. Neither the crates nor the repository at the
  packaged commit carries an MIT text or a copyright line. The checked-in text is the standard
  MIT text, with the authors the crate metadata lists (objc2-foundation lists none).
- **prctl 1.0.0** (the Linux bundle and the AppImage). It is pulled in by youki's `libcontainer`,
  which still depends on it on youki's main branch. The release predates the repository's
  LICENSE file. The checked-in text is that file from a 2017 commit, later than the release. The
  repository has been inactive for about eleven years (the operator's check).
- **selectors 0.38.0** (repository servo/stylo; the AppImage and the DMG). MPL-2.0, and neither
  the crate nor the repository at the packaged commit carries a licence file. The canonical
  MPL-2.0 text ships.
- Crates whose released package omits a licence file that their repository holds, so the
  upstream file is checked in at the release's commit: ts-rs and ts-rs-macros (Aleph-Alpha/ts-rs),
  dlopen2 and dlopen2_derive (OpenByteDev/dlopen2), alloc-stdlib (dropbox/rust-alloc-no-stdlib),
  pcsc and pcsc-sys (bluetech/pcsc-rust) and protobuf-support (stepancheg/rust-protobuf). By the
  operator's check, pcsc-rust has been inactive for about two years and rust-protobuf for about
  one; the others are active.

## The candidate asks (none sent)

- madsmtm/objc2, servo/stylo, Aleph-Alpha/ts-rs, OpenByteDev/dlopen2,
  dropbox/rust-alloc-no-stdlib, bluetech/pcsc-rust, stepancheg/rust-protobuf: package the
  repository's licence file in each published crate (and, for objc2 and stylo, add one).
- youki (`libcontainer`): replace the `prctl` crate, whose repository is inactive.
- getset (jbaublitz/getset): fill in the copyright line of the LICENSE it publishes, which is
  GitHub's MIT template left as "[year] [fullname]" (getset 0.1.7, the proxd Linux bundle and
  the AppImage; added under rr-licence-texts-24).
- Once a new release carries its own file, the exception's version tie fails at the bump. The
  entry then becomes a plain `ship` of the crate's own file, or goes away.
