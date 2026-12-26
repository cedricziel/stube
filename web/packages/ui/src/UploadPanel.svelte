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
  const failed = $derived(rows.filter((row) => row.state === "failed").length);
  /** Cancelled uploads are not counted: nobody waits for them. */
  const counted = $derived(
    rows.filter((row) => row.state !== "cancelled").length,
  );
  const summary = $derived.by(() => {
    // Only cancelled rows are left: each says so, and there is nothing to count.
    if (counted === 0) return "";
    if (failed > 0 && failed === counted)
      return failed === 1
        ? "Upload failed"
        : `${String(failed)} uploads failed`;
    const uploaded = `${String(done)} of ${String(counted)} uploaded`;
    return failed > 0 ? `${uploaded}, ${String(failed)} failed` : uploaded;
  });
  const preparing = (
    row: UploadRow,
  ): row is UploadRow & { preparing: number } =>
    row.state === "active" && typeof row.preparing === "number";
</script>

{#if rows.length > 0}
  <section class="uploads" aria-label="Uploads">
    <header>
      <h2>Uploads</h2>
      <span class="count">{summary}</span>
      <!-- Said when reading starts; the percentages on the rows are not announced. -->
      <span class="visually-hidden" role="status">
        {rows.some(preparing) ? "Preparing upload" : ""}
      </span>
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
            <span class="message error">{row.error}</span>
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
            <span class="message note">{row.note ?? "Cancelled"}</span>
          {:else if row.note}
            <span class="message note">{row.note}</span>
          {:else if preparing(row)}
            <span class="note">
              Preparing… {Math.floor(row.preparing * 100)}%
            </span>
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

  .visually-hidden {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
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
    flex-wrap: wrap;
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

  /* A message has a line of its own under the name, so it never pushes the name away. */
  .message {
    order: 1;
    flex-basis: 100%;
  }

  .error {
    color: var(--danger);
  }

  .note {
    color: var(--ink-muted);
  }
</style>
