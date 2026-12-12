# owed/release-readiness/t9/69 — the desktop ceremony composer's display limits

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** None (the arbiter's default; not an operator ruling, and the operator may set it)
> **Filed:** 2026-11-17 — rr-relay-inputs, from the fifth cross-model review of #862 and its fourth round's triage, on the arbiter's ruling rr-862-codex-delta5-triage-1; number assigned by proxenos-cf

Anchors: `release-readiness/beta-2` at `9fafe50d`; `app/src/lib/panes/FleetPane.svelte` as of #862's head.

## The gap

The desktop app's ceremony compose dialog can show a value that does not match the draft or the
daemon at that moment. None of these changes what is composed: Compose sends only the snapshot the
shown preview checked, never while a check is in flight, and the core re-validates against a fresh
baseline on save. The phone's diff is the gate. All four are display-only:

1. **An idle dialog's epoch can lag.** The preview is refreshed only on an edit, so if the daemon's
   installed epoch moves while the dialog sits open, the shown epoch is the older one. The request
   carries the fresh epoch.
2. **A save outlives a close.** Closing and reopening the dialog while a save is still running
   keeps the busy state, and when that save returns, the new dialog can show its "Wrote …" line or
   its error. The file holds the rows that save checked. (Editing the rows during a save, the
   certified review's case, is closed by #862's 5179f63b: the fields are disabled while a save
   runs. Close stays enabled, so this item stands.)
3. **A field still being typed in.** The name, address and region fields update the draft on
   `change`, so while one has focus with unsaved typing, the field can differ from the shown diff,
   and Compose can look enabled. A click sends only a snapshot the shown preview checked; whether
   pending typing commits before the click (the field's `change` on blur, which starts a check and
   refuses that click) was read, not run.
4. **The first check's button title.** Before the first preview reply, the disabled button's title
   says to fix validation errors while the dialog says "Loading the baseline…".

Each is present at `release-readiness/beta-2` (9fafe50d), from #65. The fourth's title condition
was rewritten by #862 (b57e4828, 0e505f42), which kept the behaviour. Items 2 to 4 are the fifth
round's findings, and item 1 is a known item from the fourth round's triage. Under the operator's
stop rule for #862 (rr-862-stop-rule-1), display-only findings are stated limits left to the
certified review.

## The fix, proposed

- 1: refresh the preview when the dialog regains focus, or on an interval while it is open.
- 2: disable Close while a save runs, or drop a save's result when the dialog has been reopened
  (a save sequence, like the preview's).
- 3: update the draft on `input` (each keystroke starts a check), or mark the dialog as editing
  while a field has focus with unsaved text.
- 4: title the button "checking the changes" whenever a check is in flight, the first one included.

Each changes what a person sees, so each needs the arbiter's line check, and the operator's
approval for any new string. The app has no component harness, so the wiring is read, not tested,
unless one is added.
