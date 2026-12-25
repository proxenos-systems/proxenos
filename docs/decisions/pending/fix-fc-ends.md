| Id | Date | Decision |
|---|---|---|
| rr-operator-fc-small-1 | 2026-12-24 | Operator: the words on what ends a micro-VM after proxd has stopped, on a read-only share of the user's SSH folder and on the guest images' hash; the start of a micro-VM gets a limit of 60 s. [§](#rr-operator-fc-small-1--micro-vms-after-proxd-and-a-read-only-share-of-the-ssh-folder) |
| rr-operator-fc-small-2 | 2026-12-24 | Operator: ten sentences follow `rr-operator-fc-small-1`: two lines of `CLAUDE.md`, five sentences of `invariants.md`, two of `.claude/rules/vm-backends.md`, and one of the threat model on what a share of the SSH folder gives away. [§](#rr-operator-fc-small-2--the-sentences-that-follow-the-startup-pass) |

### rr-operator-fc-small-1 — micro-VMs after proxd, and a read-only share of the SSH folder

- **Date:** 2026-12-24
- **Decided by:** operator
- **Status:** in force
- **Question:** Some normative sentences were wrong or silent. They said that a Firecracker process always survives proxd, and that no exit path leaves one behind; that rested on a trial in which no guest was running. A read-only share of the user's SSH folder got no warning, though the sandbox can read the private keys there. The guest images were called validated when they are unpacked, though the hash only decides whether to unpack again. And a create waited without a limit for Firecracker's answers. What do the texts say, and how long may a create wait?
- **Decision:** The new sentences in `invariants.md` and in the threat model are approved word for word, and so are dated notes in ADR 0023 and in the byzantion phase-8 and phase-9 PRDs, whose old text stays. A read-only share of the SSH folder gets a warning in the log and is never refused. A create waits at most 60 s for Firecracker's API as a whole. A record of the VMM in the state directory lets the next start find one whose create never finished.
- **Why:** The operator gave no reason. The reasons shown: the measurement of 2026-12-24 (`owed/release-readiness/t11/16`), and that whole live tests, a start included, take 1.7 to 8 s in CI.
- **Supersedes:** none

### rr-operator-fc-small-2 — the sentences that follow the startup pass

- **Date:** 2026-12-24
- **Decided by:** operator
- **Status:** in force
- **Question:** After `rr-operator-fc-small-1`, some sentences still said what held before, or less than the code does. Two lines of the checklist did not name the warning on a read-only share of the SSH folder and called the macOS guest image validated. Some sentences tied the startup pass to the micro-VM tier and to database rows, or took the reason `daemon_restart` as proof that a VMM had survived. The threat model no longer said why a share of the SSH folder matters. What do they say?
- **Decision:** The ten new sentences are approved word for word: two in `CLAUDE.md`, five in `invariants.md`, two in `.claude/rules/vm-backends.md` and one in the threat model.
- **Why:** The operator gave no reason. The reasons shown: the checklist must name the new warning; nothing checks the unpacked files later; the pass runs at every start and also reads the records; every row gets the reason `daemon_restart`; a record that cannot be written leaves the same gap; and the threat model should say why the share is a risk.
- **Supersedes:** none
