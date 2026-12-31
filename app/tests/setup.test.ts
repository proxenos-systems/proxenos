// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// What Setup says for each state: the approved sentences, whole.

import { describe, expect, it } from "vitest";
import type { BackendView } from "../src/lib/bindings/BackendView";
import type { PoolView } from "../src/lib/bindings/PoolView";
import type { RouteAlias } from "../src/lib/bindings/RouteAlias";
import {
  type ActionErrors,
  CONTEXT_LINE,
  FIRST_MODELS_MS,
  NO_SANDBOX_HERE,
  NO_SANDBOX_REMEDY,
  type SetupLists,
  afterRead,
  builtInLine,
  hasHostedModel,
  hasLocalModel,
  hostedLine,
  isAdded,
  isHosted,
  launchLine,
  noSandboxLine,
  noServerLine,
  nothingSaid,
  providerLine,
  readEvery,
  saidAfter,
  servesAgents,
  serverRows,
  stepFour,
  stepOne,
  unreadLists,
  whatIsKnown,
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
/** The newest read of neither list failed. */
const NEWEST = { backends: false, pools: false };

describe("the daemon of step 1, while nothing is connected", () => {
  const nobody = { nobody: true, error: "no daemon" };
  const refused = { nobody: false, error: "refused" };
  const off = { running: false, notice: null };
  const on = { running: true, notice: null };

  it("says only what the page knows", () => {
    const unknown = (error: string) => ({
      line: "Not connected yet.",
      button: "Connect",
      starts: false,
      error,
    });
    // Another daemon than this app's, whatever is known of it.
    for (const failure of [null, nobody, refused]) {
      for (const item of [off, on]) {
        expect(stepOne(false, failure, item, "its error")).toEqual(unknown("its error"));
      }
    }
    // After a disconnect nobody has asked: it may well run.
    expect(stepOne(true, null, off, "")).toEqual(unknown(""));
    expect(stepOne(true, null, on, "")).toEqual(unknown(""));
  });

  it("offers to start a daemon only where nobody listens", () => {
    expect(stepOne(true, nobody, off, "no daemon")).toEqual({
      line: "The daemon is not running.",
      button: "Start the daemon",
      starts: true,
      error: "",
    });
    const cannot = (error: string) => ({
      line: "The app can't connect to the daemon.",
      button: "Try again",
      starts: false,
      error,
    });
    expect(stepOne(true, nobody, on, "")).toEqual(cannot("no daemon"));
    expect(stepOne(true, refused, off, "")).toEqual(cannot("refused"));
    expect(stepOne(true, refused, on, "")).toEqual(cannot("refused"));
  });

  it("lets the login item say why its daemon does not listen, not why one refuses", () => {
    const item = { running: true, notice: "its daemon is gone" };
    expect(stepOne(true, nobody, item, "").error).toBe("its daemon is gone");
    expect(stepOne(true, refused, item, "").error).toBe("refused");
  });
});

describe("the three lists, each read for itself", () => {
  const good = { read: true, error: null };
  const all: SetupLists = { backends: good, pools: good, routes: good };
  const failed = (list: keyof SetupLists): SetupLists => ({
    ...all,
    [list]: { read: false, error: `${list} failed` },
  });

  it("keeps a list that was read once, and says when a later read fails", () => {
    const unread = unreadLists().pools;
    expect(unread).toEqual({ read: false, error: null });
    expect(afterRead(unread, "why")).toEqual({ read: false, error: "why" });
    const read = afterRead(afterRead(unread, "why"), null);
    expect(read).toEqual({ read: true, error: null });
    expect(afterRead(read, "why")).toEqual({ read: true, error: "why" });
  });

  describe("what an action said, after a read of the lists", () => {
    const route = (allow_hosted: boolean) => ({ allow_hosted }) as RouteAlias;
    const fails = (list: keyof SetupLists, error = "why", read = true): SetupLists => ({
      ...all,
      [list]: { read, error },
    });
    /** Both steps have an error, set while the read number 5 was the newest. */
    const said: ActionErrors = {
      stepTwo: { why: "not added", read: 5 },
      stepThree: { asked: true, why: "refused", read: 5 },
    };
    /** Which of the two are left after a read. The route is not as asked for. */
    const left = (read: number, before: SetupLists, after: SetupLists) => {
      const { stepTwo, stepThree } = saidAfter(said, read, before, after, route(false));
      expect([null, said.stepTwo]).toContain(stepTwo);
      expect([null, said.stepThree]).toContain(stepThree);
      return [stepTwo !== null, stepThree !== null];
    };
    const both = [true, true];
    /** What is left when the error of the step that rests on `list` goes. */
    const without = { backends: [false, true], pools: [false, true], routes: [true, false] };
    const names = ["backends", "pools", "routes"] as const;

    it("stays when a read that was under way ends, well or not", () => {
      for (const list of names) {
        expect(left(5, all, fails(list)), list).toEqual(both);
        expect(left(4, all, fails(list)), list).toEqual(both);
        expect(left(5, unreadLists(), fails(list, "why", false)), list).toEqual(both);
        expect(left(5, fails(list), all), list).toEqual(both);
      }
      expect(left(5, all, all)).toEqual(both);
    });

    it("gives way to the reason of a read that began later and starts to fail", () => {
      for (const list of names) {
        expect(left(6, all, fails(list)), list).toEqual(without[list]);
        expect(left(6, unreadLists(), fails(list, "why", false)), list).toEqual(without[list]);
        // The reason stands there: nothing goes without one in its place.
        const known = whatIsKnown(fails(list), false, false);
        expect([known.stepTwoError, known.stepThreeError].map((e) => e !== "why")).toEqual(
          without[list],
        );
      }
    });

    it("stays while the lists go on failing, and when a later read goes well", () => {
      for (const list of names) {
        // They failed already when the action did.
        expect(left(6, fails(list), fails(list, "another reason")), list).toEqual(both);
        expect(left(6, fails(list), all), list).toEqual(both);
        // The read that was under way fails, and so does the next one.
        const first = saidAfter(said, 5, all, fails(list), route(false));
        expect(saidAfter(first, 6, fails(list), fails(list), route(false)), list).toEqual(said);
      }
      expect(left(6, all, all)).toEqual(both);
    });

    it("a refused change goes when the route holds what was asked for", () => {
      for (const asked of [true, false]) {
        const refused = { asked, why: "refused", read: 5 };
        const after = (read: number, holds: RouteAlias | null) =>
          saidAfter({ ...said, stepThree: refused }, read, all, all, holds);
        // Its own read, or a later one.
        for (const read of [5, 6]) {
          expect(after(read, route(asked))).toEqual({ ...said, stepThree: null });
          expect(after(read, route(!asked)).stepThree).toBe(refused);
          expect(after(read, null).stepThree).toBe(refused);
        }
      }
    });

    it("nothing appears where nothing was said", () => {
      for (const holds of [route(true), route(false), null]) {
        expect(saidAfter(nothingSaid(), 6, all, fails("routes"), holds)).toEqual({
          stepTwo: null,
          stepThree: null,
        });
      }
    });
  });

  it("says nothing before the first answer, and no error", () => {
    expect(whatIsKnown(unreadLists(), false, false)).toEqual({
      providers: false,
      launch: false,
      stepTwoError: "",
      stepThreeError: "",
    });
    expect(whatIsKnown(all, false, true)).toEqual({
      providers: true,
      launch: true,
      stepTwoError: "",
      stepThreeError: "",
    });
  });

  it("without the servers and providers shows neither, and the error in both steps", () => {
    expect(whatIsKnown(failed("backends"), false, false)).toEqual({
      providers: false,
      launch: false,
      stepTwoError: "backends failed",
      stepThreeError: "backends failed",
    });
  });

  it("without the models leaves step 3 alone, and step 4 empty", () => {
    expect(whatIsKnown(failed("pools"), false, false)).toEqual({
      providers: true,
      launch: false,
      stepTwoError: "pools failed",
      stepThreeError: "",
    });
  });

  it("without the route leaves out only what the box decides", () => {
    const known = (localModel: boolean, hosted: boolean) =>
      whatIsKnown(failed("routes"), localModel, hosted);
    expect(known(true, true)).toEqual({
      providers: true,
      launch: true,
      stepTwoError: "",
      stepThreeError: "routes failed",
    });
    expect(known(false, false).launch).toBe(true);
    expect(known(false, true).launch).toBe(false);
  });

  it("says in step 4 that there is no local model only after good reads", () => {
    const later = (list: keyof SetupLists) => ({ ...all, [list]: { read: true, error: "why" } });
    const launch = (list: keyof SetupLists, localModel: boolean, hosted: boolean) =>
      whatIsKnown(later(list), localModel, hosted).launch;
    for (const list of ["backends", "pools"] as const) {
      expect([launch(list, true, true), launch(list, false, false)]).toEqual([true, false]);
    }
    // The route counts for a hosted provider alone.
    expect([true, false].map((hosted) => launch("routes", false, hosted))).toEqual([false, true]);
    expect(launch("routes", true, true)).toBe(true);
  });

  it("says in step 2 alone that a later read of the servers failed", () => {
    const later = { ...all, backends: { read: true, error: "why" } };
    const known = whatIsKnown(later, true, false);
    expect([known.providers, known.stepTwoError, known.stepThreeError]).toEqual([true, "why", ""]);
  });
});

describe("how often the lists are read again", () => {
  it("is what Settings says, and not at all when it says Off", () => {
    expect([5_000, 10_000, 60_000, 0].map((ms) => readEvery(false, ms))).toEqual([
      5_000, 10_000, 60_000, 0,
    ]);
  });

  it("is every 2 seconds after something was added, with Off too", () => {
    expect([60_000, 0].map((ms) => readEvery(true, ms))).toEqual([2_000, 2_000]);
  });
});

describe("the model servers of step 2", () => {
  it("shows one row for each server found, two at once too", () => {
    const rows = serverRows([], [], NEWEST, [look(A, "mlx"), look(B, "lm_studio")], {}, NOW);
    expect(rows.map((r) => [r.text, r.add])).toEqual([
      [`Model server found at ${A}.`, "mlx"],
      [`Model server found at ${B}.`, "lm_studio"],
    ]);
  });

  it("offers nothing for another program, and is silent where nobody answers", () => {
    const rows = serverRows([], [], NEWEST, [look(A, null), look(B, null, false)], {}, NOW);
    expect(rows.map((r) => [r.text, r.ok, r.add])).toEqual([
      [`Something answers at ${A}, but this page can't add it.`, false, null],
    ]);
  });

  it("gives an added server no row while the models were not read", () => {
    const rows = serverRows([backend("a")], null, NEWEST, [look(A, "mlx"), look(B, "lm_studio")], {}, NOW);
    expect(rows.map((r) => [r.address, r.add])).toEqual([[B, "lm_studio"]]);
  });

  it("counts the models of that server alone", () => {
    const backends = [backend("a"), backend("b", { kind: "lm_studio", endpoint_url: `${B}/` })];
    const pools = [pool("a"), pool("b"), pool("b"), pool("hosted")];
    const rows = serverRows(backends, pools, NEWEST, [look(A, "mlx"), look(B, "lm_studio")], {}, NOW);
    expect(rows.map((r) => r.text)).toEqual([
      `The server at ${A} is added. 1 model found.`,
      `The server at ${B} is added. 2 models found.`,
    ]);
    expect(rows.every((r) => r.ok && r.add === null && r.refresh)).toBe(true);
  });

  it("keeps apart two servers that were added at one address", () => {
    const backends = [backend("a"), backend("b", { kind: "lm_studio", endpoint_url: `${A}/` })];
    const rows = serverRows(backends, [], NEWEST, [look(A, "mlx"), look(B, "lm_studio")], {}, NOW);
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
      const rows = serverRows([backend("a", { endpoint_url })], [], NEWEST, [look(A, "mlx")], {}, NOW);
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
      serverRows([backend("a")], [], NEWEST, [], at, now)[0].text;
    const looking = `The server at ${A} is added. Looking for its models…`;
    const none = `No model found at ${A} yet. Load one in your model server, then press Refresh.`;
    expect(text({ [A]: NOW }, NOW)).toBe(looking);
    expect(text({ [A]: NOW }, NOW + FIRST_MODELS_MS - 1)).toBe(looking);
    expect(text({ [A]: NOW }, NOW + FIRST_MODELS_MS)).toBe(none);
    // Added before this page was opened.
    expect(text({}, NOW)).toBe(none);
  });

  it("does not say from an old list of models that a server has none", () => {
    const text = (pools: PoolView[], old: boolean) =>
      serverRows([backend("a")], pools, { ...NEWEST, pools: old }, [], {}, NOW)[0].text;
    expect(text([], true)).toBe(`The server at ${A} is added.`);
    expect(text([], false)).toMatch(/^No model found/);
    // Those that were read stay known.
    expect(text([pool("a")], true)).toBe(`The server at ${A} is added. 1 model found.`);
  });

  it("keeps one place for a server without a model, whatever is said of it", () => {
    const row = (old: boolean, now: number) =>
      serverRows([backend("a")], [], { ...NEWEST, pools: old }, [], { [A]: NOW }, now)[0];
    const none = `No model found at ${A} yet. Load one in your model server, then press Refresh.`;
    const looking = { text: `The server at ${A} is added. Looking for its models…`, place: none };
    const later = NOW + FIRST_MODELS_MS;
    // The page does look in these 15 seconds, also when a read fails.
    expect(row(false, NOW)).toMatchObject(looking);
    expect(row(true, NOW)).toMatchObject(looking);
    expect(row(true, later)).toMatchObject({ text: `The server at ${A} is added.`, place: none });
    expect(row(false, later)).toMatchObject({ text: none, place: null });
  });

  it("does not call an added server that is off ready", () => {
    const [row] = serverRows(
      [backend("a", { reachability: "unreachable" })], [pool("a")], NEWEST, [], {}, NOW,
    );
    expect(row.ok).toBe(false);
    expect(row.text).toBe(
      `Proxenos can't read the models at ${A} now. Start the server or load a model, then press Refresh.`,
    );
  });

  it("does not call a server ready while all its models are turned off", () => {
    const row = (...pools: PoolView[]) => {
      const [{ ok, text }] = serverRows([backend("a")], pools, NEWEST, [], {}, NOW);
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
  it("knows a provider that a built-in recipe can use", () => {
    const kinds = (test: (b: BackendView) => boolean) =>
      ["anthropic", "openai_compatible", "google", "mlx", "vllm"].filter((kind) =>
        test(backend("x", { kind })),
      );
    expect(kinds(isHosted)).toEqual(["anthropic", "openai_compatible", "google"]);
    expect(kinds(servesAgents)).toEqual(["anthropic", "openai_compatible"]);
  });

  it("says which recipes can use the provider that is chosen", () => {
    expect(providerLine("anthropic")).toBe(
      "Of the built-in recipes, only claude-code can use this provider.",
    );
    expect(providerLine("openrouter")).toBe(
      "Of the built-in recipes, pi and opencode can use this provider, claude-code can't.",
    );
  });

  it("says which recipes can use the providers that are added", () => {
    const line = (...kinds: string[]) => hostedLine(kinds.map((kind) => backend(kind, { kind })));
    expect(line("anthropic")).toBe(
      "A hosted provider is added. Of the built-in recipes, only claude-code can use it.",
    );
    expect(line("openai_compatible", "openai")).toBe(
      "A hosted provider is added. Of the built-in recipes, pi and opencode can use it, claude-code can't.",
    );
    expect(line("openai_compatible", "anthropic")).toBe("A hosted provider is added.");
  });

  it("has a model for them only while the provider answers and one is turned on", () => {
    const has = (over: Partial<BackendView>, ...pools: PoolView[]) =>
      hasHostedModel([backend("h", { kind: "openai_compatible", ...over })], pools);
    expect(has({}, pool("h"))).toBe(true);
    expect(has({})).toBe(false);
    expect(has({}, pool("h", false))).toBe(false);
    expect(has({ reachability: "unreachable" }, pool("h"))).toBe(false);
    expect(has({ kind: "anthropic" }, pool("h"))).toBe(true);
    expect(has({ kind: "google" }, pool("h"))).toBe(false);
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
      "You're ready. Start with claude-code, pi or opencode in Sandboxes: they work with your local model and need no account.",
    );
    expect(launchLine(true, false, false)).toBe(
      "No local model yet (step 2). Unless another of your machines serves one, an agent can start but can't answer.",
    );
    expect(launchLine(true, false, true)).toBe(
      "No local model yet (step 2). An agent uses your hosted provider if it can (step 3), and its prompts then go to that provider. If it cannot, it may give no answer.",
    );
  });
});

describe("a read that fails after good ones", () => {
  const hosted = backend("h", { kind: "openai_compatible", endpoint_url: "https://h.example" });
  type List = keyof SetupLists;
  /** The servers, their models, and how each sentence that is seen begins, with
   * the reads that it rests on: once one of them has failed it is not seen. */
  type State = [BackendView[], PoolView[], [string, List[]][]];
  const noLocal = (...on: List[]): [string, List[]] => ["No local model yet", ["backends", "pools", ...on]];
  const ready: [string, List[]] = ["You're ready.", []];
  const states: Record<string, State> = {
    "nothing added": [[], [], [[`Model server found at ${A}.`, []], noLocal()]],
    "a hosted provider alone": [
      [hosted], [pool("h")], [[`Model server found at ${A}.`, []], noLocal("routes")],
    ],
    "a server without a model": [
      [backend("a")], [], [[`No model found at ${A}`, ["pools"]], noLocal()],
    ],
    "a server with models": [
      [backend("a")], [pool("a")], [[`The server at ${A} is added. 1 model`, []], ready],
    ],
    "a server with models that is off": [
      [backend("a", { reachability: "unreachable" })],
      [pool("a")],
      [[`Proxenos can't read the models at ${A} now.`, ["backends"]], noLocal()],
    ],
    "a server whose models are all turned off": [
      [backend("a")],
      [pool("a", false)],
      [[`The server at ${A} is added. All its models are turned off`, ["pools"]], noLocal()],
    ],
    "a server found and not added": [
      [backend("b", { endpoint_url: B })],
      [pool("b")],
      [[`The server at ${B} is added. 1 model`, []], [`Model server found at ${A}.`, []], ready],
    ],
    "a server without a model, and a hosted provider": [
      [backend("a"), hosted],
      [pool("h")],
      [[`No model found at ${A}`, ["pools"]], noLocal("routes")],
    ],
  };
  const names = ["backends", "pools", "routes"] as const;
  /** The seven ways in which one, two or all of the three reads fail. */
  const ways = [1, 2, 3, 4, 5, 6, 7].map((n) => names.filter((_, i) => n & (1 << i)));

  /** What the page lays out, and what of it is seen. */
  function page([backends, pools]: State, lists: SetupLists, added: number) {
    const local = hasLocalModel(backends, pools);
    const known = whatIsKnown(lists, local, backends.some(servesAgents));
    const looks = [look(A, "mlx")];
    const old = { backends: lists.backends.error !== null, pools: lists.pools.error !== null };
    const rows = serverRows(backends, pools, old, looks, { [A]: added }, NOW);
    const last = stepFour(true, known.launch, local, hasHostedModel(backends, pools), false);
    return {
      laidOut: [
        known.providers,
        rows.map(({ key, text, place, ok, add, refresh }) => [key, place ?? text, ok, add, refresh]),
        last.text,
      ],
      seen: [...rows.map((r) => r.text), last.said ? last.text : ""],
    };
  }

  const read = { read: true, error: null };
  const good: SetupLists = { backends: read, pools: read, routes: read };
  const after = (way: List[]): SetupLists => {
    const lists = { ...good };
    for (const list of way) lists[list] = afterRead(good[list], "why");
    return lists;
  };

  it.each(Object.entries(states))("moves nothing, with %s", (_, state) => {
    // Added long ago, and just now.
    for (const added of [0, NOW]) {
      const { laidOut } = page(state, good, added);
      for (const way of ways) {
        expect(page(state, after(way), added).laidOut, `${way}`).toEqual(laidOut);
      }
    }
  });

  it.each(Object.entries(states))("says nothing from an old list, with %s", (_, state) => {
    for (const way of [[], ...ways]) {
      const { seen } = page(state, after(way), 0);
      const said = state[2].map(([begins]) => seen.some((text) => text.startsWith(begins)));
      expect(said, `${way}`).toEqual(state[2].map(([, on]) => !on.some((list) => way.includes(list))));
    }
  });

  it("leaves step 4 without a connection as it is", () => {
    const first = { text: "Start the daemon first (step 1).", said: true };
    expect(stepFour(false, false, false, false, false)).toEqual(first);
  });
});

describe("a computer that can't start a sandbox", () => {
  it("is told so on both pages, with the daemon's reason whole", () => {
    expect(noSandboxLine("/dev/kvm does not exist")).toBe(
      "This computer can't start a sandbox, and agents run only in one. The daemon says: /dev/kvm does not exist",
    );
    expect(NO_SANDBOX_REMEDY).toBe(
      "When you have fixed this, restart the computer: the daemon looks only when it starts.",
    );
    expect(NO_SANDBOX_HERE.join("")).toBe("This computer can't start a sandbox. Setup says why (step 1).");
  });

  it("starts no agent, whatever models there are and whatever was read", () => {
    const none = { text: "No agent can start on this computer yet (step 1).", said: true };
    for (const known of [false, true]) {
      for (const local of [false, true]) {
        for (const hosted of [false, true]) {
          expect(stepFour(true, known, local, hosted, true)).toEqual(none);
        }
      }
    }
  });
});

describe("the context length of step 4", () => {
  it("is the approved sentence", () => {
    expect(CONTEXT_LINE).toBe(
      "Load your model with a context length of 131,072 tokens, if your computer has enough memory. With less, an agent can forget earlier parts of a session or give no answer.",
    );
  });
});

describe("the lines under the built-in recipes", () => {
  it("go by the recipe's own id", () => {
    const line = (id: string) => builtInLine(id, "proxenos://broker");
    expect(line("5049c0de-0000-4000-8000-000000000001")).toMatch(/^A coding agent/);
    expect(line("4f43c0de-0000-4000-8000-000000000001")).toMatch(/130 MB\.$/);
    expect(line("c1a0dec0-de00-4000-8000-000000000002")).toBe(
      'Anthropic\'s coding agent, on your own models. No account needed. At its first start it asks whether you trust the folder: choose "Yes". "No" is preselected and ends it.',
    );
    expect(line("00000000-0000-4000-8000-000000000001")).toBe(null);
  });

  it("go when the recipe no longer asks our broker", () => {
    expect(
      builtInLine("c1a0dec0-de00-4000-8000-000000000002", "https://api.anthropic.com"),
    ).toBe(null);
  });
});
