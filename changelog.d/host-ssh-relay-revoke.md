section: Fixed

- **Revoking an ssh dial capability now ends the host ssh sessions opened with
  it.** A session into another fleet seat opened through `proxenos-ssh` kept
  running after its dial capability was revoked from another session, or after
  it expired, until either side closed it. It now closes: the client exits 255
  and prints `relay closed: capability_revoked` (or `capability_expired`) on
  stderr. A revoke that lands while the dial is still connecting refuses the
  dial.
