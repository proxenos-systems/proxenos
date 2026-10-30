section: Security

- **Egress now judges the address an allowed name resolves to.** A name that
  resolves to loopback, link-local (cloud metadata), `0/8`, multicast or
  broadcast is refused, and a private LAN address only for a destination with
  the new `allow_private_addresses` opt-in (`recipe allow-private`). An
  unresolvable name is now refused before `allowed` (`dns_resolution_failed`),
  still answering `502`.
