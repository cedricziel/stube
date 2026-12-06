<script lang="ts">
  import { Button, IconButton, ProgressBar } from "@stube/ui";
  import type { UploadItem, UploadQueue } from "./upload.ts";

  let { queue }: { queue: UploadQueue } = $props();

  let items = $state.raw<readonly UploadItem[]>([]);
  let paused = $state(false);
  // The queue reports every chunk; the panel redraws at most once a frame.
  $effect(() => {
    let frame = 0;
    const read = (): void => {
      frame = 0;
      items = queue.items;
      paused = queue.paused;
    };
    read();
    const stop = queue.subscribe(() => {
      frame ||= requestAnimationFrame(read);
    });
    return () => {
      stop();
      cancelAnimationFrame(frame);
    };
  });

  const done = $derived(items.filter((item) => item.state === "done").length);
  /** Failed and cancelled uploads show on their rows, not in the count. */
  const counted = $derived(
    items.filter(
      (item) => item.state !== "failed" && item.state !== "cancelled",
    ).length,
  );
  const open = (item: UploadItem): boolean =>
    item.state === "queued" ||
    item.state === "uploading" ||
    item.state === "failed";
</script>

{#if items.length > 0}
  <section class="uploads" aria-label="Uploads">
    <header>
      <h2>Uploads</h2>
      <span class="count">{done} of {counted} uploaded</span>
      <IconButton
        label={paused ? "Resume uploads" : "Pause uploads"}
        icon={paused ? "play" : "pause"}
        size="sm"
        onclick={() => {
          if (paused) queue.resume();
          else queue.pause();
        }}
      />
    </header>
    <ul>
      {#each items as item (item.id)}
        <li>
          <span class="name">{item.name}</span>
          {#if item.state === "failed"}
            <span class="error">{item.error}</span>
            <Button
              variant="quiet"
              size="sm"
              aria-label={`Retry ${item.name}`}
              onclick={() => {
                queue.retry(item.id);
              }}
            >
              Retry
            </Button>
          {:else if item.state === "cancelled"}
            <span class="note">Cancelled</span>
          {:else}
            <ProgressBar
              label={`${item.name} uploaded`}
              value={item.size === 0 ? 1 : item.sent / item.size}
            />
          {/if}
          {#if open(item)}
            <IconButton
              label={`Cancel ${item.name}`}
              icon="close"
              size="sm"
              onclick={() => {
                queue.cancel(item.id);
              }}
            />
          {/if}
        </li>
      {/each}
    </ul>
  </section>
{/if}

<style>
  .uploads {
    border-block-start: 1px solid var(--line);
    max-block-size: 12rem;
    overflow-y: auto;
  }

  header {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-1) var(--space-3);
  }

  h2 {
    margin: 0;
    font-size: inherit;
  }

  .count {
    flex: 1;
    color: var(--ink-muted);
  }

  ul {
    margin: 0;
    padding: 0 var(--space-3) var(--space-2);
    list-style: none;
  }

  li {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    min-block-size: 2rem;
  }

  li > :global([role="progressbar"]) {
    inline-size: clamp(6rem, 30%, 12rem);
  }

  .name {
    flex: 1;
    min-inline-size: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .error {
    color: var(--danger);
  }

  .note {
    color: var(--ink-muted);
  }
</style>
