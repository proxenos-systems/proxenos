| Id | Date | Decision |
|---|---|---|
| rr-empty-model-list-1 | 2026-12-22 | Operator: an empty model list from LM Studio or oMLX is a failed check, as it already is for the other engines. [§](#rr-empty-model-list-1--an-empty-model-list-is-a-failed-check) |
| rr-empty-model-list-2 | 2026-12-22 | Operator: approved the two places in invariants.md that name LM Studio and oMLX in the empty-list rule. [§](#rr-empty-model-list-2--the-invariants-text-on-the-empty-list) |
| rr-private-address-box-1 | 2026-12-22 | Operator: approved the copy of the recipe editor's private-address box: its label, its help, and the warning shown while it is on. [§](#rr-private-address-box-1--the-copy-of-the-private-address-box) |
| rr-agent-brokering-help-1 | 2026-12-22 | Operator: the help beside Allow SSH-agent brokering has one text for each platform. [§](#rr-agent-brokering-help-1--the-help-beside-ssh-agent-brokering) |
| rr-private-address-gloss-1 | 2026-12-22 | Operator: the refusal line for a private address now says that the user can allow it in the recipe editor. [§](#rr-private-address-gloss-1--the-refusal-line-for-a-private-address) |

### rr-empty-model-list-1 — an empty model list is a failed check

- **Date:** 2026-12-22
- **Decided by:** operator
- **Status:** in force
- **Question:** LM Studio and oMLX answers that list no models were read as reachable with no pools, so every pool of that engine was removed and its clients got a 404 (owed/release-readiness/t13/29). Should the adapters refuse an empty list, or the registry learn to tell a fault from an engine that is down?
- **Decision:** Both adapters refuse an empty list as a failed check, as the vLLM and llama.cpp adapters do. The pools stay, and a request answers the 503 with `Retry-After`. The measurement that rr-endpoint-503-4 asked for first, whether either engine answers an empty 200 while it restarts, is dropped: asked again the same day, the operator kept the fix as built without it.
- **Why:** The operator approved it as recommended and gave no further reason. The cost was named in the question: someone who deletes every model reads "restarting, retry shortly" until a model is added or the engine is removed.
- **Supersedes:** rr-endpoint-503-4 (in part: decision 1, that the guard stays out and that a probe comes first)

### rr-empty-model-list-2 — the invariants text on the empty list

- **Date:** 2026-12-22
- **Decided by:** operator
- **Status:** in force
- **Question:** With an empty list refused by every adapter (rr-empty-model-list-1), which words in invariants.md describe the rule for LM Studio and oMLX?
- **Decision:** Both texts are approved as proposed. The LM Studio paragraph names an empty model list beside a failed status and an unparseable body; the rule's own paragraph names both adapters, and says that a list of only non-generative models is a complete answer, so it still removes pools. CLAUDE.md stays as it is.
- **Why:** The operator approved it as asked and gave no further reason. The question named one more effect: an engine that runs with no model yet reads as unreachable until it has one.
- **Supersedes:** none

### rr-private-address-box-1 — the copy of the private-address box

- **Date:** 2026-12-22
- **Decided by:** operator
- **Status:** in force
- **Question:** rr-owed-t13-27-1117-1 fixed the shape of the control: opt-in, with a warning icon while it is on. What do its label, help and warning say, and does a `.mesh` row have one?
- **Decision:** The three texts are approved; the help also says that a row which is itself a private address is refused while the box is off, and gives its two examples as patterns, not as addresses, because the repository takes no new private address. The editor's window goes from 660 to 800 px wide, so that a row still shows a whole host name. A `.mesh` row has no box, unless it already carries the setting, so that it can be turned off.
- **Why:** The operator approved it as asked and gave no further reason.
- **Supersedes:** none

### rr-agent-brokering-help-1 — the help beside SSH-agent brokering

- **Date:** 2026-12-22
- **Decided by:** operator
- **Status:** in force
- **Question:** The recipe editor's help named the container tier on every computer. macOS and Windows refuse that tier, and the Windows backend refuses a sandbox with brokering on. One text for each platform, one shorter text for all, or no change?
- **Decision:** One text for each platform: Linux keeps its words, a Mac's names no tier, and Windows says that a recipe with brokering on will not launch there. What proxd refuses does not change.
- **Why:** The operator approved it as recommended and gave no further reason.
- **Supersedes:** none

### rr-private-address-gloss-1 — the refusal line for a private address

- **Date:** 2026-12-22
- **Decided by:** operator
- **Status:** in force
- **Question:** The ruled line for `destination_address_private` said that the setting was not yet in the app. With the editor's control built, what does it say?
- **Decision:** It names the recipe editor in place of that remark; the rest of the line stays.
- **Why:** The operator approved it as asked and gave no further reason.
- **Supersedes:** rr-refusal-legibility-16 (in part: the line for `destination_address_private`)
