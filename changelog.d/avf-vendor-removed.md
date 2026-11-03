section: Security

- **The vendored `arcbox-vz` is gone, so `cargo deny` sees the macOS VM binding.** `objc2-virtualization`
  is a pinned registry dependency, which the advisories lane checks; the vendored crate was invisible to it.
