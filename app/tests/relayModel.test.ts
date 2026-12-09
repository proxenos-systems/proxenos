// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// The relay workflow's derivations (release-readiness T4 E): the PRD's
// pinned sequences that are pure functions of D, S, R and the facts.

import { describe, expect, it } from "vitest";
import {
  changeCount,
  composeDraftKey,
  composeReady,
  composedRelayUrl,
  previewSlot,
  changeLabel,
  diffSelections,
  draftChangeLabel,
  draftHeadline,
  dropUnknown,
  leavesNoRelay,
  navReminder,
  rowNames,
  rowStatus,
  sameSelection,
  selects,
  shownSelection,
  savedSummary,
  toggle,
  undoChange,
  RELAY_URL_PREFIX,
  type RelayFacts,
} from "../src/lib/relayModel";

const A = ["fsn1", "beta"];

function facts(over: Partial<RelayFacts> = {}): RelayFacts {
  return {
    authorized: A,
    bootstrapActive: false,
    stagedRebind: false,
    effective: new Set<string>(),
    ...over,
  };
}

describe("three-state selections", () => {
  it("never equates the absent key with an explicit list naming every relay", () => {
    expect(sameSelection(null, ["fsn1", "beta"])).toBe(false);
    expect(sameSelection(["beta", "fsn1"], ["fsn1", "beta"])).toBe(true);
    expect(sameSelection([], null)).toBe(false);
  });

  it("names absent versus explicit-all as a policy change, with no row change", () => {
    const changes = diffSelections(["fsn1", "beta"], null, A);
    expect(changes).toEqual([{ kind: "policy", automatic: true }]);
    expect(changeCount(changes)).toBe(1);
    expect(savedSummary(changes)).toBe(
      "Saved policy will include future authorized relays after restart.",
    );
    // Every current row is equal.
    for (const name of A) {
      expect(rowStatus(name, facts({ effective: new Set(A) }), undefined, null, ["fsn1", "beta"]).label).toBe(
        "In use",
      );
    }
  });

  it("chooses the absent key when an edit ticks every box, never on read", () => {
    // Saved explicit-all: no draft means nothing is normalized.
    expect(diffSelections(["fsn1", "beta"], ["fsn1", "beta"], A)).toEqual([]);
    // Untick then tick again: the edit selects every box, so the key goes.
    const unticked = toggle(["fsn1", "beta"], "beta", false, A);
    expect(unticked).toEqual(["fsn1"]);
    expect(toggle(unticked, "beta", true, A)).toBeNull();
  });

  it("never treats an empty authorized list as all ticked", () => {
    expect(toggle([], "x", true, [])).toEqual([]);
    expect(toggle(null, "x", true, [])).toEqual([]);
    expect(leavesNoRelay([], facts({ authorized: [] }))).toBe(false);
  });

  it("keeps names outside the list through edits until removed", () => {
    expect(toggle(["fsn1", "ghost"], "beta", true, A)).toEqual(["fsn1", "beta", "ghost"]);
  });
});

describe("unknown-name-only differences", () => {
  it("stages the removal and names it, with no row count invented", () => {
    const saved = ["fsn1", "ghost"];
    const draft = dropUnknown(saved, "ghost");
    // Not normalized to absent, even though it now equals no outside names.
    expect(draft).toEqual(["fsn1"]);
    const changes = diffSelections(saved, draft, A);
    expect(changes).toEqual([{ kind: "drop-unknown", name: "ghost" }]);
    expect(changeLabel(changes[0])).toBe("Remove ghost from the saved list");
    expect(draftHeadline(changes)).toBe("1 change not saved");
    const st = rowStatus("ghost", facts(), draft, saved, saved);
    expect(st.label).toBe("Pending removal");
    expect(st.info).toContain("Not saved.");
    // The authorization fact stays in the (i) under the pending badge.
    expect(st.info).toContain("not in this fleet's relay list");
    // Undo restores the name.
    expect(undoChange(draft, saved, changes[0], A)).toEqual(["fsn1", "ghost"]);
  });

  it("shows a saved name outside the list as Not authorized", () => {
    const st = rowStatus("ghost", facts(), undefined, ["ghost"], ["ghost"]);
    expect(st.label).toBe("Not authorized");
    expect(st.tone).toBe("pend");
    expect(rowNames(facts(), undefined, ["ghost"], null)).toEqual(["fsn1", "beta", "ghost"]);
  });
});

describe("a saved pending removal plus a draft undo", () => {
  // Running selects fsn1 only; saved: stop fsn1, start beta; draft: keep fsn1.
  const R = ["fsn1"];
  const S = ["beta"];
  const D = toggle(S, "fsn1", true, A);
  const f = facts({ effective: new Set(["fsn1"]) });

  it("ticking fsn1 back selects every box", () => {
    expect(D).toBeNull();
  });

  it("explains that the draft cancels the saved removal", () => {
    const st = rowStatus("fsn1", f, D, S, R);
    expect(st.label).toBe("Pending addition");
    expect(st.info).toBe(
      "Not saved: this draft cancels the saved removal. The running daemon already selects fsn1.",
    );
  });

  it("keeps the saved layer on the other row", () => {
    const st = rowStatus("beta", f, D, S, R);
    expect(st.label).toBe("Pending addition");
    expect(st.info).toBe("Saved; beta will be selected after restart.");
  });

  it("counts one draft change and names the policy beside it", () => {
    const changes = diffSelections(S, D, A);
    expect(changes).toEqual([
      { kind: "add", name: "fsn1" },
      { kind: "policy", automatic: true },
    ]);
    expect(draftHeadline(changes)).toBe("1 change not saved");
    // It cancels a saved removal, so it reads as keeping the relay.
    expect(draftChangeLabel(changes[0], R, A)).toBe("Keep fsn1");
    expect(draftChangeLabel({ kind: "add", name: "beta" }, R, A)).toBe("Start using beta");
    expect(draftChangeLabel({ kind: "remove", name: "beta" }, R, A)).toBe("Keep beta unused");
    // Undoing the row change undoes the policy with it.
    expect(undoChange(D, S, changes[0], A)).toEqual(["beta"]);
  });

  it("the Use boxes show the key-absent draft, not the saved file", () => {
    const shown = shownSelection(D, S, R);
    expect(shown).toBeNull();
    for (const name of A) expect(selects(shown, name, A)).toBe(true);
    expect(shownSelection(undefined, S, R)).toEqual(S);
    expect(shownSelection(undefined, undefined, R)).toEqual(R);
  });

  it("summarizes the saved layer against the running echo", () => {
    expect(savedSummary(diffSelections(R, S, A))).toBe(
      "2 saved changes take effect at the next restart.",
    );
  });
});

describe("the draft layer", () => {
  it("says not saved and what the daemon still does", () => {
    const f = facts({ effective: new Set(["fsn1"]) });
    const D = ["beta"];
    expect(rowStatus("fsn1", f, D, ["fsn1"], ["fsn1"]).info).toBe(
      "Not saved. The running daemon still selects fsn1.",
    );
    expect(rowStatus("beta", f, D, ["fsn1"], ["fsn1"]).info).toBe(
      "Not saved. The running daemon does not select beta.",
    );
  });

  it("flags a draft leaving no relay, never in bootstrap", () => {
    expect(leavesNoRelay([], facts())).toBe(true);
    expect(leavesNoRelay(["ghost"], facts())).toBe(true);
    expect(leavesNoRelay(null, facts())).toBe(false);
    expect(leavesNoRelay([], facts({ bootstrapActive: true, authorized: [] }))).toBe(false);
  });
});

describe("bootstrap and staged rebind", () => {
  it("bootstrap with a changed file: the new name waits for a restart", () => {
    const f = facts({ authorized: [], bootstrapActive: true });
    const R = ["fsn1"];
    const S = ["fsn1", "beta"];
    expect(rowNames(f, undefined, S, R)).toEqual(["fsn1", "beta"]);
    expect(rowStatus("fsn1", f, undefined, S, R).label).toBe("Waiting for relay list");
    const beta = rowStatus("beta", f, undefined, S, R);
    expect(beta.label).toBe("Pending addition");
    expect(beta.info).toContain("No relay list is installed yet.");
    expect(diffSelections(R, S, [])).toEqual([{ kind: "add-unknown", name: "beta" }]);
  });

  it("staged rebind with S = R: Pending restart, no saved change", () => {
    const f = facts({ stagedRebind: true });
    expect(rowStatus("fsn1", f, undefined, null, null).label).toBe("Pending restart");
    expect(diffSelections(null, null, A)).toEqual([]);
  });
});

describe("the Fleet nav dot", () => {
  it("is hollow for a draft, filled for saved pending, and names both", () => {
    expect(navReminder(false, false)).toBeUndefined();
    expect(navReminder(true, false)?.fill).toBe("hollow");
    expect(navReminder(false, true)?.fill).toBe("filled");
    const both = navReminder(true, true);
    expect(both?.fill).toBe("filled");
    expect(both?.label).toContain("not saved");
    expect(both?.label).toContain("waiting for a restart");
  });
});

describe("undo of a dropped unknown name on a key-absent draft", () => {
  it("restores the name instead of doing nothing", () => {
    const saved = ["fsn1", "ghost"];
    // Remove ghost, then tick every authorized relay: the absent key.
    const draft = toggle(dropUnknown(saved, "ghost"), "beta", true, A);
    expect(draft).toBeNull();
    const changes = diffSelections(saved, draft, A);
    const drop = changes.find((c) => c.kind === "drop-unknown");
    expect(drop).toBeDefined();
    const undone = undoChange(draft, saved, drop!, A);
    expect(undone).toEqual(["fsn1", "beta", "ghost"]);
    expect(diffSelections(saved, undone, A)).toEqual([{ kind: "add", name: "beta" }]);
  });
});

describe("the composer's address field", () => {
  it("starts with https:// and leaves the untouched prefix as it is", () => {
    expect(RELAY_URL_PREFIX).toBe("https://");
    expect(composedRelayUrl("https://")).toBe("https://");
  });
  it("keeps a host typed after the prefix", () => {
    expect(composedRelayUrl("https://fsn1.relay.proxenos.systems")).toBe(
      "https://fsn1.relay.proxenos.systems",
    );
  });
  it("drops the prefix when a full address is pasted after it", () => {
    expect(composedRelayUrl("https://https://fsn1.relay.proxenos.systems")).toBe(
      "https://fsn1.relay.proxenos.systems",
    );
    // Its own scheme is kept, for the input rule to refuse by name.
    expect(composedRelayUrl("https://http://fsn1.relay.proxenos.systems")).toBe(
      "http://fsn1.relay.proxenos.systems",
    );
  });
  it("leaves an address that replaced the prefix alone", () => {
    expect(composedRelayUrl("https://hel1.relay.proxenos.systems/")).toBe(
      "https://hel1.relay.proxenos.systems/",
    );
    expect(composedRelayUrl("hel1.relay.proxenos.systems")).toBe("hel1.relay.proxenos.systems");
  });
});

describe("composeReady (the composer's Compose button and its click)", () => {
  const a = [{ name: "r", url: "https://a.example", region: null }];
  const b = [{ name: "r", url: "https://b.example", region: null }];
  const clean = { errors: [] as string[] };

  it("is off while the shown preview is an earlier draft's, even a clean one", () => {
    expect(composeReady(clean, composeDraftKey(a), composeDraftKey(b), 1, false, false)).toBe(false);
  });

  it("is on when the shown preview was computed for exactly the current draft", () => {
    expect(composeReady(clean, composeDraftKey(a), composeDraftKey(a), 1, false, false)).toBe(true);
  });

  it("is off with a refusal, with no preview, and before any reply", () => {
    const key = composeDraftKey(a);
    expect(composeReady({ errors: ["relay entry 1: url"] }, key, key, 1, false, false)).toBe(false);
    expect(composeReady(null, key, key, 1, false, false)).toBe(false);
    expect(composeReady(clean, null, key, 1, false, false)).toBe(false);
  });

  it("is off while a request is in flight, even when the key matches the shown preview", () => {
    // Preview A shown, a row added then removed before its reply: the key is A's again.
    const key = composeDraftKey(a);
    expect(composeReady(clean, key, key, 1, false, true)).toBe(false);
    expect(composeReady(clean, key, key, 1, false, false)).toBe(true);
  });

  it("takes an empty draft only with the LAN-only confirmation", () => {
    const empty = composeDraftKey([]);
    expect(composeReady(clean, empty, empty, 0, false, false)).toBe(false);
    expect(composeReady(clean, empty, empty, 0, true, false)).toBe(true);
  });

  it("keys a draft by every row's bytes, region absence included", () => {
    expect(composeDraftKey(a)).toBe(composeDraftKey([{ ...a[0] }]));
    expect(composeDraftKey(a)).not.toBe(composeDraftKey([{ ...a[0], region: "" }]));
    expect(composeDraftKey(a)).not.toBe(composeDraftKey([{ ...a[0], name: "r " }]));
  });
});

describe("previewSlot (the compose preview's slot)", () => {
  const clean = ["fsn1 row", "hel1 row"];

  it("shows a clean set's own rows", () => {
    expect(previewSlot([], ["a"], clean)).toEqual({ rows: ["a"], rowsHidden: false, refused: false });
  });

  it("keeps the last clean rows, hidden, under a refused set's sentence", () => {
    expect(previewSlot(["relay entry 1: url"], [], clean)).toEqual({
      rows: clean,
      rowsHidden: true,
      refused: true,
    });
  });

  it("has no rows to keep before any clean preview", () => {
    expect(previewSlot(["relay entry 1: url"], [], null)).toEqual({
      rows: [],
      rowsHidden: true,
      refused: true,
    });
  });
});
