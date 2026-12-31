<!-- SPDX-License-Identifier: AGPL-3.0-only
     Copyright 2026 Proxenos Systems PBC

     The mark "Agent instructions not installed" (`future/0214`): a small sign
     beside a running sandbox's name and on its terminal's tab, and the box behind
     it. Nothing where the install command ended well or the recipe has none. What
     the command printed was chosen in the sandbox: it is shown as plain text
     only. -->
<script lang="ts">
  import Icon from "./icons/Icon.svelte";
  import { instructionsNotInstalled, installOutput, whyNotInstalled } from "./agentInstructions";
  import { connectedSession } from "./daemon.svelte";
  import { jobs } from "./jobs.svelte";
  import { launchInstructions, instructionsReport } from "./launchInstructions.svelte";
  import { recipeChange } from "./recipeChange.svelte";
  import { lists } from "./recipeLists.svelte";
  import { ui } from "./ui.svelte";

  let { sandboxId }: { sandboxId: string } = $props();

  let box: HTMLDialogElement | undefined = $state();
  const outcome = $derived(launchInstructions.outcomes[sandboxId]);
  const report = $derived(instructionsReport(jobs.byId, sandboxId));
  const printed = $derived(installOutput(report));
  /** Why its recipe cannot be opened, or nothing. */
  const why = $derived.by(() => {
    if (outcome?.session !== connectedSession()) {
      return "This sandbox is from an earlier connection. Open Sandboxes, then try again.";
    }
    return lists.lacks(outcome.recipe_id) ? "This recipe was removed." : "";
  });

  function openInstructions() {
    box?.close();
    launchInstructions.toEdit = { recipeId: outcome.recipe_id, session: outcome.session };
    ui.active = "Sandboxes";
  }
</script>

{#if outcome && instructionsNotInstalled(outcome)}
  <button
    class="mark"
    title="Agent instructions not installed"
    aria-disabled={recipeChange.running}
    onclick={() => recipeChange.running || box?.showModal()}
  >
    <Icon name="warning" label="Agent instructions not installed" size={14} />
  </button>
  <dialog bind:this={box}>
    <h3>Agent instructions not installed</h3>
    <p>The sandbox is running, but the agent might not have its instructions.</p>
    <p>{whyNotInstalled(outcome, report)}</p>
    {#if printed.line}
      <p class="muted">{printed.line}</p>
    {/if}
    {#if printed.output}
      <pre>{printed.output}</pre>
    {/if}
    <div class="actions">
      <button class="btn" onclick={() => box?.close()}>Close</button>
      <button
        class="btn primary"
        disabled={why !== ""}
        title={why}
        onclick={openInstructions}
      >
        Edit instructions
      </button>
    </div>
  </dialog>
{/if}

<style>
  .mark {
    border: none;
    background: transparent;
    padding: 3px 5px;
    line-height: 1;
    /* The Terminal's active tab is dark in both themes and sets its own. */
    color: var(--instructions-mark, var(--warn));
    cursor: pointer;
  }

  dialog {
    width: 90vw;
    max-width: 560px;
    padding: 20px 24px;
    border: 1px solid var(--border);
    border-radius: 10px;
    font-size: 13px;
    white-space: normal;
  }

  dialog::backdrop {
    background: var(--backdrop);
  }

  h3 {
    margin: 0 0 10px;
    font-size: 15px;
  }

  p {
    margin: 0 0 8px;
  }

  pre {
    max-height: 40vh;
    margin: 0;
    padding: 8px;
    overflow: auto;
    border: 1px solid var(--border);
    border-radius: 6px;
    font-size: 12px;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    /* A direction mark in the output cannot turn the text around it. */
    unicode-bidi: isolate;
  }

  .actions {
    margin: 18px 0 0;
    justify-content: flex-end;
  }
</style>
