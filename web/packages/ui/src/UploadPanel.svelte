<script lang="ts">
  import Button from "./Button.svelte";
  import IconButton from "./IconButton.svelte";
  import ProgressBar from "./ProgressBar.svelte";
  import { uiTexts } from "./texts/index.ts";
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
    /**
     * One line until it is opened, then at most a third of its parent's height; a new failure
     * opens it.
     */
    collapsible?: boolean;
    /** While files are on their way, the one line says how many and how far. */
    progress?: boolean;
  }

  const t = uiTexts();

  let {
    rows,
    onretry,
    oncancel,
    paused = false,
    onpause,
    onclear,
    collapsible = false,
    progress = false,
  }: Props = $props();

  const id = $props.id();
  let open = $state(false);
  const shown = $derived(!collapsible || open);
  let failedRows: ReadonlySet<string> = new Set();
  $effect.pre(() => {
    const now = new Set(
      rows.filter((row) => row.state === "failed").map((row) => row.id),
    );
    if ([...now].some((row) => !failedRows.has(row))) open = true;
    failedRows = now;
  });

  const done = $derived(rows.filter((row) => row.state === "done").length);
  const failed = $derived(rows.filter((row) => row.state === "failed").length);
  /** Cancelled uploads are not counted: nobody waits for them. */
  const counted = $derived(
    rows.filter((row) => row.state !== "cancelled").length,
  );
  const summary = $derived.by(() => {
    // Only cancelled rows are left: each says so, and there is nothing to count.
    if (counted === 0) return "";
    if (failed > 0 && failed === counted) return t.uploads.failed(failed);
    const uploaded = t.uploads.done(done, counted);
    return failed > 0
      ? `${uploaded}, ${t.uploads.failedCount(failed)}`
      : uploaded;
  });
  /** How much of what is counted the server holds, each file as much as the next. */
  const overall = $derived(
    rows.reduce(
      (sum, row) =>
        sum +
        (row.state === "done" ? 1 : row.state === "active" ? row.fraction : 0),
      0,
    ) / Math.max(1, counted),
  );
  const active = $derived(rows.filter((row) => row.state === "active").length);
  const sending = $derived(progress && active > 0);
  /** A short list shows what failed without scrolling to it. */
  const listed = $derived(
    collapsible
      ? [...rows].sort(
          (a, b) => Number(b.state === "failed") - Number(a.state === "failed"),
        )
      : rows,
  );
  const preparing = (
    row: UploadRow,
  ): row is UploadRow & { preparing: number } =>
    row.state === "active" && typeof row.preparing === "number";
</script>

{#if rows.length > 0}
  <section
    class={["uploads", { collapsible, sending }]}
    aria-label={t.uploads.title}
  >
    <header>
      {#if collapsible}
        <h2>
          <button
            type="button"
            class="toggle"
            aria-expanded={open}
            aria-controls="{id}-rows"
            onclick={() => {
              open = !open;
            }}
          >
            <span class="chevron" aria-hidden="true">{open ? "▾" : "▸"}</span>
            {#if sending}
              <span>{t.uploads.sending(active)}</span>
              <span class="count">
                {failed > 0 ? t.uploads.failedCount(failed) : ""}
              </span>
            {:else}
              {t.uploads.title} <span class="count">{summary}</span>
            {/if}
          </button>
        </h2>
        {#if rows.some((row) => row.state === "active")}
          <span class="overall">
            <ProgressBar label={t.uploads.all} value={overall} />
          </span>
          {#if progress}<span class="percent">
              {t.uploads.percent(Math.floor(overall * 100))}
            </span>{/if}
        {/if}
      {:else}
        <h2>{t.uploads.title}</h2>
        <span class="count">{summary}</span>
      {/if}
      <!-- Said when reading starts; the percentages on the rows are not announced. -->
      <span class="visually-hidden" role="status">
        {rows.some(preparing) ? t.uploads.preparing : ""}
      </span>
      {#if onclear && !rows.some((row) => row.state === "active")}
        <Button variant="quiet" size="sm" onclick={onclear}>
          {t.uploads.clear}
        </Button>
      {/if}
      {#if onpause}
        <IconButton
          label={paused ? t.uploads.resume : t.uploads.pause}
          icon={paused ? "play" : "pause"}
          size="sm"
          onclick={() => {
            onpause(!paused);
          }}
        />
      {/if}
    </header>
    <ul id="{id}-rows" hidden={!shown}>
      {#each listed as row (row.id)}
        <li>
          <span class="name">{row.name}</span>
          {#if row.state === "failed"}
            <span class="message error">{row.error}</span>
            {#if row.retryable ?? true}
              <span class="retry">
                <Button
                  variant="quiet"
                  size="sm"
                  aria-label={t.uploads.retryRow(row.name)}
                  onclick={() => {
                    onretry(row.id);
                  }}
                >
                  {t.uploads.retry}
                </Button>
              </span>
            {/if}
          {:else if row.state === "cancelled"}
            <span class="message note">{row.note ?? t.uploads.cancelled}</span>
          {:else if row.note}
            <span class="message note">{row.note}</span>
          {:else if preparing(row)}
            <span class="note">
              {t.uploads.preparingRow(Math.floor(row.preparing * 100))}
            </span>
          {:else}
            <ProgressBar
              label={t.uploads.progress(row.name)}
              value={row.fraction}
            />
          {/if}
          {#if row.state === "active" || row.state === "failed"}
            <IconButton
              label={t.uploads.cancelRow(row.name)}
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
    container-type: inline-size;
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

  .collapsible {
    display: flex;
    flex: none;
    flex-direction: column;
    max-block-size: 33%;
    overflow: hidden;
  }

  .collapsible header h2 {
    flex: 1;
    min-inline-size: 0;
  }

  .collapsible ul {
    min-block-size: 0;
    overflow-y: auto;
  }

  .toggle {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    inline-size: 100%;
    min-block-size: var(--control-sm);
    padding: 0;
    border: 0;
    background: none;
    color: inherit;
    font: inherit;
    font-weight: inherit;
    text-align: start;
    cursor: pointer;
  }

  .toggle:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }

  .chevron {
    color: var(--ink-muted);
  }

  .toggle .count {
    font-weight: normal;
  }

  .overall {
    flex: 0 1 12rem;
    display: grid;
  }

  /* How many and how far stay on one line; the bar takes what is left. */
  .sending header h2 {
    flex: none;
    white-space: nowrap;
  }

  .sending .overall {
    flex: 1 1 0;
    min-inline-size: var(--space-8);
  }

  .percent {
    color: var(--ink-muted);
    font-variant-numeric: tabular-nums;
  }

  /* What does not fit beside the title goes to the next line, so nothing is painted over it. */
  .collapsible header {
    flex-wrap: wrap;
    justify-content: flex-end;
  }

  /* On a narrow panel the counts stand under the title, and the bar on a line of its own. */
  @container (max-width: 30rem) {
    .collapsible header h2 {
      flex: 1 1 auto;
    }

    .sending header h2 {
      white-space: normal;
    }

    .toggle {
      display: grid;
      grid-template-columns: auto 1fr;
      row-gap: 0;
    }

    .toggle > :not(.chevron) {
      grid-column: 2;
    }

    .overall,
    .sending .overall {
      flex: 1 1 60%;
    }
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
    gap: 0 var(--space-2);
    min-block-size: 2rem;
  }

  /* A note belongs to the name above it: tight within a file, more room before the next. */
  li:has(.message) {
    padding-block-end: var(--space-3);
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

  /*
   * A narrow panel gives the name the first line, beside the cancel button only; the bar, or what
   * the row says and its Retry, stand under it.
   */
  @container (max-width: 30rem) {
    li:has(> :global([role="progressbar"])) {
      padding-block-end: var(--space-2);
    }

    .name {
      flex-basis: calc(100% - 3rem);
    }

    .note,
    .retry {
      order: 1;
    }

    li > .note {
      flex-basis: 100%;
    }

    li:has(.retry) > .message {
      flex: 1 1 50%;
    }

    li > :global([role="progressbar"]) {
      order: 1;
      flex: 1 0 100%;
      inline-size: 100%;
    }
  }
</style>
