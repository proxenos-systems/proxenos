| Id | Date | Decision |
|---|---|---|
| rr-operator-3354 | 2026-12-28 | Operator: the sentences of LLM Root's "Add a machine" are approved; tester builds refuse a request file that adds a machine only once the phone can add a relay. [§](#rr-operator-3354--add-a-machine-on-the-phone) |

### rr-operator-3354 — "Add a machine" on the phone

- **Date:** 2026-12-28
- **Decided by:** operator
- **Status:** partly superseded by rr-operator-3644
- **Question:** LLM Root gets "Add a machine": it takes a new machine's identity, has the person compare eight words, signs, and gives back what the machine needs to join. Are its sentences right? Tester builds were to refuse, from the first version, a request file that adds a machine or changes a machine's keys. A first mesh on a relay still needs such a file, because the phone cannot add a relay yet: may that refusal start later?
- **Decision:** The sentences are approved. The refusal, with its sentences and its changelog line, starts in the build in which the phone can add a relay.
- **Why:** What was shown: every sentence with its place, and the case of a first mesh on a relay.
- **Supersedes:** rr-join-importer-1 (in part: when the refusal in tester builds starts)
