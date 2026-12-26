// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// What a save from the recipe editor sends: the commands as they were loaded,
// unless the person edited one.

import { describe, expect, it } from "vitest";
import type { RecipeView } from "../src/lib/bindings/RecipeView";
import { argvField, argvOf, clearedField, recipeToSave } from "../src/lib/recipeDraft";

// The shapes of the shipped setup commands: one script as one argument, on
// one line (claude-code) or on several (pi, opencode).
const SHIPPED = {
  "claude-code": ["sh", "-c", "if { latest=$(npm view x version); }; then echo ok; else npm i; fi"],
  pi: ["sh", "-c", "set -e\nmkdir -p \"$HOME/.pi/agent\"\nnode -e 'f(\"a  b\")'\n"],
  opencode: ["sh", "-c", 'set -e\ncat > "$HOME/c.json" <<EOF\n{ "a": 1 }\nEOF\nnpm i\n'],
};

const recipe = (over: Partial<RecipeView> = {}) =>
  ({
    id: "r1",
    content_hash: "h1",
    name: "claude-code",
    setup_command: SHIPPED["claude-code"],
    entrypoint: ["claude"],
    limits: { memory_bytes: 4, cpu_millicores: 2000, pids_max: 4096, wall_time_ms: 1 },
    credential_handles: [],
    ...over,
  }) as unknown as RecipeView;

/** The pane's steps: open the editor, change the draft and the texts, save. */
function save(
  loaded: RecipeView,
  edit: (r: RecipeView) => void = () => {},
  texts: { entrypoint?: string; setup?: string } = {},
): RecipeView {
  const draft = structuredClone(loaded);
  const entrypoint = argvField(draft.entrypoint);
  const setup = argvField(draft.setup_command ?? []);
  edit(draft);
  return recipeToSave(
    draft,
    { ...entrypoint, text: texts.entrypoint ?? entrypoint.text },
    { ...setup, text: texts.setup ?? setup.text },
  );
}

describe("a save", () => {
  it.each(Object.entries(SHIPPED))("of %s with a new memory limit changes that alone", (_, cmd) => {
    const loaded = recipe({ setup_command: cmd });
    const sent = save(loaded, (r) => (r.limits.memory_bytes = 8));
    expect(sent).toEqual({ ...loaded, limits: { ...loaded.limits, memory_bytes: 8 } });
  });

  it("splits an edited command at spaces, and leaves the other one", () => {
    const loaded = recipe({ setup_command: ["npm", "install"], entrypoint: ["pi"] });
    const sent = save(loaded, undefined, { setup: "  npm  install -g pi " });
    expect(sent.setup_command).toEqual(["npm", "install", "-g", "pi"]);
    expect(sent.entrypoint).toEqual(["pi"]);
  });

  it("keeps no setup as none, and an emptied one becomes none", () => {
    expect(save(recipe({ setup_command: null })).setup_command).toBeNull();
    const emptied = save(recipe({ setup_command: ["true"] }), undefined, { setup: " " });
    expect(emptied.setup_command).toBeNull();
  });

  it("sends none, or what was typed, for a shipped setup that was cleared", () => {
    const loaded = recipe();
    const entrypoint = argvField(loaded.entrypoint);
    const cleared = clearedField();
    expect(cleared.editable).toBe(true);
    expect(recipeToSave(loaded, entrypoint, cleared).setup_command).toBeNull();
    const typed = recipeToSave(loaded, entrypoint, { ...cleared, text: "npm i" });
    expect(typed.setup_command).toEqual(["npm", "i"]);
  });

  it("of a new recipe sends what was typed", () => {
    const sent = save(recipe({ setup_command: null, entrypoint: [] }), undefined, {
      entrypoint: "claude --verbose",
    });
    expect(sent.entrypoint).toEqual(["claude", "--verbose"]);
  });

  it("names an injected credential's operation after its variable", () => {
    const handle = (operation: string) => ({ operation, env_name: "NEW" });
    const loaded = recipe({
      credential_handles: ["", "env_inject:OLD", "sign"].map(handle) as never,
    });
    expect(save(loaded).credential_handles.map((c) => c.operation)).toEqual([
      "env_inject:NEW",
      "env_inject:NEW",
      "sign",
    ]);
  });
});

describe("a command's field", () => {
  it("is editable only when its text gives the same command back", () => {
    expect(argvField([]).editable).toBe(true);
    expect(argvField(["npm", "install", "-g"]).editable).toBe(true);
    for (const cmd of [...Object.values(SHIPPED), ["echo", ""], ["a\tb"], [" a"]]) {
      expect(argvField(cmd).editable).toBe(false);
    }
  });

  it("that was cleared keeps its hint's place, and one editable from the start has none", () => {
    expect(clearedField().cleared).toBe(true);
    expect(argvField([]).cleared).toBe(false);
    expect(argvField(SHIPPED.pi).cleared).toBe(false);
  });

  it("that is not editable stands for the loaded command, whatever its text", () => {
    const field = argvField(["echo", "a b"]);
    expect(argvOf({ ...field, text: "echo c" })).toEqual(["echo", "a b"]);
  });
});
