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
[Other devices](#other-devices)). For a chat UI in the browser, see
[Open WebUI](#a-chat-ui-in-the-browser-open-webui).

## Read this first: who can use it

The endpoint listens on loopback only, refuses browser pages, and asks for
**a key**. proxd makes the key and keeps it in a file that only your account can
read (`http-listen.key` in the state directory). So your own programs can use
the endpoint, and other accounts on this machine cannot, unless you give them
the key. Whoever has the key can:

- run prompts on your local backends and on your fleet's GPUs;
- spend money on any hosted provider that one of your aliases allows.

The key does not stop programs that run as you, or an administrator. If it may
have leaked, make a new one (Settings, or `proxd http-key renew`) and restart
the daemon. You can turn the check off (Settings, or
`http_listen_require_key = false` in `config.toml`); then every account on this
machine can do the above. The audit log can't tell callers apart: every request
through this listener is recorded as `host-loopback`.

## Turn it on

- **The packaged app:** on by default at `127.0.0.1:8645`. Settings shows it
  and has the off switch.
- **proxd built from source:** off by default. Set `http_listen =
  "127.0.0.1:8645"` in `<state_dir>/config.toml`, or pass `--http-listen` /
  `PROXENOS_HTTP_LISTEN`. Only a loopback address is accepted; anything else
  stops proxd at startup.

Check it from a terminal:

```sh
curl -H @<(proxd http-key --header) http://127.0.0.1:8645/v1/models
```

This works in bash and zsh. Don't type the key into a command: other accounts
can see a command's arguments. A `401` means that the key is missing or wrong.
`GET /healthz` needs none.

The packaged app doesn't put `proxd` on your `PATH`. Copy the key in Settings,
or write the full path in place of `proxd` in the commands on this page:

- **Mac:** `/Applications/Proxenos.app/Contents/MacOS/proxd`, if the app is in
  Applications.
- **Linux:** `~/.local/share/proxenos/bin/proxd`, or under `$XDG_DATA_HOME` if
  you set that. The app puts it there when you turn on launch at login.

## Point an app at it

| API | Base URL | API key |
|---|---|---|
| OpenAI-compatible | `http://127.0.0.1:8645/v1` | the endpoint's key |
| Anthropic-compatible | `http://127.0.0.1:8645` (the SDK adds `/v1/messages`) | the endpoint's key |

Copy the key in Settings, or run `proxd http-key`. proxd compares it and removes
it on arrival: it is never logged and never forwarded. Your real provider keys
stay in the credential broker and are attached per backend.

For this Python program, set the key in the terminal that starts it:
`export PROXENOS_KEY="$(proxd http-key)"`.

```python
import os

from openai import OpenAI

client = OpenAI(
    base_url="http://127.0.0.1:8645/v1",
    api_key=os.environ["PROXENOS_KEY"],
)
reply = client.chat.completions.create(
    model="proxenos/default",
    messages=[{"role": "user", "content": "Hello"}],
)
```

```sh
ANTHROPIC_BASE_URL=http://127.0.0.1:8645 ANTHROPIC_API_KEY="$(proxd http-key)" my-anthropic-app
```

### Routes

| Route | What it does |
|---|---|
| `POST /v1/chat/completions` | OpenAI chat, streaming or not |
| `POST /v1/messages` | Anthropic messages, streaming or not |
| `GET /v1/models` | The model names you can ask for (below) |
| `POST /v1/embeddings` | Not supported; returns a typed error |
| `GET /healthz` | Liveness; needs no key |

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

The same names work in a sandbox, over its own channel. Pi and OpenCode,
started from their built-in recipes, ask for `proxenos/default` if nothing
else is set. A default model that you saved in Pi, or a project's own settings
(for example `.pi/settings.json` or `opencode.json`), can name another model
or provider. Proxenos still refuses an address outside the recipe's allowed
hosts.

A hosted model is reachable only through an alias that allows hosted routing.
Asking for one by its exact name is refused, and the error names the alias
setting that would allow it.

A model whose only seat is offline still appears in the list. Asking for it
returns a `503` that names the seat; retry once it is back.

A model on a local engine that is known but down also returns a `503`, with
`Retry-After: 60`: the engine on this seat is not answering its check
(restarting, stopped, or refusing its credential), or a seat you can reach
reports its engine down. The error says which. That holds for an exact model
name, for your alias to one, and for an alias with no size floor, such as
`proxenos/default`. A client that retries a `503` gets through most restarts,
but the answer stays `503` until the engine is back, or until you fix its
credential or remove it.

An engine that lists no models at all counts as down too. If you deleted its
last model, a request for it by name gets the `503` until the engine lists a
model again or you remove the engine. Once it is registered, the app shows such
an engine as unreachable. An engine that still lists a model, even only an
embedding model, is up: a model you deleted from it gets a `404`.

These return a `404` instead:

- a size-floor alias such as `proxenos/mid`, while its engine is down;
- an alias to a hosted provider's model, while that provider is down or
  refuses its key;
- a model on another seat, if its engine was already down when this seat
  started or first reached that seat, until the engine is back;
- a model that was removed, disabled here, or never registered.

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
Open WebUI's Docker image can't connect; install it natively instead
([below](#a-chat-ui-in-the-browser-open-webui)). See
[`future/0178`](../future/0178-docker-hosted-clients-cannot-reach-the-host-inference-listener.md).

**A request body over 64 MiB is refused**, with an error shaped for the API you
called.

## A chat UI in the browser: Open WebUI

A browser chat UI is a local server that relays to this endpoint, so whoever can
reach the UI can use your models, including any hosted provider an alias allows.
Set it up so it is no easier to reach than the endpoint itself. These steps were
checked with Open WebUI 0.11.4 on macOS (2026-10-02).

1. **Install it natively**, not from its Docker image (see the `Host` refusal
   above). It needs Python 3.11 or 3.12, which `uv` installs for it:

   ```sh
   uv tool install --python 3.12 open-webui
   ```

2. **Start it on loopback, with sign-in on and signups off:**

   ```sh
   OPENAI_API_BASE_URL=http://127.0.0.1:8645/v1 \
   OPENAI_API_KEY="$(proxd http-key)" \
   ENABLE_OLLAMA_API=false \
   ENABLE_DIRECT_CONNECTIONS=false \
   ENABLE_SIGNUP=false \
   open-webui serve --host 127.0.0.1 --port 8080
   ```

   - **`--host 127.0.0.1` matters most.** Open WebUI listens on every network
     interface by default. That would let any device on your network use your
     models, with only its sign-in in the way.
   - **Keep sign-in on**, even on loopback (it is on by default). Open WebUI
     doesn't check the `Host` header, so a web page using DNS rebinding can
     reach it. With sign-in off, it signs every visitor in as a built-in admin,
     so that page could use your models through it.
   - **`ENABLE_SIGNUP=false`** refuses new accounts. The first account is still
     allowed, and it becomes the admin.
   - **Direct Connections stay off.** They make the API calls from the browser,
     which sends an `Origin` header, so this endpoint refuses them.

3. **Open `http://127.0.0.1:8080` straight away and create your account.**
   Until you do, the first visitor to create one becomes the admin.

Open WebUI keeps its settings in its own database. Once a setting has been saved
in its Admin Panel, that value wins over the variable above. Open WebUI stores
the key in its own database. After you make a new key, change it there too.

**Fleet models go through this endpoint.** proxd reaches your fleet's GPUs over
the mesh (see [Model names](#model-names)). Don't point Open WebUI, or any other
app, at another machine's inference server across your network, such as a vLLM
port on a GPU box. That request travels unencrypted, nothing authenticates it,
and it skips Proxenos's routing and audit log. Keep the engines on fleet
machines bound to loopback, so the mesh is the only way in.

**Thinking models.** Open WebUI shows a vLLM model's reasoning as a thinking
block. How much a model thinks is a setting on the model, not a button on each
message, and it depends on the model family:

- **Qwen models think by default, and thinking can be turned off.** Open the
  model's Advanced Params, choose "Add Custom Parameter", and add
  `chat_template_kwargs` with the value `{"enable_thinking": false}`. It
  reaches the engine unchanged. To switch between the two, keep the original
  model and a copy with the parameter (Workspace → Models), and pick one in the
  model menu.
- **gpt-oss has levels rather than on and off.** Set Advanced Params →
  Reasoning Effort to `low`, `medium` or `high`.
- **Hosted Anthropic models can't be used from Open WebUI.** Open WebUI speaks
  only the OpenAI API, and this endpoint serves hosted Anthropic models only on
  `/v1/messages` (see [Routes](#routes)).

**The model list** shows every alias and model. Hide the ones you don't use
under Admin Panel → Settings → Models. Open WebUI also calls a model in the
background to title each chat; its "Task Model" setting can point that at a
small alias.

## Other devices

The listener never accepts a connection from another machine, and there is no
setting that makes it. A phone or a laptop uses your models by joining the mesh
as a seat and pointing its apps at its own endpoint. The phone version of that
is planned in
[`future/0041`](../future/0041-phone-app-packaging-and-third-party-surfacing.md)
§3.

The same goes for a chat UI. Don't widen its bind address so that another
device can reach it; that device should join the mesh instead.
