// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// What the Grants pane says about the other machines of the mesh (future/0102): whether
// each has the member list and the grant set that decide on this one. Pure; pinned in
// app/tests/seatStates.test.ts.

import type { MemberSignedStateView } from "./bindings/MemberSignedStateView";
import type { SignedArtifactStateView } from "./bindings/SignedArtifactStateView";
import { relUnix } from "./format";

/** proxd's words by what they mean for the person. A word in none of them, and
 * "not_confirmed" without a reason, is "Not known". */
const HAS_IT = ["in_force", "stale"];
const NOT_YET = ["older", "none", "waiting", "newer"];
const NEEDS_YOU = ["conflict", "not_saved", "refused", "too_large", "other_root", "proof_refused"];

/** The member has no capability key: it can only coordinate, and nobody can ask it. */
function cannotBeAsked(state: SignedArtifactStateView): boolean {
  return state.state === "proof_refused" && state.reason === "issuer_has_no_capability_key";
}

/** The cell; `null` state = neither machine has one. */
export function answer(state: SignedArtifactStateView | null): string {
  if (state === null) return "—";
  if (cannotBeAsked(state)) return "Not known";
  if (HAS_IT.includes(state.state)) return "Has it";
  if (NOT_YET.includes(state.state)) return "Not yet";
  if (NEEDS_YOU.includes(state.state)) return "Needs you";
  return state.state === "not_confirmed" && state.reason !== null ? "Needs you" : "Not known";
}

/** The small type under it: proxd's own word and reason, and the number. */
export function detail(state: SignedArtifactStateView | null): string {
  if (state === null) return "";
  return [
    state.reason === null ? state.state : `${state.state}: ${state.reason}`,
    ...(state.state === "stale" ? ["refuses everything"] : []),
    ...(state.seq === null ? [] : [`number ${state.seq}`]),
  ]
    .filter((part) => part !== "")
    .join(" · ");
}

/** Under the grant set, unless that machine enforces: "Has it" alone would look too safe. */
export function enforces(m: MemberSignedStateView): string {
  if (m.posture === "on") return "";
  return m.posture === "audit" || m.posture === "off"
    ? `enforces: ${m.posture}`
    : "enforces: not known";
}

/** A machine's two cells: the answer and the lines of small type under it. */
export function cells(m: MemberSignedStateView): Record<"list" | "set", [string, ...string[]]> {
  return {
    list: [answer(m.list), detail(m.list)],
    set: [answer(m.set), detail(m.set), enforces(m)],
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
  const lists = members.filter((m) => answer(m.list) === "Has it").length;
  const line = `Confirmed by the other machines: this member list ${lists} of ${total}`;
  if (!setInForce) return `${line}. No grant set is in force here.`;
  const sets = members.filter((m) => answer(m.set) === "Has it").length;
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

/** Against the frame's own instant, like every time on this pane. */
export function lastHeardText(m: MemberSignedStateView, evaluatedAt: string): string {
  return m.last_exchange_at_unix === null
    ? "Not since proxd started"
    : relUnix(m.last_exchange_at_unix, evaluatedAt);
}

/** The notes under a machine's name. */
export function notes(m: MemberSignedStateView): string[] {
  return [
    ...(m.serves_signed_state === false
      ? ["It does not hand on the member list or the grant set to other machines."]
      : []),
    ...(m.older_build_suspected ? ["Seems to run an older version of Proxenos."] : []),
  ];
}
