<script lang="ts">
  import type { Letter } from "./document-text.ts";
  import NoteView from "./NoteView.svelte";

  /** The words of a letter, without the look of its pages. */
  let { letter }: { letter: Letter } = $props();
</script>

<div class="letter">
  <p>
    Text only. Download the file for its layout and pictures.
    {#if letter.cut}<strong>It is too long to show in full: you see its beginning.</strong>{/if}
  </p>
  <NoteView tree={letter.parts} />
  {#if letter.cut}
    <p class="end">The document goes on here. Download the file to read the rest.</p>
  {/if}
</div>

<style>
  .letter {
    place-self: start center;
    inline-size: min(100%, 45rem);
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
