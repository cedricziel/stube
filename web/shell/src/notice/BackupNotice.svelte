<script lang="ts">
  import type { ApiAccess } from "@stube/sdk";
  import { Button, Icon, IconButton } from "@stube/ui";
  import { untrack } from "svelte";
  import { backupNotices, type Notice, type NoticeStorage } from "./backup.ts";
  import { texts } from "../texts/index.ts";

  const t = texts();

  let {
    api,
    account,
    onopen,
    storage = localStorage,
  }: {
    api: Pick<ApiAccess, "fetch">;
    /** Whose closing is remembered. */
    account: string;
    onopen: () => void;
    storage?: NoticeStorage;
  } = $props();

  const EVERY = 15 * 60_000;
  const notices = untrack(() =>
    backupNotices(api, storage, `stube.backup-notice.${account}`),
  );
  let notice: Notice | null = $state(null);

  let generation = 0;
  async function check(): Promise<void> {
    const current = ++generation;
    try {
      const next = await notices.read(Date.now());
      if (current === generation && next !== undefined) notice = next;
    } catch {
      // Offline: the next check asks again.
    }
  }

  $effect(() =>
    untrack(() => {
      void check();
      const timer = setInterval(() => void check(), EVERY);
      const shown = (): void => {
        if (document.visibilityState === "visible") void check();
      };
      const recheck = (): void => {
        notice = null;
        void check();
      };
      window.addEventListener("stube:backup-recheck", recheck);
      document.addEventListener("visibilitychange", shown);
      return () => {
        clearInterval(timer);
        window.removeEventListener("stube:backup-recheck", recheck);
        document.removeEventListener("visibilitychange", shown);
      };
    }),
  );
</script>

<div role="status">
  {#if notice}
    <div class="notice">
      <span class="mark"><Icon name="warning" /></span>
      <p class="type-body">{notice.text}</p>
      <Button onclick={onopen}>{t.backup.open}</Button>
      <IconButton
        label={t.backup.close}
        icon="close"
        onclick={() => {
          if (notice) notices.close(notice.alert, Date.now());
          notice = null;
        }}
      />
    </div>
  {/if}
</div>

<style>
  .notice {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-3);
    padding: var(--space-2) var(--space-4);
    border-block-end: 1px solid var(--line);
    background: var(--warning-soft);
    color: var(--ink);
  }

  .mark {
    display: flex;
    color: var(--warning);
  }

  p {
    flex: 1;
    min-inline-size: 16rem;
    margin: 0;
  }
</style>
