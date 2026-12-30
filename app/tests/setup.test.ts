// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// What Setup says for each state: the approved sentences, whole.

import { describe, expect, it } from "vitest";
import type { BackendView } from "../src/lib/bindings/BackendView";
import type { PoolView } from "../src/lib/bindings/PoolView";
import {
  FIRST_MODELS_MS,
  builtInLine,
  hasHostedModel,
  hasLocalModel,
  isAdded,
  isHosted,
  launchLine,
  noServerLine,
  servesAgents,
  serverRows,
  stepOne,
  withHosted,
} from "../src/lib/setup";

const A = "http://127.0.0.1:8000";
const B = "http://127.0.0.1:1234";
const backend = (id: string, over: Partial<BackendView> = {}): BackendView => ({
  id,
  kind: "mlx",
  paging_policy: "demand_paged",
  endpoint_url: A,
  reachability: "reachable",
  backend_version: null,
  last_probed_at: null,
  model_filter: [],
  memory_ceiling_bytes: null,
  ...over,
});
const pool = (of: string, enabled = true) => ({ backend_instance: of, enabled }) as PoolView;
const look = (address: string, engine: string | null, answers = true) => ({
  address,
  answers,
  engine,
});
const NOW = 1_000_000;

describe("the daemon of step 1, while nothing is connected", () => {
  it("says only what the page knows", () => {
    const unknown = { line: "Not connected yet.", button: "Connect", starts: false };
    // Another daemon than this app's, whatever is known of it.
    for (const [failed, loaded] of [[false, false], [false, true], [true, false], [true, true]]) {
      expect(stepOne(false, failed, loaded)).toEqual(unknown);
    }
    // After a disconnect nobody has asked: it may well run.
    expect(stepOne(true, false, false)).toEqual(unknown);
    expect(stepOne(true, false, true)).toEqual(unknown);
    expect(stepOne(true, true, false)).toEqual({
      line: "The daemon is not running.",
      button: "Start the daemon",
      starts: true,
    });
    expect(stepOne(true, true, true)).toEqual({
      line: "The app can't connect to the daemon.",
      button: "Try again",
      starts: false,
    });
  });
});

describe("the model servers of step 2", () => {
  it("shows one row for each server found, two at once too", () => {
    const rows = serverRows([], [], [look(A, "mlx"), look(B, "lm_studio")], {}, NOW);
    expect(rows.map((r) => [r.text, r.add])).toEqual([
      [`Model server found at ${A}.`, "mlx"],
      [`Model server found at ${B}.`, "lm_studio"],
    ]);
  });

  it("offers nothing for another program, and is silent where nobody answers", () => {
    const rows = serverRows([], [], [look(A, null), look(B, null, false)], {}, NOW);
    expect(rows.map((r) => [r.text, r.ok, r.add])).toEqual([
      [`Something answers at ${A}, but this page can't add it.`, false, null],
    ]);
  });

  it("counts the models of that server alone", () => {
    const backends = [backend("a"), backend("b", { kind: "lm_studio", endpoint_url: `${B}/` })];
    const pools = [pool("a"), pool("b"), pool("b"), pool("hosted")];
    const rows = serverRows(backends, pools, [look(A, "mlx"), look(B, "lm_studio")], {}, NOW);
    expect(rows.map((r) => r.text)).toEqual([
      `The server at ${A} is added. 1 model found.`,
      `The server at ${B} is added. 2 models found.`,
    ]);
    expect(rows.every((r) => r.ok && r.add === null && r.refresh)).toBe(true);
  });

  it("keeps apart two servers that were added at one address", () => {
    const backends = [backend("a"), backend("b", { kind: "lm_studio", endpoint_url: `${A}/` })];
    const rows = serverRows(backends, [], [look(A, "mlx"), look(B, "lm_studio")], {}, NOW);
    expect(rows.map((r) => r.address)).toEqual([A, A, B]);
    expect(new Set(rows.map((r) => r.key)).size).toBe(3);
  });

  it("does not offer a server again that was added under another spelling", () => {
    for (const endpoint_url of [
      `${A}/v1`,
      "http://localhost:8000/",
      "http://LOCALHOST:8000/v1/",
      "http://[::1]:8000",
    ]) {
      const rows = serverRows([backend("a", { endpoint_url })], [], [look(A, "mlx")], {}, NOW);
      expect(rows.map((r) => r.add)).toEqual([null]);
    }
  });

  it("knows a server that is added, and no hosted provider at its address", () => {
    const at = (kind: string, endpoint_url: string) => [backend("a", { kind, endpoint_url })];
    expect(isAdded(at("mlx", "http://localhost:8000/v1"), A)).toBe(true);
    expect(isAdded(at("mlx", `${B}/`), A)).toBe(false);
    expect(isAdded(at("openai_compatible", A), A)).toBe(false);
  });

  it("looks for models for 15 seconds, then says that there is none", () => {
    const text = (at: Record<string, number>, now: number) =>
      serverRows([backend("a")], [], [], at, now)[0].text;
    const looking = `The server at ${A} is added. Looking for its models…`;
    const none = `No model found at ${A} yet. Load one in your model server, then press Refresh.`;
    expect(text({ [A]: NOW }, NOW)).toBe(looking);
    expect(text({ [A]: NOW }, NOW + FIRST_MODELS_MS - 1)).toBe(looking);
    expect(text({ [A]: NOW }, NOW + FIRST_MODELS_MS)).toBe(none);
    // Added before this page was opened.
    expect(text({}, NOW)).toBe(none);
  });

  it("does not call an added server that is off ready", () => {
    const [row] = serverRows(
      [backend("a", { reachability: "unreachable" })], [pool("a")], [], {}, NOW,
    );
    expect(row.ok).toBe(false);
    expect(row.text).toBe(
      `Proxenos can't read the models at ${A} now. Start the server or load a model, then press Refresh.`,
    );
  });

  it("does not call a server ready while all its models are turned off", () => {
    const row = (...pools: PoolView[]) => {
      const [{ ok, text }] = serverRows([backend("a")], pools, [], {}, NOW);
      return { ok, text };
    };
    const off = {
      ok: false,
      text: `The server at ${A} is added. All its models are turned off in Pools.`,
    };
    expect(row(pool("a", false))).toEqual(off);
    expect(row(pool("a", false), pool("b"))).toEqual(off);
    expect(row(pool("a", false), pool("a"))).toEqual({
      ok: true,
      text: `The server at ${A} is added. 2 models found.`,
    });
  });

  it("names where it looked when there is no server", () => {
    const rest = "Start one and load a model, then check again.";
    expect(noServerLine("")).toBe(`No model server found at the usual addresses. ${rest}`);
    expect(noServerLine(` ${A} `)).toBe(`No model server found at ${A}. ${rest}`);
  });

  it("is done when an added model server has a model", () => {
    const hosted = backend("h", { kind: "openai_compatible" });
    expect(hasLocalModel([backend("a")], [])).toBe(false);
    expect(hasLocalModel([backend("a"), hosted], [pool("h")])).toBe(false);
    expect(hasLocalModel([backend("a"), hosted], [pool("a")])).toBe(true);
  });

  it("is not done while every model is turned off", () => {
    expect(hasLocalModel([backend("a")], [pool("a", false)])).toBe(false);
    expect(hasLocalModel([backend("a")], [pool("a", false), pool("a")])).toBe(true);
  });

  it("is not done while the only server with a model is off", () => {
    const off = backend("a", { reachability: "unreachable" });
    expect(hasLocalModel([off], [pool("a")])).toBe(false);
    expect(hasLocalModel([off, backend("b")], [pool("a"), pool("b")])).toBe(true);
  });
});

describe("the hosted provider of step 3", () => {
  it("knows which provider pi and opencode can use", () => {
    const kinds = (test: (b: BackendView) => boolean) =>
      ["anthropic", "openai_compatible", "mlx", "vllm"].filter((kind) =>
        test(backend("x", { kind })),
      );
    expect(kinds(isHosted)).toEqual(["anthropic", "openai_compatible"]);
    expect(kinds(servesAgents)).toEqual(["openai_compatible"]);
  });

  it("has a model for them only while the provider answers and one is turned on", () => {
    const has = (over: Partial<BackendView>, ...pools: PoolView[]) =>
      hasHostedModel([backend("h", { kind: "openai_compatible", ...over })], pools);
    expect(has({}, pool("h"))).toBe(true);
    expect(has({})).toBe(false);
    expect(has({}, pool("h", false))).toBe(false);
    expect(has({ reachability: "unreachable" }, pool("h"))).toBe(false);
    expect(has({ kind: "anthropic" }, pool("h"))).toBe(false);
  });

  it("changes the box and nothing else of the route", () => {
    const route = {
      name: "proxenos/default",
      target_kind: "model",
      target_value: "my-model",
      policy: "prefer_local",
      allow_hosted: false,
    };
    expect(withHosted(route, true)).toEqual({ ...route, allow_hosted: true });
    expect(route.allow_hosted).toBe(false);
  });
});

describe("the launch of step 4", () => {
  it("says what is missing", () => {
    expect(launchLine(false, true, true)).toBe("Start the daemon first (step 1).");
    expect(launchLine(true, true, true)).toBe(
      "You're ready. Start with pi or opencode in Sandboxes: they work with your local model and need no account.",
    );
    expect(launchLine(true, false, false)).toBe(
      "No local model yet (step 2). Unless another of your machines serves one, an agent can start but can't answer.",
    );
    expect(launchLine(true, false, true)).toBe(
      "No local model yet (step 2). Agents will use hosted models, so prompts leave this computer.",
    );
  });
});

describe("the lines under the built-in recipes", () => {
  it("go by the recipe's own id", () => {
    const line = (id: string) => builtInLine(id, "proxenos://broker");
    expect(line("5049c0de-0000-4000-8000-000000000001")).toMatch(/^A coding agent/);
    expect(line("4f43c0de-0000-4000-8000-000000000001")).toMatch(/130 MB\.$/);
    expect(line("c1a0dec0-de00-4000-8000-000000000002")).toMatch(/^Anthropic's/);
    expect(line("00000000-0000-4000-8000-000000000001")).toBe(null);
  });

  it("go when the recipe no longer asks our broker", () => {
    expect(
      builtInLine("c1a0dec0-de00-4000-8000-000000000002", "https://api.anthropic.com"),
    ).toBe(null);
  });
});
