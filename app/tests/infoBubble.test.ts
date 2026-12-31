// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// The bubble of an (i) glyph: what a screen reader gets, what opens and closes
// it, and where it stands. There is no DOM here: the glyph, the bubble and the
// window are stand-ins with the few members that infoBubble reads, and real
// events go through the glyph. That Info.svelte wires itself to infoBubble is not
// tested here: the server render runs no effect.

import { render } from "svelte/server";
import { describe, expect, it } from "vitest";
import Info from "../src/lib/Info.svelte";
import { infoBubble, placeBubble } from "../src/lib/infoBubble";

const SENTENCE = "Since proxd on this machine started.";

function rig() {
  const asked = new Map<number, () => void>();
  let last = 0;
  const watched = new Set<unknown>();
  let tell = (_seen: { isIntersecting: boolean }[]) => {};
  const view = {
    IntersectionObserver: class {
      constructor(run: typeof tell) {
        tell = run;
      }
      observe(what: unknown) {
        watched.add(what);
      }
      disconnect() {
        watched.clear();
      }
    },
    innerWidth: 1000,
    innerHeight: 700,
    requestAnimationFrame(run: () => void) {
      asked.set(++last, run);
      return last;
    },
    cancelAnimationFrame(id: number) {
      asked.delete(id);
    },
  };
  /** Runs what was asked for the next frame, and says how much that was. */
  const frame = () => {
    const runs = [...asked.values()];
    asked.clear();
    for (const run of runs) run();
    return runs.length;
  };
  /** Tells whether the glyph is in sight, oldest first, if anybody watches it. */
  const see = (...inSight: boolean[]) => {
    if (watched.has(glyph)) tell(inSight.map((isIntersecting) => ({ isIntersecting })));
  };
  const box = { left: 100, top: 50, bottom: 64 };
  const page = { defaultView: view, activeElement: null as unknown };
  const glyph = Object.assign(new EventTarget(), {
    ownerDocument: page,
    getBoundingClientRect: () => box,
  });
  page.activeElement = glyph;
  const bubble = {
    shown: false,
    offsetWidth: 300,
    offsetHeight: 80,
    style: { left: "", top: "" },
    showPopover() {
      this.shown = true;
    },
    hidePopover() {
      this.shown = false;
    },
  };
  const heard: boolean[] = [];
  const off = infoBubble(
    glyph as unknown as HTMLElement,
    bubble as unknown as HTMLElement,
    (open) => heard.push(open),
  );
  /** Sends one event to the glyph and hands it back. */
  const send = (type: string, members: { key?: string; repeat?: boolean } = {}) => {
    const event = Object.assign(new Event(type, { bubbles: true, cancelable: true }), members);
    let passedOn = true;
    const stop = event.stopPropagation.bind(event);
    event.stopPropagation = () => {
      passedOn = false;
      stop();
    };
    glyph.dispatchEvent(event);
    return { prevented: event.defaultPrevented, passedOn };
  };
  return { page, box, bubble, heard, off, send, frame, see, watched };
}

describe("the (i) glyph for a screen reader", () => {
  it("has the sentence as its label, and the bubble is hidden from it", () => {
    const { body } = render(Info, { props: { text: SENTENCE } });
    expect(body).toContain(`aria-label="${SENTENCE}"`);
    expect(body).toMatch(/<span[^>]* popover="manual"[^>]* aria-hidden="true"[^>]*>Since proxd/);
  });
});

describe("opening the bubble", () => {
  it("opens when Tab arrives", () => {
    const r = rig();
    r.send("keyup", { key: "Tab" });
    expect(r.bubble.shown).toBe(true);
    expect(r.heard).toEqual([true]);
  });

  it("stays closed when only the focus arrives, as when a dialog opens or the window comes back", () => {
    const r = rig();
    r.send("focus");
    r.send("focusin");
    expect(r.bubble.shown).toBe(false);
  });

  it.each(["Enter", " "])("opens on the key-down of %j", (key) => {
    const r = rig();
    expect(r.send("keydown", { key }).prevented).toBe(true);
    expect(r.bubble.shown).toBe(true);
  });

  it.each(["Enter", " "])("stays closed on a repeat and on the key-up of %j", (key) => {
    const r = rig();
    expect(r.send("keydown", { key, repeat: true }).prevented).toBe(true);
    r.send("keyup", { key });
    expect(r.bubble.shown).toBe(false);
  });

  it("opens on a click and keeps the click from a label around it", () => {
    const r = rig();
    expect(r.send("click").prevented).toBe(true);
    expect(r.bubble.shown).toBe(true);
  });
});

describe("closing the bubble", () => {
  it("closes on Escape, and the dialog around it does not get that key", () => {
    const r = rig();
    r.send("click");
    expect(r.send("keydown", { key: "Escape" })).toEqual({ prevented: true, passedOn: false });
    expect(r.bubble.shown).toBe(false);
    expect(r.heard).toEqual([true, false]);
  });

  it("lets Escape pass while it is closed", () => {
    const r = rig();
    expect(r.send("keydown", { key: "Escape" })).toEqual({ prevented: false, passedOn: true });
  });

  it("closes when the focus leaves", () => {
    const r = rig();
    r.send("click");
    r.send("blur");
    expect(r.bubble.shown).toBe(false);
  });

  it("closes when the glyph goes away, and nothing opens it after that", () => {
    const r = rig();
    r.send("click");
    r.off();
    expect(r.bubble.shown).toBe(false);
    r.send("click");
    expect(r.bubble.shown).toBe(false);
  });
});

describe("the place of the bubble", () => {
  const view = { width: 1000, height: 700 };
  const size = { width: 300, height: 80 };

  it.each([
    ["under the glyph", { left: 100, top: 50, bottom: 64 }, { left: 100, top: 68 }],
    ["above it at the lower edge", { left: 100, top: 650, bottom: 664 }, { left: 100, top: 566 }],
    ["inside at the right edge", { left: 900, top: 50, bottom: 64 }, { left: 692, top: 68 }],
    ["inside at the left edge", { left: -20, top: 50, bottom: 64 }, { left: 8, top: 68 }],
  ])("is %s", (_name, glyph, at) => {
    expect(placeBubble(glyph, size, view)).toEqual(at);
  });

  it("is inside the window when there is room neither below nor above", () => {
    const glyph = { left: 100, top: 60, bottom: 74 };
    expect(placeBubble(glyph, size, { width: 1000, height: 120 })).toEqual({ left: 100, top: 32 });
  });

  it("follows the glyph and its own size in each frame", () => {
    const r = rig();
    r.send("click");
    expect(r.bubble.style).toEqual({ left: "100px", top: "68px" });
    r.box.top = 150;
    r.box.bottom = 164;
    expect(r.frame()).toBe(1);
    expect(r.bubble.style.top).toBe("168px");
    r.box.top = 650;
    r.box.bottom = 664;
    r.bubble.offsetHeight = 100;
    expect(r.frame()).toBe(1);
    expect(r.bubble.style.top).toBe("546px");
  });

  it.each([
    ["Escape", (r: ReturnType<typeof rig>) => r.send("keydown", { key: "Escape" })],
    ["the focus leaves", (r: ReturnType<typeof rig>) => r.send("blur")],
    ["the glyph goes away", (r: ReturnType<typeof rig>) => r.off()],
  ])("asks for no more frames and watches nothing once closed: %s", (_name, close) => {
    const r = rig();
    r.send("click");
    r.frame();
    expect(r.watched.size).toBe(1);
    close(r);
    expect(r.frame()).toBe(0);
    expect(r.watched.size).toBe(0);
  });

  it("goes with a glyph that scrolls out of sight, and not before", () => {
    const r = rig();
    r.send("click");
    r.see(true);
    expect(r.bubble.shown).toBe(true);
    r.see(true, false);
    expect(r.bubble.shown).toBe(false);
    expect(r.frame()).toBe(0);
    expect(r.watched.size).toBe(0);
  });

  it("closes in the next frame when the focus went without a blur, and opens again", () => {
    const r = rig();
    r.send("click");
    const glyph = r.page.activeElement;
    r.page.activeElement = null;
    r.frame();
    expect(r.bubble.shown).toBe(false);
    expect(r.heard).toEqual([true, false]);
    expect(r.frame()).toBe(0);
    expect(r.watched.size).toBe(0);
    r.page.activeElement = glyph;
    r.send("click");
    expect(r.bubble.shown).toBe(true);
  });
});
