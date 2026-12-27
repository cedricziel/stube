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

  let {
    enabled,
    api,
    objects,
  }: {
    /** `features.notifications` of the manifest. */
    enabled: boolean;
    api: Pick<ApiAccess, "fetch">;
    objects: ModuleContext["objects"];
  } = $props();

  const client = untrack(() => notificationClient(api));
  let inbox = $state.raw<Page | null>(null);
  let failed = $state(false);
  /** The last change did not reach the server. */
  let refused = $state(false);
  /** The list is loaded with the first look at it. */
  let looked = $state(false);
  let generation = 0;

  async function load(): Promise<void> {
    const current = ++generation;
    try {
      const page = await client.list();
      if (current !== generation) return;
      inbox = page;
      failed = false;
    } catch {
      if (current === generation) failed = true;
    }
  }

  async function more(): Promise<void> {
    const shown = inbox;
    if (!shown?.next_cursor) return;
    const current = ++generation;
    try {
      const next = await client.list(shown.next_cursor);
      if (current === generation)
        inbox = { ...next, items: [...shown.items, ...next.items] };
    } catch {
      if (current === generation) failed = true;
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
    await load();
    return true;
  }

  async function open(notice: Notice): Promise<void> {
    if (!notice.read_at)
      await change(() => client.markRead({ ids: [notice.id] }));
    if (notice.subject) await objects.open(notice.subject.id);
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
    <Popover title="Notifications">
      {#snippet trigger(props)}
        <IconButton
          {...props}
          icon="bell"
          label={unread
            ? `Notifications, ${countText(unread)} unread`
            : "Notifications"}
          size="lg"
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
            {client}
            onopen={open}
            onread={() => change(() => client.markRead({ all: true }))}
            ondismiss={(id: string) => change(() => client.dismiss(id))}
            onmore={more}
            onretry={load}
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
