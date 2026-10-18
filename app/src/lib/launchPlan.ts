// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// What the launch dialog says about a role this app build cannot name (PR
// #642 D4/D5). The plan marks such a role `known: false` and realizes it
// like a workspace: where that binds, the launch is refused naming it;
// where it is guest scratch, the dialog says so. Svelte-free, so `node
// --test` pins it (app/tests/).

import type { LaunchRoleView } from "./bindings/LaunchRoleView";

/** The refusal line for an unknown role that needs a folder, or null. */
export function unknownRoleRefusal(roles: LaunchRoleView[]): string | null {
  const r = roles.find((x) => !x.known && x.required);
  return r
    ? `This recipe declares the role ${r.role}, which this app cannot supply a folder for. Launch it from the CLI with an explicit path.`
    : null;
}

/** One sentence per unknown role that becomes guest scratch, naming its
 * guest path (the coordinator's D5 wording). */
export function unknownScratchNotes(roles: LaunchRoleView[]): string[] {
  return roles
    .filter((x) => !x.known && x.temporary)
    .map((x) => `${x.guest_path} starts empty and is lost when the sandbox ends.`);
}
