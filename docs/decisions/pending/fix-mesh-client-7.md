| Id | Date | Decision |
|---|---|---|
| rr-operator-infer-body-1 | 2026-12-24 | Operator: the invariants say how the endpoint reads a request body: checked whole, never parsed into a tree, one body at a time for each source. [§](#rr-operator-infer-body-1--how-the-endpoint-reads-a-request-body) |

### rr-operator-infer-body-1 — how the endpoint reads a request body

- **Date:** 2026-12-24
- **Decided by:** operator
- **Status:** in force
- **Question:** The invariants' passage on the model rewrite named the call that made the rewrite safe, `as_object_mut()`. The endpoint no longer parses a request body into a tree, so that call is gone. May the passage say instead, as shown, how a body is read, with the four tests that pin it?
- **Decision:** Yes, exactly as shown.
- **Why:** The operator gave no reason. What was shown: the old text names a call that the fix removes, and the rule itself stays: a body is a JSON object, or it is refused as `malformed`.
- **Supersedes:** none
