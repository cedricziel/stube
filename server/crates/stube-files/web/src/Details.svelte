<script lang="ts">
  import { Icon } from "@stube/ui";
  import type { FileNode } from "./api.ts";
  import { formatDate, formatSize, iconOf, kindOf } from "./format.ts";

  let {
    node,
    locale,
    timeZone,
  }: {
    /** The selected item, or the folder itself. */
    node: FileNode;
    locale: string;
    timeZone: string;
  } = $props();
</script>

<aside class="details" aria-label="Details">
  <div class="head">
    <span class="glyph"><Icon name={iconOf(node)} size="lg" /></span>
    <h2>{node.name || "Home"}</h2>
  </div>
  <dl>
    <dt>Kind</dt>
    <dd>{kindOf(node)}</dd>
    {#if node.size !== null}
      <dt>Size</dt>
      <dd>{formatSize(node.size, locale)}</dd>
    {/if}
    <dt>Modified</dt>
    <dd>{formatDate(node.modified_at, locale, timeZone)}</dd>
    {#if node.media_type}
      <dt>Type</dt>
      <dd>{node.media_type}</dd>
    {/if}
    {#if !node.available}
      <dt>Status</dt>
      <dd>Unavailable</dd>
    {/if}
  </dl>
</aside>

<style>
  .details {
    padding: var(--space-4);
    border-inline-start: 1px solid var(--line);
    background: var(--surface-raised);
    overflow-y: auto;
  }

  .head {
    display: grid;
    justify-items: center;
    gap: var(--space-2);
    margin-block-end: var(--space-4);
    text-align: center;
  }

  h2 {
    margin: 0;
    font: var(--type-title);
    overflow-wrap: anywhere;
  }

  .glyph {
    display: grid;
    place-items: center;
    inline-size: 4rem;
    block-size: 4rem;
    border-radius: var(--radius-lg);
    background: var(--accent-soft);
    color: var(--accent-ink);
  }

  dl {
    display: grid;
    grid-template-columns: auto 1fr;
    gap: var(--space-2) var(--space-3);
    margin: 0;
  }

  dt {
    color: var(--ink-muted);
    font: var(--type-label);
  }

  dd {
    margin: 0;
    font: var(--type-body);
    overflow-wrap: anywhere;
  }
</style>
