# OpenRouter `/models` capture (v1.0/phase-5, 5.3)

A real capture of the OpenRouter catalog, used by the `OpenAiCompatibleAdapter`
fixture parse test (`openai_compatible.rs`). It is both the **enrichment** fixture
(pricing strings → cost vectors, `context_length`, `architecture.modality`) and the
**scale** fixture (~300 models — the catalog the `model_filter` exists for).

## Capture command

The `/models` list contains **no secrets** (it's a public catalog; the Bearer key, if
sent, rides the request header). Safe to commit verbatim.

```sh
export OPENROUTER_API_KEY=sk-or-v1-...   # optional for /models, but matches the probe path

curl -s "https://openrouter.ai/api/v1/models" \
  -H "Authorization: Bearer $OPENROUTER_API_KEY" \
  | python3 -m json.tool > models.json
```

Expected: a `data[]` of ~300 entries. The fixture should contain at least one **priced**
model (`pricing.prompt`/`completion` non-zero strings), at least one **free** model
(`pricing.prompt: "0"`, often an `id` ending `:free`), and a model whose
`architecture.modality` indicates image input (e.g. `"text+image->text"`) so the
modality mapping is exercised against real values.
