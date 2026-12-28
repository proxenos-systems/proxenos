// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// What the Grants pane says about the other machines of the mesh (future/0102): whether
// each has the member list and the grant set that decide on this one. Pure; pinned in
// app/tests/seatStates.test.ts.

import type { MemberSignedStateView } from "./bindings/MemberSignedStateView";
import type { SignedArtifactStateView } from "./bindings/SignedArtifactStateView";
import { relUnix } from "./format";

/** proxd's words by what they mean for the person. A word in none of them, and
 * "not_confirmed" without a reason, is "Unknown". */
const SYNCED = ["in_force", "stale"];
const PENDING = ["older", "none", "waiting"];
const NEWER = ["newer"];
const PROBLEM = ["conflict", "not_saved", "refused", "too_large", "other_root", "proof_refused"];

/** The member has no capability key: it can only coordinate, and nobody can ask it. */
function cannotBeAsked(state: SignedArtifactStateView): boolean {
  return state.state === "proof_refused" && state.reason === "issuer_has_no_capability_key";
}

/** The cell; `null` state = neither machine has one. */
export function answer(state: SignedArtifactStateView | null): string {
  if (state === null) return "—";
  if (cannotBeAsked(state)) return "Unknown";
  if (SYNCED.includes(state.state)) return "Synced";
  if (PENDING.includes(state.state)) return "Pending";
  if (NEWER.includes(state.state)) return "Newer";
  if (PROBLEM.includes(state.state)) return "Problem";
  return state.state === "not_confirmed" && state.reason !== null ? "Problem" : "Unknown";
}

/** The colour class that an answer borrows from the app's badges, as in grantPolicy.ts:
 * green, blue, red, and grey for "Unknown". `null`: a dash, no badge. */
function tone(word: string): string | null {
  switch (word) {
    case "Synced":
      return "on";
    case "Pending":
    case "Newer":
      return "audit";
    case "Problem":
      return "malformed";
    case "Unknown":
      return "off";
  }
  return null;
}

/** The two files that a machine has a cell for. */
type Which = "list" | "set";

/** What to do about a "Problem", in the words that sort the steps in
 * docs/user/taking-access-back.md. Each state has a line for a reason not named here, so
 * a reason of a later proxd has one too. */
export function whatToDo({ state, reason }: SignedArtifactStateView, which: Which): string {
  switch (state) {
    case "conflict":
      return which === "list" ? "Sign a new member list" : "Sign a new grant set";
    case "too_large":
    case "refused":
      return "Copy the files to that machine";
    case "not_saved":
      return "Check the disk on that machine";
    case "other_root":
      return "Put both machines on the same mesh";
  }
  // One machine refused the other's proof. Each judges by its own clock and version.
  switch (reason) {
    case "expired":
    case "not_yet_valid":
      return "Check the clocks on both machines";
    case "unsupported_version":
      return "Update Proxenos on both machines";
  }
  if (state === "not_confirmed") return "Check the machine you are on";
  return reason === "bad_signature"
    ? "Remove that machine, then add it again"
    : "Check that machine";
}

/** proxd's own word, reason and number: of a "Problem", and of a word that this app does
 * not know. */
export function raw(state: SignedArtifactStateView | null): string {
  if (state === null) return "";
  const said = answer(state);
  const known = state.state === "not_confirmed" || cannotBeAsked(state);
  if (said !== "Problem" && (said !== "Unknown" || known)) return "";
  return [
    state.reason === null ? state.state : `${state.state}: ${state.reason}`,
    ...(state.seq === null ? [] : [`number ${state.seq}`]),
  ]
    .filter((part) => part !== "")
    .join(" · ");
}

/** What a machine at each setting blocks while its set is too old, or dated ahead: where a
 * grant is needed (`POLICY_ROWS` in grantPolicy.ts), such a set grants nothing. */
const BLOCKS: Record<string, string> = {
  on: "It blocks everything that needs a grant.",
  audit: "It blocks signing for other machines.",
  off: "It blocks SSH logins and signing for other machines.",
};

/** For a machine with such a set, since "Synced" alone would look too safe. proxd does not
 * say which of the two it is. "" where the setting is not known. */
export function blocks(m: MemberSignedStateView): string {
  const what = m.set?.state === "stale" && m.posture !== null ? BLOCKS[m.posture] : undefined;
  return what === undefined ? "" : `Its grant set is too old or dated in the future. ${what}`;
}

/** The colour of an enforcement setting: green where it is on, amber where it is not. A
 * word that this app does not know has none. */
export function enforcementTone(posture: string): string {
  if (posture === "on") return "on";
  return posture === "audit" || posture === "off" ? "unsupported" : "";
}

export type Cell = { word: string; tone: string | null };

/** A machine's cells: one short word each, so that all rows have one height. What is
 * longer stands under the table (`notes`). */
export function cells(m: MemberSignedStateView): Record<Which | "enforcement", Cell> {
  const [list, set] = [answer(m.list), answer(m.set)];
  const setting = m.posture === null ? "" : enforcementTone(m.posture);
  return {
    list: { word: list, tone: tone(list) },
    // Amber where a note says what it blocks.
    set: { word: set, tone: blocks(m) === "" ? tone(set) : "unsupported" },
    enforcement:
      m.posture === null || setting === ""
        ? { word: "Unknown", tone: tone("Unknown") }
        : { word: m.posture, tone: setting },
  };
}

/** The line above the table. No members is not always "alone in the list": a proxd from
 * before future/0102 sends none, and the answer does not tell the two apart. */
export function confirmedLine(
  members: MemberSignedStateView[],
  localDeviceUuid: string | null,
  setInForce: boolean,
): string {
  const total = members.length;
  if (total === 0) {
    return localDeviceUuid === null
      ? "proxd names no other machine, and no member list in force here names this one."
      : "proxd names no other machine: this one is alone in the member list, or proxd is an older version that cannot say.";
  }
  const lists = members.filter((m) => answer(m.list) === "Synced").length;
  const line = `Confirmed by the other machines: this member list ${lists} of ${total}`;
  if (!setInForce) return `${line}. No grant set is in force here.`;
  const sets = members.filter((m) => answer(m.set) === "Synced").length;
  return `${line}, this grant set ${sets} of ${total}.`;
}

/** Where every machine that can be asked fails at a proof, this seat's or its own, the
 * cause is most likely here: a wrong clock, no key, or not in the list. */
export function lookHereFirst(members: MemberSignedStateView[]): string {
  const lists = members
    .map((m) => m.list)
    .filter((state) => state !== null)
    .filter((state) => !cannotBeAsked(state));
  const failed = lists.every(
    (state) =>
      state.state === "proof_refused" || (state.state === "not_confirmed" && state.reason !== null),
  );
  return lists.length > 0 && failed
    ? "Nothing could be confirmed with any other machine. Look at this one first: its clock, its key, and whether the member list names it."
    : "";
}

/** Against the frame's own instant, like every time on this pane. Never = since proxd
 * started on this machine: the heading says so. */
export function lastHeardText(m: MemberSignedStateView, evaluatedAt: string): string {
  return m.last_exchange_at_unix === null
    ? "Not since start"
    : relUnix(m.last_exchange_at_unix, evaluatedAt);
}

/** What else is known about a machine. "Sharing off" names the setting: a coordinator still
 * gives out the member list with it. */
export function remarks(m: MemberSignedStateView): string[] {
  const all: string[] = [];
  if (m.serves_signed_state === false) {
    all.push(
      "Sharing off. That machine does not give the member list or the grant set to other machines. A coordinator still gives out the member list.",
    );
  }
  if (m.older_build_suspected) all.push("Possibly an older Proxenos version.");
  return all;
}

/** `says`: proxd's own words, "" = none. `text` is "" where the app knows only those. */
export type Note = { text: string; says: string; warn: boolean };

/** Everything about a machine that is longer than a word, in full under the table. */
export function notes(m: MemberSignedStateView): Note[] {
  const [list, set] = [raw(m.list), raw(m.set)];
  const todo = (state: SignedArtifactStateView | null, which: Which) =>
    state !== null && answer(state) === "Problem" ? `${whatToDo(state, which)}.` : "";
  const [forList, forSet] = [todo(m.list, "list"), todo(m.set, "set")];
  const found: Note[] = [];
  if (forList === forSet && list !== "" && set !== "") {
    const says = list === set ? list : `member list ${list}, grant set ${set}`;
    found.push({ text: forList, says, warn: false });
  } else {
    if (list !== "") found.push({ text: forList, says: `member list ${list}`, warn: false });
    if (set !== "") found.push({ text: forSet, says: `grant set ${set}`, warn: false });
  }
  if (blocks(m) !== "") found.push({ text: blocks(m), says: "", warn: true });
  return [...found, ...remarks(m).map((text) => ({ text, says: "", warn: false }))];
}
