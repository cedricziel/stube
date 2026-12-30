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
      error =
        "Could not create a request. Check that you can edit and share this folder.";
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
      notice = "Request revoked. Received files are still in the folder.";
    } catch {
      error =
        "Could not revoke this request. Reopen File requests to check its status.";
    } finally {
      busy = false;
    }
  }
  async function copy() {
    if (!created) return;
    try {
      await navigator.clipboard.writeText(created.url);
      notice = "Link copied.";
    } catch {
      notice = "Select the link and copy it manually.";
    }
  }
</script>

<Dialog bind:open title="File requests" {onclose}>
  <div class="requests" bind:this={panel}>
    {#if created}
      <TextField
        label="Upload link"
        readonly
        value={created.url}
        onfocus={(event: FocusEvent & { currentTarget: HTMLInputElement }) => {
          event.currentTarget.select();
        }}
      />
      <p>Copy this link before closing. It will only be shown once.</p>
      <Button onclick={() => void copy()}>Copy upload link</Button>
    {:else if folder}
      <p>
        Anyone with this link can send files to <strong>{label}</strong>. They
        cannot see or download files. Each file can be up to 100 MB.
      </p>
      <Select
        label="Expires after"
        bind:value={days}
        options={[
          { value: "1", label: "1 day" },
          { value: "7", label: "7 days" },
          { value: "30", label: "30 days" },
        ]}
      />
      <Button variant="primary" disabled={busy} onclick={() => void create()}>
        Create upload link
      </Button>
    {/if}
    <p role="status">{notice}</p>
    {#if error}<p role="alert">{error}</p>{/if}
    <h3>My active requests</h3>
    {#if loadFailed}<p role="alert">
        Could not load earlier requests. Reopen File requests to try again.
      </p>{/if}
    {#each links as link (link.id)}
      {@const reference = link.id.slice(-8)}
      <div class="request">
        <div>
          {link.object.title}
          <p>Request {reference}</p>
          {#if link.expires_at}<p>
              Expires {formats.date(link.expires_at)}
            </p>{/if}
        </div>
        <Button
          size="sm"
          aria-label={`Revoke request ${reference} for ${link.object.title}`}
          disabled={busy}
          onclick={() => void revoke(link.id)}
        >
          Revoke
        </Button>
      </div>
    {:else}
      {#if !error && !loadFailed}<p>
          {busy ? "Loading…" : "No active requests."}
        </p>{/if}
    {/each}
  </div>
  {#snippet actions()}<Button
      disabled={creating}
      onclick={() => {
        open = false;
      }}
    >
      Done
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
