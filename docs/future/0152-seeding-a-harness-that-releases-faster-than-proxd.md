# future/0152 — Seeding a harness that releases faster than proxd (Hermes)

> **Status:** Open
> **Kind:** design-input
> **Blocking:** Not blocking; `hermes` is registerable and not seeded (the
> decision recorded in `harness-recipes.md` §Hermes Agent, 2026-09-24). Hermes
> is likely to be a major integration once Proxenos ships, so how it is seeded
> needs designing before it is seeded. The recipe pins a release tag compiled
> into proxd (`HERMES_GIT_TAG`), and Hermes publishes dated releases every few
> days — v0.21.5 (`v2026.9.24`) appeared during the demo, three days after
> the pinned v0.21.4. A seeded row never changes after it is stored (the
> reseed generations were removed, release-readiness F3), so under today's
> machinery a Hermes bump is a proxd release and a live re-validation that
> reaches fresh installs and new registrations only. An existing install gets
> it only through a targeted migration in that release, or a remove and
> re-register. proxd's startup WARN names stored wildcard egress rows only,
> never a stale pin.
> **Trigger:** planning the first release that seeds `hermes`, or any second
> seeded harness with a release cadence faster than proxd's.
> **Related:** [future/0015](0015-recipe-base-image-layering.md) (a pre-baked
> harness layer), [future/0141](0141-a-recipe-launch-asks-for-two-folders.md)
> (who owns the harness folder the install lives in),
> [future/0115](0115-model-listing-metadata-for-client-side-selection.md)
> (model metadata), `harness-recipes.md` §The seeded defaults.

## What the demo established about the pin

- **The pin is the right default.** The tag's own `scripts/install.sh` runs,
  not the website's, which already differed from the tag's copy on the day it
  was pinned. Upstream moving mid-demo changed nothing for the demo.
- **The pin does not upgrade anyone.** The setup installs only
  `if [ ! -x /harness/.local/bin/hermes ]`, so a harness folder that already
  holds a Hermes keeps it forever: bumping `HERMES_GIT_TAG` reaches only cold
  folders. A seed that bumps must also re-install on a version mismatch.
- **The install is version-coupled.** It runs `install.sh --stage venv
  python-deps config path` to get around an upstream bug (`check_cxx_compiler`
  under `set -e` aborts the one-command install); a later release may rename
  stages or fix the bug, so each bump needs a real cold install to validate.
- **Tags are mutable.** A pin by tag trusts GitHub and the upstream
  maintainers not to move it; a commit SHA does not.

## A second blocker: the model floor

A seeded brokered recipe uses `proxenos/default` (`AliasTarget::Any`) so it
works with whatever the operator has. Hermes refuses a context window under
64K and needs native tool calls, and `proxenos/default` promises neither. A
seeded `hermes` that routes to a small model fails at startup — which breaks
the seeded-recipe rule ("a seeded recipe must work out of box"). Seeding needs
an alias or class that promises a floor (context length, tool calling), and
routing does not model context length today.

## Options

1. **Compiled-in pin, bumped per proxd release** — today's mechanism, plus a
   version marker in the harness folder so setup re-installs on a mismatch.
   Reproducible; the project owns the cadence (the future/0015 §1 argument);
   Hermes users wait for a proxd release.
2. **The pin as recipe data**: the seed carries a default ref (tag + commit
   SHA + the install script's SHA-256), and the operator can move it
   (`recipe update --harness-ref`, or the app) without a proxd release.
   Decouples the cadences; the operator owns freshness for a bumped recipe.
3. **Track upstream at launch** — install the latest release. Always fresh,
   never reproducible, and a compromised release runs at the next launch. The
   blast radius is the sandbox (egress allow-list, brokered agent, grants),
   which is the containment argument for it, not a reason to prefer it.
4. **Pre-bake Hermes into a harness layer** (future/0015 §1): no install at
   launch, a bump is an image rebuild, the image digest is the pin.

A leaning, not a decision: (2) with the commit-SHA pin and a version-marker
re-install, because it keeps the pin reproducible while letting a Hermes
release reach operators between proxd releases. The model floor is needed
under every option.
