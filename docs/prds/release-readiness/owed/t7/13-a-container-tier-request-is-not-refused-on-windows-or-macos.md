# owed/release-readiness/t7/13 — A container-tier request is not refused on Windows or macOS
> **Status:** Fixed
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
> **Fixed:** PR #1014 (2026-12-22) — shipped: macOS and Windows refuse a request for the container
> tier as `unavailable`, whatever `allow_container` says, at the registry's create door and, for a
> recipe, at launch before anything is issued (`container_gate`, 83558b09); a request that names
> no kind gets the platform's own sandbox (`kind_request_on`); in the app, Require virtualized is
> on and cannot be turned off there (532d0d31); ADR 0038, `invariants.md`, `vm-backends.md` and
> `harness-recipes.md` say so; deviation: the refusal is in the shared registry and launch doors,
> not in the HCS and AVF backends; a stored container recipe can also be corrected in the app, not
> only registered again, and one can still be registered there and is refused at launch; the
> function that plans a recipe's mounts keeps its container rows for macOS and Windows, which no
> launch reaches; the app's box has no automated test; the refusal has not run live on Windows,
> where CI runs the tests of both doors; pins, one cited batch at bd5fec7d on macOS with its
> predictions frozen first, each a `discriminate-package` run read MET with 1 run, 1 failed: a
> missing kind read as the container (`917089f19f6ccc31`),
> `a_kind_left_out_decodes_to_the_platforms_own_sandbox`: `20261222-195040Z-58695-000000`; the
> platform ignored (`252039781dc0f1a8`), `kind_request_proto_round_trips_and_pins_tags`:
> `20261222-195100Z-61015-000000`; the key admits off Linux (`830a1fe70c3ab993`),
> `off_linux_a_native_create_refuses_whatever_the_key_says`: `20261222-195107Z-61692-000000`; the
> refusal's first wording (`e3ce3ef222b67276`),
> `off_linux_a_native_create_refuses_whatever_the_key_says`: `20261222-195219Z-66540-000000`; no
> gate at the create door (`e0bf43aef8691433`),
> `a_container_create_is_refused_before_the_backend_runs`: `20261222-195112Z-61939-000000`; no
> gate at the launch door (`5d5a336b919e898a`),
> `a_container_recipe_off_linux_refuses_before_any_mint_until_it_is_changed`:
> `20261222-195119Z-62372-000000`; a recipe with no kind stored as a container
> (`89849d11fbe776b5`), `a_recipe_with_no_kind_is_stored_as_the_platforms_own`:
> `20261222-195135Z-64559-000000`; the CLI shows it as a container (`0be1ab1106875c25`),
> `recipe_json_shows_a_kind_left_out_as_the_platforms_own`: `20261222-195149Z-65148-000000`;
> another wire code (`f3907ed8f2247d6a`), `sandbox_management_through_ipc`:
> `20261222-195204Z-65913-000000` (this test's macOS part never runs in CI); controls VIOLATED,
> every test passed: `20261222-195232Z-67351-000000`, `20261222-195239Z-67622-000000`,
> `20261222-195243Z-67949-000000`, `20261222-195246Z-68147-000000`,
> `20261222-195250Z-68364-000000`

**2026-12-27 (ADR 0039):** the container is a kind that does not exist now, on every platform. A
recipe stored with it can be listed and removed; it can no longer be corrected in the app, as the
text above says, nor saved or launched. Register it again.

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
