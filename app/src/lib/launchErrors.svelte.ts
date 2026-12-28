// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// The Sandboxes page's error lines. Every reload of the lists clears the
// page's own, and the end of any launch reloads them: a failed launch's reason
// in that line was gone before it was drawn (#28).

import type { JobView } from "./bindings/JobView";

interface Reason {
  text: string;
  /** The sandbox it is about, where the text does not say so. */
  sandbox?: string;
}

export class LaunchErrors {
  /** What the last read or change on the page ran into. */
  page: string | null = $state(null);
  /** What went wrong with launches, their terminals or their workspace folders,
   * oldest first: two launches can run at once, and each may leave a sandbox to
   * destroy. */
  launch: Reason[] = $state([]);
  /** When the person destroyed which sandbox. */
  private gone = new Map<string, number>();

  /** The lists are read again. */
  reload(): void {
    this.page = null;
  }

  /** A launch, or an attach by hand, begins; or the person pressed Refresh.
   * Returns what puts the reasons back, for a launch that was refused at once:
   * none began. */
  startAfresh(): () => void {
    const earlier = this.launch;
    const at = Date.now();
    this.launch = [];
    return () => {
      this.launch = [...earlier.filter((r) => !this.goneSince(at, r)), ...this.launch];
    };
  }

  /** The person destroyed a sandbox: a reason that asks for that is done. One
   * whose sandbox ended by itself stays, or nobody learns why it failed. */
  destroyed(sandboxId: string): void {
    const at = Date.now();
    this.gone.set(sandboxId, at);
    this.launch = this.launch.filter((r) => !this.goneSince(at, r));
  }

  /** A launch ended. Another's reason stays, however this one went. The app
   * hears of the end late: by then the person may have destroyed the sandbox,
   * and the reason says so. A launch that began after that may still name it,
   * as the one in its way. */
  launchEnded(
    { name, startedAt }: { name: string; startedAt: number },
    job: Pick<JobView, "state" | "error_code" | "error_message">,
  ): void {
    if (job.state !== "failed") return;
    const text = `${name} did not start: ${job.error_message ?? "unknown"} (${job.error_code ?? "?"})`;
    const gone = this.goneSince(startedAt, { text });
    this.add({ text: gone ? `${text} You have destroyed this sandbox since.` : text });
  }

  /** A launch began, but its choice of folder, or of none, was not saved. Not
   * the page's own line: the end of that very launch would clear it. */
  workspaceNotRemembered(why: string): void {
    this.add({ text: `the workspace folder was not remembered: ${why}` });
  }

  /** A sandbox's terminal did not open. */
  attachFailed(sandbox: string, why: string): void {
    this.add({ text: `attach failed: ${why}`, sandbox });
  }

  /** Whether the person destroyed the reason's sandbox at `at` or later. */
  private goneSince(at: number, { text, sandbox }: Reason): boolean {
    return [...this.gone].some(
      ([id, when]) => when >= at && (id === sandbox || text.includes(id)),
    );
  }

  private add(reason: Reason): void {
    this.launch = [...this.launch, reason];
  }
}

/** The page's one instance. It lives here because the page unmounts when the
 * person leaves it, also when a launch opens its terminal. */
export const errors = new LaunchErrors();
