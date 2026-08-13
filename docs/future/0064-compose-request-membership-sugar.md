# future/0064 — compose-request membership sugar: `--existing all`, `--drop`

> **Status:** Open
> **Kind:** deferred-refinement
> **Blocking:** Not blocking. Post-transition, the common ceremony is
> "same members, new ceiling/validity" — today that means one `--existing
> <uuid>` per member, eight times, pasted from the alias file. Two flags
> close the gap: `--existing all` (every member of `--installed`, keys
> verbatim — the validity-refresh idiom) and `--drop <uuid>` (all-except —
> the retirement idiom, which also composes the tombstone-correct shape
> by OMISSION rather than asking the operator to enumerate survivors).
> Both are pure composer convenience over the frozen v4 schema; the
> phone's diff + tombstones remain the gate. Recorded at the epoch-18
> close (gortyn/1.1 B4) where the eight-flag verbosity first bit.
