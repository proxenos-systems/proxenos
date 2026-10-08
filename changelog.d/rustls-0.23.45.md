section: Security

- **proxd's TLS stack no longer accepts TLS 1.3 handshake messages across
  encryption-level boundaries** (rustls 0.23.45, GHSA-2mjx-qc3c-rqvc), on the
  mesh's QUIC links and its HTTPS clients alike. Nothing to do beyond updating.
