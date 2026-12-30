| Id | Date | Decision |
|---|---|---|
| rr-operator-3279 | 2026-12-28 | Operator: no text in Setup names a particular model server. [§](#rr-operator-3279--no-model-server-is-named-in-setup) |
| rr-operator-3282 | 2026-12-28 | Operator: a box in Setup, off by default, lets agents use hosted models. [§](#rr-operator-3282--hosted-models-for-agents-off-by-default) |
| rr-operator-3284 | 2026-12-28 | Operator: Setup's step 2 has one row for each model server, with its address. [§](#rr-operator-3284--one-row-for-each-model-server) |
| rr-operator-3316-3 | 2026-12-28 | Operator: three sentences of Setup, for states that had none or a wrong one, are approved. [§](#rr-operator-3316-3--three-sentences-of-setup) |
| rr-operator-3290 | 2026-12-28 | Operator: once Claude Code has answered when opened from the app, Setup and Sandboxes recommend it beside Pi and OpenCode. [§](#rr-operator-3290--setup-recommends-claude-code-too) |
| rr-setup-scan-1 | 2026-12-29 | Arbiter, under the operator's standing word: the disclosure scan's stops on three lines of `onboarding.rs` that name a public product are answered for this branch. [§](#rr-setup-scan-1--the-scans-stops-on-a-model-servers-name) |
| rr-operator-3587 | 2026-12-29 | Operator: two sentences on how long a model's context must be are approved, one in Setup and one in Sandboxes. [§](#rr-operator-3587--how-long-a-models-context-must-be) |
| rr-operator-3595 | 2026-12-29 | Operator: without a local model, Setup's last step says which agents answer and who gets their prompts. [§](#rr-operator-3595--who-gets-the-prompts-without-a-local-model) |
| rr-setup-scan-2 | 2026-12-29 | Arbiter, under the operator's standing word: the disclosure scan's stops on two dated notes that name public products are answered for this branch. [§](#rr-setup-scan-2--the-scans-stops-on-two-dated-notes) |
| rr-setup-scan-3 | 2026-12-29 | Arbiter, under the operator's standing word: the disclosure scan's stop on a test line with a made-up recipe's name is answered for this branch. [§](#rr-setup-scan-3--the-scans-stop-on-a-made-up-recipes-name) |

### rr-operator-3279 — no model server is named in Setup

- **Date:** 2026-12-28
- **Decided by:** operator
- **Status:** in force
- **Question:** Setup's texts named the model servers that it can add. Should they?
- **Decision:** No. The texts are generic, although adapters for particular servers are built in. Agents keep their names.
- **Why:** No reason was given with the answer.
- **Supersedes:** none

### rr-operator-3282 — hosted models for agents, off by default

- **Date:** 2026-12-28
- **Decided by:** operator
- **Status:** partly superseded by rr-operator-3595
- **Question:** The built-in recipes use local models only, so a hosted provider added in Setup does nothing for them. May Setup have a box that lets agents use hosted models, and are its words right?
- **Decision:** Yes. The box is off by default. Its text says that prompts then leave the computer, and that a hosted model may be used although a local one is there.
- **Why:** What was shown: the box changes the route `proxenos/default`, which other recipes and programs can use too, and the text says so.
- **Supersedes:** none

### rr-operator-3284 — one row for each model server

- **Date:** 2026-12-28
- **Decided by:** operator
- **Status:** in force
- **Question:** Some of the generic sentences for step 2 were not true in the code. Are the corrected ones right?
- **Decision:** Yes. Each model server has a row of its own with its address, and the buttons that opened one particular server leave Setup.
- **Why:** What was shown: each approved sentence beside the corrected one, with the reason.
- **Supersedes:** none

### rr-operator-3316-3 — three sentences of Setup

- **Date:** 2026-12-28
- **Decided by:** operator
- **Status:** in force
- **Question:** The local reviews found states in which an approved sentence is not true, or in which none was approved: the app cannot connect, although its login item is loaded; the models of an added server are all turned off in Pools; the person has disconnected. Are the new sentences right?
- **Decision:** Yes to all three, letter for letter. After a disconnect, step 1 says that nothing is connected yet and offers to connect.
- **Why:** What was shown: each sentence beside the state in which it is read.
- **Supersedes:** none

### rr-operator-3290 — Setup recommends Claude Code too

- **Date:** 2026-12-28
- **Decided by:** operator
- **Status:** partly superseded by rr-operator-3587
- **Question:** With the placeholder token, Claude Code started and answered from a local model in a terminal. May Setup and Sandboxes then recommend it beside Pi and OpenCode, and are the new sentences right?
- **Decision:** Yes, on one condition: the change is merged and Claude Code has answered when it was opened from the app. Until then the earlier sentences stay.
- **Why:** What was shown: each earlier sentence beside the new one. The condition was met on 2026-12-29, in one Linux virtual machine, with a local model and no account.
- **Supersedes:** rr-operator-3276, as far as Setup says that Claude Code does not work yet

### rr-setup-scan-1 — the scan's stops on a model server's name

- **Date:** 2026-12-29
- **Decided by:** arbiter
- **Status:** in force
- **Question:** `app/src-tauri/src/onboarding.rs` names a kind of model server that Setup can add: in a table, in a comment and in a test. The disclosure scan stops at these three lines. May they stay?
- **Decision:** Yes, for this branch only: three lines, each by its hash. They are answered in the local checks' own file and not under `docs/decisions/answered/`, because the class that stops them is a private one (t9/129). Any other line, or a changed one, still stops. The scan itself is not changed.
- **Why:** The name is a public product's, and the code on `main` has the same kind. By the operator's standing word the arbiter settles stops of this kind after reading each line.
- **Supersedes:** none

### rr-operator-3587 — how long a model's context must be

- **Date:** 2026-12-29
- **Decided by:** operator
- **Status:** in force
- **Question:** An agent can forget earlier parts of a session, or give no answer, when the model is loaded with a short context. May Setup's last step name a length, and may the text at the top of Sandboxes point there in place of "without further setup"?
- **Decision:** Yes to both sentences, letter for letter. A first form, which named one agent and its need, was not approved.
- **Why:** What was shown: the old and the new sentences. The length is the one that was enough in long test sessions with one agent and two local models.
- **Supersedes:** rr-operator-3290, as far as the sentence at the top of Sandboxes goes

### rr-operator-3595 — who gets the prompts without a local model

- **Date:** 2026-12-29
- **Decided by:** operator
- **Status:** in force
- **Question:** Without a local model, Setup's last step said that agents use hosted models. A provider answers only the built-in recipes that speak its form of the API, so with one kind of provider some agents get no answer. Is a corrected sentence right?
- **Decision:** Yes, letter for letter: an agent uses the hosted provider if it can, its prompts then go to that provider, and if it cannot, it may give no answer.
- **Why:** What was shown: the old and the new sentence. The new one also names who gets the prompts.
- **Supersedes:** rr-operator-3282, as far as the line of Setup's last step goes

### rr-setup-scan-2 — the scan's stops on two dated notes

- **Date:** 2026-12-29
- **Decided by:** arbiter
- **Status:** in force
- **Question:** Two closed phase documents, those of v1.0/phase-9 and v1.0/phase-10, each get a dated note that names a kind of model server. The disclosure scan stops at these two lines. May they stay?
- **Decision:** Yes, for this branch only: two lines, each by its hash, answered in the same way as in rr-setup-scan-1. Any other line, or a changed one, still stops. The scan itself is not changed.
- **Why:** The names are public products', and the goals that the notes stand under name them already. By the operator's standing word the arbiter settles stops of this kind after reading each line.
- **Supersedes:** none

### rr-setup-scan-3 — the scan's stop on a made-up recipe's name

- **Date:** 2026-12-29
- **Decided by:** arbiter
- **Status:** in force
- **Question:** `app/tests/jobs.test.ts` has a line with the name of a public product for a made-up recipe. The order of the launches is turned, so the line's two names change places, and the disclosure scan stops at the changed line. May it stay?
- **Decision:** Yes, for this branch only: one line, by its hash, answered in the same way as in rr-setup-scan-1. Any other line, or a changed one, still stops. The scan itself is not changed.
- **Why:** The line on `main` has the same two names, and the recipe is made up. By the operator's standing word the arbiter settles stops of this kind after reading each line.
- **Supersedes:** none
