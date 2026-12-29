// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// The one dot on Settings has two reasons, each with its own owner. Both write
// it here, so that neither takes away the other's.

import { ui, type NavReminder } from "./ui.svelte";

/** The dot for the two reasons; its label names each that holds. The daemon's
 * comes first: it can be settled at once, in the pane itself. */
export function settingsDot(daemonOld: boolean, versionOld: boolean): NavReminder | null {
  if (daemonOld && versionOld) {
    return {
      fill: "filled",
      label: "The daemon is older than this app, and this version is more than 90 days old",
    };
  }
  if (daemonOld) return { fill: "filled", label: "The daemon is older than this app" };
  if (versionOld) return { fill: "filled", label: "This version is more than 90 days old" };
  return null;
}

const reasons = { daemonOld: false, versionOld: false };

/** Set one reason, and the dot with it. */
export function markSettings(changed: Partial<typeof reasons>): void {
  Object.assign(reasons, changed);
  const dot = settingsDot(reasons.daemonOld, reasons.versionOld);
  if (dot) ui.reminders.Settings = dot;
  else delete ui.reminders.Settings;
}
