// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// What the Setup page says for the state it is in. No text names a model
// server or a provider: a name stands only in the list where a provider is
// chosen (rr-operator-3279).

import type { BackendView } from "./bindings/BackendView";
import type { ModelServerLook } from "./bindings/ModelServerLook";
import type { PoolView } from "./bindings/PoolView";
import type { RouteAlias } from "./bindings/RouteAlias";
import type { ConnectFailure } from "./daemon.svelte";

/** The kinds that are a model server, here or on the local network. */
const MODEL_SERVERS = ["mlx", "lm_studio", "vllm", "llama_cpp", "lemonade"];
/** The kinds that are a hosted provider, and those of them whose form a
 * built-in recipe speaks: claude-code one, pi and opencode the other. */
const HOSTED = ["anthropic", "openai_compatible", "openai", "google"];
const FOR_CLAUDE_CODE = ["anthropic"];
const FOR_PI_AND_OPENCODE = ["openai_compatible", "openai"];
const HOSTED_FOR_AGENTS = [...FOR_CLAUDE_CODE, ...FOR_PI_AND_OPENCODE];

/** How long a server just added may take before "no model" is said: proxd
 * asks each server every 5 seconds unless it is told otherwise. */
export const FIRST_MODELS_MS = 15_000;

/** How often the page reads the lists again, `0` for not at all: as Settings
 * says, but every 2 seconds while something just added has yet to show its
 * models. That belongs to the person's press, so it holds with "Off" too. */
export const readEvery = (waiting: boolean, refreshMs: number): number =>
  waiting ? 2000 : refreshMs;

/** One model server on the page. `add` is the kind to add it as. `key` is the
 * added server's id: the daemon may hold two at one address, and the page's
 * list breaks on a key that comes twice. `place`: a longer sentence whose space
 * the row keeps while it says less. */
export type ServerRow = {
  key: string;
  address: string;
  text: string;
  place: string | null;
  ok: boolean;
  add: string | null;
  refresh: boolean;
};

/** Step 1 without a connection: its line, its button, whether the button
 * starts the daemon (it then says so below, as the login item goes on), and
 * its error. */
export type StepOne = { line: string; button: string; starts: boolean; error: string };

/** What step 1 says while nothing is connected. `own`: this app starts the
 * daemon it connects to. `failure`: why the last attempt to connect failed;
 * without one the page cannot know whether a daemon runs. `loginItem`: whether
 * the login service reports the daemon, and what it says of it. `error`: the
 * connection's own error line, empty where nobody has asked for a daemon. */
export function stepOne(
  own: boolean,
  failure: ConnectFailure | null,
  loginItem: { running: boolean; notice: string | null },
  error: string,
): StepOne {
  if (!own || !failure) {
    return { line: "Not connected yet.", button: "Connect", starts: false, error };
  }
  // Only where nobody listens may a daemon be started.
  if (failure.nobody && !loginItem.running) {
    return {
      line: "The daemon is not running.",
      button: "Start the daemon",
      starts: true,
      error: "",
    };
  }
  return {
    line: "The app can't connect to the daemon.",
    button: "Try again",
    starts: false,
    // Where nobody listens, the login item may know why.
    error: (failure.nobody ? loginItem.notice : null) ?? failure.error,
  };
}

/** What step 1 adds where the daemon says why no sandbox can start (Linux). */
export const noSandboxLine = (reason: string): string =>
  `This computer can't start a sandbox, and agents run only in one. The daemon says: ${reason}`;
export const NO_SANDBOX_REMEDY =
  "When you have fixed this, restart the computer: the daemon looks only when it starts.";
/** The same above the recipes, on the Sandboxes page. The word in the middle is
 * a button that opens Setup: the sidebar has none while the app is connected. */
export const NO_SANDBOX_HERE = ["This computer can't start a sandbox. ", "Setup", " says why (step 1)."] as const;

/** One of the three lists that the page reads: whether it was read on this
 * connection, and why the newest read of it failed. */
export type ListRead = { read: boolean; error: string | null };
export type SetupLists = { backends: ListRead; pools: ListRead; routes: ListRead };

export const unreadLists = (): SetupLists => ({
  backends: { read: false, error: null },
  pools: { read: false, error: null },
  routes: { read: false, error: null },
});

/** A list after a read of it that failed with `error`, or did not. What was
 * read once stays known. */
export const afterRead = (before: ListRead, error: string | null): ListRead => ({
  read: before.read || error === null,
  error,
});

/** What an action said in a step when it failed, and the number of the newest
 * read of the lists that may not take it away. */
export interface ActionError {
  why: string;
  read: number;
}

/** A change of the box in step 3 that was refused, and what it asked for. Its
 * own read, which follows it, is a part of it: `read` is that one's number. */
export interface RefusedChange extends ActionError {
  asked: boolean;
}

export interface ActionErrors {
  stepTwo: ActionError | null;
  stepThree: RefusedChange | null;
}

export const nothingSaid = (): ActionErrors => ({ stepTwo: null, stepThree: null });

/** What the read number `read` leaves of what actions said: a step shows what
 * happened last. An action's error goes only when a list of its step starts to
 * fail in a read that began after it. One that was under way takes nothing
 * away, however it ends. A refused change also goes when the route holds what
 * was asked for: then only the answer was lost. */
export function saidAfter(
  { stepTwo, stepThree }: ActionErrors,
  read: number,
  before: SetupLists,
  after: SetupLists,
  route: RouteAlias | null,
): ActionErrors {
  const goes = (said: ActionError | null, lists: (keyof SetupLists)[]) =>
    said !== null &&
    read > said.read &&
    lists.some((list) => before[list].error === null && after[list].error !== null);
  const changed = route?.allow_hosted === stepThree?.asked;
  return {
    stepTwo: goes(stepTwo, ["backends", "pools"]) ? null : stepTwo,
    stepThree: goes(stepThree, ["routes"]) || changed ? null : stepThree,
  };
}

/** What the steps can say with the lists that were read, and their errors: an
 * unread list is no empty one. `providers`: the servers and providers, for the
 * rows of step 2 and for step 3. `launch`: step 4's line. A local model stays
 * known; that there is none is said only when the newest reads went well. A
 * failed read changes what is said and nothing that is laid out: what may not be
 * said keeps its place, or the steps would move. */
export function whatIsKnown(
  { backends, pools, routes }: SetupLists,
  localModel: boolean,
  hostedForAgents: boolean,
): { providers: boolean; launch: boolean; stepTwoError: string; stepThreeError: string } {
  const fresh = (list: ListRead) => list.read && list.error === null;
  return {
    providers: backends.read,
    // The route's box counts only without a local model, for a provider.
    launch:
      localModel || (fresh(backends) && fresh(pools) && (!hostedForAgents || fresh(routes))),
    stepTwoError: backends.error ?? pools.error ?? "",
    stepThreeError: (backends.read ? null : backends.error) ?? routes.error ?? "",
  };
}

const bare = (address: string) => address.replace(/\/+$/, "");
/** One server under all its spellings: without a path such as /v1, and with
 * localhost and ::1 as 127.0.0.1. */
function sameServer(address: string): string {
  if (!URL.canParse(address)) return address;
  const url = new URL(address);
  if (["localhost", "[::1]"].includes(url.hostname)) url.hostname = "127.0.0.1";
  return url.origin;
}
export const isModelServer = (b: BackendView): boolean => MODEL_SERVERS.includes(b.kind);

/** Whether a model server is already added at `address`. */
export const isAdded = (backends: BackendView[], address: string): boolean =>
  backends.some((b) => isModelServer(b) && sameServer(b.endpoint_url) === sameServer(address));
const models = (n: number) => `${n} model${n === 1 ? "" : "s"}`;

/** Each added model server, then each address that answers and is not added.
 * `pools` is `null` while the models were not read: an added server then has no
 * row, which would say that it has none. `old`: whether the newest read of the
 * servers, or of the models, failed. `addedAt` holds when a server was added on
 * this page. A server without a model has one place, whatever is said of it. */
export function serverRows(
  backends: BackendView[],
  pools: PoolView[] | null,
  old: { backends: boolean; pools: boolean },
  looks: ModelServerLook[],
  addedAt: Record<string, number>,
  now: number,
): ServerRow[] {
  const added = pools === null ? [] : backends.filter(isModelServer);
  const rows = added.map((b): ServerRow => {
    const address = bare(b.endpoint_url);
    const own = (pools ?? []).filter((p) => p.backend_instance === b.id);
    const count = own.length;
    const row = { key: b.id, address, place: null, ok: false, add: null, refresh: true };
    const isThere = `The server at ${address} is added.`;
    // That something is not there, or can't be used now, is not said from an old
    // list: `on` is the list that the sentence rests on. Its place stays.
    const unlessOld = (on: "backends" | "pools", text: string): ServerRow =>
      old[on] ? { ...row, text: isThere, place: text } : { ...row, text };
    if (count > 0 && b.reachability === "unreachable") {
      return unlessOld(
        "backends",
        `Proxenos can't read the models at ${address} now. Start the server or load a model, then press Refresh.`,
      );
    }
    if (count > 0) {
      return own.some((p) => p.enabled)
        ? { ...row, ok: true, text: `${isThere} ${models(count)} found.` }
        : unlessOld("pools", `${isThere} All its models are turned off in Pools.`);
    }
    const none = `No model found at ${address} yet. Load one in your model server, then press Refresh.`;
    if (now - (addedAt[address] ?? -Infinity) < FIRST_MODELS_MS) {
      return { ...row, text: `${isThere} Looking for its models…`, place: none };
    }
    return unlessOld("pools", none);
  });
  for (const look of looks) {
    const address = bare(look.address);
    if (!look.answers || isAdded(backends, address)) continue;
    rows.push({
      key: address,
      address,
      text: look.engine
        ? `Model server found at ${address}.`
        : `Something answers at ${address}, but this page can't add it.`,
      place: null,
      ok: look.engine !== null,
      add: look.engine,
      refresh: false,
    });
  }
  return rows;
}

/** What is said when the last look found no server to add and none is
 * added: `typed` is the address a person gave. */
export function noServerLine(typed: string): string {
  const where = typed.trim() ? typed.trim() : "the usual addresses";
  return `No model server found at ${where}. Start one and load a model, then check again.`;
}

/** Whether one of these kinds has a model that agents can use. A server that
 * is off, or refuses its key, keeps its models in the list and serves none,
 * and nothing is routed to a model that is turned off in Pools. */
function hasModel(kinds: string[], backends: BackendView[], pools: PoolView[]): boolean {
  const servers = new Set(
    backends
      .filter((b) => kinds.includes(b.kind) && b.reachability !== "unreachable")
      .map((b) => b.id),
  );
  return pools.some((p) => p.enabled && servers.has(p.backend_instance));
}

/** Step 2 is done when an added model server has such a model. */
export const hasLocalModel = (backends: BackendView[], pools: PoolView[]): boolean =>
  hasModel(MODEL_SERVERS, backends, pools);

/** Whether a built-in recipe has a hosted model, once the box allows it. */
export const hasHostedModel = (backends: BackendView[], pools: PoolView[]): boolean =>
  hasModel(HOSTED_FOR_AGENTS, backends, pools);

export const isHosted = (b: BackendView): boolean => HOSTED.includes(b.kind);

export const servesAgents = (b: BackendView): boolean => HOSTED_FOR_AGENTS.includes(b.kind);

/** Which built-in recipes can use a provider of these kinds, called `it`;
 * `null` when both sorts are among them, or neither. */
function whoCanUse(kinds: string[], it: string): string | null {
  const claudeCode = kinds.some((k) => FOR_CLAUDE_CODE.includes(k));
  const others = kinds.some((k) => FOR_PI_AND_OPENCODE.includes(k));
  if (claudeCode === others) return null;
  return claudeCode
    ? `Of the built-in recipes, only claude-code can use ${it}.`
    : `Of the built-in recipes, pi and opencode can use ${it}, claude-code can't.`;
}

/** Under step 3's form, for the provider that is chosen in it. */
export const providerLine = (provider: string): string | null =>
  whoCanUse([provider === "anthropic" ? "anthropic" : "openai_compatible"], "this provider");

/** What step 3 says once a hosted provider is added. */
export function hostedLine(backends: BackendView[]): string {
  const who = whoCanUse(backends.map((b) => b.kind), "it");
  return who ? `A hosted provider is added. ${who}` : "A hosted provider is added.";
}

/** The route that the built-in recipes ask for. Its `allow_hosted` is the
 * box in step 3. */
export const AGENTS_ROUTE = "proxenos/default";

/** That route with its box set; everything else on it as it is. */
export function withHosted(route: RouteAlias, allowed: boolean): RouteAlias {
  return { ...route, allow_hosted: allowed };
}

/** Step 4's line, and whether it may be said (`whatIsKnown`). `noSandbox`: the
 * connected daemon says why none can start; no model changes that. */
export const stepFour = (
  connected: boolean,
  known: boolean,
  localModel: boolean,
  hosted: boolean,
  noSandbox: boolean,
): { text: string; said: boolean } =>
  noSandbox
    ? { text: "No agent can start on this computer yet (step 1).", said: true }
    : { text: launchLine(connected, localModel, hosted), said: !connected || known };

export function launchLine(connected: boolean, localModel: boolean, hosted: boolean): string {
  if (!connected) return "Start the daemon first (step 1).";
  if (localModel) {
    return "You're ready. Start with claude-code, pi or opencode in Sandboxes: they work with your local model and need no account.";
  }
  return hosted
    ? "No local model yet (step 2). An agent uses your hosted provider if it can (step 3), and its prompts then go to that provider. If it cannot, it may give no answer."
    : "No local model yet (step 2). Unless another of your machines serves one, an agent can start but can't answer.";
}

/** Under step 4's line, whenever the daemon runs. No other text names the number. */
export const CONTEXT_LINE =
  "Load your model with a context length of 131,072 tokens, if your computer has enough memory. With less, an agent can forget earlier parts of a session or give no answer.";

/** The built-in recipes, by their fixed ids: a copy has an id of its own,
 * and so no line. An edited one keeps its id, and has the line only while it
 * still asks our broker. */
const BUILT_IN: Record<string, string> = {
  "c1a0dec0-de00-4000-8000-000000000002":
    'Anthropic\'s coding agent, on your own models. No account needed. At its first start it asks whether you trust the folder: choose "Yes". "No" is preselected and ends it.',
  "5049c0de-0000-4000-8000-000000000001":
    "A coding agent for the terminal, on your own models. No account needed.",
  "4f43c0de-0000-4000-8000-000000000001":
    "A coding agent for the terminal, on your own models. No account needed. The first launch downloads about 130 MB.",
};

export const builtInLine = (recipeId: string, baseUrl: string): string | null =>
  baseUrl === "proxenos://broker" ? (BUILT_IN[recipeId] ?? null) : null;
