// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// Shared async-job state (runes module). The Rust job watcher emits a
// `job-changed` Tauri event per state change; one app-level listener
// folds them into this $state map, and panes derive from it. Jobs are
// session-scoped daemon-side (8.2): another session clears them.

import { listen } from "@tauri-apps/api/event";
import type { JobView } from "./bindings/JobView";
import type { SandboxView } from "./bindings/SandboxView";
import { calibrateSubmit, describeError } from "./ipc";
import { errors } from "./launchErrors.svelte";
import { instructionsOfLaunch } from "./launchInstructions.svelte";

// Keep in lockstep with JOB_CHANGED_EVENT in app/src-tauri/src/jobs.rs
// (only the name can drift; the payload type is codegen'd).
const JOB_CHANGED_EVENT = "job-changed";

export const jobs = $state({
  byId: {} as Record<string, JobView>,
  // Submit-time context the wire deliberately doesn't echo (JobProto
  // carries no request): which pool a calibrate job belongs to.
  calibratingPool: {} as Record<string, string>,
  // Same for launches: which recipe (id + display name) a
  // recipe_launch job was submitted for, when, and in which session.
  // `attach` is the program to open in a terminal when it has started,
  // `null` for a launch without one: kept here, because the page that asked
  // may be gone by then.
  launchingRecipe: {} as Record<
    string,
    {
      recipeId: string;
      name: string;
      startedAt: number;
      attach: string[] | null;
      session: string | null;
    }
  >,
  /** Why the last calibration failed or was refused, until the next one or a
   * Refresh. */
  calibrationError: null as string | null,
});

let listening = false;

/** Install the app-level job-event listener (idempotent; called once
 * from the shell). */
export async function initJobEvents(): Promise<void> {
  if (listening) return;
  listening = true;
  await listen<JobView>(JOB_CHANGED_EVENT, (e) => {
    jobs.byId[e.payload.id] = e.payload;
  });
}

/** Asks the daemon to calibrate a pool. */
export async function calibrate(poolId: string): Promise<void> {
  jobs.calibrationError = null;
  try {
    jobs.calibratingPool[await calibrateSubmit(poolId)] = poolId;
  } catch (e) {
    jobs.calibrationError = describeError(e);
  }
}

/** Takes the calibrations that have ended off the list and keeps why one
 * failed. Returns whether any had. */
export function calibrationsEnded(): boolean {
  let any = false;
  for (const jobId of Object.keys(jobs.calibratingPool)) {
    const job = jobs.byId[jobId];
    if (!job || job.state === "running") continue;
    any = true;
    delete jobs.calibratingPool[jobId];
    if (job.state === "failed") {
      jobs.calibrationError = `Calibration failed: ${job.error_message ?? job.error_code ?? "unknown"}`;
    }
  }
  return any;
}

/** Record which recipe a freshly submitted launch job targets. */
export function trackLaunch(
  jobId: string,
  recipeId: string,
  name: string,
  attach: string[] | null,
  session: string | null,
): void {
  jobs.launchingRecipe[jobId] = { recipeId, name, startedAt: Date.now(), attach, session };
}

/** A launch that runs has no `reason`, one that failed keeps its row and says
 * why. */
export interface LaunchRow {
  jobId: string;
  name: string;
  startedAt: number;
  recipeId: string | null;
  reason: string | null;
}

/** The rows of the launches, the newest first. */
export function launchRows(): LaunchRow[] {
  const running = Object.entries(jobs.launchingRecipe)
    .filter(([jobId]) => (jobs.byId[jobId]?.state ?? "running") === "running")
    .map(([jobId, t]) => ({
      jobId,
      name: t.name,
      startedAt: t.startedAt,
      recipeId: t.recipeId,
      reason: null,
    }));
  const failed = errors.launch.flatMap((r) =>
    r.launch ? [{ ...r.launch, recipeId: null, reason: r.text }] : [],
  );
  return [...running, ...failed].sort((a, b) => b.startedAt - a.startedAt);
}

export type RunningRow =
  | { id: string; at: number; launch: LaunchRow; sandbox: null }
  | { id: string; at: number; launch: null; sandbox: SandboxView };

/** The launches and the sandboxes in one list, the newest first: a launch by its
 * start, a sandbox by its creation, which is after its launch's start. So one
 * that has just been created is above every launch that began before that. */
export function newestFirst(launches: LaunchRow[], sandboxes: SandboxView[]): RunningRow[] {
  return [
    ...launches.map((l) => ({ id: l.jobId, at: l.startedAt, launch: l, sandbox: null })),
    ...sandboxes.map((s) => ({ id: s.id, at: Date.parse(s.created_at), launch: null, sandbox: s })),
  ].sort((a, b) => b.at - a.at);
}

/** A terminal to open: a sandbox, its tab's title and the program. */
export interface Terminal {
  sandboxId: string;
  title: string;
  argv: string[];
}

/** Takes the launches that have ended off the list; each that failed leaves its
 * reason, and `failed` is the job of the newest that did. `attach` is the
 * terminal that launch-and-attach asked for, of the newest launch if there are
 * several. It is `null` while a dialog is open on the page, and for a person who
 * comes back to the page (`returning`) and has another terminal open: opening
 * one would take them away from what they do. The sandbox then stands in the
 * list, with its Attach. */
export function launchesEnded(page: {
  returning: boolean;
  dialogOpen: boolean;
  terminalOpen: boolean;
}): { any: boolean; failed: string | null; attach: Terminal | null } {
  let any = false;
  let failed: { jobId: string; startedAt: number } | null = null;
  let newest: (Terminal & { startedAt: number }) | null = null;
  for (const [jobId, t] of Object.entries(jobs.launchingRecipe)) {
    const job = jobs.byId[jobId];
    if (!job || job.state === "running") continue;
    any = true;
    if (job.state === "failed" && t.startedAt >= (failed?.startedAt ?? 0)) {
      failed = { jobId, startedAt: t.startedAt };
    }
    delete jobs.launchingRecipe[jobId];
    errors.launchEnded({ jobId, name: t.name, startedAt: t.startedAt }, job);
    instructionsOfLaunch(t.recipeId, t.session, job);
    if (
      t.attach &&
      job.state !== "failed" &&
      job.result?.kind === "recipe_launch" &&
      t.startedAt >= (newest?.startedAt ?? 0)
    ) {
      newest = {
        sandboxId: job.result.sandbox_id,
        title: t.name,
        argv: t.attach,
        startedAt: t.startedAt,
      };
    }
  }
  const held = page.dialogOpen || (page.returning && page.terminalOpen);
  const ended = { any, failed: failed?.jobId ?? null };
  if (!newest || held) return { ...ended, attach: null };
  const { sandboxId, title, argv } = newest;
  return { ...ended, attach: { sandboxId, title, argv } };
}

/** The last session that a read showed, and the state folder it was opened with. */
let session: string | null = null;
let folder: string | null = null;

/** The connection's status was read. Another session: every job of the last one
 * died with it (8.2 registry semantics), also when Apply & reconnect replaced it
 * with no disconnect between. No session changes nothing: a connect that failed
 * reads as none, although the app core keeps the old one, and the next read
 * shows it again, its launches still running. A launch that failed while
 * another page was open still tells its reason. A session with another state
 * folder is another daemon's: no reason goes along, since the sandbox it names
 * is not there. */
export function jobsForSession(id: string | null, stateDir: string): void {
  if (id === null || id === session) return;
  session = id;
  for (const [jobId, { name, startedAt }] of Object.entries(jobs.launchingRecipe)) {
    const job = jobs.byId[jobId];
    if (job) errors.launchEnded({ jobId, name, startedAt }, job);
  }
  calibrationsEnded();
  if (folder !== null && folder !== stateDir) {
    errors.startAfresh();
    jobs.calibrationError = null;
  }
  folder = stateDir;
  jobs.byId = {};
  jobs.calibratingPool = {};
  jobs.launchingRecipe = {};
}
