<script lang="ts">
  import { Table } from "@stube/ui";
  import type { Letter } from "./document-text.ts";
  import NoteView from "./NoteView.svelte";
  import { paperTexts } from "./texts/paper.ts";

  /** The words of a document, without the look of its pages. */
  let { letter }: { letter: Letter } = $props();
  const t = paperTexts();
</script>

<div class={["letter", { wide: letter.sheets }]}>
  {#if letter.without !== undefined || letter.cut}<p>
      {letter.without && t.without[letter.without]}
      {#if letter.cut}<strong>{t.cut}</strong>{/if}
    </p>{/if}
  {#each letter.sheets ?? [] as sheet, at (at)}
    <div class="sheet">
      {#if sheet.columns.length > 0}
        <Table
          fit
          label={sheet.name}
          columns={sheet.columns}
          rows={sheet.rows}
        />
      {:else}
        <h2>{sheet.name}</h2>
        <p>{t.emptySheet}</p>
      {/if}
    </div>
  {:else}
    <NoteView tree={letter.parts} />
  {/each}
  {#if letter.cut}
    <p class="end">{t.goesOn}</p>
  {/if}
</div>

<style>
  .letter {
    place-self: start center;
    inline-size: min(100%, 45rem);
  }
  .wide {
    place-self: stretch;
    inline-size: auto;
  }
  .sheet {
    /* A small table keeps its values together. */
    inline-size: fit-content;
    max-inline-size: 100%;
    box-sizing: border-box;
    padding: var(--space-3) var(--space-4) 0;
    /* A cell may hold several lines. */
    white-space: pre-line;
  }
  .sheet > :is(h2, p) {
    margin: 0;
    padding: var(--space-2);
  }
  h2 {
    font: var(--type-heading);
  }
  p {
    margin: 0;
    padding: var(--space-3) var(--space-4) 0;
    color: var(--ink-muted);
  }
  strong {
    color: var(--ink);
  }
  .end {
    padding-block: var(--space-3) var(--space-6);
    border-block-start: 1px solid var(--line);
    color: var(--ink);
  }
</style>
