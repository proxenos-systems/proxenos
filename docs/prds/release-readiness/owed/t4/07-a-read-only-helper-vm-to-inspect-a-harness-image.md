# owed/release-readiness/t4/07 — A read-only helper VM to inspect or export a harness image
> **Status:** Owed
> **Kind:** deferred-feature
> **Owed-because:** later-phase
> **Blocking:** after 1.0: An operator cannot look inside an image whose recipe was removed, and
> looking otherwise means launching the recipe; the item records that a tool does not gate the
> release (rr-owed-bulk-1117-1).
> **Filed:** 2026-10-19 — the harness-image design session (unattended builder; operator rulings relayed by the coordinator)

## The gap

Nothing on the host mounts or parses a harness image (a design rule). Inspection is a launch of
the recipe's own sandbox VM (`recipe launch <id> --exec …`, or the app's terminal). That does
not reach an image whose recipe was removed (0268 R-8 keeps the file, unreachable), and it runs
the recipe's setup. The operator ruled (2026-10-19, with Q1) that a tool does not gate the
release and, if needed, is a helper VM that mounts the image read-only.

## Bounds

- Host browsing loss on AVF / Windows `Native` is accepted (Q1 ruling).
- Export/import today: launch the recipe with a workspace bind and copy inside the guest.

## Candidate fixes (unverified)

- `recipe inspect <id>` (name TBD): a proxd-owned VM attaches the image READ-ONLY only while no
  sandbox holds its lock, mounts it `ro,noload` (no journal replay, no write), and offers a
  shell or a copy-out to an operator-chosen folder. The only parser of the image is a throwaway
  guest kernel.
- Trigger: an operator needs to look inside an image without launching its recipe, or after the
  recipe was removed.

Source: the harness-image design session (release-readiness, 2026-10-19), Q2.
