section: Security

- **proxd no longer trusts the compromised eMudhra CA keys.** `webpki-roots`
  1.0.10 drops `emSign ECC Root CA - G3`, and `rustls-webpki` 0.103.16 refuses
  the distrusted emSign intermediates whose private keys were recovered in
  October 2026 (RUSTSEC-2026-0381, RUSTSEC-2026-0382). proxd's hosted-backend
  and mesh HTTPS clients trust the bundled roots, so update every seat.
