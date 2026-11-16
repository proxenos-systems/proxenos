# owed/release-readiness/t13/93 — Rebuilding a mesh is leave, then join, on every machine

> **Status:** Owed
> **Kind:** deferred-feature
> **Owed-because:** later-phase
> **Blocking:** No (the operator's word, rr-join-rebuild-1, 2026-11-14): it does not block public
> release.
> **Filed:** 2026-11-14 — proxenos-cf, on the operator's ruling rr-join-rebuild-1 (relayed by
> rr-arbiter-session); number assigned by proxenos-cf

## The limit

The operator ruled on 2026-11-14 (paraphrased) that a machine which already trusts a root keeps
refusing a join for a DIFFERENT root, so a rebuilt mesh is "leave, then join" on each machine.
That is the join-ceremony design's behaviour as planned (its PRD on the join design branch: the
reverse step, and the refusal to replace an installed root), kept by the ruling. The reason given
with the question: a join always starts from a clean state and never mixes two meshes' files.

The cost is ergonomic: after a root is lost or rebuilt, a person runs two commands on every
machine, in order, and a machine that is missed keeps trusting the old root (and refusing the new
one) until someone does.

## What is owed

A UX item to CONSIDER with the restore and rebuild work, not a commitment to build: whether a
one-command rebuild (leave the old root and join the new one as one confirmed step) can keep the
clean-state property. It returns as a plan with a Warrant if it is taken up.
Close when that work decides it: built, or recorded as declined with the reason.

## Related

- `future/0069` (the on-device restore drill), `future/0062` (the baseline safety copy: losing
  the record without losing the root forces a full re-enrollment), `future/0035` (seed escrow
  recovery): the restore and rebuild work this item is weighed with.
- The join-ceremony design (the join step and its reverse step). The join-owned settings file
  (to be `<state_dir>/join.toml`, rr-join-p1-d-1; its normative wording approved by name,
  rr-join-p1-approve-1, and landing with its build): the reverse step deletes it and the next
  join writes it.
