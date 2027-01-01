<!-- A quiet way into something occasional, for the foot of the sidebar or of the album list. The
chevron says that it opens something; without it the line reads as a footnote. -->
<script lang="ts">
  import { Icon } from "@stube/ui";
  import type { Snippet } from "svelte";

  let { onclick, children }: { onclick: () => void; children: Snippet } =
    $props();
</script>

<button type="button" class="line" {onclick}>
  <span>{@render children()}</span>
  <Icon name="chevron-right" size="sm" />
</button>

<style>
  .line {
    display: flex;
    gap: var(--space-2);
    align-items: center;
    justify-content: space-between;
    inline-size: 100%;
    min-block-size: var(--control-md);
    padding: 0 var(--space-3);
    border: 0;
    border-radius: var(--radius-md);
    background: none;
    color: var(--ink);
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
