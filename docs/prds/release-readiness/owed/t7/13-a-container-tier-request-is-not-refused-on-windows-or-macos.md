# owed/release-readiness/t7/13 — A container-tier request is not refused on Windows or macOS
> **Status:** Owed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** later-phase
> **Blocking:** Gate RELEASE (T7; REL-9): On macOS and Windows the CLI, the app and a stored
> recipe accept and show a container tier that selects nothing: the same VM runs. The error is in
> the safe direction, but it misstates what runs, and the fix is a typed refusal that also refuses
> stored container-tier rows until re-registered, a behaviour change that is cheaper before the
> first stable release than after it. macOS beta testers can meet it at BETA without harm
> (rr-owed-gates-1117-1).
> **Filed:** 2026-10-20 — the harness-image build (PR A), on the operator's ruling the same day while ruling the build's T7f merge text (paraphrased: refuse the container tier on Windows, and do the same on macOS, which has no containers by default either; a follow-up, not this build)

## The gap

Neither Windows nor macOS has a container backend: on both, a `--tier container` (`--kind native`)
request runs the platform VM, the same HCS Linux UVM or AVF VM as `--tier virtualized`. ADR 0038
(T7f) left one difference on Windows, the harness role's managed folder on `Native`, and the
harness image removed it (both HCS kinds now take the recipe's image). So the tier choice on those
platforms selects nothing, yet a stored recipe, the CLI and the app still accept and display it,
which misstates what runs.

## The fix (plan first)

- A typed refusal of the container tier at the HCS and AVF create doors (and the matching CLI/app
  wording).
- An ADR 0038 amendment covering its "the key is inert off Linux" and "`--tier container` restores
  the managed folder" text.
- The Windows and AVF sections of `docs/architecture/invariants.md` and the runbook
  (`docs/architecture/harness-recipes.md`).
- Stored container-tier rows on those seats: refused at launch until re-registered, as ADR 0038
  already does for Linux rows without the key.
