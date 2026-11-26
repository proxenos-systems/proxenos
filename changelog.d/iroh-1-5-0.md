section: Security

- **The mesh transport moves to iroh 1.5.0.** It carries upstream's fixes for
  relay frames that let one admitted member disconnect another, a bound on the
  relay handshake, and a macOS receive spin. Relays take it when redeployed,
  seats when updated; 1.4.1 and 1.5.0 interoperate. A relay first runs the new
  certificate-renewal client at its next renewal (owed t8/16).
