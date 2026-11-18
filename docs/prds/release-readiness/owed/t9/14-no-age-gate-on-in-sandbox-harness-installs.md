# owed/release-readiness/t9/14 — no minimum package age on installs a harness makes inside its sandbox
> **Status:** Owed
> **Kind:** design-input
> **Owed-because:** later-phase
> **Blocking:** after 1.0: A harness in a sandbox can install a package published minutes ago; the
> sandbox contains it, so this is defense in depth, and it needs its own design first (the item
> says so) (rr-owed-bulk-1117-1).
> **Filed:** 2026-10-21 — rr-advisories builder (advisories signed-autofix PR), from the advisories lane's rework list

## The gap

The package-age rule (3 days in every ecosystem, operator ruling 2026-10-21) now covers the repo's
own resolves: bun through `app/bunfig.toml`, Cargo through the CI lock check. A harness running in a
sandbox can install packages too (npm, pip, cargo and others, through the egress proxy), and nothing
applies a minimum age there.

## Bounds

The sandbox is the containment for what a harness installs; this is defense in depth, not a
boundary. A harness's own outbound choices are its own, so any gate here is a recipe or image
default the user can see and change, never a silent rewrite of a request.

## Candidate fixes

A recipe-level default (for example `NPM_CONFIG_MIN_RELEASE_AGE`-style settings or a bunfig in the
harness image where the package manager supports one), or an egress-side policy. Each needs its own
design with the warrant questions first.
