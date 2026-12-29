<script lang="ts">
  import type { ApiAccess, ModuleContext } from "@stube/sdk";
  import { IconButton, Popover } from "@stube/ui";
  import { untrack } from "svelte";
  import {
    countText,
    type Notice,
    notificationClient,
    type Page,
  } from "../context/notifications.ts";
  import { texts } from "../texts/index.ts";

  const t = texts();

  let {
    enabled,
    api,
    objects,
    locale,
    captioned = false,
  }: {
    /** `features.notifications` of the manifest. */
    enabled: boolean;
    api: Pick<ApiAccess, "fetch">;
    objects: ModuleContext["objects"];
    locale?: string | undefined;
    /** Names the button under its icon, as on a phone's bar. */
    captioned?: boolean;
  } = $props();

  const client = untrack(() => notificationClient(api));
  let inbox = $state.raw<Page | null>(null);
  let failed = $state(false);
  /** The last change did not reach the server. */
  let refused = $state(false);
  /** "Show more" did not get its page. */
  let stalled = $state(false);
  let unopened = $state(false);
  /** The list is loaded with the first look at it. */
  let looked = $state(false);
  let generation = 0;
  /** How many pages the list shows. */
  let pages = 1;

  async function load(depth = 1): Promise<void> {
    const current = ++generation;
    try {
      let page = await client.list();
      let read = 1;
      for (; read < depth && page.next_cursor; read++) {
        const next = await client.list(page.next_cursor);
        page = { ...next, items: [...page.items, ...next.items] };
      }
      if (current !== generation) return;
      inbox = page;
      pages = read;
      failed = false;
      stalled = false;
    } catch {
      if (current === generation) failed = true;
    }
  }

  async function more(): Promise<void> {
    const shown = inbox;
    if (!shown?.next_cursor) return;
    const current = ++generation;
    stalled = false;
    try {
      const next = await client.list(shown.next_cursor);
      if (current !== generation) return;
      inbox = { ...next, items: [...shown.items, ...next.items] };
      pages++;
    } catch {
      if (current === generation) stalled = true;
    }
  }

  /** Runs a change and shows what the server holds afterwards. */
  async function change(act: () => Promise<unknown>): Promise<boolean> {
    refused = false;
    try {
      await act();
    } catch {
      refused = true;
      return false;
    }
    await load(pages);
    return true;
  }

  /** Whether what the notice is about, if anything, was opened. */
  async function open(notice: Notice): Promise<boolean> {
    unopened = false;
    if (!notice.read_at)
      await change(() => client.markRead({ ids: [notice.id] }));
    try {
      if (notice.subject) await objects.open(notice.subject.id);
    } catch {
      unopened = true;
    }
    return !unopened;
  }

  $effect(() => {
    if (!enabled) return;
    return untrack(() => {
      void load();
      const shown = (): void => {
        if (document.visibilityState === "visible") void load();
      };
      document.addEventListener("visibilitychange", shown);
      return () => {
        document.removeEventListener("visibilitychange", shown);
      };
    });
  });

  const unread = $derived(inbox?.unread_count ?? 0);
</script>

{#if enabled}
  <span class="tray">
    <Popover title={t.notifications.title}>
      {#snippet trigger(props)}
        <IconButton
          {...props}
          icon="bell"
          label={unread
            ? t.notifications.unread(countText(unread))
            : t.notifications.title}
          size="lg"
          caption={captioned ? t.notifications.title : undefined}
          onclick={() => {
            looked = true;
            void load();
          }}
        />
      {/snippet}
      {#if looked}
        {#await import("./NotificationList.svelte") then { default: NotificationList }}
          <NotificationList
            {inbox}
            {failed}
            {refused}
            {stalled}
            {unopened}
            {client}
            {locale}
            onopen={open}
            onread={() => change(() => client.markRead({ all: true }))}
            ondismiss={(id: string) => change(() => client.dismiss(id))}
            onmore={more}
            onretry={() => load()}
          />
        {/await}
      {/if}
    </Popover>
    {#if unread}
      <span class="badge" aria-hidden="true">{countText(unread)}</span>
    {/if}
  </span>
{/if}

<style>
  .tray {
    position: relative;
    display: inline-flex;
  }

  .badge {
    position: absolute;
    inset-block-start: 0;
    inset-inline-end: 0;
    min-inline-size: var(--icon-sm);
    padding-inline: var(--space-1);
    border-radius: var(--radius-full);
    background: var(--glow);
    color: var(--on-glow);
    font: var(--type-meta);
    text-align: center;
    pointer-events: none;
  }
</style>
