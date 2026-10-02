# Connecting apps to the local inference endpoint

proxd serves one inference endpoint on this machine that speaks both the OpenAI
and the Anthropic API. An app that can talk to either API can use every model
Proxenos routes to, without holding a single provider key: the backends on this
machine, your fleet's GPUs over the mesh, and the hosted providers you have
allowed.

This page covers apps running on the same machine as proxd. Sandboxed harnesses
don't use it; each sandbox gets its own inference channel
([`docs/architecture/endpoint.md`](../architecture/endpoint.md)). Apps on other
devices reach your models through the mesh, never through this listener (see
[Other devices](#other-devices)).

## Read this first: who can use it

The endpoint has **no caller authentication**. It listens on loopback only, and
it refuses browser pages, but any program running on this machine can use it.
That includes programs run by **other user accounts on the same machine**.
Anything that reaches it can:

- run prompts on your local backends and on your fleet's GPUs;
- spend money on any hosted provider that one of your aliases allows.

On a machine you share with other people, turn it off (Settings, or remove
`http_listen`). The audit log can't tell callers apart: every request through
this listener is recorded as `host-loopback`.

## Turn it on

- **The packaged app:** on by default at `127.0.0.1:8645`. Settings shows it
  and has the off switch.
- **proxd built from source:** off by default. Set `http_listen =
  "127.0.0.1:8645"` in `<state_dir>/config.toml`, or pass `--http-listen` /
  `PROXENOS_HTTP_LISTEN`. Only a loopback address is accepted; anything else
  stops proxd at startup.

Check it from a terminal:

```sh
curl http://127.0.0.1:8645/v1/models
```

## Point an app at it

| API | Base URL | API key |
|---|---|---|
| OpenAI-compatible | `http://127.0.0.1:8645/v1` | any non-empty string |
| Anthropic-compatible | `http://127.0.0.1:8645` (the SDK adds `/v1/messages`) | any non-empty string |

The key is only there because clients insist on sending one. proxd removes it
on arrival: it is never logged, never compared and never forwarded. Your real
provider keys stay in the credential broker and are attached per backend.

```python
from openai import OpenAI

client = OpenAI(base_url="http://127.0.0.1:8645/v1", api_key="unused")
reply = client.chat.completions.create(
    model="proxenos/default",
    messages=[{"role": "user", "content": "Hello"}],
)
```

```sh
ANTHROPIC_BASE_URL=http://127.0.0.1:8645 ANTHROPIC_API_KEY=unused my-anthropic-app
```

### Routes

| Route | What it does |
|---|---|
| `POST /v1/chat/completions` | OpenAI chat, streaming or not |
| `POST /v1/messages` | Anthropic messages, streaming or not |
| `GET /v1/models` | The model names you can ask for (below) |
| `POST /v1/embeddings` | Not supported; returns a typed error |
| `GET /healthz` | Liveness |

There is no translation between the two APIs. The local engines (oMLX, vLLM,
LM Studio, llama.cpp) are reachable through both. A hosted Anthropic model is
reachable only through `/v1/messages`, and a hosted OpenAI model only through
`/v1/chat/completions`. Asking for a model on the other API gets an error that
says so, never a converted request.

The request body passes through unchanged except for `model`, which proxd
rewrites to the backend's own name for the model it picked. So sampling
settings and backend-specific fields (for example vLLM's
`chat_template_kwargs`) reach the backend as you sent them. Streams pass
through as they arrive.

## Model names

`GET /v1/models` lists aliases first, then exact model names.

- **`proxenos/default`**: your best available model, with no size floor.
- **`proxenos/small`, `mid`, `large`, `frontier`**: size floors. They match only
  models you have classified, so on a fresh install they may match nothing.
- **Your own aliases** (for example `local/draft`), as you defined them.
- **Exact model names**, as each backend reports them. With fleet inference on
  (`[mesh] use_fleet_inference = true`), this includes the models served by
  other seats, routed over the mesh.

A hosted model is reachable only through an alias that allows hosted routing.
Asking for one by its exact name is refused, and the error names the alias
setting that would allow it.

A model whose only seat is offline still appears in the list. Asking for it
returns a `503` that names the seat; retry once it is back.

## What it refuses, and what to do instead

**A request with an `Origin` header gets a `403`.** Browsers send this header,
and so do the web views inside Electron and Tauri apps. The refusal is what
stops a web page you visit from using your models. To use the endpoint from:

- **a desktop app built on Electron or Tauri**, make the call from its native
  side (Electron's main process, Tauri's Rust side or its HTTP plugin), which
  sends no `Origin`;
- **a page in a browser**, run a small local server that serves the page and
  makes the API calls itself. Give that server the same two checks: refuse a
  foreign `Origin`, and refuse a `Host` that isn't its own loopback address.

**A request whose `Host` isn't a loopback address gets a `403`.** This is the
DNS-rebinding defence. It also refuses **Docker containers on this machine**,
because they reach the host as `host.docker.internal` (measured 2026-10-01). So
Open WebUI's Docker image can't connect; install it natively instead. See
[`future/0178`](../future/0178-docker-hosted-clients-cannot-reach-the-host-inference-listener.md).

**A request body over 64 MiB is refused**, with an error shaped for the API you
called.

## Other devices

The listener never accepts a connection from another machine, and there is no
setting that makes it. A phone or a laptop uses your models by joining the mesh
as a seat and pointing its apps at its own endpoint. The phone version of that
is planned in
[`future/0041`](../future/0041-phone-app-packaging-and-third-party-surfacing.md)
§3.
