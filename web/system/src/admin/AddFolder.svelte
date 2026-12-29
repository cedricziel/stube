<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Button, Dialog, Icon, TextField } from "@stube/ui";
  import { onMount } from "svelte";
  import { apiClient, asProblem, explain, RetryKey } from "../api.ts";
  import type {
    AdminMount,
    HostFolder,
    HostFolders,
    MountRoot,
  } from "./api.ts";
  import { adminTexts } from "../texts/admin/index.ts";

  const t = adminTexts();
  const say = t.serverFolders.adding;

  let {
    ctx,
    roots,
    onadded,
    onclose,
  }: {
    ctx: ModuleContext;
    /** The top folders, at least one. */
    roots: readonly MountRoot[];
    onadded: (mount: AdminMount) => void;
    onclose: () => void;
  } = $props();

  /** The top folder looked into; null while there are several to choose from. */
  let root = $state.raw<MountRoot | null>(null);
  /** The folder looked into, below the top folder. */
  let path = $state("");
  let found = $state.raw<HostFolders | null>(null);
  let failed: string | null = $state(null);
  let label = $state("");
  let refusal: string | null = $state(null);
  let busy = $state(false);
  let list: HTMLElement | undefined = $state();
  /** Counts the looks, so a slow answer never replaces a later one. */
  let looks = 0;
  const retry = new RetryKey();
  const client = $derived(apiClient(ctx.api));

  const name = $derived(path.slice(path.lastIndexOf("/") + 1));
  const where = $derived(
    root === null
      ? say.chooseDisk
      : path === ""
        ? root.path
        : `${root.path}/${path}`,
  );

  onMount(() => {
    const only = roots.length === 1 ? roots[0] : undefined;
    if (only) void look(only, "");
  });

  async function look(top: MountRoot, below: string): Promise<void> {
    const mine = ++looks;
    root = top;
    path = below;
    label = below.slice(below.lastIndexOf("/") + 1);
    found = null;
    failed = null;
    refusal = null;
    try {
      const { data } = await client.GET(
        "/api/v1/admin/files/mount-roots/{root}/folders",
        {
          params: { path: { root: top.id }, query: { path: below } },
          signal: ctx.signal,
        },
      );
      if (mine === looks) found = data;
    } catch (error) {
      if (mine === looks) failed = explain(error);
    }
  }

  function enter(folder: HostFolder): void {
    if (root === null) return;
    void look(root, folder.path);
    // The button that had the focus is gone.
    list?.focus();
  }

  function up(): void {
    if (root === null) return;
    if (path === "") {
      looks += 1;
      root = null;
      found = null;
      failed = null;
    } else {
      void look(root, path.slice(0, Math.max(path.lastIndexOf("/"), 0)));
    }
    list?.focus();
  }

  async function add(): Promise<void> {
    if (busy || root === null || path === "") return;
    const body = { root: root.id, path, label: label.trim() };
    busy = true;
    refusal = null;
    try {
      const { data } = await client.POST("/api/v1/admin/files/mounts", {
        body,
        params: { header: { "Idempotency-Key": retry.for(body) } },
        signal: ctx.signal,
      });
      retry.settle();
      onadded(data);
    } catch (error) {
      retry.settle(asProblem(error));
      refusal = explain(error);
    } finally {
      busy = false;
    }
  }
</script>

<Dialog
  bind:open={
    () => true,
    (open) => {
      if (!open) onclose();
    }
  }
  title={say.title}
  description={say.intro}
>
  <div class="picker">
    <p class="where" role="status">
      <span class="type-meta muted">{say.folder}</span>
      <strong>{where}</strong>
    </p>
    {#if root !== null && (path !== "" || roots.length > 1)}
      <div>
        <Button variant="quiet" disabled={busy} onclick={up}>{say.up}</Button>
      </div>
    {/if}
    <div
      class="folders"
      role="group"
      aria-label={say.foldersIn(where)}
      tabindex="-1"
      bind:this={list}
    >
      {#if root === null}
        {#each roots as top (top.id)}
          <button type="button" onclick={() => void look(top, "")}>
            <Icon name="folder" size="sm" />{top.path}
          </button>
        {/each}
      {:else if failed !== null}
        <p class="error" role="alert">{failed}</p>
      {:else if found === null}
        <p class="muted">{say.loading}</p>
      {:else}
        {#each found.items as folder (folder.path)}
          <button
            type="button"
            disabled={busy}
            onclick={() => {
              enter(folder);
            }}
          >
            <Icon name="folder" size="sm" />{folder.name}
          </button>
        {:else}
          <p class="muted">
            {path === "" ? say.nothingHere : say.nothingInside}
          </p>
        {/each}
        {#if found.more}
          <p class="muted">{say.tooMany}</p>
        {/if}
      {/if}
    </div>
    {#if path !== ""}
      <TextField
        label={t.serverFolders.name}
        description={say.nameAdvice}
        maxlength={80}
        disabled={busy}
        bind:value={label}
      />
    {/if}
    {#if refusal}<p class="error" role="alert">{refusal}</p>{/if}
  </div>
  {#snippet actions()}
    <Button disabled={busy} onclick={onclose}>{t.common.cancel}</Button>
    <Button
      variant="primary"
      loading={busy}
      disabled={path === "" || label.trim() === "" || failed !== null}
      onclick={() => void add()}
    >
      {name === "" ? say.add : say.addNamed(name)}
    </Button>
  {/snippet}
</Dialog>

<style>
  .picker {
    display: grid;
    gap: var(--space-3);
  }

  .where {
    display: grid;
    gap: var(--space-1);
    overflow-wrap: anywhere;
  }

  .folders {
    display: grid;
    align-content: start;
    gap: var(--space-1);
    max-block-size: min(40dvh, 20rem);
    overflow-y: auto;
  }

  .folders button {
    display: flex;
    gap: var(--space-2);
    align-items: center;
    min-block-size: var(--touch-target);
    padding: var(--space-2) var(--space-3);
    border: none;
    border-radius: var(--radius-sm);
    background: none;
    color: var(--ink);
    font: var(--type-body);
    letter-spacing: var(--type-body-tracking);
    text-align: start;
    cursor: pointer;
    overflow-wrap: anywhere;
  }

  .folders button:hover:not(:disabled),
  .folders button:focus-visible {
    outline: none;
    background: var(--surface-hover);
  }

  .folders button:disabled {
    color: var(--ink-disabled);
    cursor: not-allowed;
  }

  .folders p {
    padding: var(--space-2) var(--space-3);
  }

  p {
    margin: 0;
  }

  .muted {
    color: var(--ink-muted);
  }

  .error {
    color: var(--danger);
  }
</style>
