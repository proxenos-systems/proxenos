// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// What the Grants pane says about the other machines of the mesh (future/0102): the
// answer to every word of proxd's, and that nothing reads as "Synced" by mistake.

import { describe, expect, it } from "vitest";
import {
  answer,
  blocks,
  cells,
  confirmedLine,
  lastHeardText,
  lookHereFirst,
  notes,
  raw,
  remarks,
  whatToDo,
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

/** Word, reason, the answer, and for a "Problem" what to do. */
const ANSWERS: [string, string | null, string, string?][] = [
  ["in_force", null, "Synced"],
  ["stale", null, "Synced"],
  ["older", null, "Pending"],
  ["none", null, "Pending"],
  ["waiting", null, "Pending"],
  ["newer", null, "Newer"],
  ["conflict", null, "Problem", "Sign a new grant set"],
  ["not_saved", null, "Problem", "Check the disk on that machine"],
  ["refused", "zero_refresh_interval", "Problem", "Copy the files to that machine"],
  ["refused", null, "Problem", "Copy the files to that machine"],
  ["too_large", null, "Problem", "Copy the files to that machine"],
  ["other_root", null, "Problem", "Put both machines on the same mesh"],
  ["proof_refused", "issuer_has_no_capability_key", "Unknown"],
  ["not_confirmed", null, "Unknown"],
  ["a_word_of_later", null, "Unknown"],
  ["a_word_of_later", "expired", "Unknown"],
  ["", null, "Unknown"],
];

/** Every reason to refuse a proof (`REFUSAL_REASONS`, crates/proxenos-mesh/src/keryx.rs)
 * and one of a later version: what to do where this machine refused, and where it was
 * refused. */
const PROOFS: [string, string, string][] = [
  ["unsupported_version", "Update Proxenos on both machines", "Update Proxenos on both machines"],
  ["malformed", "Check that machine", "Check the machine you are on"],
  ["unknown_issuer", "Check that machine", "Check the machine you are on"],
  ["bad_signature", "Remove that machine, then add it again", "Check the machine you are on"],
  ["audience_mismatch", "Check that machine", "Check the machine you are on"],
  ["not_yet_valid", "Check the clocks on both machines", "Check the clocks on both machines"],
  ["expired", "Check the clocks on both machines", "Check the clocks on both machines"],
  ["validity_window_exceeds_max", "Check that machine", "Check the machine you are on"],
  ["refused_grant_kind", "Check that machine", "Check the machine you are on"],
  ["insufficient_grant", "Check that machine", "Check the machine you are on"],
  ["issuer_not_peer", "Check that machine", "Check the machine you are on"],
  ["a_reason_of_later", "Check that machine", "Check the machine you are on"],
];
for (const [reason, there, here] of PROOFS) {
  ANSWERS.push(["proof_refused", reason, "Problem", there]);
  ANSWERS.push(["not_confirmed", reason, "Problem", here]);
}
// This machine has no key, so nobody can judge what it says.
ANSWERS.push([
  "not_confirmed",
  "issuer_has_no_capability_key",
  "Problem",
  "Check the machine you are on",
]);

describe("a machine's row", () => {
  it("holds one word a cell", () => {
    const m = machine({ list: state("in_force"), set: state("not_saved"), posture: "audit" });
    expect(cells(m)).toEqual({
      list: { word: "Synced", tone: "on" },
      set: { word: "Problem", tone: "malformed" },
      enforcement: { word: "audit", tone: "unsupported" },
    });
  });

  it.each([
    ["on", "on", "on"],
    ["off", "off", "unsupported"],
    [null, "Unknown", "off"],
    ["a_word_of_later", "Unknown", "off"],
  ])("at %s shows the setting %s in the badge colour of %s", (posture, word, tone) => {
    expect(cells(machine({ posture })).enforcement).toEqual({ word, tone });
  });
});

describe("the notes under the table", () => {
  const texts = (over: Partial<MemberSignedStateView>) =>
    notes(machine(over)).map(({ text, says }) => [text, says]);

  it("are none for a machine in order", () => {
    expect(notes(machine())).toEqual([]);
    expect(notes(machine({ list: null, set: null, serves_signed_state: null }))).toEqual([]);
  });

  it.each([
    [
      "on",
      "Its grant set is too old or dated in the future. It blocks everything that needs a grant.",
    ],
    [
      "audit",
      "Its grant set is too old or dated in the future. It blocks signing for other machines.",
    ],
    [
      "off",
      "Its grant set is too old or dated in the future. It blocks SSH logins and signing for other machines.",
    ],
    ["a_word_of_later", ""],
    [null, ""],
  ])("say what a machine at %s blocks by a stale set", (posture, text) => {
    const m = machine({ posture, list: state("stale"), set: state("stale") });
    expect(blocks(m)).toBe(text);
    expect(cells(m).set).toEqual({ word: "Synced", tone: text === "" ? "on" : "unsupported" });
    expect(notes(m)).toEqual(text === "" ? [] : [{ text, says: "", warn: true }]);
  });

  it("name the file where a new one must be signed", () => {
    expect(texts({ list: state("conflict"), set: state("conflict") })).toEqual([
      ["Sign a new member list.", "member list conflict · number 21"],
      ["Sign a new grant set.", "grant set conflict · number 21"],
    ]);
  });

  it("say once what is the same for both files", () => {
    const both = { list: state("not_saved"), set: { ...state("not_saved"), seq: "8" } };
    expect(texts({ list: state("proof_refused", "expired"), set: state("proof_refused", "expired") })).toEqual([
      ["Check the clocks on both machines.", "proof_refused: expired · number 21"],
    ]);
    expect(texts(both)).toEqual([
      ["Check the disk on that machine.", "member list not_saved · number 21, grant set not_saved · number 8"],
    ]);
  });

  it("show a word that this app does not know", () => {
    expect(texts({ set: state("a_word_of_later") })).toEqual([
      ["", "grant set a_word_of_later · number 21"],
    ]);
  });

  it("end with the remarks", () => {
    const m = machine({ serves_signed_state: false, older_build_suspected: true });
    expect(remarks(m)).toEqual([
      "Sharing off. That machine does not give the member list or the grant set to other machines. A coordinator still gives out the member list.",
      "Possibly an older Proxenos version.",
    ]);
    expect(notes(m).map(({ text }) => text)).toEqual(remarks(m));
  });
});

describe("what a cell says", () => {
  it.each(ANSWERS)("%s, reason %s", (word, reason, text, todo) => {
    const given = state(word, reason);
    expect(answer(given)).toBe(text);
    expect(todo !== undefined).toBe(text === "Problem");
    if (todo !== undefined) {
      expect(whatToDo(given, "set")).toBe(todo);
    expect(notes(machine({ set: given })).map((note) => note.text)).toContain(`${todo}.`);
    }
  });

  it("has a dash where neither machine has one", () => {
    expect([answer(null), raw(null)]).toEqual(["—", ""]);
    expect(cells(machine({ list: null })).list).toEqual({ word: "—", tone: null });
  });

  it.each([
    ["in_force", "on"],
    ["older", "audit"],
    ["newer", "audit"],
    ["conflict", "malformed"],
    ["not_confirmed", "off"],
    ["a_word_of_later", "off"],
  ])("borrows for %s the badge colour of %s", (word, tone) => {
    expect(cells(machine({ list: state(word) })).list.tone).toBe(tone);
  });

  it.each([
    ["not_confirmed", "expired", "not_confirmed: expired · number 21"],
    ["conflict", null, "conflict · number 21"],
    ["a_word_of_later", "expired", "a_word_of_later: expired · number 21"],
    ["not_confirmed", null, ""],
    ["proof_refused", "issuer_has_no_capability_key", ""],
    ["in_force", null, ""],
    ["older", null, ""],
    ["newer", null, ""],
  ])("proxd's own words for %s, reason %s: %s", (word, reason, text) => {
    expect(raw(state(word, reason))).toBe(text);
  });

  it("names no number where proxd names none", () => {
    expect(raw({ ...state("other_root"), seq: null })).toBe("other_root");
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
      "Not since start",
    );
  });
});
