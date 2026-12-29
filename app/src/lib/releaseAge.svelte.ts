// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// The age of this release, shell-wide: whoever serves the update file can keep
// serving an old one, so the app says by itself when its release is more than 90
// days old. It only says so; it blocks nothing.

import { releaseAgeNotice } from "./ipc";
import { markSettings } from "./settingsDot";

export const releaseAge = $state({
  /** The release's date as text once it is more than 90 days ago. */
  date: null as string | null,
});

/** Ask the app core afresh. A question that fails changes nothing on the page. */
export async function checkReleaseAge(): Promise<void> {
  try {
    releaseAge.date = await releaseAgeNotice();
  } catch (e) {
    console.warn("could not read the release's age:", e);
    return;
  }
  markSettings({ versionOld: releaseAge.date !== null });
}

let started = false;

/** Ask at the start and every 6 hours, for an app that is left open. Called
 * once, from the shell. */
export function initReleaseAge(): void {
  if (started) return;
  started = true;
  void checkReleaseAge();
  setInterval(() => void checkReleaseAge(), 6 * 60 * 60 * 1000);
}
