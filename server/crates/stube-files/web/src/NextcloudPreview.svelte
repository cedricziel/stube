<script lang="ts">
  import { Button, Dialog, ProgressBar } from "@stube/ui";
  import { onDestroy } from "svelte";
  import type { Formats } from "./format.ts";
  import { inspect, picker, type Preview } from "./nextcloud.ts";

  let {
    signal,
    formats,
    onclose,
  }: {
    signal: AbortSignal;
    formats: Formats;
    onclose: () => void;
  } = $props();
  let open = $state(true);
  let busy = $state(false);
  let result = $state.raw<Preview | null>(null);
  let failed = $state(false);
  const controller = new AbortController();
  onDestroy(() => {
    controller.abort();
  });

  async function choose() {
    if (busy || signal.aborted || !picker.showDirectoryPicker) return;
    const run = AbortSignal.any([signal, controller.signal]);
    busy = true;
    failed = false;
    result = null;
    try {
      const root = await picker.showDirectoryPicker({ mode: "read" });
      const preview = await inspect(root, run);
      if (!run.aborted) result = preview;
    } catch (error) {
      if (
        !run.aborted &&
        !(error instanceof DOMException && error.name === "AbortError")
      )
        failed = true;
    } finally {
      busy = false;
    }
  }
</script>

<Dialog bind:open title="Preview Nextcloud folder" {onclose}>
  <div class="summary">
    {#if busy}
      <ProgressBar label="Reading local folder" />
      <p role="status">Reading local folder…</p>
    {:else if result}
      <div role="status">
        <strong><bdi>{result.name}</bdi></strong>
        <p>
          {result.files}
          {result.files === 1 ? "file" : "files"} · {result.folders}
          {result.folders === 1 ? "folder" : "folders"} · {formats.size(
            result.bytes,
          )}
        </p>
        <p>
          Includes the selected folder. Available space in Stube is unknown.
        </p>
        {#if result.gaps.length}<strong>
            Excluded ({result.gaps.length})
          </strong>{/if}
      </div>
      {#if result.gaps.length}
        <ul>
          {#each result.gaps as gap, index (index)}
            <li><bdi>{gap}</bdi></li>
          {/each}
        </ul>
      {/if}
    {:else}
      <p>
        Choose one folder synced by Nextcloud on this device. Make it available
        offline first.
      </p>
      {#if failed}<p role="alert">
          Couldn’t read this folder. Check folder access and try again.
        </p>{/if}
    {/if}
    <p>
      Only local items count. Shares, earlier versions and unsynced items are
      excluded. Nothing is uploaded or changed.
    </p>
  </div>
  {#snippet actions()}
    <Button
      variant="quiet"
      onclick={() => {
        controller.abort();
        open = false;
      }}
    >
      {busy ? "Stop" : "Close"}
    </Button>
    {#if !busy}
      <Button variant="primary" onclick={() => void choose()}>
        {result ? "Choose another folder" : "Choose folder"}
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
