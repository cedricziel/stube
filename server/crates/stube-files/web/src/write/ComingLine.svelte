<script lang="ts">
  import { Button, Icon, Spinner } from "@stube/ui";
  import type { Coming } from "../notes/adding.svelte.ts";

  let { coming, onretry, onremove }: { coming: Coming; onretry: () => void; onremove: () => void } = $props();
</script>

<span class="line" class:failed={coming.error !== undefined} role="group" aria-label={coming.name}>
  {#if coming.error === undefined}
    <Spinner size="sm" label="Uploading" />
    <span class="words">Uploading {coming.name}{coming.percent ? `, ${String(coming.percent)}%` : ""}</span>
  {:else}
    <Icon name="error" size="sm" />
    <span class="words">{coming.name} is not in the note. {coming.error}</span>
    {#if coming.again}<Button size="sm" onclick={onretry}>Try again</Button>{/if}
  {/if}
  <Button size="sm" variant="quiet" onclick={onremove}>Remove</Button>
</span>

<style>
  .line {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2);
    margin-block: var(--space-1);
    padding: var(--space-2) var(--space-3);
    border: 1px solid var(--line);
    border-radius: var(--radius-sm);
    background: var(--surface-sunken);
    color: var(--ink-muted);
    font: var(--type-meta);
    text-indent: 0;
    user-select: none;
  }
  .failed {
    background: var(--danger-soft);
    color: var(--ink);
  }
  @media (pointer: coarse) {
    .line :global(button) {
      min-block-size: var(--touch-target);
    }
  }
  .words {
    flex: 1 1 12rem;
    overflow-wrap: anywhere;
  }
</style>
