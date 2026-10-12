section: Changed

- **CI-built proxd bundles now carry an SPDX 2.3 SBOM (`sbom.spdx.json`)
  instead of a copy of `Cargo.lock`.** Every producer refuses a bundle without
  one; its bytes are normalized so a same-host rebuild still matches.
