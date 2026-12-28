// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// The Grants pane's posture-policy vocabulary (PRD ux.md D5, ruled
// 2026-10-13, its words 2026-12-27): the matrix, the human-in-the-loop badge
// and the Signing keys column read the SAME words, so they live in one place.
// These are words about what a posture does, never a verdict on a record or a report of
// whether this seat can ask (no factor-readiness read exists, CX-Q06), and
// they name no factor or platform.

/** The three postures, in the matrix's column order. */
export const POSTURES = ["off", "audit", "on"] as const;
export type Posture = (typeof POSTURES)[number];

/** One matrix cell: its word, the colour class it borrows from the posture
 * badges, and an optional (i). */
export type PolicyCell = { word: string; tone: "off" | "audit" | "on"; info?: string };

const ALLOWED: PolicyCell = { word: "Not needed", tone: "off" };
const LOGGED: PolicyCell = { word: "Recorded only", tone: "audit" };
const REQUIRED: PolicyCell = { word: "Needed", tone: "on" };

/** The human-in-the-loop row's cells. The `off` text comes from the code
 * (`approval.rs`: posture off, signing is not evaluated and nothing asks),
 * the other two from the ruled string as CX-Q06 qualified them. */
export const HIL_CELLS: Record<Posture, PolicyCell> = {
  off: {
    word: "no ask",
    tone: "off",
    info: "At off, signing grants are not evaluated and no allowance use is spent; no approval prompt is shown.",
  },
  audit: {
    word: "logged, no ask",
    tone: "audit",
    info: "At audit, an eligible would-be ask is logged and spends one allowance use only when the approval axis is prompt and a factor is enrolled. No approval sheet is shown. A covering standing record needs no ask.",
  },
  on: {
    word: "ask",
    tone: "on",
    info: "At on, an eligible sign covered only by an allowance asks the person at this seat when the approval axis is prompt, a factor is enrolled and the helper is available. A covering standing record needs no ask; missing prerequisites can refuse.",
  },
};

export type PolicyRow = { label: string; info?: string; cells: Record<Posture, PolicyCell> };

/** The matrix: "Is a grant needed?" at each posture. */
export const POLICY_ROWS: PolicyRow[] = [
  {
    label: "Use of hosted models",
    cells: { off: ALLOWED, audit: LOGGED, on: REQUIRED },
  },
  {
    label: "SSH logins from other machines",
    info: "Only on a seat that serves ssh: serving is the opt-in, the grant is the gate.",
    cells: { off: REQUIRED, audit: LOGGED, on: REQUIRED },
  },
  {
    label: "SSH signing for sandboxes on the machine",
    cells: { off: ALLOWED, audit: LOGGED, on: REQUIRED },
  },
  {
    label: "SSH signing for other machines",
    cells: { off: REQUIRED, audit: REQUIRED, on: REQUIRED },
  },
  {
    label: "Asks you for approval",
    info: "An allowance supports runtime human approval under the conditions in each cell. These are posture-policy words, not per-record authorization or factor readiness.",
    cells: HIL_CELLS,
  },
];

/** The card's added (i) sentence (D5, ruled wording). */
export const HIL_INVENTORY_NOTE =
  "This inventory does not report whether this seat can ask. The request still has to match the record's seat, subject, window and other constraints.";

/** The human-in-the-loop cell for a posture this build knows; `null` for
 * one it does not (the vocabulary is append-only: no guessed word). */
export function hilCell(posture: string): PolicyCell | null {
  return (POSTURES as readonly string[]).includes(posture)
    ? HIL_CELLS[posture as Posture]
    : null;
}
