# future/0071 — the auto-refresh ladder defaults to Off, not 10 s

> **Status:** Open
> **Kind:** defect
> **Severity:** low
> **Blocking:** **Gate BETA** of the release-readiness PRD
> (docs/prds/release-readiness/README.md, hoisted 2026-10-06). `loadRefreshMs`
> (`app/src/lib/settings.svelte.ts`) reads the persisted cadence with
> `Number(localStorage.getItem(REFRESH_MS_KEY))` and accepts any value present
> in `REFRESH_OPTIONS`. `Number(null)` is `0`, and `0` IS a ladder entry — the
> "Off" option — so an ABSENT key resolves to Off rather than falling through to
> `DEFAULT_REFRESH_MS`. The comment directly above the return says the opposite
> ("anything else (absent, stale, garbage) falls back to the default"), which is
> how it survived: the intent is stated, just not implemented. Effect: on a
> fresh profile the Pools, Credentials and Recipes panes never auto-refresh
> until the operator visits Settings and picks a cadence, and the picker shows
> "Off" as though they had chosen it. Fix is one line — check for the key's
> presence before coercing, e.g. read the raw string first and fall back when it
> is `null` — plus deciding whether existing profiles that legitimately chose
> Off should be preserved (they should: only an absent key is ambiguous). Found
> while planning the Grants pane (gortyn/1.1), which deliberately does not poll
> at all and so is unaffected; fixing it inside an app-pane commit would have
> been a drive-by change to three other panes' runtime behaviour.
