<script lang="ts" generics="T extends { id: string; name: string }">
  import Button from "./Button.svelte";
  import Dialog from "./Dialog.svelte";
  import Spinner from "./Spinner.svelte";
  import { uiTexts } from "./texts/index.ts";

  interface Question {
    readonly title: string;
    readonly description: string;
    readonly action?: string;
  }

  let {
    title,
    description,
    items,
    about,
    none,
    failed,
    restoring,
    disabled = false,
    more = false,
    loadingMore = false,
    moreFailed = false,
    confirm,
    onrestore,
    onmore,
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
    /** More items can be fetched after these. */
    more?: boolean;
    /** The next page is on its way. */
    loadingMore?: boolean;
    /** The next page could not be loaded. */
    moreFailed?: boolean;
    /** Asks before an item is restored, when the answer is a question. */
    confirm?: (item: T) => Question | undefined;
    onrestore: (item: T) => void;
    /** Loads the next page. */
    onmore?: () => void;
    /** Loads the items again after a failure. */
    onretry?: () => void;
    onclose: () => void;
  } = $props();
  const texts = uiTexts();
  const busy = $derived(restoring !== undefined);
  let asking = $state.raw<{ item: T; question: Question }>();

  function restore(item: T) {
    const question = confirm?.(item);
    if (question) asking = { item, question };
    else onrestore(item);
  }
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
              restore(item);
            }}
          >
            {texts.restore.action}
          </Button>
        </li>
      {/each}
    </ul>
    {#if moreFailed}
      <p class="more-failed" role="alert">{texts.list.moreFailed}</p>
    {/if}
    {#if more || loadingMore || moreFailed}
      <div class="more">
        <Button
          size="sm"
          disabled={disabled || loadingMore}
          loading={loadingMore}
          onclick={() => onmore?.()}
        >
          {loadingMore
            ? texts.list.loadingMore
            : moreFailed
              ? texts.problem.retry
              : texts.restore.more}
        </Button>
      </div>
    {/if}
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

{#if asking}
  {const { question } = $derived(asking)}
  <Dialog
    bind:open={
      () => true,
      (open) => {
        if (!open) asking = undefined;
      }
    }
    title={question.title}
    description={question.description}
  >
    {#snippet actions()}
      <Button disabled={busy} onclick={() => (asking = undefined)}>
        {texts.restore.cancel}
      </Button>
      <Button
        variant="primary"
        disabled={busy}
        onclick={() => {
          const item = asking?.item;
          asking = undefined;
          if (item) onrestore(item);
        }}
      >
        {question.action ?? texts.restore.action}
      </Button>
    {/snippet}
  </Dialog>
{/if}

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
  .failed,
  .more-failed {
    margin-block-end: var(--space-3);
    color: var(--danger);
  }
  .more-failed {
    margin-block: var(--space-3) 0;
  }
  .more {
    margin-block-start: var(--space-3);
  }
</style>
