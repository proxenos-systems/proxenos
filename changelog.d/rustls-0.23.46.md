section: Security

- **proxd's TLS stack moves to rustls 0.23.46**, which fixes four advisories
  published 2026-10-14 (RUSTSEC-2026-0346 through 0349). None is reachable
  in proxd's configuration: no brotli certificate compression, no Encrypted
  Client Hello, no custom session store, and no hybrid post-quantum key
  exchange to downgrade. Nothing to do beyond updating.
