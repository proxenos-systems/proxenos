<!-- SPDX-License-Identifier: AGPL-3.0-only
     Copyright 2026 Proxenos Systems PBC

     An on/off switch with its state word (PRD ux.md D9): a real button
     with role="switch" + aria-checked, so it keeps an accessible name, a
     checked state and keyboard operation (Space/Enter) like the checkbox
     it replaces. The state word sits beside the label and never changes
     the control's size (no-CLS). -->
<script lang="ts">
  let {
    checked,
    disabled = false,
    label,
    stateWord,
    onchange,
  }: {
    checked: boolean;
    disabled?: boolean;
    label: string;
    stateWord: string;
    onchange: (next: boolean) => void;
  } = $props();

  // The name is the label alone; the state word is a description, so the
  // name stays stable across toggles and the state is not read twice
  // (aria-checked already carries on/off).
  const stateId = $props.id();
</script>

<button
  class="switch"
  class:on={checked}
  role="switch"
  aria-checked={checked}
  aria-label={label}
  aria-describedby={stateId}
  {disabled}
  onclick={() => onchange(!checked)}
>
  <span class="track" aria-hidden="true"><span class="knob"></span></span>
  <span class="label">{label}</span>
  <span class="state" id={stateId}>{stateWord}</span>
</button>

<style>
  .switch {
    display: inline-flex;
    align-items: center;
    gap: 10px;
    margin: 8px 0;
    padding: 2px 0;
    border: none;
    background: transparent;
    color: var(--fg);
    font: inherit;
    cursor: pointer;
    text-align: left;
  }

  .switch:disabled {
    cursor: default;
    opacity: 0.55;
  }

  .track {
    position: relative;
    flex: none;
    width: 30px;
    height: 18px;
    border-radius: 9px;
    background: var(--border);
    transition: background 120ms;
  }

  .knob {
    position: absolute;
    top: 2px;
    left: 2px;
    width: 14px;
    height: 14px;
    border-radius: 50%;
    /* Off: a muted knob, so it stays visible on the --border track in the
       dark scheme too (--bg on --border is ~1.4:1 there). */
    background: var(--fg-muted);
    transition: transform 120ms;
  }

  .switch.on .track {
    background: var(--brand);
  }

  .switch.on .knob {
    background: var(--on-brand);
    transform: translateX(12px);
  }

  .switch:focus-visible {
    outline: 2px solid var(--brand);
    outline-offset: 3px;
    border-radius: 4px;
  }

  .state {
    color: var(--fg-muted);
    font-size: 13px;
  }
</style>
