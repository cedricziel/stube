<script lang="ts">
  import { Button, Icon, Spinner } from "@stube/ui";
  import type { WriteTexts } from "../texts/write-en.ts";
  import type { Coming } from "../notes/adding.svelte.ts";

  let {
    coming,
    texts: t,
    onretry,
    onremove,
  }: {
    coming: Coming;
    /** Given, since the editor puts this in its text and not into the window. */
    texts: WriteTexts["coming"];
    onretry: () => void;
    onremove: () => void;
  } = $props();
</script>

<span
  class={["line", { failed: coming.error !== undefined }]}
  role="group"
  aria-label={coming.name}
>
  {#if coming.error === undefined}
    <Spinner size="sm" label={t.label} />
    <span class="words">{t.percent(coming.name, coming.percent)}</span>
  {:else}
    <Icon name="error" size="sm" />
    <span class="words">{t.missing(coming.name, coming.error)}</span>
    {#if coming.again}<Button size="sm" onclick={onretry}>
        {t.again}
      </Button>{/if}
  {/if}
  <Button size="sm" variant="quiet" onclick={onremove}>{t.remove}</Button>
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
