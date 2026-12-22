| Id | Date | Decision |
|---|---|---|
| rr-agora-lapsed-mesh-1 | 2026-12-21 | Operator: a hosted mesh whose members have all lapsed is shut out of the relay once agora judges members at the clock; accepted and documented, with an owed item for a recovery that needs no restart. [§](#rr-agora-lapsed-mesh-1--a-fully-lapsed-hosted-mesh-is-shut-out-of-the-relay) |

### rr-agora-lapsed-mesh-1 — a fully lapsed hosted mesh is shut out of the relay

- **Date:** 2026-12-21
- **Decided by:** operator
- **Status:** in force
- **Question:** With t13/111's fix, agora refuses a member whose certificate has lapsed. If every member of a hosted mesh has lapsed, none is left to publish the renewed member list, and the filled slot does not warm again. Accept that and document it, let a fully lapsed slot warm again, or accept it and also file an owed item for a recovery that needs no restart?
- **Decision:** Accept it, give the ways back in the agora README, and file the owed item.
- **Why:** The arbiter recommended it because the restart that recovers one mesh drops every other mesh's connections. Letting a lapsed slot warm again would reopen the relay to any holder of that mesh's voucher at every full lapse.
- **Supersedes:** none
