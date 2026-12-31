| Id | Date | Decision |
|---|---|---|
| rr-operator-3309 | 2026-12-28 | Partly superseded by rr-operator-3746. Operator: a dial by relay also counts as an arrival when its handshake is refused, fails or finishes under another key than its relay connection's. The count and the gap of rr-operator-3057 stay. [§](#rr-operator-3309--a-dial-by-relay-under-another-key-is-an-arrival) |
| rr-operator-3285 | 2026-12-28 | Partly superseded by rr-operator-3786. Operator: owed t9/66 closes with one point named as open, the size of the relay's process on Linux. Owed t9/182 carries it at Gate RELEASE. [§](#rr-operator-3285--owed-t966-closes-and-the-relays-process-size-stays-open) |
| rr-operator-3105 | 2026-12-27 | Operator: a hosted relay whose `[coordinator] relay_urls` has more than one entry does not start. Owed t9/66 closes on its three parts; what is left becomes owed t9/182. [§](#rr-operator-3105--a-hosted-relay-names-one-relay-address) |
| rr-operator-3057 | 2026-12-27 | Partly superseded by rr-operator-3309; rr-operator-3746. Operator: a hosted relay replaces its coordinator's endpoint after 450,000 arrivals, at most every 2 minutes; the relay's key cache holds 131,072 keys; owed t9/66 is measured by three parts. [§](#rr-operator-3057--when-a-hosted-relay-replaces-its-coordinators-endpoint) |

### rr-operator-3309 — a dial by relay under another key is an arrival

- **Date:** 2026-12-28
- **Decided by:** operator
- **Status:** partly superseded by rr-operator-3746
- **Question:** A dial by relay was not counted, because its relay connection is. One such connection can carry dials under many keys. Do those count as arrivals for the replacement of the coordinator's endpoint?
- **Decision:** Yes. A dial by relay counts when its handshake is refused, fails or finishes under another key than its relay connection's. The count and the gap of rr-operator-3057 stay.
- **Why:** The endpoint keeps something for each key, so the count must see each key.
- **Supersedes:** rr-operator-3057 (in part: what counts as an arrival)

### rr-operator-3285 — owed t9/66 closes, and the relay's process size stays open

- **Date:** 2026-12-28
- **Decided by:** operator
- **Status:** partly superseded by rr-operator-3786
- **Question:** A replacement of the coordinator's endpoint frees what the endpoint kept, but on Linux the size that the system shows for the relay's process still grew over many replacements. May owed t9/66 close with that point named, or does it stay open until the size is settled?
- **Decision:** It closes. Owed t9/182 carries the process size, which then blocks the release. The size is decided again before the public launch, or earlier if a relay grows.
- **Why:** The operator took the recommended way. The reasons given with the question: the three parts that t9/66 is measured by are done, and the release gate stays as strong when it moves to the point that is open. The cause is not established and no cure is shown.
- **Supersedes:** none

### rr-operator-3105 — a hosted relay names one relay address

- **Date:** 2026-12-27
- **Decided by:** operator
- **Status:** in force
- **Question:** The replacement of the coordinator's endpoint (rr-operator-3057) counts only what passes the box's own relay. Shall a hosted relay that names two relay addresses still start? And does owed t9/66 close on the three parts of rr-operator-3057, with the rest in a new item?
- **Decision:** A hosted relay with more than one entry in `[coordinator] relay_urls` refuses to start, with an error that names the setting. Owed t9/66 closes on the three parts. The snapshot door's rebuild, owed before a door is switched on, and the measurements not taken become owed t9/182.
- **Why:** The reasons shown: an arrival over a second relay is not counted, so on such a box the replacement bounds nothing. The price: a relay whose settings name two addresses does not start after the update.
- **Supersedes:** none

### rr-operator-3057 — when a hosted relay replaces its coordinator's endpoint

- **Date:** 2026-12-27
- **Decided by:** operator
- **Status:** partly superseded by rr-operator-3309; rr-operator-3746
- **Question:** A hosted relay's coordinator keeps state for the keys that reach it (owed t9/66), and the fix chosen is to replace its endpoint. After how many arrivals, how often at most, how large is the relay's key cache, and by what is the release blocker measured?
- **Decision:** Replace after 450,000 arrivals, at most once in 2 minutes. An arrival is a relay connection that the gate lets in, or a direct handshake that its deadline does not cut off. The relay's key cache holds 131,072 keys. The blocker is measured by three parts, each built and tested: that replacement, the cache's size, and the old endpoint leaving the relay before the new one joins. The same bound for the snapshot door stays open, owed before a door is switched on.
- **Why:** The operator took the recommended values as asked. The reasons given with the question: a lower count and a shorter gap bound what one flood can hold between two replacements, and the cache should be larger than the number of machines one relay serves. The measurements behind the values are kept outside the repository.
- **Supersedes:** none
