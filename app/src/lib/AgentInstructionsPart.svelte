<!-- SPDX-License-Identifier: AGPL-3.0-only
     Copyright 2026 Proxenos Systems PBC

     The recipe editor's section "Agent instructions" (`future/0214`), the same in
     every recipe: the text and the command that this recipe holds. Its line is
     always there; the rest opens by the person's own click, by a save that was
     refused because of it, or from the mark "Agent instructions not
     installed". "Off" shows what the recipe keeps grayed out, until it is cleared;
     else every box keeps its place in every state (no-CLS). The rules are in
     agentInstructions.ts. -->
<script lang="ts">
  import {
    chooseInstructions,
    clearInstructions,
    keptInstructions,
    instructionsLine,
    instructionsProblem,
    type InstructionsDraft,
  } from "./agentInstructions";

  let {
    draft = $bindable(),
    open = $bindable(),
    defaultText,
  }: {
    draft: InstructionsDraft;
    open: boolean;
    /** The daemon's; `null` = it is older than the agent instructions. */
    defaultText: string | null;
  } = $props();

  const uid = $props.id();
  const kept = $derived(defaultText === null ? null : keptInstructions(draft, defaultText));
  const CHOICES: [InstructionsDraft["choice"], string][] = [
    ["default", "Default"],
    ["custom", "Custom"],
    ["off", "Off"],
  ];
</script>

<button
  class="line"
  disabled={defaultText === null}
  aria-expanded={open}
  aria-controls="{uid}-part"
  onclick={() => (open = !open)}
>
  <span class="turn" class:open aria-hidden="true">›</span>
  Agent instructions
  <span class="state">
    {defaultText === null ? "Not available in this daemon" : instructionsLine(draft, defaultText)}
  </span>
</button>

{#if open && defaultText !== null}
  <div class="part" id="{uid}-part">
    <div class="row" role="radiogroup" aria-label="Instructions">
      <span>Instructions</span>
      {#each CHOICES as [choice, name] (choice)}
        <label>
          <input
            type="radio"
            name="{uid}-text"
            checked={draft.choice === choice}
            onchange={() => (draft = chooseInstructions(draft, choice, defaultText))}
          />
          {name}
        </label>
      {/each}
    </div>
    {#if draft.choice === "off"}
      {#if kept}
        {#if kept.text !== null}
          <label class="command off">
            Custom text (not used)
            <textarea rows="3" readonly value={kept.text}></textarea>
          </label>
        {/if}
        <label class="command off">
          Install command (not run)
          <textarea class="mono" rows="6" readonly value={kept.command}></textarea>
        </label>
        <div class="under">
          <p class="hint">
            Proxenos does not run this command and gives the agent no instructions. Instructions
            from an earlier launch stay in the agent's folder.
          </p>
          <button class="btn" onclick={() => (draft = clearInstructions())}>
            {kept.text === null ? "Clear command" : "Clear text and command"}
          </button>
        </div>
      {:else}
        <p class="hint">
          Proxenos gives the agent no instructions. Instructions from an earlier launch stay in the
          agent's folder.
        </p>
      {/if}
    {:else}
      {@const custom = draft.choice === "custom"}
      <textarea
        rows="12"
        aria-label="The text of the agent instructions"
        value={custom ? draft.custom : defaultText}
        readonly={!custom}
        oninput={(e) => (draft.custom = e.currentTarget.value)}
      ></textarea>
      <label class="command">
        Install command
        <textarea
          class="mono"
          rows="6"
          spellcheck="false"
          bind:value={draft.command}
          placeholder={`printf '%s\\n' "$PROXENOS_INSTRUCTIONS" > "$HOME/.my-agent/instructions.md"`}
        ></textarea>
      </label>
      <p class="problem" role="status">{instructionsProblem(draft) ?? ""}</p>
      <p class="hint">
        Proxenos runs this command at each launch, after the setup command.
        <span class="mono">$PROXENOS_INSTRUCTIONS</span> contains the text.
      </p>
    {/if}
  </div>
{/if}

<style>
  .line {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    margin: 10px 0 8px;
    padding: 4px 0;
    border: none;
    background: transparent;
    font: inherit;
    font-size: 12px;
    color: var(--fg);
    text-align: left;
    cursor: pointer;
  }

  .line:disabled {
    cursor: default;
    color: var(--fg-muted);
  }

  .turn {
    width: 1em;
    text-align: center;
    font-size: 15px;
    line-height: 1;
  }

  .turn.open {
    transform: rotate(90deg);
  }

  .state,
  .row,
  .command,
  .hint {
    font-size: 12px;
    color: var(--fg-muted);
  }

  .part {
    display: flex;
    flex-direction: column;
    gap: 6px;
    margin-bottom: 12px;
    padding: 10px 12px;
    border: 1px solid var(--border);
    border-radius: 6px;
  }

  .row {
    display: flex;
    gap: 12px;
  }

  .row label {
    display: flex;
    align-items: center;
    gap: 5px;
  }

  .command {
    display: flex;
    flex-direction: column;
    gap: 3px;
  }

  textarea {
    width: 100%;
    box-sizing: border-box;
    resize: vertical;
    font-size: 13px;
    padding: 4px 8px;
    border: 1px solid var(--border);
    border-radius: 6px;
    background: var(--bg);
    color: var(--fg);
  }

  textarea:not(.mono) {
    font-family: inherit;
  }

  textarea:read-only {
    color: var(--fg-muted);
  }

  .off textarea {
    background: var(--bg-sidebar);
    opacity: 0.7;
  }

  /* Reserved (no-CLS): one line, empty or not. */
  .problem {
    min-height: 1.5em;
    margin: 0;
    font-size: 12px;
    color: var(--warn);
  }

  .hint {
    margin: 0;
  }

  .under {
    display: flex;
    align-items: flex-start;
    gap: 12px;
  }

  .under .hint {
    flex: 1;
  }

  .under button {
    padding: 3px 10px;
    font-size: 12px;
    white-space: nowrap;
  }
</style>
