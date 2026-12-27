| Id | Date | Decision |
|---|---|---|
| rr-operator-3074 | 2026-12-27 | Operator: the free relay registration's numbers, its two daily totals and one dated sentence in ADR 0028 are approved, for the code only. [§](#rr-operator-3074--the-free-relay-registrations-numbers) |

### rr-operator-3074 — the free relay registration's numbers

- **Date:** 2026-12-27
- **Decided by:** operator
- **Status:** in force
- **Question:** With which numbers does the entitlement service register a mesh for the free relays (release-readiness T8.5), what does it count, and what does ADR 0028 say about its routes?
- **Decision:** A registration lasts 90 to 120 days without a renewal, its end rounded up to a 30-day grid. A BASIC voucher is valid for 7 days, and a nonce for 120 seconds. In an hour, one IPv4 address or IPv6 /64 gets 10 registrations, renewals and deletes together, one IPv6 /48 gets 30, and one IPv4 address or IPv6 /64 gets 60 voucher fetches. At most 100,000 registrations are stored. Two totals of the last finished day are counted: new registrations, and internal errors together with registrations refused at that cap. ADR 0028 gets one dated sentence that names the five routes. Putting any of it on a server, and the issuer key, are decided apart.
- **Why:** None of the numbers is measured. 90 days is the longest device certificate, so each signing on the phone can renew. The grid keeps the day of a registration out of the database. The cap protects the disk that the paid service writes to; at 30 an hour one /48 alone cannot fill it. The routes write no log line, so the second total is what shows a fault.
- **Supersedes:** none
