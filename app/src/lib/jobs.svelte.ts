// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// Shared async-job state (runes module). The Rust job watcher emits a
// `job-changed` Tauri event per state change; one app-level listener
// folds them into this $state map, and panes derive from it. Jobs are
// session-scoped daemon-side (8.2): another session clears them.

import { listen } from "@tauri-apps/api/event";
import type { JobView } from "./bindings/JobView";
import { errors } from "./launchErrors.svelte";

// Keep in lockstep with JOB_CHANGED_EVENT in app/src-tauri/src/jobs.rs
// (only the name can drift; the payload type is codegen'd).
const JOB_CHANGED_EVENT = "job-changed";

export const jobs = $state({
  byId: {} as Record<string, JobView>,
  // Submit-time context the wire deliberately doesn't echo (JobProto
  // carries no request): which pool a calibrate job belongs to.
  calibratingPool: {} as Record<string, string>,
  // Same for launches: which recipe (id + display name) a
  // recipe_launch job was submitted for, and when.
  launchingRecipe: {} as Record<
    string,
    { recipeId: string; name: string; startedAt: number }
  >,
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

/** Record which pool a freshly submitted calibrate job targets. */
export function trackCalibrate(jobId: string, poolId: string): void {
  jobs.calibratingPool[jobId] = poolId;
}

/** Drop a finished (or vanished) calibrate job's tracking. */
export function untrackCalibrate(jobId: string): void {
  delete jobs.calibratingPool[jobId];
}

/** Record which recipe a freshly submitted launch job targets. */
export function trackLaunch(
  jobId: string,
  recipeId: string,
  name: string,
): void {
  jobs.launchingRecipe[jobId] = { recipeId, name, startedAt: Date.now() };
}

/** Drop a finished (or vanished) launch job's tracking. */
export function untrackLaunch(jobId: string): void {
  delete jobs.launchingRecipe[jobId];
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
  for (const [jobId, launch] of Object.entries(jobs.launchingRecipe)) {
    const job = jobs.byId[jobId];
    if (job) errors.launchEnded(launch, job);
  }
  if (folder !== null && folder !== stateDir) errors.startAfresh();
  folder = stateDir;
  jobs.byId = {};
  jobs.calibratingPool = {};
  jobs.launchingRecipe = {};
}
