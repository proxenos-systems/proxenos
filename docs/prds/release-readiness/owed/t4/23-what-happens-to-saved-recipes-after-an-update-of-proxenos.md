# owed/release-readiness/t4/23 — What happens to saved recipes after an update of Proxenos

> **Status:** Owed
> **Kind:** design-input
> **Owed-because:** later-phase
> **Filed:** 2026-12-28 — the operator's question on how the built-in agents stay current; not a gate of the first release

## The gap

An update of Proxenos never changes a saved recipe, the built-in ones included. So a new setup, version or default for
`claude-code`, `pi` or `opencode` reaches new installs and new registrations only. What is so today:

- **A built-in recipe is written once.** Each has its own marker file in the state folder. A new one lands once on an
  existing install; one that the user removed does not come back. Rewriting stored ones was tried and taken out on
  2026-10-12, because it could give an install hosts that its user never chose (`harness-recipes.md`, "The seeded defaults").
- **One that a release drops stays.** `claude-code-local` is no longer built in, and an install that has it keeps it.
- **Built-in and own recipes lie in one table.** An edit changes the built-in one in place, under the same id. No column
  says that a recipe is built in or edited. Two enabled recipes cannot have the same name.
- **The agent's home belongs to the recipe's id** (`<collection>/<recipe id>/`). An edit keeps it. A recipe registered
  again has a new id and starts with an empty home: sign-in, settings and sessions stay behind in the old folder.
- **The agents differ.** The `claude-code` recipe, an old one too, brings Claude Code to npm's newest at every launch. Our
  Pi and OpenCode versions stand in the setup text, so an old recipe keeps the old ones.

## Bounds

Open questions, none decided:

- **Where does an edit go?** One example to weigh: built-in recipes stay apart and cannot be edited, and an edit is saved
  as the user's own copy. An update could then replace the built-in ones. But a copy has a new id, so an empty home, unless
  the home is shared or moved; and it no longer follows our changes. Editing in place, as today, keeps the home.
- **What becomes of recipes edited before such a change,** and of a built-in one that a release drops?
- **An "update available" button** changes a recipe only on a click. It must know that the recipe is an unedited one of
  ours: by a list of the content hashes that we shipped, or by a mark in the table. For an edited one: nothing, or a hint?
- **May new hosts or rights come with such an update,** and how does the user see them first?

## Candidate fix

None chosen. Related: `future/0344` (one candidate for the button: the editor shows what differs, and the user takes it or
leaves it), `future/0142` (two places to edit a recipe) and `future/0152` (an agent that releases faster than `proxd`).
