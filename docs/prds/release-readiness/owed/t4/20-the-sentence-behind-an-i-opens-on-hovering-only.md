# owed/release-readiness/t4/20 — The sentence behind an (i) in the desktop app opens on hovering only
> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** later-phase
> **Filed:** 2026-12-27 — the operator's look at the Grants pane for future/0102; older than that change

## The gap

The (i) glyph (`app/src/lib/Info.svelte`) keeps its sentence in `title` and in `aria-label`. The
sentence shows when a mouse rests on the glyph. With the keyboard the glyph takes the focus and
gets a ring, but the sentence does not open, and a tap does not open it either. So a person who
sees the screen and uses only the keyboard cannot read it.

## Bounds

- Every (i) and every warning glyph of that component, in eight files under `app/src/lib/panes/`.
- What the Grants pane's glyphs say about one machine also stands in plain sight, in the notes
  under its table. The sentences at its headings and in its reference table do not.
- That a screen reader reads the sentence is concluded from the label: nobody has listened to it
  with VoiceOver, and no test holds that the sentence is in the label.

## Candidate fix

Unverified: the component shows its sentence on focus and on a tap too, closes it with Escape, and
moves nothing around it. A test holds the label, and somebody listens to it once with VoiceOver.

**Update, 2026-12-31: the cure is in; VoiceOver is left.** With the change that adds this note, the
sentence also opens in a bubble: when Tab reaches the glyph, on Enter or Space, and on a click (a
tap on a touch screen was not tried). It closes on Escape, when the focus leaves the glyph, and when
the glyph scrolls out of sight. A limit: in a test page it stayed open with the glyph 2 px past the
right or the bottom edge of a small pane's inner area, by reading under its scroll bar; further out
was not tried. The bubble lies over the page, so nothing moves. The label is as before, and
`app/tests/infoBubble.test.ts` holds it, with what opens and closes the bubble. No test holds that
the component uses that code. The item stays Owed for one thing: nobody has listened to a glyph with
VoiceOver yet.
