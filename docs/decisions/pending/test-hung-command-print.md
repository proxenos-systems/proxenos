| Id | Date | Decision |
|---|---|---|
| rr-1054-frame-2 | 2026-12-23 | Operator: a Firecracker guest sends a client's end to proxd as data, in the pull request that found the gap, and no new owed item is opened for it; the invariant's text is approved word for word. Arbiter: the format is not a cross-release promise, and which closes count as an end. [§](#rr-1054-frame-2--a-firecracker-guest-sends-a-clients-end-as-data) |

### rr-1054-frame-2 — a Firecracker guest sends a client's end as data

- **Date:** 2026-12-23
- **Decided by:** operator (the approach, that it lands now, and the normative text); arbiter (the plan's bounds and the rule for a close)
- **Status:** in force
- **Question:** Firecracker passes a guest's one-sided vsock shutdown on to nobody, so proxd never learned that a client in the sandbox had finished sending. The first fix for the SSH agent that stopped after 32 uses closed the whole connection once the client was gone. That could cut the end of an upload, and it left a client that had only finished sending without its answer. Is that second gap recorded as a new owed item, or fixed now?
- **Decision:** Fixed now, in the same pull request. On the three data ports the guest's relays send their bytes in length-marked pieces behind a greeting, and an empty piece is the end. proxd refuses a connection without the greeting. A connection that closes between two pieces has ended; one that closes inside a piece has failed, unless proxd had ended its own direction before. The format may change: both sides change together and the number in it goes up. A destination that ends first still ends both directions; that stays a stated limit.
- **Why:** Closing one owed item by opening another does not reduce what is owed, and the fix replaces the earlier workarounds instead of adding to them. A close between two pieces has to be an ordinary end, because Firecracker closes both directions when the destination ends first, and those connections would otherwise be audited as failed with zero bytes.
- **Supersedes:** none
