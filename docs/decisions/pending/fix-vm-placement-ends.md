| Id | Date | Decision |
|---|---|---|
| rr-operator-host-network-1 | 2026-12-24 | Operator: `NetworkingMode::Host` is refused at create, on every platform and tier. [§](#rr-operator-host-network-1--host-networking-is-refused-at-create) |
| rr-operator-host-network-2 | 2026-12-24 | Spent. Operator: `CLAUDE.md`'s checklist gets one line on that refusal. |
| rr-operator-readme0181-1 | 2026-12-24 | Spent. Operator: the note at 0181 in the release-readiness README says that a create that goes on without a scope, with a warning, gives the VMM no swap limit either. |
| rr-operator-vmm-slices-1 | 2026-12-24 | Operator: the words in `invariants.md` on how long proxd waits for the session bus and systemd when it places a micro-VM and when it starts. [§](#rr-operator-vmm-slices-1--how-long-proxd-waits-for-systemd) |

### rr-operator-host-network-1 — host networking is refused at create

- **Date:** 2026-12-24
- **Decided by:** operator
- **Status:** in force
- **Question:** `NetworkingMode::Host` asks for the computer's own network. Only the Linux container backend refused it. The micro-VM backends never looked at it, so by their code such a sandbox starts without any network, and nobody is told. What does a create that asks for it get?
- **Decision:** A refusal (`bad_request`) at the registry's create door, on every platform and tier, before a tier is chosen, with a text that points to the network policy. The value stays in the wire format.
- **Why:** A sandbox on the computer's own network is to be avoided if possible, hence a strict rule. The mode could come back if another type of sandbox needs it.
- **Supersedes:** none

### rr-operator-vmm-slices-1 — how long proxd waits for systemd

- **Date:** 2026-12-24
- **Decided by:** operator
- **Status:** in force
- **Question:** proxd asks systemd over the session bus to place each micro-VM, and at startup to stop the slices that an earlier proxd left. What does a bus or a systemd that does not answer hold up, and for how long?
- **Decision:** The paragraph in `invariants.md` is approved word for word. A create opens its connection before it takes the lock that other creates need. The opening has 10 s, and so has each request to systemd; at most 4 threads open connections. The request that starts the scope is made under the lock, so one that gets no answer also holds up this user's other micro-VM creates for that time. At startup, when the micro-VM tier is offered, every surviving VMM that proxd can still identify is killed first; then the slices are stopped over one connection, up to the first stop that systemd does not answer. What is left waits for the next start, which stops the slices that are empty by then.
- **Why:** The operator gave no reason.
- **Supersedes:** none
