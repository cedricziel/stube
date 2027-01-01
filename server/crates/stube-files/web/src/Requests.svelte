<script lang="ts">
  import { onMount } from "svelte";
  import type { ModuleContext } from "@stube/sdk";
  import {
    Button,
    Dialog,
    TextField,
    Select,
    createLink,
    myLinks,
    unshare,
    type ShareLink,
  } from "@stube/ui";
  import type { Formats } from "./format.ts";
  import { requestsTexts } from "./texts/requests.ts";

  let {
    ctx,
    folder,
    label,
    formats,
    onclose,
  }: {
    ctx: ModuleContext;
    folder: string | null;
    label: string;
    formats: Formats;
    onclose: () => void;
  } = $props();
  const t = requestsTexts();
  let open = $state(true);
  let links = $state<ShareLink[]>([]);
  let creating = $state(false);
  let panel: HTMLDivElement | undefined = $state();
  $effect(() => {
    if (!creating) return;
    const dialog = panel?.closest("dialog");
    const prevent = (event: Event) => {
      event.preventDefault();
    };
    dialog?.addEventListener("cancel", prevent);
    return () => dialog?.removeEventListener("cancel", prevent);
  });
  let busy = $state(true);
  let days = $state("7");
  let error = $state("");
  let loadFailed = $state(false);
  let notice = $state("");
  let created = $state<{ id: string; url: string }>();
  onMount(() => {
    const controller = new AbortController();
    void myLinks(ctx.api, AbortSignal.any([ctx.signal, controller.signal]))
      .then((items) => {
        links = items.filter(
          (link) =>
            link.role === "uploader" && link.object.type === "files/folder",
        );
      })
      .catch(() => {
        loadFailed = true;
      })
      .finally(() => {
        busy = false;
      });
    return () => {
      controller.abort();
    };
  });
  async function create() {
    if (!folder || busy) return;
    creating = true;
    busy = true;
    error = notice = "";
    try {
      const link = await createLink(
        ctx.api,
        folder,
        "uploader",
        new Date(Date.now() + Number(days) * 86400000).toISOString(),
        ctx.signal,
      );
      created = { id: link.id, url: link.url };
      links = [link, ...links];
    } catch {
      error = t.notCreated;
    } finally {
      creating = false;
      busy = false;
    }
  }
  async function revoke(id: string) {
    busy = true;
    error = notice = "";
    try {
      await unshare(ctx.api, "share-links", id, ctx.signal);
      links = links.filter((link) => link.id !== id);
      if (created?.id === id) created = undefined;
      notice = t.ended;
    } catch {
      error = t.notEnded;
    } finally {
      busy = false;
    }
  }
  async function copy() {
    if (!created) return;
    try {
      await navigator.clipboard.writeText(created.url);
      notice = t.copied;
    } catch {
      notice = t.notCopied;
    }
  }
</script>

<Dialog bind:open title={t.title} {onclose}>
  <div class="requests" bind:this={panel}>
    {#if created}
      <TextField
        label={t.link}
        readonly
        value={created.url}
        onfocus={(event: FocusEvent & { currentTarget: HTMLInputElement }) => {
          event.currentTarget.select();
        }}
      />
      <p>{t.once}</p>
      <Button onclick={() => void copy()}>{t.copy}</Button>
    {:else if folder}
      <p>
        {t.about[0]}<strong>{label}</strong>{t.about[1]}
      </p>
      <Select
        label={t.lasts}
        bind:value={days}
        options={[1, 7, 30].map((count) => ({
          value: String(count),
          label: t.days(count),
        }))}
      />
      <Button variant="primary" disabled={busy} onclick={() => void create()}>
        {t.create}
      </Button>
    {/if}
    <p role="status">{notice}</p>
    {#if error}<p role="alert">{error}</p>{/if}
    <h3>{t.mine}</h3>
    {#if loadFailed}<p role="alert">
        {t.unread}
      </p>{/if}
    {#each links as link (link.id)}
      {const reference = $derived(link.id.slice(-8))}
      <div class="request">
        <div>
          {link.object.title}
          <p>{t.request(reference)}</p>
          {#if link.expires_at}<p>
              {t.until(formats.date(link.expires_at))}
            </p>{/if}
        </div>
        <Button
          size="sm"
          aria-label={t.endNamed(reference, link.object.title)}
          disabled={busy}
          onclick={() => void revoke(link.id)}
        >
          {t.end}
        </Button>
      </div>
    {:else}
      {#if !error && !loadFailed}<p>
          {busy ? t.loading : t.none}
        </p>{/if}
    {/each}
  </div>
  {#snippet actions()}<Button
      disabled={creating}
      onclick={() => {
        open = false;
      }}
    >
      {t.done}
    </Button>{/snippet}
</Dialog>

<style>
  .requests {
    display: grid;
    gap: var(--space-3);
    overflow-wrap: anywhere;
  }
  .request {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
    overflow-wrap: normal;
  }
  .request > div {
    overflow-wrap: anywhere;
  }
  p,
  h3 {
    margin: 0;
  }
  h3 {
    font: var(--type-label);
  }
  .request p {
    font: var(--type-meta);
    color: var(--ink-muted);
  }
</style>
