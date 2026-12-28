| Id | Date | Decision |
|---|---|---|
| rr-operator-3074 | 2026-12-27 | Operator: the free relay registration's numbers, its two daily totals and one dated sentence in ADR 0028 are approved, for the code only. [§](#rr-operator-3074--the-free-relay-registrations-numbers) |
| rr-operator-3083 | 2026-12-27 | Operator: voucher fetches for the free relays are also limited per IPv6 /48, to 300 an hour, for the code only. [§](#rr-operator-3083--voucher-fetches-per-ipv6-48) |
| rr-operator-3090 | 2026-12-27 | Operator: the entitlement service's database driver writes no log line per statement, on the free routes and the paid ones, for the code only. [§](#rr-operator-3090--the-database-drivers-statement-lines) |

### rr-operator-3074 — the free relay registration's numbers

- **Date:** 2026-12-27
- **Decided by:** operator
- **Status:** in force
- **Question:** With which numbers does the entitlement service register a mesh for the free relays (release-readiness T8.5), what does it count, and what does ADR 0028 say about its routes?
- **Decision:** A registration lasts 90 to 120 days without a renewal, its end rounded up to a 30-day grid. A BASIC voucher is valid for 7 days, and a nonce for 120 seconds. In an hour, one IPv4 address or IPv6 /64 gets 10 registrations, renewals and deletes together, one IPv6 /48 gets 30, and one IPv4 address or IPv6 /64 gets 60 voucher fetches. At most 100,000 registrations are stored. Two totals of the last finished day are counted: new registrations, and internal errors together with registrations refused at that cap. ADR 0028 gets one dated sentence that names the five routes. Putting any of it on a server, and the issuer key, are decided apart.
- **Why:** What was shown: none of the numbers is measured. 90 days is the longest device certificate, so each signing on the phone can renew. The grid keeps the day of a registration out of the database. The cap protects the disk that the paid service writes to; at 30 an hour one /48 alone cannot fill it. The routes write no log line, so the second total is what shows a fault.
- **Supersedes:** none

### rr-operator-3083 — voucher fetches per IPv6 /48

- **Date:** 2026-12-27
- **Decided by:** operator
- **Status:** in force
- **Question:** The free relay registration limits voucher fetches per IPv4 address or IPv6 /64 (rr-operator-3074). Does an IPv6 /48 get a limit of its own?
- **Decision:** Yes, 300 fetches an hour, asked before the /64 is counted and counted after it. Putting it on a server is decided apart.
- **Why:** What was shown: not measured. The free routes remember at most 65,536 sources an hour, which is the number of /64s in one /48, so without it one network could fill that memory and shut new callers out. A machine fetches once a day, so 300 an hour serve 7,200 machines in one /48. The price: customers whom a provider puts into one /48 share the 300.
- **Supersedes:** none

### rr-operator-3090 — the database driver's statement lines

- **Date:** 2026-12-27
- **Decided by:** operator
- **Status:** in force
- **Question:** The free relay routes write no log line, but the database driver can write one of its own for each statement, and at the level a deployment runs with it does so for a slow one. Does that stay?
- **Decision:** No. The driver's lines per statement are switched off, the warning about a slow one included, for the free and the paid routes. The driver's warning about a request that waits more than two seconds for a connection stays. Putting it on a server is decided apart.
- **Why:** What was shown: such a line names no mesh, but it shows at what time a registration was written. Both sides share one pool, and the switch is the pool's; a second pool would be more code and a second way into one database. The price: a slow statement no longer shows in the log.
- **Supersedes:** none
