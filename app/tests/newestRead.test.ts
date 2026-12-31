// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

import { describe, expect, it } from "vitest";
import { NewestRead } from "../src/lib/newestRead";

/** A page whose reads end when the test says so. `shown` is what they wrote. */
function page() {
  const reads = new NewestRead();
  const shown: string[] = [];
  const begin = (name: string) => {
    let end!: (ok: boolean) => void;
    let fail!: (why: Error) => void;
    const wait = new Promise<boolean>((resolve, reject) => {
      end = resolve;
      fail = reject;
    });
    const answer = reads.run(async (isNewest) => {
      const ok = await wait;
      if (isNewest()) shown.push(`${name} ${ok ? "well" : "badly"}`);
      return ok;
    });
    return { answer, end, fail };
  };
  return { reads, shown, begin };
}

describe("of the reads that overlap", () => {
  it("only the one that began last writes, also when an older one ends later", async () => {
    const { shown, begin } = page();
    const [older, newer] = [begin("older"), begin("newer")];
    newer.end(true);
    expect(await newer.answer).toBe(true);
    older.end(false);
    expect(await older.answer).toBe(true);
    expect(shown).toEqual(["newer well"]);
  });

  it("an older one that ends well does not cover up that the newest failed", async () => {
    const { shown, begin } = page();
    const [older, newer] = [begin("older"), begin("newer")];
    newer.end(false);
    expect(await newer.answer).toBe(false);
    older.end(true);
    expect(await older.answer).toBe(false);
    expect(shown).toEqual(["newer badly"]);
  });

  it("an older one that ends first waits for the newest one's answer", async () => {
    const { shown, begin } = page();
    const [older, newer] = [begin("older"), begin("newer")];
    let answered = false;
    void older.answer.then(() => (answered = true));
    older.end(true);
    await new Promise((r) => setTimeout(r));
    expect([answered, shown]).toEqual([false, []]);
    newer.end(true);
    expect(await older.answer).toBe(true);
    expect(shown).toEqual(["newer well"]);
  });

  it("an older one that throws has the newest one's answer too", async () => {
    const { begin } = page();
    const [older, newer] = [begin("older"), begin("newer")];
    older.fail(new Error("made up"));
    newer.end(true);
    expect(await older.answer).toBe(true);
  });
});

describe("a read that is dropped", () => {
  it("writes nothing and answers no", async () => {
    const { reads, shown, begin } = page();
    const read = begin("old");
    reads.drop();
    read.end(true);
    expect(await read.answer).toBe(false);
    expect(shown).toEqual([]);
  });

  it("stays dropped when a new one has begun since", async () => {
    const { reads, shown, begin } = page();
    const old = begin("old");
    reads.drop();
    const next = begin("next");
    next.end(true);
    expect(await next.answer).toBe(true);
    old.end(true);
    expect(await old.answer).toBe(false);
    expect(shown).toEqual(["next well"]);
  });

  it("answers no also when it was already waiting for a newer one", async () => {
    const { reads, begin } = page();
    const [older, newer] = [begin("older"), begin("newer")];
    older.end(true);
    await new Promise((r) => setTimeout(r));
    reads.drop();
    const next = begin("next");
    next.end(true);
    newer.end(true);
    expect(await older.answer).toBe(false);
  });
});

it("a read that throws answers no", async () => {
  const { begin } = page();
  const read = begin("only");
  read.fail(new Error("made up"));
  expect(await read.answer).toBe(false);
});
