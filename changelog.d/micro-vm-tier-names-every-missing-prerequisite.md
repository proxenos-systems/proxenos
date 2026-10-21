section: Changed

- **When the Linux micro-VM tier is unavailable, proxd now names every
  missing prerequisite, not just the first.** The startup warning and the
  refusal a micro-VM sandbox gets list each of `/dev/kvm`, the `firecracker`
  binary and the embedded guest image that is missing, so fixing one no
  longer reveals the next on the following restart. A host with no
  `/dev/kvm` at all is told that, distinctly from one that only lacks permission,
  and the binary's remedy now matches `proxenos-doctor virtualization`'s (a
  Linux proxd bundle ships it).
