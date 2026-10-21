<!-- SPDX-License-Identifier: AGPL-3.0-only
     Copyright 2026 Proxenos Systems PBC

     Copies one full value (a key fingerprint, a device id, a host path)
     where the screen shows a shortened or chunked rendering of it. The
     WebView's own clipboard API, so no Tauri permission is added. The
     label flips to "Copied" in place; the button's width is fixed by its
     longest label, so nothing beside it moves (no-CLS). A refused write
     says so in the same place rather than failing silently. -->
<script lang="ts">
  let { value, label = "Copy", name }: { value: string; label?: string; name: string } =
    $props();

  let copyState: "idle" | "copied" | "failed" = $state("idle");
  let timer: ReturnType<typeof setTimeout> | undefined;

  async function copy() {
    clearTimeout(timer);
    try {
      await navigator.clipboard.writeText(value);
      copyState = "copied";
    } catch {
      copyState = "failed";
    }
    timer = setTimeout(() => (copyState = "idle"), 1500);
  }
</script>

<button class="btn small copy" aria-label={`${label} ${name}`} title={value} onclick={copy}>
  <span class:hidden={copyState !== "idle"}>{label}</span>
  <span class="alt" class:hidden={copyState !== "copied"}>Copied</span>
  <span class="alt" class:hidden={copyState !== "failed"}>Copy failed</span>
</button>

<style>
  .copy {
    display: inline-grid;
    padding: 2px 10px;
    font-size: 12px;
  }

  /* All three labels share one grid cell, so the widest sets the width. */
  .copy > span {
    grid-area: 1 / 1;
  }

  .hidden {
    visibility: hidden;
  }
</style>
