# future/0345 — Running sandboxes and recipes share one page, so what runs has only a small area

> **Status:** Open
> **Kind:** deferred-refinement
> **Blocking:** Not blocking. Everything can be reached; with many sandboxes a user scrolls in a small area. The
> operator asked for a design of two pages on 2026-12-30.
> **Related:** `docs/architecture/invariants.md` ("No layout-shifting UI"), `docs/architecture/app.md` (the launch
> surfaces), [future/0338](0338-the-recipe-editor-shows-the-setup-script-on-one-line.md) (the recipe editor)

## The gap

The app's Sandboxes page (`app/src/lib/panes/RecipesPane.svelte`) shows what is running, and below it the recipes. The
area of the running sandboxes has a fixed height, enough for three rows, and scrolls inside itself. With more than
three, a user has to scroll in a small box to find a sandbox, also in a tall window.

The fixed height is there for a reason. An area that grows with each sandbox would move the recipes below it, and an
element that is on the screen must not move. So the area stays as it is until the two parts have a page each.

## Candidate fix

Two pages: one for the running sandboxes, one for the recipes. The list of what runs can then use the height of the
window, and nothing stands below it that could move.

## What a design has to settle

- The names of the two pages. They are open.
- What the user sees after a launch. It begins at a recipe. Once it has begun, its progress or its error stands in a row
  among the running sandboxes, which is then the other page.
- Which of the two pages Setup leads to, and which one opens the terminal after a launch. Today both rules name the one
  page (`app/src/lib/panes/OnboardingPane.svelte`, `app/src/lib/launch.ts`).

The design comes first, with pictures. The operator sees the screens before anything is built.
