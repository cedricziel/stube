<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Button, Dialog, ProgressBar } from "@stube/ui";
  import { onDestroy } from "svelte";
  import { exportFolder, type ExportResult } from "./export.ts";
  import { exportTexts } from "./texts/export.ts";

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

  const t = exportTexts();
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
        t.issues,
      );
      if (!signal.aborted) result = outcome;
    } catch (cause) {
      if (
        !signal.aborted &&
        !(cause instanceof DOMException && cause.name === "AbortError")
      )
        error = t.failed;
    } finally {
      if (task === run) task = null;
    }
  }
</script>

<Dialog bind:open title={t.title(label)} {onclose}>
  <div class="summary">
    {#if task}
      <ProgressBar label={t.copying} />
      <p>{t.now} {path}</p>
      <p>{t.partial}</p>
    {:else if result}
      <div role="status">
        <strong>
          {t.verified(result.verified)}
        </strong>
        <p>{t.destination(result.directory)}</p>
        {#if result.issues.length}
          <p>{t.check}</p>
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
        {t.about}
      </p>
      <p>
        {t.what}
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
      {task ? t.stop : t.close}
    </Button>
    {#if !task && !result}
      <Button variant="primary" onclick={() => void start()}>
        {t.choose}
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
