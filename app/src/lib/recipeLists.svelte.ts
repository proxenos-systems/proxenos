// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// The lists of the Sandboxes page, with the session they were read in (runes
// module). They count only while that session is the connected one. So nothing is
// cleared when another daemon answers, and an old read that ends late changes
// nothing. The page unmounts when the person leaves it; what still runs then
// reads for the next one.

import type { CredentialView } from "./bindings/CredentialView";
import type { RecipeLaunchEvent } from "./bindings/RecipeLaunchEvent";
import type { RecipeView } from "./bindings/RecipeView";
import type { SandboxView } from "./bindings/SandboxView";
import { connectedSession } from "./daemon.svelte";
import {
  credentialsList,
  describeError,
  recipeLaunchesRecent,
  recipesList,
  sandboxesList,
} from "./ipc";
import { instructionsRead } from "./launchInstructions.svelte";
import { NewestRead } from "./newestRead";

export interface Lists {
  session: string;
  recipes: RecipeView[];
  /** The daemon's default agent instructions; `null` = it is older than they
   * are. */
  defaultInstructions: string | null;
  sandboxes: SandboxView[];
  launches: RecipeLaunchEvent[];
  credentials: CredentialView[];
}

export class RecipeLists {
  private reads = new NewestRead();
  /** The last good read. */
  private last: Lists | null = $state.raw(null);
  /** Why the last read failed. */
  private failure: { session: string; text: string } | null = $state.raw(null);
  /** A read runs. */
  reading = $state(false);

  /** The last good read of the connected session. It stays while another read
   * runs, and when that one fails. */
  get current(): Lists | null {
    return this.last?.session === connectedSession() ? this.last : null;
  }

  /** Why the connected session's last read failed, until one works. */
  get error(): string | null {
    return this.failure?.session === connectedSession() ? this.failure.text : null;
  }

  /** A read of the connected session has ended, well or badly. */
  get ended(): boolean {
    return this.current !== null || this.error !== null;
  }

  /** Whether an empty list means that there is nothing: no read runs, and the
   * last one ended well. */
  get fresh(): boolean {
    return this.current !== null && !this.reading && this.error === null;
  }

  /** Whether the lists are the connected daemon's and do not have this recipe.
   * Not read is not removed. */
  lacks(recipeId: string): boolean {
    return this.current !== null && !this.current.recipes.some((r) => r.id === recipeId);
  }

  /** Reads them all again. The answer is `NewestRead`'s: whether the read that
   * began last went well. */
  read(): Promise<boolean> {
    const session = connectedSession();
    if (session === null) return Promise.resolve(false);
    return this.reads.run(async (isNewest) => {
      this.reading = true;
      try {
        const [list, sandboxes, launches, credentials] = await Promise.all([
          recipesList(),
          sandboxesList(false),
          recipeLaunchesRecent(),
          // Only the editor needs them: a failure hides no list. Read with the
          // others, so that no editor opens with another daemon's.
          credentialsList().catch(() => []),
        ]);
        if (!isNewest()) return false;
        this.last = {
          session,
          recipes: list.recipes,
          defaultInstructions: list.default_agent_instructions,
          sandboxes,
          launches,
          credentials,
        };
        this.failure = null;
        instructionsRead(launches, session);
        return true;
      } catch (e) {
        if (isNewest()) this.failure = { session, text: describeError(e) };
        return false;
      } finally {
        if (isNewest()) this.reading = false;
      }
    });
  }
}

/** The app's one instance. */
export const lists = new RecipeLists();
