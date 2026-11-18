// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// The relay-selection workflow's derivations (release-readiness T4 E, PRD
// ux.md "E implementation contract"), pure so the pinned sequences run
// under vitest without a webview. Three values per connected config path:
// the draft D (RAM only), the saved selection S (config.toml) and the
// running echo R (tag 98). A selection is three-state: `null` = the key is
// absent = every authorized relay, now and in future; `[]` = none; names =
// exactly those. An explicit list is never normalized to `null` on read.

/** `null` = key absent (all authorized, future relays join automatically). */
export type Selection = string[] | null;

/** One difference between two selections, as the review names it. */
export type RelayChange =
  /** An authorized relay starts being used. */
  | { kind: "add"; name: string }
  /** An authorized relay stops being used. */
  | { kind: "remove"; name: string }
  /** A saved name outside the relay list leaves the saved list. */
  | { kind: "drop-unknown"; name: string }
  /** A name outside the relay list joins the saved list (a hand edit). */
  | { kind: "add-unknown"; name: string }
  /** The future-relay policy flips (key absent vs an explicit list). */
  | { kind: "policy"; automatic: boolean };

/** The authorization and runtime facts a row's Status reads; never D or S. */
export type RelayFacts = {
  /** The installed relay list (A), in ceiling order. */
  authorized: string[];
  bootstrapActive: boolean;
  stagedRebind: boolean;
  /** Names in the running daemon's effective set. */
  effective: ReadonlySet<string>;
};

export type StatusLabel =
  | "Pending addition"
  | "Pending removal"
  | "Not authorized"
  | "Waiting for relay list"
  | "Pending restart"
  | "In use"
  | "Not in use";

/** A row's one Status badge: its words, its colour class and the (i) text.
 * `pend` is the warn colour; red never marks a pending state. */
export type RowStatus = {
  label: StatusLabel;
  tone: "pend" | "neutral" | "ok";
  info: string;
};

/** Whether `sel` uses `name`, given the authorized list. */
export function selects(sel: Selection, name: string, authorized: readonly string[]): boolean {
  return sel === null ? authorized.includes(name) : sel.includes(name);
}

/** Three-state equality: order-insensitive; absent ≠ any explicit list,
 * including one naming every authorized relay (a policy difference). */
export function sameSelection(a: Selection, b: Selection): boolean {
  if (a === null || b === null) return a === b;
  const as = [...new Set(a)].sort();
  const bs = [...new Set(b)].sort();
  return as.length === bs.length && as.every((n, i) => n === bs[i]);
}

/** Names an explicit selection holds outside the authorized list. */
export function unknownNames(sel: Selection, authorized: readonly string[]): string[] {
  return sel === null ? [] : sel.filter((n) => !authorized.includes(n));
}

/** What changes going from `from` to `to`: authorized rows in ceiling
 * order, then names outside the list, then the policy flip. */
export function diffSelections(
  from: Selection,
  to: Selection,
  authorized: readonly string[],
): RelayChange[] {
  const out: RelayChange[] = [];
  for (const name of authorized) {
    const f = selects(from, name, authorized);
    const t = selects(to, name, authorized);
    if (f !== t) out.push({ kind: t ? "add" : "remove", name });
  }
  const outside = [
    ...new Set([...unknownNames(from, authorized), ...unknownNames(to, authorized)]),
  ];
  for (const name of outside) {
    const f = from?.includes(name) ?? false;
    const t = to?.includes(name) ?? false;
    if (f !== t) out.push({ kind: t ? "add-unknown" : "drop-unknown", name });
  }
  if ((from === null) !== (to === null)) out.push({ kind: "policy", automatic: to === null });
  return out;
}

/** How many changes a summary counts. The policy flip counts only when it
 * is the whole difference: otherwise it rides along with the row changes
 * and is named, not counted. */
export function changeCount(changes: readonly RelayChange[]): number {
  const rows = changes.filter((c) => c.kind !== "policy").length;
  return rows > 0 ? rows : changes.length;
}

/** The review's words for one change. */
export function changeLabel(c: RelayChange): string {
  switch (c.kind) {
    case "add":
      return `Start using ${c.name}`;
    case "remove":
      return `Stop using ${c.name}`;
    case "drop-unknown":
      return `Remove ${c.name} from the saved list`;
    case "add-unknown":
      return `Add ${c.name} to the saved list`;
    case "policy":
      return c.automatic
        ? "Future authorized relays will join automatically"
        : "Future authorized relays will no longer join automatically";
  }
}

/** A draft change's words: a change that returns a relay to what the
 * running daemon does already cancels a saved change, so it reads as
 * keeping, not starting or stopping. */
export function draftChangeLabel(
  c: RelayChange,
  running: Selection,
  authorized: readonly string[],
): string {
  if (c.kind === "add" && selects(running, c.name, authorized)) return `Keep ${c.name}`;
  if (c.kind === "remove" && !selects(running, c.name, authorized)) {
    return `Keep ${c.name} unused`;
  }
  return changeLabel(c);
}

/** The draft after the operator ticks or unticks `name`. Every authorized
 * box ticked by an edit, with no names outside the list left, chooses the
 * absent key; any other state is an explicit list in ceiling order, then
 * the remaining outside names. An empty authorized list never reads as
 * "all ticked". */
export function toggle(
  base: Selection,
  name: string,
  checked: boolean,
  authorized: readonly string[],
): Selection {
  const ticked = authorized.filter((n) =>
    n === name ? checked : selects(base, n, authorized),
  );
  const outside = unknownNames(base, authorized);
  if (authorized.length > 0 && ticked.length === authorized.length && outside.length === 0) {
    return null;
  }
  return [...ticked, ...outside];
}

/** The draft after the operator removes a saved name outside the list. */
export function dropUnknown(base: Selection, name: string): Selection {
  return base === null ? null : base.filter((n) => n !== name);
}

/** The draft after undoing one of its changes against the saved `saved`. */
export function undoChange(
  draft: Selection,
  saved: Selection,
  change: RelayChange,
  authorized: readonly string[],
): Selection {
  switch (change.kind) {
    case "add":
    case "remove":
      return toggle(draft, change.name, selects(saved, change.name, authorized), authorized);
    case "drop-unknown":
      // A key-absent draft has no list to put the name back into: restore
      // it as the explicit list of every authorized relay plus the name.
      return draft === null ? [...authorized, change.name] : [...draft, change.name];
    case "add-unknown":
      return dropUnknown(draft, change.name);
    case "policy":
      // Offered only when the flip is the whole draft.
      return saved;
  }
}

/** Whether `sel` leaves this seat no relay once a restart applies it.
 * Silent with no installed list: in bootstrap the config relays serve, and
 * an empty installed list is no change of the operator's. */
export function leavesNoRelay(sel: Selection, facts: RelayFacts): boolean {
  if (facts.bootstrapActive || facts.authorized.length === 0) return false;
  return facts.authorized.every((n) => !selects(sel, n, facts.authorized));
}

/** The selection the Use boxes show: the draft when there is one, else
 * the saved file, else the running echo. `null` is a selection (every
 * authorized relay), so each fallback tests for `undefined`, never `??`. */
export function shownSelection(
  draft: Selection | undefined,
  saved: Selection | undefined,
  running: Selection,
): Selection {
  if (draft !== undefined) return draft;
  if (saved !== undefined) return saved;
  return running;
}

/** The row names the table shows: the authorized list, then every name a
 * draft, the saved file or the running echo holds outside it. */
export function rowNames(
  facts: RelayFacts,
  draft: Selection | undefined,
  saved: Selection | undefined,
  running: Selection | undefined,
): string[] {
  const outside = new Set<string>();
  for (const sel of [draft, saved, running]) {
    if (sel === undefined) continue;
    for (const n of unknownNames(sel, facts.authorized)) outside.add(n);
  }
  return [...facts.authorized, ...outside];
}

/** One row's Status (the contract's precedence): a draft difference, then
 * a saved difference, then Not authorized / Waiting for relay list /
 * Pending restart, then In use / Not in use from the running effective
 * set. `draft` undefined = no draft; `saved` undefined = the file is
 * unavailable (no saved layer can be shown). The authorization and
 * bootstrap facts stay in the (i) when a pending badge wins. */
export function rowStatus(
  name: string,
  facts: RelayFacts,
  draft: Selection | undefined,
  saved: Selection | undefined,
  running: Selection,
): RowStatus {
  const a = facts.authorized;
  const inList = a.includes(name);
  const r = selects(running, name, a);
  const fact = inList
    ? ""
    : facts.bootstrapActive
      ? " No relay list is installed yet."
      : ` ${name} is not in this fleet's relay list, so the daemon skips it.`;
  if (saved !== undefined && draft !== undefined) {
    const d = selects(draft, name, a);
    const s = selects(saved, name, a);
    if (d !== s) {
      const runningNow = r
        ? `The running daemon already selects ${name}.`
        : `The running daemon does not select ${name}.`;
      const info =
        d === r
          ? `Not saved: this draft cancels the saved ${s ? "addition" : "removal"}. ${runningNow}`
          : `Not saved. The running daemon ${r ? "still selects" : "does not select"} ${name}.`;
      return { label: d ? "Pending addition" : "Pending removal", tone: "pend", info: info + fact };
    }
  }
  if (saved !== undefined) {
    const s = selects(saved, name, a);
    if (s !== r) {
      const info = s
        ? `Saved; ${name} will be selected after restart.`
        : `Saved; the running daemon still selects ${name}.`;
      return { label: s ? "Pending addition" : "Pending removal", tone: "pend", info: info + fact };
    }
  }
  if (!inList && facts.bootstrapActive) {
    return {
      label: "Waiting for relay list",
      tone: "neutral",
      info: `Saved name; no relay list is installed yet. ${name} is used once the fleet's list names it.`,
    };
  }
  if (!inList) {
    return {
      label: "Not authorized",
      tone: "pend",
      info: `Saved, but not in this fleet's relay list. The daemon skips it, and a restart does not authorize it.`,
    };
  }
  if (r && facts.stagedRebind) {
    return {
      label: "Pending restart",
      tone: "pend",
      info: "Selected, but the relay list is not in use yet. It takes effect at the next restart.",
    };
  }
  return facts.effective.has(name)
    ? {
        label: "In use",
        tone: "ok",
        info: "Selected in the current daemon echo; health is a separate observation.",
      }
    : { label: "Not in use", tone: "neutral", info: "Not selected by the current daemon." };
}

/** The saved layer's one-line summary (S against R), or "" when S = R. */
export function savedSummary(changes: readonly RelayChange[]): string {
  if (changes.length === 0) return "";
  const parts: string[] = [];
  const rows = changes.filter((c) => c.kind !== "policy").length;
  if (rows > 0) {
    parts.push(
      rows === 1
        ? "1 saved change takes effect at the next restart."
        : `${rows} saved changes take effect at the next restart.`,
    );
  }
  const policy = changes.find((c) => c.kind === "policy");
  if (policy && policy.kind === "policy") {
    parts.push(
      policy.automatic
        ? "Saved policy will include future authorized relays after restart."
        : "Saved policy will stop including future authorized relays after restart.",
    );
  }
  return parts.join(" ");
}

/** The draft layer's headline. */
export function draftHeadline(changes: readonly RelayChange[]): string {
  const n = changeCount(changes);
  return n === 1 ? "1 change not saved" : `${n} changes not saved`;
}

/** The Fleet nav dot: hollow for a draft only, filled once anything saved
 * waits for a restart; the label names every pending layer. */
export function navReminder(
  hasDraft: boolean,
  savedPending: boolean,
): { fill: "hollow" | "filled"; label: string } | undefined {
  if (hasDraft && savedPending) {
    return {
      fill: "filled",
      label: "Relay changes not saved, and saved relay changes waiting for a restart",
    };
  }
  if (savedPending) return { fill: "filled", label: "Saved relay changes waiting for a restart" };
  if (hasDraft) return { fill: "hollow", label: "Relay changes not saved" };
  return undefined;
}

// --- the ceremony composer's address field ---------------------------------

/** A new compose row's address starts with the only scheme a relay may use. */
export const RELAY_URL_PREFIX = "https://";

/** A full address pasted after the pre-filled prefix keeps its own scheme:
 * the doubled prefix is dropped. Anything else is left for the input rule. */
export function composedRelayUrl(value: string): string {
  const rest = value.slice(RELAY_URL_PREFIX.length);
  return value.startsWith(RELAY_URL_PREFIX) && /^https?:\/\//i.test(rest) ? rest : value;
}

// --- the ceremony composer's readiness -------------------------------------

/** One serialization of a drafted relay set, field by field, so a draft read
 * at two moments compares equal exactly when every row's bytes do. */
export function composeDraftKey(
  rows: readonly { name: string; url: string; region: string | null }[],
): string {
  return JSON.stringify(rows.map((r) => [r.name, r.url, r.region]));
}

/** Compose is ready only when no preview request is in flight, the preview on
 * screen was computed for exactly the current draft (`previewDraft`, the key
 * of the rows SENT with the request whose reply is shown, equals
 * `currentDraft`), that preview has no refusal, and the draft is non-empty or
 * the LAN-only confirmation is given. A pending check therefore never leaves
 * a stale preview standing in for a new draft, nor for an undone edit whose
 * own check is still running. */
// The draft-key equality is the literal form of "the rows sent are the rows
// the shown preview judged": with every edit path refreshing the preview,
// `!inFlight` implies it today, and the equality keeps holding should an edit
// path ever skip the refresh.
export function composeReady(
  preview: { errors: readonly string[] } | null,
  previewDraft: string | null,
  currentDraft: string,
  rowCount: number,
  lanOnly: boolean,
  inFlight: boolean,
): boolean {
  return (
    !inFlight &&
    preview != null &&
    previewDraft === currentDraft &&
    preview.errors.length === 0 &&
    (rowCount > 0 || lanOnly)
  );
}

// --- the ceremony composer's preview slot ----------------------------------

/** What fills the preview's slot. A clean set shows its own rows. A refused
 * set shows the refusal sentence, and the slot keeps the last clean
 * preview's rows, hidden, so that nothing below it moves; before any clean
 * preview there are none to keep. */
export function previewSlot<R>(
  errors: readonly string[],
  rows: readonly R[],
  lastCleanRows: readonly R[] | null,
): { rows: readonly R[]; rowsHidden: boolean; refused: boolean } {
  if (errors.length === 0) return { rows, rowsHidden: false, refused: false };
  return { rows: lastCleanRows ?? [], rowsHidden: true, refused: true };
}
