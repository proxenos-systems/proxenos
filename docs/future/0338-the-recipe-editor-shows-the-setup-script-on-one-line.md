# future/0338 — The recipe editor shows the setup script on one line, and it cannot be edited there

> **Status:** Open
> **Kind:** deferred-refinement
> **Blocking:** Not blocking. Nothing fails; a user cannot easily see what a recipe's setup does. The operator asked for
> the item on 2026-12-28.
> **Related:** `docs/architecture/harness-recipes.md` (how a setup command writes an agent's configuration),
> [future/0332](0332-should-proxenos-keep-secrets-out-of-recipes-or-warn.md) (the notes beside the same field)

## The gap

What Proxenos does for one agent stands in that agent's recipe, mostly in its setup command: a script that runs in the
sandbox at every launch, installs the agent where needed and, for an agent that reads a file, writes its configuration.
That is the right place, because a user can change it and another agent needs no change to Proxenos. But the app does not
make it easy to see:

- **One line:** the editor shows the whole script in a one-line field (`app/src/lib/panes/RecipesPane.svelte`).
- **Not editable:** a command with white space inside an argument, which every shipped setup command has, can only be
  kept or cleared (`argvField` in `app/src/lib/recipeDraft.ts`).
- **Not explained:** no comment in the shipped scripts tells the user which file a step writes, and why. In Pi's script
  the program that writes the files is itself one long line, so a field of several lines alone would not make it readable.

## Candidate fix

- A field of several lines that shows the script as it is and lets the user change it. A command that is a plain list of
  arguments keeps today's field.
- In each shipped script, a comment above each step: which file it writes, whether it replaces a file that is there, and
  why the agent needs it. Pi's program gets line breaks.

## What a design has to settle

- How the editor tells a script (`sh -c <script>`) from a plain list of arguments without reading shell text.
- The programs of Pi and Hermes stand between single quotes in the shell script, so a comment inside them can hold no
  apostrophe.
- A comment changes the shipped recipe. A stored recipe keeps its old script until its owner takes the new one.
- The screen is shown to the operator before it is built.

A field that lists configuration files with their contents was looked at and is not proposed: Pi's model list is fetched
at launch, and Hermes's file is made by its own installer (`docs/architecture/harness-recipes.md`).
