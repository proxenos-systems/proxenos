| Id | Date | Decision |
|---|---|---|
| rr-operator-infer-body-2 | 2026-12-24 | Operator: the invariants name the one key for which a request body is refused although it is valid JSON, and two phase-7 documents get a dated note. [§](#rr-operator-infer-body-2--the-one-key-a-request-body-may-not-have) |
| rr-operator-infer-body-1 | 2026-12-24 | Operator: the invariants say how the endpoint reads a request body: checked whole, never parsed into a tree, one body at a time for each source. [§](#rr-operator-infer-body-1--how-the-endpoint-reads-a-request-body) |

### rr-operator-infer-body-2 — the one key a request body may not have

- **Date:** 2026-12-24
- **Decided by:** operator
- **Status:** in force
- **Question:** serde_json keeps one key for itself, `$serde_json::private::RawValue`. Since #1069 a request body that has it anywhere is refused; before, some such bodies were taken. The documents still said without exception that unknown fields pass through untouched. May the invariants name the exception, and may two closed phase-7 documents each get a dated note, all three as shown?
- **Decision:** Yes, all three texts exactly as shown.
- **Why:** The operator gave no reason. What was shown: no client is known to send that key, and the documents did not name the exception.
- **Supersedes:** none

### rr-operator-infer-body-1 — how the endpoint reads a request body

- **Date:** 2026-12-24
- **Decided by:** operator
- **Status:** in force
- **Question:** The invariants' passage on the model rewrite named the call that made the rewrite safe, `as_object_mut()`. The endpoint no longer parses a request body into a tree, so that call is gone. May the passage say instead, as shown, how a body is read, with the four tests that pin it?
- **Decision:** Yes, exactly as shown.
- **Why:** The operator gave no reason. What was shown: the old text names a call that the fix removes, and the rule itself stays: a body is a JSON object, or it is refused as `malformed`.
- **Supersedes:** none
