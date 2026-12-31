| Id | Date | Decision |
|---|---|---|
| rr-operator-3277 | 2026-12-28 | Operator: owed `release-readiness/t7/18` moves from after 1.0 to before the first release: Setup says before the launch that a Linux computer has no KVM. [§](#rr-operator-3277--setup-says-before-the-launch-that-a-linux-computer-has-no-kvm) |
| rr-operator-3288 | 2026-12-28 | Operator: owed `release-readiness/t9/100` is split. On a relay's door the two behaviours of the QUIC library are fixed before that relay serves outsiders; on seats and coordinators they are accepted, as `t9/186`. [§](#rr-operator-3288--the-librarys-path-probes-are-fixed-on-the-door-and-accepted-elsewhere) |
| rr-operator-3649 | 2026-12-30 | Operator: `t8/08` closes as Accepted, without code. [§](#rr-operator-3649--t808-closes-without-code) |
| rr-operator-3657-2 | 2026-12-30 | Spent. Operator: approved, word for word, how the split of rr-operator-3288 reads elsewhere: in the security posture statement one row for the door and one for the other endpoints, with its introduction, and "fixed or accepted there" in its second paragraph; in ADR 0028's door amendment, rule 5, the last bracket. |
| rr-operator-3675 | 2026-12-30 | Spent. Operator: approved, word for word, texts that catch up with what is built: the invariants say that every backend, not both, ties the inference channel to the recipe's target, and that `bun audit` also runs in the release workflow at a tag, where a finding stops the release; and dated notes stand in the release-readiness plan at REL-4 and t13/108. |
| rr-operator-3686 | 2026-12-31 | Operator: the security posture statement names accepted items beside the open ones, and its upkeep keeps their rows. [§](#rr-operator-3686--the-security-posture-statement-keeps-accepted-items) |
| rr-operator-3705 | 2026-12-31 | Operator: the acceptance of `t9/186` holds for the coordinator of a hosted relay too, and the security posture statement says who can use it there. [§](#rr-operator-3705--the-acceptance-of-t9186-holds-for-a-hosted-relays-coordinator) |
| rr-operator-3781-1 | 2026-12-31 | Operator: approved, word for word, corrections in the invariants and the security posture statement, a row there for `t9/190`, and in the version rules how a failed bundle build is run again. [§](#rr-operator-3781-1--a-row-for-t9190-and-how-a-failed-bundle-build-is-run-again) |

### rr-operator-3277 — Setup says before the launch that a Linux computer has no KVM

- **Date:** 2026-12-28
- **Decided by:** operator
- **Status:** in force
- **Question:** On a Linux computer without KVM no sandbox can run, and its user learns that only from a failed launch. Must Setup say it before the launch, and by when? Owed `release-readiness/t7/18` was set for after 1.0.
- **Decision:** Yes, before the first release.
- **Why:** The reasons shown: since t7/18 was set for after 1.0, the Linux container option was removed, so such a computer has no sandbox at all.
- **Supersedes:** rr-owed-bulk-1117-1 (in part: t7/18's gate)

### rr-operator-3288 — the library's path probes are fixed on the door and accepted elsewhere

- **Date:** 2026-12-28
- **Decided by:** operator
- **Status:** in force
- **Question:** Owed `release-readiness/t9/100` holds two behaviours of the QUIC library on every endpoint: a peer that has completed the handshake can make the endpoint send path probes to addresses that the peer names, and it learns the machine's interface addresses. May the item be split into the relay's door and the rest, what does each part hold up, and may `t8/13` say that a direct dialer which a seat then refuses may start probes too?
- **Decision:** Yes. The door's part stays owed, at medium: it is fixed before a relay that serves outsiders turns its door on, and before the public store release if the phone uses the door. The part of seats and coordinators becomes `t9/186`, accepted, at moderate, and holds up nothing. The sentence goes into `t8/13`.
- **Why:** The reasons shown: two machines need both behaviours to find a direct path to each other, the door needs neither, and the library has no switch for them.
- **Supersedes:** rr-door-transport-defaults-1 (in part: that t9/100 records both behaviours on every endpoint, and that its gate for the public store release is still to be set)

### rr-operator-3649 — t8/08 closes without code

- **Date:** 2026-12-30
- **Decided by:** operator
- **Status:** in force
- **Question:** After the trace of the voucher refresh, does a seat whose clock runs ahead need a fix, or is `owed/release-readiness/t8/08` accepted as it is?
- **Decision:** Accepted, no code.
- **Why:** The reasons shown: the refresh timer never reads the seat's clock and the service sets the expiry; on that seat the refresh came about 5 seconds earlier each day, and about 6 days are left at each refresh.
- **Supersedes:** none

### rr-operator-3686 — the security posture statement keeps accepted items

- **Date:** 2026-12-31
- **Decided by:** operator
- **Status:** in force
- **Question:** Some items in the security posture statement are accepted now and no longer open. The statement spoke of open items alone, and its upkeep would have taken the rows of accepted ones out at the next edit. May it name both, and may the release guide's lock check by hand use the pinned `bun` in place of whatever the computer has?
- **Decision:** Yes to both, word for word. The statement names every known security item that is still open, or accepted as it is; steps 2 and 3 of its upkeep read items whose status is `Open`, `Owed` or `Accepted`; the row of `t9/180` also names rr-operator-3651. In the release guide, section 1, the lock check takes the pinned `bun` into a throwaway folder.
- **Why:** The reasons shown: the rows of accepted items stay by the operator's own decisions, and the check by hand then uses the same `bun` as the release.
- **Supersedes:** none

### rr-operator-3705 — the acceptance of t9/186 holds for a hosted relay's coordinator

- **Date:** 2026-12-31
- **Decided by:** operator
- **Status:** in force
- **Question:** rr-operator-3288 accepts the library's path probes on seats and coordinators. On a hosted relay the coordinator serves many meshes, so a member of any of them can use it, and a stranger too while a mesh's place waits for its first list. Does the acceptance stand there?
- **Decision:** Yes. The security posture statement's row and `t9/186` say who can use it there.
- **Why:** The reasons shown: two machines need both behaviours to find a direct path, and the library has no switch; the packets are small, the coordinator's limits on sessions hold for these peers too, and it touches the relay's machine, not a seat.
- **Supersedes:** none

### rr-operator-3781-1 — a row for t9/190, and how a failed bundle build is run again

- **Date:** 2026-12-31
- **Decided by:** operator
- **Status:** in force
- **Question:** May five places be corrected, one in the invariants (how the backends tie the inference channel to the recipe) and four in the security posture statement; may its upkeep keep the row of a fixed item that names a limit that stays; does it get a row for `t9/190`, a machine that cannot be removed with the phone alone; and may the version rules say that a failed bundle build is run again whole, not with `--failed`?
- **Decision:** Yes to all, word for word. The row of `t9/190` also says that removing a machine with the phone alone is planned.
- **Why:** The reasons shown: the corrected places said something untrue or named the wrong item; a fixed item's row can name a limit that stays, as that of `t9/51` does; a lost machine that stays trusted is neither denial of service nor address disclosure, so the statement's own rule asks for the row; and the bundle jobs refuse sources of an earlier attempt, so the old advice leads to a stop.
- **Supersedes:** none
