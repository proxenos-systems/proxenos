section: Security

- **Revoking an ssh dial capability now ends the host ssh sessions opened with
  it.** A session into another fleet seat opened through `proxenos-ssh` kept
  running after its dial capability was revoked from another session, until
  either side closed it. It now closes: the client exits 255 and prints a
  line starting `proxenos-ssh: relay closed: capability_revoked` on stderr. A
  revoke that lands while the dial is still connecting refuses the dial. A
  dial capability minted with an expiry also ends its session at the expiry
  (`capability_expired`); `proxenos-ssh` mints its own without one.
