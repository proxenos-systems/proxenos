section: Security

- **The virtualized tier refuses a Firecracker VMM older than v1.16.2.**
  v1.16.0 and v1.16.1 carry CVE-2026-122192 / GHSA-48ww-rqpp-2mgm; our VMs do
  not meet its conditions, so this is hardening. Bundles ship v1.16.2; an
  override pointing at an older VMM loses the tier until it is unset or updated.
