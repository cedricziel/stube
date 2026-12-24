<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Button, Dialog, ProgressBar } from "@stube/ui";
  import { onDestroy } from "svelte";
  import { exportFolder, type ExportResult } from "./export.ts";

  let {
    ctx,
    folder,
    label,
    space,
    onclose,
  }: {
    ctx: ModuleContext;
    folder: string;
    label: string;
    space: string | null;
    onclose: () => void;
  } = $props();

  const browser = window as Window & {
    showDirectoryPicker?: (options: {
      mode: "readwrite";
    }) => Promise<FileSystemDirectoryHandle>;
  };
  let open = $state(true);
  let task = $state<AbortController | null>(null);
  let path = $state("");
  let result = $state.raw<ExportResult | null>(null);
  let error = $state("");

  onDestroy(() => task?.abort());

  async function start(): Promise<void> {
    if (!browser.showDirectoryPicker || task) return;
    const run = new AbortController();
    task = run;
    error = "";
    const signal = AbortSignal.any([ctx.signal, run.signal]);
    try {
      const parent = await browser.showDirectoryPicker({ mode: "readwrite" });
      signal.throwIfAborted();
      const outcome = await exportFolder(
        ctx.api,
        folder,
        space,
        parent,
        signal,
        (item) => {
          if (!signal.aborted) path = item;
        },
      );
      if (!signal.aborted) result = outcome;
    } catch (cause) {
      if (
        !signal.aborted &&
        !(cause instanceof DOMException && cause.name === "AbortError")
      )
        error =
          "Could not finish the export. Check folder permissions and free space, then try again.";
    } finally {
      if (task === run) task = null;
    }
  }
</script>

<Dialog bind:open title={`Export ${label}`} {onclose}>
  <div class="summary">
    {#if task}
      <ProgressBar label="Copying and verifying files" />
      <p>Copying and verifying… {path}</p>
      <p>Stopping leaves a partial copy.</p>
    {:else if result}
      <div role="status">
        <strong>
          {result.verified}
          {result.verified === 1 ? "file" : "files"} verified
        </strong>
        <p>Destination: {result.directory}</p>
        {#if result.issues.length}
          <p>Check these items before relying on this copy.</p>
        {/if}
      </div>
      {#if result.issues.length}
        <ul>
          {#each result.issues as issue, index (index)}
            <li>{issue}</li>
          {/each}
        </ul>
      {/if}
    {:else}
      <p>
        Choose a private location outside synced folders. Files makes a new
        folder and checks each saved copy against Stube.
      </p>
      <p>
        This copies current files you can access, including hidden files and
        folders. It skips external items, trash and pending uploads.
      </p>
      {#if error}<p role="alert">{error}</p>{/if}
    {/if}
  </div>
  {#snippet actions()}
    <Button
      variant="quiet"
      onclick={() => {
        open = false;
      }}
    >
      {task ? "Stop" : "Close"}
    </Button>
    {#if !task && !result}
      <Button variant="primary" onclick={() => void start()}>
        Choose destination
      </Button>
    {/if}
  {/snippet}
</Dialog>

<style>
  .summary {
    overflow-wrap: anywhere;
  }
  p,
  ul {
    margin: var(--space-2) 0;
  }
  ul {
    padding-inline-start: var(--space-5);
  }
  [role="alert"] {
    color: var(--danger);
  }
</style>
