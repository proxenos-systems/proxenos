| Id | Date | Decision |
|---|---|---|
| rr-operator-http-key-1 | 2026-12-24 | Operator: the local model port asks every caller for one key that only the owner's account can read, on by default; the binding texts say so in the words shown. [§](#rr-operator-http-key-1--the-local-model-port-asks-for-one-key) |
| rr-operator-http-key-2 | 2026-12-24 | Operator: the host-listener invariant says that a refused request's body is read and dropped first, within two limits. [§](#rr-operator-http-key-2--a-refused-requests-body-is-read-within-two-limits) |
| rr-operator-recipe-secrets-1 | 2026-12-24 | Operator: Principles 3 and 8 say that the owner may choose to put a secret in a sandbox, by naming it in a recipe, and ADR 0027 notes that its rule on the harness role is retired. [§](#rr-operator-recipe-secrets-1--a-secret-in-a-recipe-is-the-owners-choice) |

### rr-operator-recipe-secrets-1 — a secret in a recipe is the owner's choice

- **Date:** 2026-12-24
- **Decided by:** operator
- **Status:** in force
- **Question:** Principles 3 and 8 say that agents never see secret material. A recipe can name a credential whose value the sandbox then gets, and an
  owner can type a key into a recipe. May the two principles say so, in the words shown? And may ADR 0027 say that its rule "the harness role stays
  guest tmpfs always" is retired since ADR 0026's decision 6 was amended?
- **Decision:** Yes to all, in the words shown. Whether Proxenos should refuse or warn about a secret in a recipe is an open question, tracked, and it
  blocks nothing.
- **Why:** The operator: putting a secret in a recipe is the owner's decision, like pasting it into the sandbox's terminal. So the words name a choice,
  not an exception.
- **Supersedes:** none

### rr-operator-http-key-1 — the local model port asks for one key

- **Date:** 2026-12-24
- **Decided by:** operator
- **Status:** in force
- **Question:** The loopback port for inference asked for nothing, so any account on the computer could use the owner's models (`future/0179`). It now asks
  for one key, unless the owner turns that off. The binding texts said that the port has no caller authentication, on purpose. May they say the new
  rule, in the words shown: the host-listener, seat-boundary and client-credential invariants, the lists of settings and of the app's write surface,
  the Windows custody rule, ADR 0002's bound 3, what a stored recipe and its audit rows hold, and two comments in `proto/audit_events.proto`?
- **Decision:** Yes to all, in the words shown. The one key names no caller. A second key, a key that names a caller, and seat or RBAC logic stay
  forbidden on this port.
- **Why:** The operator gave no reason for the words. Shown with them: the key keeps other accounts out, administrators aside, and it cannot tell seats
  apart, so the seat boundary stays at the mesh ingress. Shown as open: an account that takes the port before proxd starts gets what clients send,
  the key included.
- **Supersedes:** none

### rr-operator-http-key-2 — a refused request's body is read within two limits

- **Date:** 2026-12-24
- **Decided by:** operator
- **Status:** in force
- **Question:** A request without the local port's key gets its `401` after its body was read and dropped, for at most 64 MiB and 5 s in all; one that
  carries `Expect` gets it at once. The host-listener invariant said only that such a request is refused. May it say this, in the words shown, and
  name the test `a_refused_body_is_read_within_two_limits`?
- **Decision:** Yes, in the words shown.
- **Why:** The operator gave no reason for the words. The review of #1075 asked for them: without them a later change could take the read out, or
  raise its limits, and nothing normative would speak against it.
- **Supersedes:** none
