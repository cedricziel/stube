<!-- A quiet way into something occasional, for the foot of the sidebar or of the album list. -->
<script lang="ts">
  import type { Snippet } from "svelte";

  let { onclick, children }: { onclick: () => void; children: Snippet } = $props();
</script>

<button type="button" class="line" {onclick}>{@render children()}</button>

<style>
  .line {
    inline-size: 100%;
    min-block-size: var(--control-md);
    padding: 0 var(--space-3);
    border: 0;
    border-radius: var(--radius-md);
    background: none;
    color: var(--ink-muted);
    font: var(--type-meta);
    letter-spacing: var(--type-meta-tracking);
    text-align: start;
    cursor: pointer;
  }
  .line:hover {
    background: var(--surface-hover);
  }
  .line:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }
</style>
