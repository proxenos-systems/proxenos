// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// How each sandbox's install command for the agent instructions ended (runes
// module). The Sandboxes page
// fills it from the audit rows it reads, and at a launch's end from the launch's
// own answer, so a terminal that opens at once has its mark from the start. The
// Terminal page reads it too, and the Sandboxes page unmounts when the person
// leaves it.

import type { AgentInstructionsReportView } from "./bindings/AgentInstructionsReportView";
import type { JobView } from "./bindings/JobView";
import type { RecipeLaunchEvent } from "./bindings/RecipeLaunchEvent";

export type InstructionsOutcome = Pick<
  RecipeLaunchEvent,
  "recipe_id" | "agent_instructions_result" | "agent_instructions_exit_code"
> & {
  /** The session it was learned in. A sandbox and its terminal outlive that, and
   * another daemon can have a recipe of the same id. */
  session: string | null;
};

export const launchInstructions = $state({
  /** By sandbox id. */
  outcomes: {} as Record<string, InstructionsOutcome>,
  /** The recipe whose instructions the Sandboxes page is asked to open, and its
   * outcome's session. */
  toEdit: null as { recipeId: string; session: string | null } | null,
});

/** The lists were read in `session`. A read that began before a launch ended does
 * not have its row yet, so what is known of a sandbox stays. */
export function instructionsRead(launches: RecipeLaunchEvent[], session: string): void {
  for (const l of launches) launchInstructions.outcomes[l.sandbox_id] = { ...l, session };
}

/** A launch that was pressed in `session` ended, before the lists are read again. */
export function instructionsOfLaunch(
  recipeId: string,
  session: string | null,
  job: Pick<JobView, "result">,
): void {
  if (job.result?.kind !== "recipe_launch") return;
  const report = job.result.agent_instructions_report;
  launchInstructions.outcomes[job.result.sandbox_id] = {
    recipe_id: recipeId,
    session,
    agent_instructions_result: report?.result ?? null,
    agent_instructions_exit_code: report?.exit_code ?? null,
  };
}

/** The launch's own report, while the app and its session last. */
export function instructionsReport(
  jobs: Record<string, Pick<JobView, "result">>,
  sandboxId: string,
): AgentInstructionsReportView | null {
  for (const { result } of Object.values(jobs)) {
    if (result?.kind === "recipe_launch" && result.sandbox_id === sandboxId) {
      return result.agent_instructions_report;
    }
  }
  return null;
}
