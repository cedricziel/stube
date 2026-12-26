<script lang="ts">
  import Button from "./Button.svelte";
  import IconButton from "./IconButton.svelte";
  import ProgressBar from "./ProgressBar.svelte";
  import type { UploadRow } from "./types.ts";

  interface Props {
    rows: readonly UploadRow[];
    onretry: (id: string) => void;
    oncancel: (id: string) => void;
    paused?: boolean;
    /** Offers the pause button; a queue without pause leaves it out. */
    onpause?: (paused: boolean) => void;
    /** Offers "Clear list" once no row is active. */
    onclear?: () => void;
  }

  let {
    rows,
    onretry,
    oncancel,
    paused = false,
    onpause,
    onclear,
  }: Props = $props();

  const done = $derived(rows.filter((row) => row.state === "done").length);
  /** Failed and cancelled uploads show on their rows, not in the count. */
  const counted = $derived(
    rows.filter((row) => row.state !== "failed" && row.state !== "cancelled")
      .length,
  );
</script>

{#if rows.length > 0}
  <section class="uploads" aria-label="Uploads">
    <header>
      <h2>Uploads</h2>
      <span class="count">{done} of {counted} uploaded</span>
      {#if onclear && !rows.some((row) => row.state === "active")}
        <Button variant="quiet" size="sm" onclick={onclear}>Clear list</Button>
      {/if}
      {#if onpause}
        <IconButton
          label={paused ? "Resume uploads" : "Pause uploads"}
          icon={paused ? "play" : "pause"}
          size="sm"
          onclick={() => {
            onpause(!paused);
          }}
        />
      {/if}
    </header>
    <ul>
      {#each rows as row (row.id)}
        <li>
          <span class="name">{row.name}</span>
          {#if row.state === "failed"}
            <span class="error">{row.error}</span>
            {#if row.retryable ?? true}
              <Button
                variant="quiet"
                size="sm"
                aria-label={`Retry ${row.name}`}
                onclick={() => {
                  onretry(row.id);
                }}
              >
                Retry
              </Button>
            {/if}
          {:else if row.state === "cancelled"}
            <span class="note">{row.note ?? "Cancelled"}</span>
          {:else if row.note}
            <span class="note">{row.note}</span>
          {:else}
            <ProgressBar label={`${row.name} uploaded`} value={row.fraction} />
          {/if}
          {#if row.state === "active" || row.state === "failed"}
            <IconButton
              label={`Cancel ${row.name}`}
              icon="close"
              size="sm"
              onclick={() => {
                oncancel(row.id);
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
