| Id | Date | Decision |
|---|---|---|
| rr-empty-model-list-1 | 2026-12-22 | Operator: an empty model list from LM Studio or oMLX is a failed check, as it already is for the other engines. [§](#rr-empty-model-list-1--an-empty-model-list-is-a-failed-check) |

### rr-empty-model-list-1 — an empty model list is a failed check

- **Date:** 2026-12-22
- **Decided by:** operator
- **Status:** in force
- **Question:** LM Studio and oMLX answers that list no models were read as reachable with no pools, so every pool of that engine was removed and its clients got a 404 (owed/release-readiness/t13/29). Should the adapters refuse an empty list, or the registry learn to tell a fault from an engine that is down?
- **Decision:** Both adapters refuse an empty list as a failed check, as the vLLM and llama.cpp adapters do. The pools stay, and a request answers the 503 with `Retry-After`.
- **Why:** The operator approved it as recommended and gave no further reason. The cost was named in the question: someone who deletes every model reads "restarting, retry shortly" until a model is added or the engine is removed.
- **Supersedes:** none
