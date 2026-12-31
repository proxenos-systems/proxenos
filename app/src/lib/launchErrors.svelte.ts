// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// The Sandboxes page's error lines. The end of any launch reads the lists
// again, so no read of them clears a line that is about something else.

import type { JobView } from "./bindings/JobView";

interface Reason {
  text: string;
  /** The sandbox whose terminal did not open, and its tab's title: the line
   * stands in the sandbox's row. */
  sandbox?: string;
  title?: string;
  /** The launch that failed: the line stands in the row it had. */
  launch?: EndedLaunch;
}

/** A launch as the app tracked it. */
export interface EndedLaunch {
  jobId: string;
  name: string;
  startedAt: number;
}

export class LaunchErrors {
  private pageLine: { text: string } | null = $state(null);
  /** Why the lists on the page could not be read, until a read works. */
  read: string | null = $state(null);
  /** What went wrong with launches, their terminals or their workspace folders,
   * oldest first: two launches can run at once, and each may leave a sandbox to
   * destroy. */
  launch: Reason[] = $state([]);
  /** When the person destroyed which sandbox. */
  private gone = new Map<string, number>();

  /** What the person's last change on the page ran into. Only their next
   * action takes it away. The same words set again are a new line. */
  get page(): string | null {
    return this.pageLine?.text ?? null;
  }
  set page(text: string | null) {
    this.pageLine = text === null ? null : { text };
  }

  /** The person pressed Refresh or attaches by hand, or another daemon
   * answers: the lines go. */
  startAfresh(): void {
    this.standing()();
  }

  /** Notes the lines that stand now, and returns what takes exactly these away.
   * A launch calls it once it has begun, so a refused one changes nothing. */
  standing(): () => void {
    const { pageLine, launch } = this;
    return () => {
      if (this.pageLine === pageLine) this.pageLine = null;
      this.launch = this.launch.filter((r) => !launch.includes(r));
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
    launch: EndedLaunch,
    job: Pick<JobView, "state" | "error_code" | "error_message">,
  ): void {
    if (job.state !== "failed") return;
    const text = `${launch.name} did not start: ${job.error_message ?? "unknown"} (${job.error_code ?? "?"})`;
    const gone = this.goneSince(launch.startedAt, { text });
    this.add({
      text: gone ? `${text} You have destroyed this sandbox since.` : text,
      launch,
    });
  }

  /** The launch of the recipe `name` began, but its choice of folder, or of
   * none (`cleared`), was not saved. */
  workspaceNotSaved(name: string, cleared: boolean, why: string): void {
    const what = cleared ? "forgotten" : "remembered";
    this.add({ text: `${name}: the workspace folder was not ${what}: ${why}` });
  }

  /** A sandbox's terminal did not open. No reason for one that the person has
   * destroyed. */
  attachFailed(sandbox: string, title: string, why: string): void {
    if (this.gone.has(sandbox)) return;
    this.launch = this.launch.filter((r) => r.sandbox !== sandbox);
    this.add({ text: `attach failed: ${why}`, sandbox, title });
  }

  /** The lines without a row, for the top of the page. `sandboxes` are those in
   * the list, `null` before it is read. A terminal's reason comes last, once its
   * sandbox is not in the list, and names what the row would. */
  withoutRow(sandboxes: string[] | null): string[] {
    const own = this.launch.filter((r) => !r.launch && !r.sandbox);
    const gone = this.launch.filter(
      (r) => r.sandbox && sandboxes && !sandboxes.includes(r.sandbox),
    );
    return [...own.map((r) => r.text), ...gone.map((r) => `${r.title}: ${r.text}`)];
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
