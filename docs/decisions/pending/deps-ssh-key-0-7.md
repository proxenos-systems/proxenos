| Id | Date | Decision |
|---|---|---|
| rr-0244-564-yes-1 | 2026-12-28 | Spent. Operator: the line that a sandbox reads for `bind_signature_unsupported` names an RSA key outside 2048 to 4096 bits as a cause too. What is refused does not change. |
| rr-0244-563-yes-1 | 2026-12-28 | Spent. Operator: the release blocker `future/0244` closes with the move to `ssh-key` 0.7.1; the accepted advisories RUSTSEC-2026-0620 and RUSTSEC-2026-0543 stay accepted. |
| rr-0244-545-yes-1 | 2026-12-28 | Operator: the SSH broker keeps accepting RSA server keys of 2048 to 4096 bits, now by a check of its own, and `ssh-key` 0.7 comes in with the crates it needs. [§](#rr-0244-545-yes-1--which-rsa-server-keys-the-ssh-broker-accepts) |

### rr-0244-545-yes-1 — which RSA server keys the SSH broker accepts

- **Date:** 2026-12-28
- **Decided by:** operator
- **Status:** in force
- **Question:** `ssh-key` 0.7 clears two accepted advisories (RUSTSEC-2023-0071 and RUSTSEC-2026-0387), but by itself it verifies RSA keys of 1024 to 8192 bits, where 0.6 allowed 2048 to 4096. Take the wider range, or keep today's? And may the update bring its new crates into proxd?
- **Decision:** The range stays 2048 to 4096 bits, by a check in the broker. A key outside it is refused as before, and the audit reason now says that it could not be checked, not that it was invalid. `crypto-primes` and `ssh-derive` are accepted as new dependencies. The security page drops the rows that the update ends, and the broker's README states the range. A minimum of 3072 bits and post-quantum server keys are tracked for later (`future/0339`); neither is decided here.
- **Why:** The operator took the recommendation. The reasons shown: no server that works today stops working, and no weak key gets in.
- **Supersedes:** none
