| Id | Date | Decision |
|---|---|---|
| rr-first-owner-1 | 2026-12-23 | Operator: only the account proxd runs as may become the owner of a new store, and a proxd that runs as SYSTEM gets no owner. [§](#rr-first-owner-1--who-may-own-a-new-store) |
| rr-pipe-name-1 | 2026-12-23 | Operator: a Windows pipe listener keeps its last instance open until the next one stands, and the invariants say so. [§](#rr-pipe-name-1--a-windows-pipe-listener-keeps-its-name) |
| rr-helper-stop-deadline-1 | 2026-12-23 | Operator: a stop request from proxd to the Windows helper gives up after 90 seconds, and the sandbox stays listed as active. [§](#rr-helper-stop-deadline-1--a-stop-request-to-the-windows-helper-gives-up) |
| rr-1051-tests-1 | 2026-12-23 | Operator: five tests that closed gortyn/phase-8 records cite may go, by name. [§](#rr-1051-tests-1--five-cited-tests-may-go) |
| rr-failed-create-stop-1 | 2026-12-23 | Operator: proxd goes on asking for the stop of a VM that a failed Windows create left, until the helper confirms it or proxd ends. [§](#rr-failed-create-stop-1--the-stop-after-a-failed-windows-create) |

### rr-pipe-name-1 — a Windows pipe listener keeps its name

- **Date:** 2026-12-23
- **Decided by:** operator
- **Status:** in force
- **Question:** When Windows cannot make the next pipe instance, proxd drops the one it has, and its client with it, and can lose the pipe's
  name to another account (`future/0262`). What should it do, and what do the invariants say?
- **Decision:** It keeps the instance it has, retries, and then serves the same client. The invariants' words for it are approved in two
  places: the host agent door's paragraph and the rule on Windows host IPC pipes.
- **Why:** The reasons shown: today the client is dropped and the name can be lost to another account.
- **Supersedes:** none

### rr-first-owner-1 — who may own a new store

- **Date:** 2026-12-23
- **Decided by:** operator
- **Status:** in force
- **Question:** The first account that connects to a new store becomes its owner, unless it is Windows' SYSTEM account (`future/0301`). Who
  may become the owner, and what about a proxd that itself runs as SYSTEM?
- **Decision:** Only the account that proxd itself runs as. Every other account is refused on an empty store. The `IdentityStore` trait gains
  `local_user`, which looks up and never creates. A proxd that runs as SYSTEM gets no owner until such a seat is designed
  (`future/0028`). The invariants' words for it are approved.
- **Why:** The reasons shown: on Linux and macOS nothing changes, since another account is already turned away there. For SYSTEM, the refusal
  can be opened later, and an owner once stored cannot be taken back.
- **Supersedes:** the operator's ruling of 2026-10-16 on W4 and W6 of the gortyn/phase-8 code security review (it has no ledger id).

### rr-helper-stop-deadline-1 — a stop request to the Windows helper gives up

- **Date:** 2026-12-23
- **Decided by:** operator
- **Status:** partly superseded by rr-operator-vm-stop-deadline-1
- **Question:** With rr-pipe-name-1 a request to the Windows helper waits while the helper cannot make its next pipe instance, where it used to
  end as an error. A request to stop a sandbox's VM then holds up every later stop of that sandbox. Should it give up?
- **Decision:** Yes, for a stop request alone: after 90 seconds, the connect included. An error comes back, the sandbox stays listed as active, and
  the stop can be tried again. Create and start requests get no deadline; `future/0090` stays open for them.
- **Why:** The reasons shown: the helper's own stop waits at most twice 30 seconds, so 90 seconds cuts no working stop short. A create that timed out
  could leave a VM that nobody tracks.
- **Supersedes:** none

### rr-1051-tests-1 — five cited tests may go

- **Date:** 2026-12-23
- **Decided by:** operator
- **Status:** in force
- **Question:** The change for rr-pipe-name-1 and rr-first-owner-1 removes five tests that closed gortyn/phase-8 records cite. May they go?
- **Decision:** Yes, by name: `local_system_first_on_an_empty_store_never_becomes_owner`, `local_system_racing_the_operator_never_becomes_owner`,
  `the_empty_slot_arm_retries_through_the_helper`, `a_failed_connect_stands_the_replacement_up_before_dropping_the_instance` and
  `a_failed_refill_after_a_connect_counts_the_client_it_drops`. The records keep their text and get one dated line for each.
- **Why:** The reasons shown: four rules are held by tests that run the code. The fifth rule is gone, since that client is no longer dropped.
- **Supersedes:** none

### rr-failed-create-stop-1 — the stop after a failed Windows create

- **Date:** 2026-12-23
- **Decided by:** operator
- **Status:** in force
- **Question:** A VM left by a create that failed before its row was written was asked to stop three times and then forgotten. With
  rr-helper-stop-deadline-1 a helper that does not answer leads there too. Should proxd go on asking, and may the sentence in invariants.md change?
- **Decision:** Yes. The stop is asked three times before the create's error returns, and after that in the background, 10 seconds apart and
  doubling to 300, until the helper confirms it or proxd ends. The sentence in invariants.md says so.
- **Why:** The operator gave no reasons of their own. On record: no sandbox is listed for such a VM, so nothing else can ask for its stop, and it
  could run on unnoticed; the change is small and in code that this work already changes.
- **Supersedes:** rr-hcs-rowless-stop-1 (in part: that the stop is asked at most three times)
