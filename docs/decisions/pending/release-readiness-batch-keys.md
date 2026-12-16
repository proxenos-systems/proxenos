| Id | Date | Decision |
|---|---|---|
| rr-voucher-cap-1 | 2026-12-15 | Operator and arbiter: `decode_token` refuses a paid voucher token over 4096 characters before decoding it, on relays and seats alike; a longer voucher within the cap needs no redeploy, and one past it ships the higher cap first. [§](#rr-voucher-cap-1--the-paid-voucher-token-is-capped-at-4096-characters-before-decode) |
| rr-macos-acl-1 | 2026-12-15 | Operator: on macOS the mesh key files and the state directory are refused when they carry any extended allow entry, own or inherited; deny entries pass; the entries are read by a system call in `proxenos-ipc`, with no new dependency. [§](#rr-macos-acl-1--macos-key-custody-refuses-an-extended-allow-entry) |

### rr-voucher-cap-1 — the paid voucher token is capped at 4096 characters before decode

- **Date:** 2026-12-15
- **Decided by:** operator (the cap) and arbiter (the number)
- **Status:** in force
- **Question:** A paid relay and a seat decode a voucher token of any length, while the free relay's token is capped. Does the paid token get a length cap before decode, and how large?
- **Decision:** Yes. `VOUCHER_TOKEN_MAX_LEN` is 4096 base64url characters, the free path's number, kept as its own constant. A token over it is `Malformed`, so no reason string changes, and nothing checks at mint. A voucher past the cap ships the higher cap to relays and installed seats first.
- **Why:** An unauthenticated client could make a relay decode as long a token as its HTTP layer admits. Today's widest voucher is 228 characters, so the cap leaves about 18 times that.
- **Supersedes:** none

### rr-macos-acl-1 — macOS key custody refuses an extended allow entry

- **Date:** 2026-12-15
- **Decided by:** operator
- **Status:** in force
- **Question:** On macOS a file can carry extended access entries its mode does not show, and the owner-only checks read only the mode and the owner. Are such entries judged, and how are they read?
- **Decision:** Yes. Any allow entry, the file's own or inherited, refuses a mesh key file and the state directory, and the refusal names the command that removes it. Deny entries pass. The entries are read through macOS's own ACL calls in `proxenos-ipc`, on the open handle; a crate for it and an out-of-scope declaration were both considered and not taken.
- **Why:** An allow entry grants access in addition to the mode, so an owner-only mode alone does not show owner-only access. Deny entries only narrow access, and macOS puts one on home folders. The calls are few and need no new dependency.
- **Supersedes:** none
