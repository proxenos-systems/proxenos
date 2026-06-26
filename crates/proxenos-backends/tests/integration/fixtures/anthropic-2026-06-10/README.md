# Anthropic `/v1/models` capture (v1.0/phase-5, 5.3)

Real captures of the Anthropic native-API model list, used by the
`AnthropicAdapter` fixture parse + pagination-stitch tests (`anthropic.rs`,
`hosted_e2e.rs`). The hosted wiremock e2e otherwise runs on synthetic bodies; these
captures pin the mapping (`max_input_tokens` → `context_window`,
`capabilities.image_input.supported` → Vision) against the live schema and prove the
pagination stitch with a **real** continuation page.

## Why two pages

`/v1/models` is cursor-paginated. To force a genuine continuation (so the stitch test
isn't fiction), capture with a small `limit` so the first page reports
`"has_more": true` with a `last_id`, then fetch the next page via `after_id`.

## Capture commands

The model list contains **no secrets** — the key rides the request header, never the
response body — so the captured JSON is safe to commit verbatim (no redaction needed).

```sh
export ANTHROPIC_API_KEY=sk-ant-api03-...   # a real key (a low-limit/dedicated key is fine)

# Page 1 — small limit forces has_more=true + a last_id cursor.
curl -s "https://api.anthropic.com/v1/models?limit=1" \
  -H "x-api-key: $ANTHROPIC_API_KEY" \
  -H "anthropic-version: 2023-06-01" \
  | python3 -m json.tool > models-page1.json

# Read the cursor, then fetch the continuation page.
LAST_ID=$(python3 -c 'import json,sys; print(json.load(open("models-page1.json"))["last_id"])')
curl -s "https://api.anthropic.com/v1/models?limit=1&after_id=$LAST_ID" \
  -H "x-api-key: $ANTHROPIC_API_KEY" \
  -H "anthropic-version: 2023-06-01" \
  | python3 -m json.tool > models-page2.json
```

Expected: `models-page1.json` has `"has_more": true` + a `last_id`; `models-page2.json`
is a different model (the stitch). At least one model should carry
`capabilities.image_input.supported: true` and a `max_input_tokens` so the
context-window + Vision mapping is exercised against real data.
