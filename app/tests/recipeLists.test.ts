// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// Whose lists the Sandboxes page shows: one row for each state and each event.
// The four reads are stand-ins that end when the test says so.

import { beforeEach, expect, it, vi } from "vitest";

/** One read of the lists, as the app core sees it. */
interface Asked {
  ok: (what: string) => Promise<void>;
  fail: (why: string) => Promise<void>;
}
const asked: Asked[] = [];
const credentials = vi.hoisted(() => ({ fail: false }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn(async () => () => {}) }));
vi.mock("../src/lib/ipc", () => ({
  describeError: (e: unknown) => String(e),
  recipesList: () =>
    new Promise((resolve, reject) => {
      const settled = () => new Promise<void>((r) => setTimeout(r));
      asked.push({
        ok: (what) => {
          resolve({ recipes: [{ id: what }], default_agent_instructions: `text of ${what}` });
          return settled();
        },
        fail: (why) => {
          reject(why);
          return settled();
        },
      });
    }),
  sandboxesList: async () => [{ id: "sandbox" }],
  recipeLaunchesRecent: async () => [{ sandbox_id: "sandbox", recipe_id: "r" }],
  credentialsList: async () => {
    if (credentials.fail) throw "no keychain";
    return [{ id: "credential" }];
  },
}));
const { daemon } = await import("../src/lib/daemon.svelte");
const { RecipeLists } = await import("../src/lib/recipeLists.svelte");
const { launchInstructions } = await import("../src/lib/launchInstructions.svelte");

type RecipeLists = InstanceType<typeof RecipeLists>;

function connected(session: string | null): void {
  daemon.status = { ...daemon.status, connected: session !== null, session_id: session };
}

/** What the page shows: its recipes, the error line, whether an empty list means
 * that there is nothing, and whether a line about a sandbox knows the rows. */
function page(lists: RecipeLists) {
  return {
    recipes: lists.current?.recipes.map((r) => r.id) ?? null,
    error: lists.error,
    fresh: lists.fresh,
    ended: lists.ended,
  };
}
const NOTHING = { recipes: null, error: null, fresh: false, ended: false };
const shows = (recipe: string) => ({ recipes: [recipe], error: null, fresh: true, ended: true });

let lists: RecipeLists;
beforeEach(() => {
  asked.length = 0;
  credentials.fail = false;
  connected("one");
  lists = new RecipeLists();
});

const read = async (what: string) => {
  void lists.read();
  await asked.at(-1)?.ok(what);
};

/** Each begins connected to "one", with nothing read. */
const TABLE: [string, () => Promise<void> | void, ReturnType<typeof page>][] = [
  ["not connected", async () => { await read("a"); connected(null); }, NOTHING],
  ["not read yet", () => {}, NOTHING],
  ["not read yet, a read runs", () => void lists.read(), NOTHING],
  [
    "not read, the read failed",
    async () => { void lists.read(); await asked[0].fail("why"); },
    { recipes: null, error: "why", fresh: false, ended: true },
  ],
  [
    "not read, the read failed, another runs",
    async () => { void lists.read(); await asked[0].fail("why"); void lists.read(); },
    { recipes: null, error: "why", fresh: false, ended: true },
  ],
  ["read well", () => read("a"), shows("a")],
  [
    "read well, another read runs",
    async () => { await read("a"); void lists.read(); },
    { recipes: ["a"], error: null, fresh: false, ended: true },
  ],
  [
    "read well, the last read failed",
    async () => { await read("a"); void lists.read(); await asked[1].fail("why"); },
    { recipes: ["a"], error: "why", fresh: false, ended: true },
  ],
  [
    "a good read after a failed one",
    async () => { void lists.read(); await asked[0].fail("why"); await read("b"); },
    shows("b"),
  ],
  ["another daemon, with no disconnect", async () => { await read("a"); connected("two"); }, NOTHING],
  [
    "another daemon after a failed read",
    async () => { void lists.read(); await asked[0].fail("why"); connected("two"); },
    NOTHING,
  ],
  [
    "another daemon was read",
    async () => { await read("a"); connected("two"); await read("b"); },
    shows("b"),
  ],
  [
    "another daemon cannot be read",
    async () => { await read("a"); connected("two"); void lists.read(); await asked[1].fail("why"); },
    { recipes: null, error: "why", fresh: false, ended: true },
  ],
  [
    "the same session again",
    async () => { await read("a"); connected(null); connected("one"); },
    shows("a"),
  ],
  [
    "an old read of the same daemon ends last, well",
    async () => { void lists.read(); await read("new"); await asked[0].ok("old"); },
    shows("new"),
  ],
  [
    "an old read of the same daemon ends last, badly",
    async () => { void lists.read(); await read("new"); await asked[0].fail("old"); },
    shows("new"),
  ],
  [
    "an old read ends while the new one runs",
    async () => { await read("a"); void lists.read(); void lists.read(); await asked[1].ok("old"); },
    { recipes: ["a"], error: null, fresh: false, ended: true },
  ],
  [
    "a read of the first daemon ends well before the second is read",
    async () => { void lists.read(); connected("two"); await asked[0].ok("a"); },
    NOTHING,
  ],
  [
    "a read of the first daemon ends badly before the second is read",
    async () => { void lists.read(); connected("two"); await asked[0].fail("why"); },
    NOTHING,
  ],
  [
    "a read of the first daemon ends after the second was read",
    async () => { void lists.read(); connected("two"); await read("b"); await asked[0].ok("a"); },
    shows("b"),
  ],
];

it.each(TABLE)("%s", async (_, events, want) => {
  await events();
  expect(page(lists)).toEqual(want);
});

it("asks nothing without a connection", async () => {
  connected(null);
  expect(await lists.read()).toBe(false);
  expect([asked.length, lists.reading]).toEqual([0, false]);
});

it("answers whether the read that began last went well", async () => {
  const overtaken = lists.read();
  const failed = lists.read();
  await asked[0].ok("old");
  await asked[1].fail("why");
  expect([await overtaken, await failed]).toEqual([false, false]);
  const good = lists.read();
  await asked[2].ok("a");
  expect(await good).toBe(true);
});

it("a recipe is gone only when the connected daemon's lists do not have it", async () => {
  expect(lists.lacks("a")).toBe(false);
  await read("a");
  expect([lists.lacks("a"), lists.lacks("b")]).toEqual([false, true]);
  connected("two");
  expect(lists.lacks("b")).toBe(false);
});

it("what the editor needs comes with the lists, and no credentials hide none", async () => {
  await read("a");
  expect(lists.current).toMatchObject({
    session: "one",
    defaultInstructions: "text of a",
    sandboxes: [{ id: "sandbox" }],
    credentials: [{ id: "credential" }],
  });
  expect(launchInstructions.outcomes["sandbox"].recipe_id).toBe("r");
  credentials.fail = true;
  await read("b");
  expect(page(lists)).toEqual(shows("b"));
  expect(lists.current?.credentials).toEqual([]);
});
