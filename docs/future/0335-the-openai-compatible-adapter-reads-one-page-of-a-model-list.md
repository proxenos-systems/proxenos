# future/0335 — The OpenAI-compatible adapter reads one page of a model list and knows one sign of a cut one

> **Status:** Open
> **Kind:** defect
> **Severity:** low
> **Blocking:** None.
> **Trigger:** a provider or gateway that sends its model list in pages is to be used through this kind of backend.
> **Related:** `docs/architecture/backends.md` (`OpenAiCompatibleAdapter`), `docs/architecture/invariants.md` (the
> destructive-empty rule)

## The gap

The adapter asks for `{endpoint}/models` once and follows no pages. That has two costs:

- **A list cut under another sign still removes pools.** The adapter reads `has_more` alone. When a provider announces
  more pages in another way, such as a `next` link, a `next_page_token` or a `Link` header, the first page counts as the
  whole list, and the reconcile removes every pool that it does not name. This is as old as the adapter. No provider that
  does this has been seen; the gap is read from the code.
- **A provider that sends `has_more: true` can't be used.** Since PR #1142 that answer fails the probe, so no pool is
  removed, but the backend stays unreachable until the provider sends its whole list. An example is a gateway that passes
  on Anthropic's model list: the adapter asks for the largest page only at Anthropic's own address.

## Candidate fix (not designed)

Follow the pages where the way to the next one is known, with the same limits as `AnthropicAdapter`: a cursor that does
not advance is an error, and so is a list of more than a fixed number of pages. Which signs count as "more pages" for a
provider that Proxenos does not know is the open question.

The fix also adds this adapter's rule to the destructive-empty bullet in `invariants.md`.
