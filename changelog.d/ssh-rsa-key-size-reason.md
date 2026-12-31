section: Fixed

- **The audit log no longer calls an SSH server's signature invalid because of the size of its RSA key.**
  For an RSA key smaller than 2048 or larger than 4096 bits the reason is now
  `bind_signature_unsupported`. As before, a signature by such a key does not prove which server it
  is. If the client and the server support host-bound requests (OpenSSH 8.9 or later), the key can
  still name the server.
