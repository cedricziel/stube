<script lang="ts">
  import { Button, IconButton, Spinner, Switch } from "@stube/ui";
  import { tick, untrack } from "svelte";
  import type {
    Category,
    Notice,
    NotificationClient,
    Page,
  } from "../context/notifications.ts";
  import { titleOf } from "../place.ts";
  import { texts } from "../texts/index.ts";

  const t = texts();

  let {
    inbox,
    failed,
    refused,
    stalled,
    unopened,
    client,
    locale,
    onopen,
    onread,
    ondismiss,
    onmore,
    onretry,
  }: {
    inbox: Page | null;
    failed: boolean;
    refused: boolean;
    stalled: boolean;
    unopened: boolean;
    client: NotificationClient;
    /** How times are written; the browser's way without it. */
    locale?: string | undefined;
    onopen: (notice: Notice) => Promise<boolean>;
    onread: () => Promise<boolean>;
    ondismiss: (id: string) => Promise<boolean>;
    onmore: () => Promise<void>;
    onretry: () => Promise<void>;
  } = $props();

  let list: HTMLElement | undefined = $state();
  let said = $state("");
  let categories: readonly Category[] = $state([]);
  let unloaded = $state(false);
  /** The category whose last change was not saved. */
  let unsaved: string | null = $state(null);

  $effect(() => {
    untrack(() => {
      void client.preferences().then(
        (found) => {
          categories = found;
        },
        () => {
          unloaded = true;
        },
      );
    });
  });

  async function choose(category: string, on: boolean): Promise<void> {
    unsaved = null;
    try {
      categories = await client.choose(category, on);
      said = t.notifications.saved;
    } catch {
      unsaved = category;
      said = "";
    }
  }

  async function dismiss(index: number, id: string): Promise<void> {
    said = "";
    if (!(await ondismiss(id))) return;
    await tick();
    said = t.notifications.dismissed;
    // The pressed button is gone: focus goes to the one that took its place.
    const buttons =
      list?.querySelectorAll<HTMLButtonElement>(".dismiss button");
    const next = buttons?.[Math.min(index, buttons.length - 1)];
    (next ?? list)?.focus();
  }

  /** Focuses the row at `index`, or the last one. */
  function focusRow(index: number): void {
    const rows = list?.querySelectorAll<HTMLButtonElement>(".open");
    (rows?.[Math.min(index, rows.length - 1)] ?? list)?.focus();
  }

  async function open(
    event: MouseEvent,
    index: number,
    notice: Notice,
  ): Promise<void> {
    const popover = (event.currentTarget as Element).closest<HTMLElement>(
      "[popover]",
    );
    const unread = !notice.read_at;
    if (notice.subject) popover?.hidePopover();
    if (!(await onopen(notice))) popover?.showPopover();
    else if (unread && !notice.subject) {
      await tick();
      focusRow(index + 1);
    }
  }

  async function readAll(): Promise<void> {
    if (!(await onread())) return;
    await tick();
    focusRow(0);
  }

  const name = (notice: Notice): string =>
    notice.subject ? titleOf(notice.subject) : notice.title;
  const when = $derived(
    new Intl.DateTimeFormat(locale, {
      day: "numeric",
      month: "short",
      hour: "numeric",
      minute: "2-digit",
    }),
  );
</script>

<div class="panel" bind:this={list} tabindex="-1">
  {#if failed}
    <div class="problem" role="alert">
      <span>{t.notifications.failed}</span>
      <Button onclick={() => void onretry()}>{t.common.tryAgain}</Button>
    </div>
  {/if}
  {#if refused}
    <p class="problem" role="alert">{t.notifications.refused}</p>
  {/if}
  {#if unopened}
    <p class="problem" role="alert">{t.notifications.unopened}</p>
  {/if}
  {#if inbox}
    {#if inbox.unread_count}
      <div class="all">
        <Button variant="quiet" onclick={() => void readAll()}>
          {t.notifications.markAllRead}
        </Button>
      </div>
    {/if}
    {#if inbox.items.length}
      <ul>
        {#each inbox.items as notice, index (notice.id)}
          <li class={{ unread: !notice.read_at }}>
            <button
              type="button"
              class="open"
              onclick={(event) => void open(event, index, notice)}
            >
              {#if !notice.read_at}<span class="hidden">
                  {`${t.notifications.unreadMark} `}
                </span>{/if}
              <span class="title">{notice.title}</span>
              {#if notice.subject}
                <span class="subject">{titleOf(notice.subject)}</span>
              {/if}
              {#if notice.body}<span class="body">{notice.body}</span>{/if}
              <span class="meta">
                {#if notice.actor}{`${notice.actor.name ?? t.notifications.left} · `}{/if}<time
                  datetime={notice.created_at}
                >
                  {when.format(new Date(notice.created_at))}
                </time>
              </span>
            </button>
            <span class="dismiss">
              <IconButton
                label={t.notifications.dismiss(name(notice))}
                icon="close"
                size="sm"
                onclick={() => void dismiss(index, notice.id)}
              />
            </span>
          </li>
        {/each}
      </ul>
      {#if stalled}
        <p class="problem" role="alert">
          {t.notifications.olderFailed}
        </p>
      {/if}
      {#if inbox.next_cursor}
        <Button variant="quiet" onclick={() => void onmore()}>
          {stalled ? t.common.tryAgain : t.notifications.more}
        </Button>
      {/if}
    {:else}
      <p class="empty">{t.notifications.none}</p>
    {/if}
  {:else if !failed}
    <Spinner label={t.notifications.loading} />
  {/if}
  {#if categories.length}
    <details>
      <summary>{t.notifications.choose}</summary>
      <div class="switches">
        {#each categories as category (category.id)}
          <!-- The server's answer moves the switch, so a refused change leaves it. -->
          <Switch
            label={category.title}
            error={unsaved === category.id
              ? t.notifications.notSaved
              : undefined}
            bind:checked={
              () => category.channels.in_app,
              (on: boolean) => void choose(category.id, on)
            }
          />
        {/each}
      </div>
    </details>
  {/if}
  {#if unloaded}
    <p class="empty">{t.notifications.settingsFailed}</p>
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
