| Id | Date | Decision |
|---|---|---|
| rr-voucher-cap-1 | 2026-12-15 | Operator and arbiter: `decode_token` refuses a paid voucher token over 4096 characters before decoding it, on relays and seats alike; a longer voucher within the cap needs no redeploy, and one past it ships the higher cap first. [§](#rr-voucher-cap-1--the-paid-voucher-token-is-capped-at-4096-characters-before-decode) |

### rr-voucher-cap-1 — the paid voucher token is capped at 4096 characters before decode

- **Date:** 2026-12-15
- **Decided by:** operator (the cap) and arbiter (the number)
- **Status:** in force
- **Question:** A paid relay and a seat decode a voucher token of any length, while the free relay's token is capped. Does the paid token get a length cap before decode, and how large?
- **Decision:** Yes. `VOUCHER_TOKEN_MAX_LEN` is 4096 base64url characters, the free path's number, kept as its own constant. A token over it is `Malformed`, so no reason string changes, and nothing checks at mint. A voucher past the cap ships the higher cap to relays and installed seats first.
- **Why:** An unauthenticated client could make a relay decode as long a token as its HTTP layer admits. Today's widest voucher is 228 characters, so the cap leaves about 18 times that.
- **Supersedes:** none
