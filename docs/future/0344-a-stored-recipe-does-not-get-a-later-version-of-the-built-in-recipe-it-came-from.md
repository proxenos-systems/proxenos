# future/0344 — A stored recipe does not get a later version of the built-in recipe it came from

> **Status:** Open
> **Kind:** deferred-feature
> **Blocking:** Not blocking. An installation keeps the built-in recipes that it was first given, with their setup command, hosts and agent instructions.
> **Trigger:** the first release after one that people have installed that changes a built-in recipe.
> **Related:** [future/0152](0152-seeding-a-harness-that-releases-faster-than-proxd.md) (the pinned Hermes release, one
> case of this), [future/0214](0214-an-agent-learns-why-it-was-refused-only-when-its-repository-says-where-to-look.md)
> (the agent instructions), `owed/release-readiness/t4/23` (the wider question: built-in recipes that come or go, and
> where an edit is saved), `docs/architecture/harness-recipes.md`

## The gap

proxd stores a built-in recipe once per installation. After that the row is the user's, and an update of Proxenos does
not change it. The same holds for a recipe that `recipe register --harness` made. So a better setup command, a host that
an agent newly needs, or a corrected install command for the agent instructions reaches new installations only. Nothing
tells the user that their recipe is older than the one that this proxd ships.

Today's ways: edit the recipe by hand, or register the shipped one under another name and copy from it.

The default text of the agent instructions is not part of this: it is not stored in a recipe, so a new one reaches every
recipe that uses the default.

## A candidate

An update that shows the difference and asks. The recipe editor compares the stored recipe with the shipped one for the
same agent, shows each field that differs, and the user takes it or leaves it. Nothing changes without that yes, since a
difference can be the user's own edit. Open: how a stored recipe says which built-in recipe it came from.
