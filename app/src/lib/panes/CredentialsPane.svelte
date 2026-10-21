<!-- SPDX-License-Identifier: AGPL-3.0-only
     Copyright 2026 Proxenos Systems PBC

     The credentials pane (v1.0/8.5): enroll/rotate/revoke over the
     broker RPCs, and per-credential handle/use visibility from the
     existing audit kinds. The sk-ant-oat* subscription-token refusal
     is the broker's (daemon-side, normative); this pane mirrors it
     pre-submit as a courtesy and renders both as the same friendly
     callout pointing at the claude-code-subscription mount pattern. -->
<script lang="ts">
  // Per-instance ids for the aria-labelledby pairs below (headings named
  // by their text alone, so an (i) inside never joins the name).
  const uid = $props.id();
  import Info from "../Info.svelte";
  import PaneLede from "../PaneLede.svelte";
  import { connect, daemon } from "../daemon.svelte";
  import {
    credentialEnroll,
    credentialRevoke,
    credentialRotate,
    credentialUsage,
    credentialsList,
    describeError,
    isAppError,
    type CredentialUsageEvent,
    type CredentialView,
  } from "../ipc";
  import { relTime } from "../format";
  import { settings } from "../settings.svelte";

  const KINDS = [
    { value: "api_key", label: "API key" },
    { value: "oauth_token", label: "OAuth token" },
    { value: "ssh_private_key", label: "SSH private key (PEM)" },
    { value: "username_password", label: "Username + password" },
    { value: "generic", label: "Generic secret" },
  ] as const;

  const KNOWN_PROVIDERS = [
    "anthropic",
    "openrouter",
    "openai",
    "github",
    "google",
  ] as const;

  let credentials: CredentialView[] = $state([]);
  let usage: CredentialUsageEvent[] = $state([]);
  let error: string | null = $state(null);
  let selectedId: string | null = $state(null);
  /** Credential id armed for the two-click revoke. */
  let confirmRevoke: string | null = $state(null);
  /** Ticks the relative-time cells. */
  let now = $state(Date.now());

  // ---- Enroll / rotate dialogs ----
  let enrollEl: HTMLDialogElement | undefined;
  let rotateEl: HTMLDialogElement | undefined;
  let enroll = $state({
    provider: "",
    kind: "api_key",
    label: "",
    scopes: "",
    secret: "",
    expires: "",
  });
  let rotating: CredentialView | null = $state(null);
  let rotateSecret = $state("");
  /** A dialog-scoped failure (the pane banner stays for table ops). */
  let dialogError: string | null = $state(null);
  let busy = $state(false);

  /** Mirrors the broker's refusal check (leading-whitespace-trimmed
   * prefix). The daemon is the gate; this only saves a round-trip and
   * lets the callout render before submit. */
  function looksLikeSubscriptionToken(secret: string): boolean {
    return secret.trimStart().startsWith("sk-ant-oat");
  }

  /** The daemon-side refusal carries the runbook-naming message. */
  function isSubscriptionRefusal(e: unknown): boolean {
    return isAppError(e) && e.message.includes("sk-ant-oat");
  }

  const enrollIsOat = $derived(looksLikeSubscriptionToken(enroll.secret));
  const rotateIsOat = $derived(looksLikeSubscriptionToken(rotateSecret));

  const selected = $derived(
    credentials.find((c) => c.id === selectedId) ?? null,
  );
  /** The selected credential's history, newest first, recent tail. */
  const selectedUsage = $derived(
    usage
      .filter((u) => u.credential_id === selectedId)
      .slice(-30)
      .reverse(),
  );

  async function load() {
    error = null;
    try {
      [credentials, usage] = await Promise.all([
        credentialsList(),
        credentialUsage(),
      ]);
    } catch (e) {
      error = describeError(e);
    }
  }

  $effect(() => {
    if (daemon.status.connected) {
      void load();
    } else {
      credentials = [];
      usage = [];
      selectedId = null;
    }
  });

  // Relative-time clock, paced by the operator's auto-refresh setting
  // (Off = freeze the "x ago" labels until a manual reload).
  $effect(() => {
    const ms = settings.refreshMs;
    if (ms <= 0) return;
    const t = setInterval(() => (now = Date.now()), ms);
    return () => clearInterval(t);
  });

  function openEnroll() {
    enroll = {
      provider: "",
      kind: "api_key",
      label: "",
      scopes: "",
      secret: "",
      expires: "",
    };
    dialogError = null;
    enrollEl?.showModal();
  }

  function openRotate(c: CredentialView) {
    rotating = c;
    rotateSecret = "";
    dialogError = null;
    rotateEl?.showModal();
  }

  async function saveEnroll() {
    busy = true;
    dialogError = null;
    try {
      const id = await credentialEnroll({
        provider: enroll.provider.trim(),
        kind: enroll.kind,
        label: enroll.label.trim(),
        scopes: enroll.scopes
          .split(",")
          .map((s) => s.trim())
          .filter(Boolean),
        secret: enroll.secret,
        expiresAt: enroll.expires ? `${enroll.expires}T00:00:00Z` : null,
      });
      enrollEl?.close();
      enroll.secret = "";
      await load();
      selectedId = id;
    } catch (e) {
      dialogError = isSubscriptionRefusal(e) ? "oat" : describeError(e);
    } finally {
      busy = false;
    }
  }

  async function saveRotate() {
    if (!rotating) return;
    busy = true;
    dialogError = null;
    try {
      await credentialRotate(rotating.id, rotateSecret);
      rotateEl?.close();
      rotateSecret = "";
      rotating = null;
      await load();
    } catch (e) {
      dialogError = isSubscriptionRefusal(e) ? "oat" : describeError(e);
    } finally {
      busy = false;
    }
  }

  async function revoke(c: CredentialView) {
    if (confirmRevoke !== c.id) {
      confirmRevoke = c.id;
      setTimeout(() => {
        if (confirmRevoke === c.id) confirmRevoke = null;
      }, 3000);
      return;
    }
    confirmRevoke = null;
    error = null;
    try {
      await credentialRevoke(c.id, "revoked from the control plane");
      await load();
    } catch (e) {
      error = describeError(e);
    }
  }

  const EVENT_LABELS: Record<string, string> = {
    "handle.issued": "handle issued",
    "handle.used": "used",
    "handle.use_denied": "use denied",
    "credential.resolved": "daemon resolved",
  };

  const REASON_LABELS: Record<string, string> = {
    expired: "handle expired",
    revoked: "handle revoked",
    binding_mismatch: "handle bound to another session/task",
    operation_not_permitted: "operation not permitted by the handle",
    use_limit_exceeded: "use limit exceeded",
    authorizing_capability_invalid: "authorizing capability revoked or expired",
    credential_revoked: "credential revoked",
    credential_not_found: "credential gone",
    not_found: "handle unknown",
    internal: "internal error",
  };

  const CONSUMER_LABELS: Record<string, string> = {
    backend_probe: "backend probe",
    pool_calibrate: "pool calibration",
    endpoint_dispatch: "endpoint dispatch",
  };

  function eventDetail(u: CredentialUsageEvent): string {
    if (u.event_kind === "handle.use_denied") {
      return REASON_LABELS[u.reason ?? ""] ?? (u.reason || "—");
    }
    if (u.event_kind === "credential.resolved") {
      return CONSUMER_LABELS[u.operation ?? ""] ?? (u.operation || "—");
    }
    return u.operation || "—";
  }

  function kindLabel(kind: string): string {
    return KINDS.find((k) => k.value === kind)?.label ?? kind;
  }
</script>

{#snippet oatCallout()}
  <div class="callout">
    <strong>That's a Claude subscription token (sk-ant-oat…) — the broker
    never stores those.</strong>
    <p>
      Pro/Max OAuth tokens belong to Claude Code's own interactive use;
      extracting one into a secret store is the pattern Anthropic's
      terms target. The supported path is the
      <span class="mono">claude-code-subscription</span> mount pattern:
      mount your Claude Code config directory into the sandbox and let
      the harness manage its own login. Interactive sessions only —
      never automation (automation uses a metered
      <span class="mono">sk-ant-api…</span> key or local inference).
      See <span class="mono">docs/architecture/harness-recipes.md</span>.
    </p>
    <p>
      An API key (<span class="mono">sk-ant-api…</span>) enrolls
      normally.
    </p>
  </div>
{/snippet}

<div class="pane-head">
  <h1>Credentials</h1>
  {#if daemon.status.connected}
    <div class="head-actions">
      <button class="btn" onclick={() => load()}>Refresh</button>
      <button class="btn primary" onclick={() => openEnroll()}>Enroll</button>
    </div>
  {/if}
</div>
<PaneLede
  pane="Credentials"
  lede="Credentials the broker holds and how recipes use them."
>
  <p>
    Secrets the broker holds for your harnesses — API keys, tokens, SSH
    keys. The host credential backend holds enrolled secrets. Brokered
    inference uses a credential on the host. A recipe that declares
    environment injection deliberately exposes the selected value to guest
    processes through the post-handshake control channel, never the OCI
    spec environment or kernel command line. Select a row to inspect its
    uses.
  </p>
</PaneLede>

{#if !daemon.status.connected}
  <p class="muted">Not connected to the daemon.</p>
  <button class="btn primary" disabled={daemon.busy} onclick={() => connect()}>
    Connect
  </button>
{:else}
  {#if error}
    <p class="error">{error}</p>
  {/if}

  {#if credentials.length === 0}
    <p class="muted">
      No credentials enrolled. Enroll one to let recipes inject it into
      launches, or to authenticate a hosted backend.
    </p>
  {:else}
    <table class="data creds">
      <thead>
        <tr>
          <th>Provider</th>
          <th>Kind</th>
          <th>Label</th>
          <th>Scopes</th>
          <th>Created</th>
          <th>Last used</th>
          <th>Expires</th>
          <th>Status</th>
          <th></th>
        </tr>
      </thead>
      <tbody>
        {#each credentials as c (c.id)}
          <tr
            class="selectable"
            class:selected={selectedId === c.id}
            onclick={() => (selectedId = selectedId === c.id ? null : c.id)}
          >
            <td class="mono">{c.provider}</td>
            <td>{kindLabel(c.kind)}</td>
            <td>{c.label}</td>
            <td class="mono scopes">{c.scopes.join(", ") || "—"}</td>
            <td>{relTime(c.created_at, now)}</td>
            <td>{relTime(c.last_used_at, now)}</td>
            <td>{c.expires_at ? relTime(c.expires_at, now) : "—"}</td>
            <td>
              <span class="badge" class:revoked={c.revoked}>
                {c.revoked ? "revoked" : "active"}
              </span>
            </td>
            <td class="row-actions">
              {#if !c.revoked}
                <button
                  class="btn small"
                  onclick={(e) => {
                    e.stopPropagation();
                    openRotate(c);
                  }}
                >
                  Rotate
                </button>
                <button
                  class="btn small"
                  class:danger={confirmRevoke === c.id}
                  onclick={(e) => {
                    e.stopPropagation();
                    void revoke(c);
                  }}
                >
                  {confirmRevoke === c.id ? "Confirm revoke" : "Revoke"}
                </button>
              {/if}
            </td>
          </tr>
        {/each}
      </tbody>
    </table>
  {/if}

  {#if selected}
    <h2 aria-labelledby="{uid}-h1">
      <span id="{uid}-h1">Usage — <span class="mono">{selected.provider}/{selected.label}</span></span><Info
        text="Every audited touch of this credential: handles issued to launches, each use (with the sandbox it came from), denials, and daemon-side resolutions for hosted backends. Straight from the hash-chained audit log."
      />
    </h2>
    {#if selectedUsage.length === 0}
      <p class="muted">
        Never used. Handles are issued when a recipe naming this
        credential launches; hosted backends resolve it on their first
        probe or request.
      </p>
    {:else}
      <table class="data usage">
        <thead>
          <tr>
            <th>When</th>
            <th>Event</th>
            <th>Detail</th>
            <th>Sandbox</th>
          </tr>
        </thead>
        <tbody>
          {#each selectedUsage as u (u.sequence)}
            <tr>
              <td title={u.timestamp}>{relTime(u.timestamp, now)}</td>
              <td>
                <span
                  class="badge"
                  class:ok-badge={u.event_kind === "handle.used" ||
                    u.event_kind === "credential.resolved"}
                  class:denied={u.event_kind === "handle.use_denied"}
                >
                  {EVENT_LABELS[u.event_kind] ?? u.event_kind}
                </span>
              </td>
              <td>{eventDetail(u)}</td>
              <td class="mono">
                {u.calling_sandbox ? u.calling_sandbox.slice(0, 8) : "—"}
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
    {/if}
  {/if}
{/if}

<dialog bind:this={enrollEl} class="editor">
  <h3>Enroll a credential</h3>
  <div class="fields">
    <label>
      Provider
      <input
        class="mono"
        list="known-providers"
        bind:value={enroll.provider}
        placeholder="e.g. anthropic"
      />
      <datalist id="known-providers">
        {#each KNOWN_PROVIDERS as p (p)}<option value={p}></option>{/each}
      </datalist>
    </label>
    <label>
      Kind
      <select bind:value={enroll.kind}>
        {#each KINDS as k (k.value)}
          <option value={k.value}>{k.label}</option>
        {/each}
      </select>
    </label>
    <label>
      Label
      <input
        bind:value={enroll.label}
        placeholder="unique per provider, e.g. anthropic-api"
      />
    </label>
    <label>
      Scopes <span class="optional">(optional, comma-separated)</span>
      <input class="mono" bind:value={enroll.scopes} placeholder="repo, api" />
    </label>
    <label>
      Secret
      {#if enroll.kind === "ssh_private_key"}
        <textarea
          class="mono"
          rows="6"
          bind:value={enroll.secret}
          placeholder="-----BEGIN OPENSSH PRIVATE KEY-----"
        ></textarea>
      {:else}
        <input
          class="mono"
          type="password"
          bind:value={enroll.secret}
          placeholder="pasted, stored in the Keychain, never shown again"
        />
      {/if}
    </label>
    <label>
      Expires <span class="optional">(optional)</span>
      <input type="date" bind:value={enroll.expires} />
    </label>
  </div>
  {#if enrollIsOat || dialogError === "oat"}
    {@render oatCallout()}
  {:else if dialogError}
    <p class="error">{dialogError}</p>
  {/if}
  <div class="actions">
    <button class="btn" onclick={() => enrollEl?.close()}>Cancel</button>
    <button
      class="btn primary"
      disabled={busy ||
        enrollIsOat ||
        !enroll.provider.trim() ||
        !enroll.label.trim() ||
        !enroll.secret}
      onclick={() => saveEnroll()}
    >
      {busy ? "Enrolling…" : "Enroll"}
    </button>
  </div>
</dialog>

<dialog bind:this={rotateEl} class="editor">
  {#if rotating}
    <h3 aria-labelledby="{uid}-h2">
      <span id="{uid}-h2">Rotate <span class="mono">{rotating.provider}/{rotating.label}</span></span><Info
        text="Replaces the stored secret; metadata, handles, and history stay. In-flight uses are serialized against the swap daemon-side."
      />
    </h3>
    <div class="fields">
      <label>
        New secret
        {#if rotating.kind === "ssh_private_key"}
          <textarea class="mono" rows="6" bind:value={rotateSecret}></textarea>
        {:else}
          <input class="mono" type="password" bind:value={rotateSecret} />
        {/if}
      </label>
    </div>
    {#if rotateIsOat || dialogError === "oat"}
      {@render oatCallout()}
    {:else if dialogError}
      <p class="error">{dialogError}</p>
    {/if}
    <div class="actions">
      <button class="btn" onclick={() => rotateEl?.close()}>Cancel</button>
      <button
        class="btn primary"
        disabled={busy || rotateIsOat || !rotateSecret}
        onclick={() => saveRotate()}
      >
        {busy ? "Rotating…" : "Rotate"}
      </button>
    </div>
  {/if}
</dialog>

<style>
  .pane-head {
    display: flex;
    align-items: baseline;
    gap: 12px;
  }

  .pane-head h1 {
    margin-right: auto;
  }

  .head-actions {
    display: flex;
    gap: 8px;
  }

  .creds,
  .usage {
    max-width: 1000px;
  }

  .selectable {
    cursor: pointer;
  }

  .selectable:hover td {
    background: var(--brand-wash);
  }

  tr.selected td {
    background: var(--brand-hover);
  }

  .scopes {
    max-width: 160px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .badge.revoked,
  .badge.denied {
    background: var(--err-tint);
    color: var(--err);
  }

  .badge.ok-badge {
    background: var(--ok-tint);
    color: var(--ok);
  }

  .row-actions {
    display: flex;
    gap: 6px;
  }

  .btn.small {
    padding: 2px 10px;
    font-size: 12px;
  }

  .btn.danger {
    border-color: var(--err);
    color: var(--err);
  }

  .callout {
    max-width: 520px;
    margin: 12px 0 0;
    padding: 10px 14px;
    border: 1px solid var(--warn);
    border-radius: 8px;
    background: var(--warn-wash);
    font-size: 13px;
  }

  .callout p {
    margin: 6px 0 0;
    color: var(--fg-muted);
  }

  .editor {
    max-width: 460px;
    padding: 20px 24px;
    border: 1px solid var(--border);
    border-radius: 10px;
  }

  .editor::backdrop {
    background: var(--backdrop);
  }

  .editor h3 {
    margin: 0 0 14px;
    font-size: 15px;
  }

  .fields {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .fields label {
    display: flex;
    flex-direction: column;
    gap: 3px;
    font-size: 12px;
    color: var(--fg-muted);
  }

  .optional {
    color: var(--fg-muted);
    font-weight: 400;
  }

  .fields input,
  .fields select,
  .fields textarea {
    font: inherit;
    font-size: 13px;
    padding: 4px 8px;
    border: 1px solid var(--border);
    border-radius: 6px;
    background: var(--bg);
    color: var(--fg);
  }

  .editor .actions {
    margin: 18px 0 0;
    justify-content: flex-end;
  }
</style>
