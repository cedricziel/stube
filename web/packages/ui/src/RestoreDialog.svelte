<script lang="ts" generics="T extends { id: string; name: string }">
  import Button from "./Button.svelte";
  import Dialog from "./Dialog.svelte";
  import Spinner from "./Spinner.svelte";
  import { uiTexts } from "./texts/index.ts";

  let {
    title,
    description,
    items,
    about,
    none,
    failed,
    restoring,
    disabled = false,
    onrestore,
    onretry,
    onclose,
  }: {
    title: string;
    /** How long they can be restored, and who sees them then. */
    description: string;
    /** What the person deleted. Nothing while it loads. */
    items: readonly T[] | undefined;
    /** What an item holds and until when it can be restored. */
    about: (item: T) => string;
    /** What to say when there is nothing to restore. */
    none: string;
    /** What went wrong, and what the person can do. */
    failed?: string | undefined;
    /** The ID of the item that is on its way back. The dialog stays open until the answer. */
    restoring?: string | undefined;
    /** Another change is not finished. */
    disabled?: boolean;
    onrestore: (item: T) => void;
    /** Loads the items again after a failure. */
    onretry?: () => void;
    onclose: () => void;
  } = $props();
  const texts = uiTexts();
  const busy = $derived(restoring !== undefined);
</script>

<Dialog
  locked={busy}
  bind:open={
    () => true,
    (open) => {
      if (!open) onclose();
    }
  }
  {title}
  {description}
>
  {#if failed}<p class="failed" role="alert">{failed}</p>{/if}
  {#if items?.length}
    <ul>
      {#each items as item (item.id)}
        <li>
          <span>{item.name}<small>{about(item)}</small></span>
          <Button
            size="sm"
            aria-label={texts.restore.item(item.name)}
            disabled={disabled || busy}
            loading={restoring === item.id}
            onclick={() => {
              onrestore(item);
            }}
          >
            {texts.restore.action}
          </Button>
        </li>
      {/each}
    </ul>
  {:else if items}
    <p>{none}</p>
  {:else if !failed}
    <Spinner label={texts.loading} />
  {/if}
  {#snippet actions()}
    {#if failed && !items && onretry}
      <Button onclick={onretry}>{texts.problem.retry}</Button>
    {/if}
    <Button disabled={busy} onclick={onclose}>{texts.restore.close}</Button>
  {/snippet}
</Dialog>

<style>
  ul {
    display: grid;
    gap: var(--space-3);
    margin: 0;
    padding: 0;
    list-style: none;
  }
  li {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }
  span {
    flex: 1;
    min-width: 0;
    overflow-wrap: anywhere;
  }
  small,
  p {
    color: var(--ink-muted);
  }
  small {
    display: block;
    font: var(--type-meta);
  }
  p {
    margin: 0;
  }
  .failed {
    margin-block-end: var(--space-3);
    color: var(--danger);
  }
</style>
