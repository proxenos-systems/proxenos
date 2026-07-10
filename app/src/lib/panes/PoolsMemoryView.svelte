<!-- SPDX-License-Identifier: AGPL-3.0-only
     Copyright 2026 Proxenos Systems PBC

     The Memory section (v1.0/8.4): the actively LOADED models per
     local backend — deliberately separated from the full pools table,
     because on a demand-paged backend most known models are paged out
     and consume nothing. Two representations of the same loaded set:
     a compact list with memory stats, and the proportional map (the
     probe-observed admission ceiling as the frame, weight bytes as
     box sizes, free headroom as the remainder). Read-only by design:
     managing WHAT is loaded is the engine's job (tenet 1) — this is
     the fleet's view of the consequence. -->
<script lang="ts">
  import { backendKindLabel } from "../format";
  import type { BackendView, PoolView } from "../ipc";

  let {
    backends,
    pools,
    mode,
    hostTotalBytes,
  }: {
    backends: BackendView[];
    pools: PoolView[];
    mode: "list" | "map";
    hostTotalBytes: number | null;
  } = $props();

  // Binary gigabytes labeled "GB" — the macOS memory convention
  // (Activity Monitor's), so a 128 GB machine reads 128.0, not 137.4.
  const gb = (bytes: number) => `${(bytes / 2 ** 30).toFixed(1)} GB`;

  type Box = { pool: PoolView; size: number };
  type Strip = {
    backend: BackendView;
    boxes: Box[];
    /** Loaded models the backend reported no size for. */
    unknown: PoolView[];
    loadedBytes: number;
    /** Proportional denominator: max(ceiling, Σ sizes) — estimates may
     * overshoot the ceiling; never let the map overflow its frame. */
    frame: number;
    ceiling: number | null;
    /** Host total minus the admission ceiling — memory the backend
     * will never claim (single-node v1.0: the host IS the backend's
     * machine). `null` when either side is unknown. */
    reserved: number | null;
    pagedOut: number;
    notServed: number;
  };

  const strips: Strip[] = $derived.by(() =>
    backends
      .filter((b) => b.paging_policy !== "hosted")
      .map((b) => {
        const mine = pools.filter((p) => p.backend_instance === b.id);
        const loaded = mine.filter(
          (p) => p.residency === "resident" || p.residency === "evictable",
        );
        const boxes = loaded
          .flatMap((p) =>
            p.size_bytes != null ? [{ pool: p, size: p.size_bytes }] : [],
          )
          .sort((a, z) => z.size - a.size);
        const unknown = loaded.filter((p) => p.size_bytes == null);
        const loadedBytes = boxes.reduce((sum, x) => sum + x.size, 0);
        const ceiling = b.memory_ceiling_bytes;
        const reserved =
          hostTotalBytes != null && ceiling != null && hostTotalBytes > ceiling
            ? hostTotalBytes - ceiling
            : null;
        const frame = Math.max(
          hostTotalBytes ?? 0,
          ceiling ?? 0,
          loadedBytes,
          1,
        );
        return {
          backend: b,
          boxes,
          unknown,
          loadedBytes,
          frame,
          ceiling,
          reserved,
          pagedOut: mine.filter((p) => p.residency === "paged_out").length,
          notServed: mine.filter((p) => p.residency === "not_served").length,
        };
      }),
  );

  /** State label: on a demand-paged backend a resident model is
   * resident BECAUSE it is pinned (the 0 derivation). */
  function stateLabel(s: Strip, p: PoolView): string {
    if (p.residency === "resident") {
      return s.backend.paging_policy === "demand_paged"
        ? "pinned"
        : "resident";
    }
    return "evictable";
  }

  function boxTitle(s: Strip, b: Box): string {
    return `${b.pool.model_variant_id} — ${gb(b.size)}, ${stateLabel(s, b.pool)}`;
  }
</script>

{#if strips.length === 0}
  <p class="muted">
    The memory section covers local backends only — none registered.
  </p>
{/if}

{#each strips as s (s.backend.id)}
  <div class="strip-head">
    <span>{backendKindLabel(s.backend.kind)}</span>
    <span class="muted">
      {gb(s.loadedBytes)} loaded{s.ceiling != null
        ? ` of ${gb(s.ceiling)} budget`
        : " — no ceiling reported"}{hostTotalBytes != null
        ? ` · ${gb(hostTotalBytes)} total`
        : ""}
    </span>
  </div>

  {#if mode === "list" && s.boxes.length === 0 && s.unknown.length === 0}
    <p class="muted empty">
      Nothing loaded — {s.pagedOut} model{s.pagedOut === 1 ? "" : "s"} paged
      out, loadable on demand.
    </p>
  {:else if mode === "list"}
    <table class="data loaded">
      <thead>
        <tr>
          <th>Model</th>
          <th>Size</th>
          <th>Budget share</th>
          <th>State</th>
        </tr>
      </thead>
      <tbody>
        {#each s.boxes as box (box.pool.id)}
          <tr>
            <td class="mono">{box.pool.model_variant_id}</td>
            <td>{gb(box.size)}</td>
            <td>
              {s.ceiling != null
                ? `${((box.size / s.ceiling) * 100).toFixed(0)}%`
                : "—"}
            </td>
            <td>
              <span class="badge {box.pool.residency}">
                {stateLabel(s, box.pool)}
              </span>
            </td>
          </tr>
        {/each}
        {#each s.unknown as p (p.id)}
          <tr>
            <td class="mono">{p.model_variant_id}</td>
            <td class="muted">unknown</td>
            <td class="muted">—</td>
            <td><span class="badge {p.residency}">{stateLabel(s, p)}</span></td>
          </tr>
        {/each}
      </tbody>
    </table>
    {#if s.pagedOut > 0 || s.notServed > 0}
      <p class="under muted">
        {s.pagedOut} paged out{s.notServed > 0
          ? ` · ${s.notServed} not served`
          : ""} — consuming no memory (see the pools table)
      </p>
    {/if}
  {:else}
    <div class="strip">
      {#each s.boxes as box (box.pool.id)}
        <div
          class="mem-box {box.pool.residency}"
          style:width="{(box.size / s.frame) * 100}%"
          title={boxTitle(s, box)}
        >
          <span class="label">{box.pool.model_variant_id}</span>
          <span class="size">{gb(box.size)}</span>
        </div>
      {/each}
      {#each s.unknown as p (p.id)}
        <div
          class="mem-box unknown"
          title="{p.model_variant_id} — loaded, size unknown"
        >
          ?
        </div>
      {/each}
      {#if s.ceiling != null && s.ceiling > s.loadedBytes}
        <div
          class="mem-box free"
          style:width="{((s.ceiling - s.loadedBytes) / s.frame) * 100}%"
          title="free headroom — {gb(s.ceiling - s.loadedBytes)}"
        >
          <span class="label">free · {gb(s.ceiling - s.loadedBytes)}</span>
        </div>
      {/if}
      {#if s.reserved != null && s.ceiling != null}
        <div
          class="mem-box reserved"
          style:width="{(s.reserved / s.frame) * 100}%"
          title="reserved — host memory outside the backend's admission budget ({gb(
            s.frame,
          )} total − {gb(s.ceiling)} budget)"
        >
          <span class="label">reserved · {gb(s.reserved)}</span>
        </div>
      {/if}
    </div>
    {#if s.boxes.length === 0 && s.unknown.length === 0}
      <p class="under muted">
        Nothing loaded — {s.pagedOut} model{s.pagedOut === 1 ? "" : "s"} paged
        out, loadable on demand.
      </p>
    {/if}
  {/if}
{/each}

<style>
  .strip-head {
    display: flex;
    justify-content: space-between;
    align-items: baseline;
    max-width: 880px;
    margin: 14px 0 6px;
  }

  .empty {
    margin: 4px 0 0;
  }

  table.loaded {
    max-width: 880px;
  }

  .strip {
    display: flex;
    max-width: 880px;
    height: 58px;
    border: 1px solid var(--border);
    border-radius: 8px;
    overflow: hidden;
    background: var(--bg);
  }

  .mem-box {
    display: flex;
    flex-direction: column;
    justify-content: center;
    gap: 1px;
    padding: 0 8px;
    min-width: 0;
    overflow: hidden;
    border-right: 1px solid rgba(255, 255, 255, 0.55);
    font-size: 11px;
    line-height: 1.25;
  }

  .mem-box .label,
  .mem-box .size {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .mem-box .size {
    opacity: 0.75;
  }

  /* Pinned resident: the strongest claim on memory. */
  .mem-box.resident {
    background: var(--brand);
    color: #fff;
  }

  /* Loaded but evictable under pressure. */
  .mem-box.evictable {
    background: rgba(0, 123, 167, 0.18);
    color: var(--fg);
  }

  .mem-box.unknown {
    flex: 0 0 34px;
    align-items: center;
    background: repeating-linear-gradient(
      45deg,
      rgba(93, 107, 118, 0.12),
      rgba(93, 107, 118, 0.12) 6px,
      transparent 6px,
      transparent 12px
    );
    color: var(--fg-muted);
  }

  .mem-box.free {
    background: transparent;
    color: var(--fg-muted);
  }

  /* Memory the backend will never claim: darkened, end of the strip. */
  .mem-box.reserved {
    border-right: none;
    background: rgba(28, 39, 48, 0.55);
    color: rgba(255, 255, 255, 0.85);
  }

  .under {
    font-size: 12px;
    margin: 4px 0 0;
    max-width: 880px;
  }
</style>
