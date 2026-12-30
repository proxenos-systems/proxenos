section: Fixed

- **The audit log no longer calls an SSH server's signature invalid because of the size of its RSA key.**
  For an RSA key smaller than 2048 or larger than 4096 bits the reason is now
  `bind_signature_unsupported`. Such a key is refused as before.
