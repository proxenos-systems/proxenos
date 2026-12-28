// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// What the Grants pane says about the other machines of the mesh (future/0102): the
// answer to every word of proxd's, and that nothing reads as "has it" by mistake.

import { describe, expect, it } from "vitest";
import {
  answer,
  cells,
  confirmedLine,
  detail,
  enforces,
  lastHeardText,
  lookHereFirst,
  notes,
} from "../src/lib/seatStates";
import type { MemberSignedStateView } from "../src/lib/bindings/MemberSignedStateView";
import type { SignedArtifactStateView } from "../src/lib/bindings/SignedArtifactStateView";

const SELF = "11111111-1111-4111-8111-111111111111";

function state(word: string, reason: string | null = null): SignedArtifactStateView {
  return { state: word, seq: "21", reason };
}

function machine(over: Partial<MemberSignedStateView> = {}): MemberSignedStateView {
  return {
    device_uuid: "22222222-2222-4222-8222-222222222222",
    words: null,
    connected: true,
    last_exchange_at_unix: "1000",
    serves_signed_state: true,
    older_build_suspected: false,
    posture: "on",
    list: state("in_force"),
    set: state("in_force"),
    ...over,
  };
}

/** Word, reason, the answer, the small type (every state here has the number 21). */
const ANSWERS: [string, string | null, string, string][] = [
  ["in_force", null, "Has it", "in_force · number 21"],
  ["stale", null, "Has it", "stale · refuses everything · number 21"],
  ["older", null, "Not yet", "older · number 21"],
  ["none", null, "Not yet", "none · number 21"],
  ["waiting", null, "Not yet", "waiting · number 21"],
  ["newer", null, "Not yet", "newer · number 21"],
  ["conflict", null, "Needs you", "conflict · number 21"],
  ["not_saved", null, "Needs you", "not_saved · number 21"],
  ["refused", "zero_refresh_interval", "Needs you", "refused: zero_refresh_interval · number 21"],
  ["refused", null, "Needs you", "refused · number 21"],
  ["too_large", null, "Needs you", "too_large · number 21"],
  ["other_root", null, "Needs you", "other_root · number 21"],
  ["proof_refused", "expired", "Needs you", "proof_refused: expired · number 21"],
  [
    "proof_refused",
    "issuer_has_no_capability_key",
    "Not known",
    "proof_refused: issuer_has_no_capability_key · number 21",
  ],
  [
    "not_confirmed",
    "issuer_has_no_capability_key",
    "Needs you",
    "not_confirmed: issuer_has_no_capability_key · number 21",
  ],
  ["not_confirmed", "expired", "Needs you", "not_confirmed: expired · number 21"],
  ["not_confirmed", null, "Not known", "not_confirmed · number 21"],
  ["a_word_of_later", null, "Not known", "a_word_of_later · number 21"],
  ["a_word_of_later", "expired", "Not known", "a_word_of_later: expired · number 21"],
  ["", null, "Not known", "number 21"],
];

describe("a machine's two cells", () => {
  it("each speak of their own file", () => {
    const m = machine({ list: state("in_force"), set: state("older"), posture: "audit" });
    expect(cells(m)).toEqual({
      list: ["Has it", "in_force · number 21"],
      set: ["Not yet", "older · number 21", "enforces: audit"],
    });
  });
});

describe("what a cell says", () => {
  it.each(ANSWERS)("%s, reason %s", (word, reason, text, small) => {
    expect(answer(state(word, reason))).toBe(text);
    expect(detail(state(word, reason))).toBe(small);
  });

  it("has a dash where neither machine has one, and no number where none was named", () => {
    expect([answer(null), detail(null)]).toEqual(["—", ""]);
    expect(detail({ ...state("none"), seq: null })).toBe("none");
  });

  it.each([
    ["on", ""],
    ["audit", "enforces: audit"],
    ["off", "enforces: off"],
    [null, "enforces: not known"],
    ["a_word_of_later", "enforces: not known"],
  ])("at %s: %s", (posture, text) => {
    expect(enforces(machine({ posture }))).toBe(text);
  });
});

describe("the line on top", () => {
  const counted = ["in_force", "stale"];
  const others = [...new Set(ANSWERS.map(([word]) => word))].filter(
    (word) => !counted.includes(word),
  );

  it("counts only machines that have the very same one, the list apart from the set", () => {
    const has = counted.map((word) => machine({ list: state(word), set: state("older") }));
    const hasNot = others.map((word) => machine({ list: state(word), set: state(word) }));
    const neither = machine({ list: null, set: null });
    const members = [...has, ...hasNot, neither, machine({ list: null, set: state("stale") })];
    const total = members.length;
    expect(others.length).toBeGreaterThan(9);
    expect(confirmedLine(members, SELF, true)).toBe(
      `Confirmed by the other machines: this member list 2 of ${total}, this grant set 1 of ${total}.`,
    );
  });

  it("counts the list alone where no set is in force", () => {
    const members = [machine({ set: null }), machine({ list: state("older"), set: state("newer") })];
    expect(confirmedLine(members, SELF, false)).toBe(
      "Confirmed by the other machines: this member list 1 of 2. No grant set is in force here.",
    );
  });

  it("says when there is nobody to compare with", () => {
    expect(confirmedLine([], SELF, true)).toBe(
      "proxd names no other machine: this one is alone in the member list, or proxd is an older version that cannot say.",
    );
    expect(confirmedLine([], null, false)).toBe(
      "proxd names no other machine, and no member list in force here names this one.",
    );
  });
});

describe("the line that sends the person to this machine", () => {
  const with_ = (word: string, reason: string | null) => machine({ list: state(word, reason) });
  const keyless = with_("proof_refused", "issuer_has_no_capability_key");
  const text =
    "Nothing could be confirmed with any other machine. Look at this one first: its clock, its key, and whether the member list names it.";

  it.each([
    ["this seat has no key", [with_("not_confirmed", "issuer_has_no_capability_key"), keyless]],
    ["this seat's clock is wrong", [with_("proof_refused", "expired"), with_("not_confirmed", "expired")]],
  ])("is there: %s", (_, members) => {
    expect(lookHereFirst(members)).toBe(text);
  });

  it.each([
    ["one answers", [with_("not_confirmed", "expired"), with_("older", null)]],
    ["one has not answered yet", [with_("not_confirmed", "expired"), with_("not_confirmed", null)]],
    ["only a coordinator", [keyless]],
    ["no list anywhere", [machine({ list: null })]],
    ["nobody", []],
  ])("is not there: %s", (_, members) => {
    expect(lookHereFirst(members)).toBe("");
  });
});

describe("the rest of a row", () => {
  it("tells the last answer against the read's own time", () => {
    expect(lastHeardText(machine(), "1180")).toBe("3m earlier");
    expect(lastHeardText(machine({ last_exchange_at_unix: null }), "1180")).toBe(
      "Not since proxd started",
    );
  });

  it("notes what is known, and nothing where it is not", () => {
    const keeps = "It does not hand on the member list or the grant set to other machines.";
    const old = "Seems to run an older version of Proxenos.";
    expect(notes(machine())).toEqual([]);
    expect(notes(machine({ serves_signed_state: null }))).toEqual([]);
    expect(notes(machine({ serves_signed_state: false }))).toEqual([keeps]);
    expect(notes(machine({ serves_signed_state: null, older_build_suspected: true }))).toEqual([old]);
  });
});
