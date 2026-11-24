section: Changed

- **The relay answers QUIC address discovery on UDP 7842 whenever
  `[relay.tls]` is set,** so seats can learn a public address for a direct
  link. Open UDP 7842 in the relay's firewall; agora does not start if it
  cannot bind that port (crates/proxenos-agora/README.md).
