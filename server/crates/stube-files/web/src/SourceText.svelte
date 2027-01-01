<script lang="ts">
  /** A file's text as typed. Only the lines near the window are laid out, or 100,000 stop the page. */
  let { text }: { text: string } = $props();

  const LINES = 200;
  // Each piece ends with its line break, so together they are the text itself.
  const pieces = $derived(
    text.match(
      new RegExp(`(?:[^\\n]*\\n){1,${String(LINES)}}|[^\\n]+$`, "g"),
    ) ?? [],
  );
</script>

<pre>{#each pieces as piece, at (at)}<span
      style:--lines={at < pieces.length - 1 ? LINES : 1}>{piece}</span
    >{/each}</pre>

<style>
  pre {
    place-self: stretch;
    margin: 0;
    padding: var(--space-3);
    white-space: pre-wrap;
    font: var(--type-code);
  }
  span {
    display: block;
    content-visibility: auto;
    contain-intrinsic-block-size: auto calc(var(--lines) * 1lh);
  }
</style>
