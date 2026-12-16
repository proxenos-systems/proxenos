section: Security

- **The mesh transport moves to iroh 1.7.0, with post-quantum key exchange by
  default.** Seat-to-seat connections and a seat's connection to the relay now
  offer the hybrid X25519MLKEM768 first and keep X25519 for older peers, so
  1.5.0 and 1.7.0 seats and relays interoperate while the fleet updates. Relays
  take it when redeployed, seats when updated; relay protocol v3 stays off
  (owed t8/19).
