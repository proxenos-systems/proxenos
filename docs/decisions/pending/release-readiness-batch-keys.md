| Id | Date | Decision |
|---|---|---|
| rr-voucher-cap-1 | 2026-12-15 | Operator and arbiter: `decode_token` refuses a paid voucher token over 4096 characters before decoding it, on relays and seats alike; a longer voucher within the cap needs no redeploy, and one past it ships the higher cap first. [§](#rr-voucher-cap-1--the-paid-voucher-token-is-capped-at-4096-characters-before-decode) |
| rr-macos-acl-1 | 2026-12-15 | Operator: on macOS the mesh key files and the state directory are refused when they carry any extended allow entry, own or inherited; deny entries pass; the entries are read by a system call in `proxenos-ipc`, with no new dependency. [§](#rr-macos-acl-1--macos-key-custody-refuses-an-extended-allow-entry) |
| rr-windows-owner-1 | 2026-12-15 | Operator (the invariant's text) and arbiter: on Windows a mesh key file owned by anyone but the daemon's account, SYSTEM or Administrators is refused; its access-entry rule stays as it was. [§](#rr-windows-owner-1--a-windows-mesh-key-files-owner-is-judged) |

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

### rr-windows-owner-1 — a Windows mesh key file's owner is judged

- **Date:** 2026-12-15
- **Decided by:** operator (the invariant's text) and arbiter (which rule)
- **Status:** in force
- **Question:** On Windows the mesh key loaders judge a key file's access entries and not its owner, while the daemon's state files have both judged. Do the key files take the state files' whole rule, or only its owner set?
- **Decision:** Only its owner set: the daemon's account, SYSTEM or Administrators, one function shared with the state files, judged before the access entries. The access-entry rule keeps tolerating Administrators. The invariant says that the check has not yet run on a Windows seat, and `owed/release-readiness/t9/111` stays open until it has.
- **Why:** An owner can rewrite a file's access entries whatever they say, so a foreign owner could re-grant the file after the check. The state files' whole rule would refuse a key file that an elevated daemon created, because that file carries an Administrators entry.
- **Supersedes:** none
