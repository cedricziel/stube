<script lang="ts">
  import { Button, Dialog, Icon, type MenuItem } from "@stube/ui";
  import { filesTexts } from "./texts/files.ts";

  let {
    open = $bindable(false),
    title,
    items,
    onclose,
  }: {
    open?: boolean;
    /** The item the actions belong to; it labels the sheet. */
    title: string;
    /** What the sheet offers, in order; a destructive one comes last. */
    items: readonly MenuItem[];
    /** Called after the sheet closes, however it closed. */
    onclose?: () => void;
  } = $props();

  const t = filesTexts();

  const iconed = $derived(items.some((item) => item.icon));
</script>

<Dialog bind:open {title} placement="bottom" {onclose}>
  <div class="sheet">
    {#each items as item, i (item.id)}
      {#if item.danger && i > 0 && !items[i - 1]?.danger}
        <div class="separator" role="separator"></div>
      {/if}
      <button
        type="button"
        class={{ danger: item.danger }}
        disabled={item.disabled}
        onclick={() => {
          open = false;
          item.onselect();
        }}
      >
        {#if item.icon}<Icon name={item.icon} size="sm" />
        {:else if iconed}<span class="no-icon"></span>{/if}
        {item.label}
      </button>
    {/each}
  </div>
  {#snippet actions()}
    <Button
      variant="quiet"
      onclick={() => {
        open = false;
      }}
    >
      {t.actions.cancel}
    </Button>
  {/snippet}
</Dialog>

<style>
  /* A phone's action sheet: full-width rows, every one a touch target. */
  .sheet {
    display: grid;
    gap: var(--space-1);
  }
  /* Keeps labels aligned when only some actions have icons. */
  .no-icon {
    flex: none;
    inline-size: var(--icon-sm);
  }
  .sheet button {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    min-block-size: var(--touch-target);
    padding: var(--space-2) var(--space-3);
    border: none;
    border-radius: var(--radius-sm);
    background: none;
    color: var(--ink);
    font: var(--type-body);
    letter-spacing: var(--type-body-tracking);
    text-align: start;
    cursor: pointer;
  }
  .sheet button:hover:not(:disabled),
  .sheet button:focus-visible {
    outline: none;
    background: var(--surface-hover);
  }
  .sheet button:disabled {
    color: var(--ink-disabled);
    cursor: not-allowed;
  }
  .danger {
    color: var(--danger);
  }
  .separator {
    block-size: 1px;
    margin: var(--space-1) 0;
    background: var(--line);
  }
</style>
