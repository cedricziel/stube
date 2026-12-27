<script lang="ts">
  import { Button, IconButton, Spinner, Switch } from "@stube/ui";
  import { tick, untrack } from "svelte";
  import type {
    Category,
    Notice,
    NotificationClient,
    Page,
  } from "../context/notifications.ts";

  let {
    inbox,
    failed,
    refused,
    client,
    onopen,
    onread,
    ondismiss,
    onmore,
    onretry,
  }: {
    inbox: Page | null;
    failed: boolean;
    refused: boolean;
    client: NotificationClient;
    onopen: (notice: Notice) => Promise<void>;
    onread: () => Promise<unknown>;
    ondismiss: (id: string) => Promise<boolean>;
    onmore: () => Promise<void>;
    onretry: () => Promise<void>;
  } = $props();

  let list: HTMLElement | undefined = $state();
  let said = $state("");
  let categories: readonly Category[] = $state([]);
  /** The category whose last change was not saved. */
  let unsaved: string | null = $state(null);

  $effect(() => {
    untrack(() => {
      void client.preferences().then(
        (found) => {
          categories = found;
        },
        () => undefined,
      );
    });
  });

  async function choose(category: string, on: boolean): Promise<void> {
    unsaved = null;
    try {
      categories = await client.choose(category, on);
      said = "Saved";
    } catch {
      unsaved = category;
      said = "";
    }
  }

  async function dismiss(index: number, id: string): Promise<void> {
    said = "";
    if (!(await ondismiss(id))) return;
    await tick();
    said = "Dismissed";
    // The pressed button is gone: focus goes to the one that took its place.
    const buttons =
      list?.querySelectorAll<HTMLButtonElement>(".dismiss button");
    const next = buttons?.[Math.min(index, buttons.length - 1)];
    (next ?? list)?.focus();
  }

  async function open(event: MouseEvent, notice: Notice): Promise<void> {
    const popover = (event.currentTarget as Element).closest<HTMLElement>(
      "[popover]",
    );
    if (notice.subject) popover?.hidePopover();
    await onopen(notice);
  }

  const name = (notice: Notice): string =>
    notice.subject?.title ?? notice.title;
  const when = new Intl.DateTimeFormat(undefined, {
    day: "numeric",
    month: "short",
    hour: "numeric",
    minute: "2-digit",
  });
</script>

<div class="panel" bind:this={list} tabindex="-1">
  {#if failed}
    <div class="problem" role="alert">
      <span>Notifications could not be loaded.</span>
      <Button onclick={() => void onretry()}>Try again</Button>
    </div>
  {/if}
  {#if refused}
    <p class="problem" role="alert">That did not work. Try again.</p>
  {/if}
  {#if inbox}
    {#if inbox.unread_count}
      <div class="all">
        <Button variant="quiet" onclick={() => void onread()}>
          Mark all read
        </Button>
      </div>
    {/if}
    {#if inbox.items.length}
      <ul>
        {#each inbox.items as notice, index (notice.id)}
          <li class:unread={!notice.read_at}>
            <button
              type="button"
              class="open"
              onclick={(event) => void open(event, notice)}
            >
              {#if !notice.read_at}<span class="hidden">Unread: </span>{/if}
              <span class="title">{notice.title}</span>
              {#if notice.subject}
                <span class="subject">{notice.subject.title}</span>
              {/if}
              {#if notice.body}<span class="body">{notice.body}</span>{/if}
              <span class="meta">
                {#if notice.actor?.name}{`${notice.actor.name} · `}{/if}<time
                  datetime={notice.created_at}
                >
                  {when.format(new Date(notice.created_at))}
                </time>
              </span>
            </button>
            <span class="dismiss">
              <IconButton
                label="Dismiss: {name(notice)}"
                icon="close"
                size="sm"
                onclick={() => void dismiss(index, notice.id)}
              />
            </span>
          </li>
        {/each}
      </ul>
      {#if inbox.next_cursor}
        <Button variant="quiet" onclick={() => void onmore()}>Show more</Button>
      {/if}
    {:else}
      <p class="empty">Nothing new.</p>
    {/if}
  {:else if !failed}
    <Spinner label="Loading notifications" />
  {/if}
  {#if categories.length}
    <details>
      <summary>What to notify me about</summary>
      <div class="switches">
        {#each categories as category (category.id)}
          <!-- The server's answer moves the switch, so a refused change leaves it. -->
          <Switch
            label={category.title}
            error={unsaved === category.id ? "Not saved" : undefined}
            bind:checked={
              () => category.channels.in_app,
              (on: boolean) => void choose(category.id, on)
            }
          />
        {/each}
      </div>
    </details>
  {/if}
  <span class="hidden" role="status">{said}</span>
</div>

<style>
  .panel {
    display: grid;
    gap: var(--space-2);
    inline-size: min(20rem, calc(100vw - 4 * var(--space-4)));
    max-block-size: 60vh;
    overflow-y: auto;
  }

  .all {
    justify-self: end;
  }

  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }

  li {
    display: flex;
    align-items: start;
    gap: var(--space-1);
    border-block-end: 1px solid var(--line);
  }

  .open {
    display: grid;
    flex: 1;
    gap: var(--space-1);
    min-inline-size: 0;
    padding: var(--space-2);
    border: none;
    border-radius: var(--radius-sm);
    background: none;
    color: var(--ink);
    font: var(--type-body);
    text-align: start;
    overflow-wrap: anywhere;
    cursor: pointer;
  }

  .open:hover {
    background: var(--surface-hover);
  }

  .open:focus-visible,
  summary:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }

  .unread .title {
    font-weight: 600;
  }

  .meta,
  .body,
  .empty {
    color: var(--ink-muted);
    font: var(--type-meta);
  }

  .empty {
    margin: 0;
  }

  summary {
    padding-block: var(--space-2);
    border-radius: var(--radius-sm);
    cursor: pointer;
  }

  .switches {
    display: grid;
    padding-inline: var(--space-2);
  }

  /* The label toggles too, so it carries the touch height. */
  .switches :global(label) {
    display: inline-flex;
    align-items: center;
    min-block-size: var(--touch-target);
  }

  .problem {
    margin: 0;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2);
  }

  .hidden {
    position: absolute;
    inline-size: 1px;
    block-size: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
</style>
