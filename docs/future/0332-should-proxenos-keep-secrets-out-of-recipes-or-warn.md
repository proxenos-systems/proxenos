# future/0332 — Should Proxenos keep secrets out of recipes, or warn about them?

> **Status:** Open
> **Kind:** design-input
> **Blocking:** Not blocking. An open question. Putting a secret into a sandbox is the owner's decision, like pasting it
> into that sandbox's terminal (rr-operator-threat-model-1's page says so to users). Trigger: a recipe is shared or
> exported, somebody other than the owner may read recipes, or a tester pastes a key into one.
> **Related:** [future/0145](0145-a-brokered-recipe-cannot-carry-a-tool-credential.md) and
> [future/0256](0256-an-unmodified-cli-in-a-sandbox-cannot-use-a-brokered-credential.md) (credentials for a harness's
> tools), [future/0257](0257-a-sandboxed-harness-has-no-typed-tool-that-can-use-a-brokered-credential.md) (typed tools),
> `docs/architecture/harness-recipes.md`

## The question

The operator left it open (2026-12-24) whether Proxenos should do something against secrets in recipes. There are two
cases, and they need not get the same answer.

## Case 1: a credential named in the recipe

The owner enrolls a credential and names it in the recipe (`credential_handles`). The recipe stores its id, the
operation and the name of the environment variable, never the secret. The secret goes into the sandbox at launch, and
every program there can read it. The secret itself stays in the operating system's keychain.

## Case 2: a secret typed as plain text

`extra_env`, `setup_command` and `entrypoint` take free text (`crates/proxenos-recipes/src/types.rs`). A key that is
typed there is stored as it is:

- **In the recipe's row** in `state.db`, until the text is edited out or the recipe is removed.
- **For `extra_env`, also in the rows of older sandboxes:** a new sandbox's row holds none of its values, but a row from
  before that change (2026-12-25) still holds what it had. Destroying the sandbox or removing the recipe does not
  remove that row.
- **Wherever a recipe is shown:** `recipe list`, `recipe get` and the app's editor give the whole text to a caller that
  may manage recipes.

**What is checked today:** the names in `extra_env` must not be empty or repeated; no value and no command is looked at.
Two rules are near it. An endpoint address with a user name or password is refused at register and at update. And an
`extra_env` value for the endpoint's own API key variable does not reach the sandbox; it is still stored, and nothing
says that it was left out.

**What the app says:** since 2026-12-25 its recipe editor shows two fixed notes, beside the entrypoint and setup command
and beside the extra environment. They ask for no passwords or keys there and say that the text is saved as plain text.
Still open: recipes that are stored already, and a recipe that another program registers with proxd, where nobody sees
the notes.

## The choices, for each case

- **Nothing:** it stays the owner's decision, and the guide says which way keeps the secret out of the recipe.
- **A warning** when a recipe is registered or edited, in the app and on the command line.
- **A refusal** at the same place. For case 1 that would end the recipes that call a provider directly and the
  interactive Claude Code recipe, which need the key inside.

## What a design has to settle

- What a warning or a refusal in case 2 goes by. Recognising a secret in free text would be a hand-written scanner, and
  that needs the operator's approval before any work on it. It would also miss some keys and flag other text.
- Without a scanner: whether the app's fixed notes are enough, or the owner can also set a mark on a value.
- What happens to recipes that are stored already.
