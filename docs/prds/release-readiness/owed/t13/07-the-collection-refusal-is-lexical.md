# owed/release-readiness/t13/07 — the collection refusal is lexical

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** later-phase
> **Blocking:** after 1.0: A launch path spelled through a caller-side alias that is no link
> into the harness collection is not refused. The check is a safety rail against a mistaken path,
> not a boundary, until a launch-only principal exists (the item's trigger) (rr-owed-bulk-1117-1).
> **Filed:** 2026-10-19 — release-readiness T13 / 0268 PR 1 builder (the design's label `t13/04`; the operator's 2026-10-19 Q5 (b) answer)

## The gap

A recipe launch refuses any role's host path inside or containing the managed
harness collection (`harness_folder::check_supplied_paths`). The test is
lexical (`inside`: `.` dropped, `..` collapsed, ASCII case folded on
macOS/Windows), run against the collection's configured, bound and canonical
spellings, on the path as given and as resolved, so a collection-side alias
(`/home` ↔ `/var/home`) and a link on the supplied path are caught. A
CALLER-side spelling of the collection or of an ancestor that is no link is not:
the macOS `/System/Volumes/Data` firmlink spelling, a non-ASCII case or
normalization variant, a Windows 8.3 short name, a trailing dot or space, the
`\\.\` device prefix, an admin share, a `subst` drive.

## Bounds

Not a boundary today: raw create (`CreateSandbox`) checks no host path at all,
and the owner session that launches recipes also holds `sandbox_lifecycle_all`,
so the refusal is a safety rail against a mistaken launch path (a
home-directory workspace above all), not a defence against the session holder.

## The candidate fix

An identity test: compare each ancestor of the supplied path, by device +
inode (the file id on Windows), with the collection. It catches every alias
that resolves, at the cost of filesystem work per launch path; the
check-to-bind race remains (moot against the session holder).

## Trigger

A launch-only principal is built (the `RecipeLaunch` split the dispatch
anticipates), when the refusal becomes a boundary.
