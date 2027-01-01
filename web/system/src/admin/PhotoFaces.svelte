<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Button, Dialog, focusedElement, Switch } from "@stube/ui";
  import { onDestroy, tick, untrack } from "svelte";
  import {
    apiClient,
    asProblem,
    explain,
    RetryKey,
    type Schemas,
  } from "../api.ts";
  import { adminTexts } from "../texts/admin/index.ts";

  const t = adminTexts();
  /** How often a running deletion is checked. */
  const POLL_MS = 3000;
  /** The longest wait after answers that did not come. */
  const MAX_POLL_MS = 60_000;
  const deletion = new RetryKey();

  let {
    ctx,
    signal,
    faces,
    onchange,
  }: {
    ctx: ModuleContext;
    signal: AbortSignal;
    /** How face recognition is, as last read. */
    faces: Schemas["PhotosFaces"];
    /** Reads `faces` again; false when nothing was learnt. It says itself what went wrong. */
    onchange: () => Promise<boolean>;
  } = $props();

  // A saved choice stays here until it was read, so that the switch never jumps back.
  let wanted: boolean | null = $state(null);
  const enabled = $derived(wanted ?? faces.enabled);
  let asking: "on" | "delete" | null = $state(null);
  let busy = $state(false);
  let failure: string | null = $state(null);
  /** All face data is being deleted, as last read or just asked for. */
  let deleting = $state(false);
  /** A deletion ended while this was on screen. */
  let deleted = $state(false);
  let line: HTMLElement | undefined = $state();
  let timer: ReturnType<typeof setTimeout> | undefined;
  let gone = false;
  let failures = 0;

  async function change(request: () => Promise<unknown>): Promise<void> {
    busy = true;
    failure = null;
    deleted = false;
    try {
      await request();
      if (await onchange()) wanted = null;
      else watch();
    } catch (error) {
      wanted = null;
      failure = explain(error);
      // It may have been done although the answer was lost.
      watch();
    } finally {
      busy = false;
      asking = null;
    }
  }

  const save = (on: boolean) =>
    change(async () => {
      wanted = on;
      await apiClient(ctx.api).PATCH("/api/v1/settings/{module}/household", {
        params: { path: { module: "photos" } },
        body: { face_recognition: on },
        signal,
      });
      // A deletion asked for after this is another one.
      deletion.settle();
    });

  async function deleteAll(): Promise<void> {
    await change(async () => {
      try {
        await apiClient(ctx.api).DELETE("/api/photos/v1/faces", {
          params: { header: { "Idempotency-Key": deletion.for(null) } },
          signal,
        });
        deletion.settle();
        deleting = true;
      } catch (error) {
        deletion.settle(asProblem(error));
        throw error;
      }
    });
    await tick();
    // The button that asked is gone.
    const at = focusedElement();
    if (!at || at === document.body) line?.focus();
  }

  $effect(() => {
    const now = faces;
    untrack(() => {
      // One that is being saved is not in there yet.
      if (!busy) wanted = null;
      if (deleting && now.data !== "deleting") deleted = true;
      deleting = now.data === "deleting";
      if (deleting) watch();
    });
  });

  /** Reads again in a while, and until something was read and no deletion runs. */
  function watch(): void {
    clearTimeout(timer);
    if (gone || signal.aborted) return;
    timer = setTimeout(
      () => void again(),
      Math.min(POLL_MS * 2 ** failures, MAX_POLL_MS),
    );
  }

  async function again(): Promise<void> {
    if (document.visibilityState === "hidden") {
      watch();
      return;
    }
    const read = await onchange();
    failures = read ? 0 : failures + 1;
    // What was read asks again itself while the deletion runs.
    if (!read) watch();
  }

  onDestroy(() => {
    gone = true;
    clearTimeout(timer);
  });
</script>

<div class="faces">
  <Switch
    label={t.search.faces.label}
    disabled={busy}
    bind:checked={
      () => enabled,
      (on) => {
        if (on) asking = "on";
        else void save(false);
      }
    }
  />
  <p class="type-body muted">{t.search.faces.about}</p>
  {#if faces.data === "stored" && !enabled && !deleting}
    <p class="type-body muted">{t.search.faces.kept}</p>
    <div>
      <Button
        variant="danger-outline"
        disabled={busy}
        onclick={() => {
          asking = "delete";
        }}
      >
        {t.search.faces.delete}
      </Button>
    </div>
  {/if}
  <div role="status" tabindex="-1" bind:this={line}>
    {#if deleting}
      <p class="type-body muted">{t.search.faces.deleting}</p>
    {:else if deleted}
      <p class="type-body muted">{t.search.faces.deleted}</p>
    {/if}
  </div>
  {#if failure}
    <p class="error" role="alert">{failure}</p>
  {/if}
</div>

<Dialog
  bind:open={
    () => asking === "on",
    (open) => {
      if (!open) asking = null;
    }
  }
  title={t.search.faces.onQuestion}
  description={t.search.faces.onDetail}
  locked={busy}
>
  {#snippet actions()}
    <Button
      disabled={busy}
      onclick={() => {
        asking = null;
      }}
    >
      {t.common.cancel}
    </Button>
    <Button variant="primary" loading={busy} onclick={() => void save(true)}>
      {t.search.faces.on}
    </Button>
  {/snippet}
</Dialog>

<Dialog
  bind:open={
    () => asking === "delete",
    (open) => {
      if (!open) asking = null;
    }
  }
  title={t.search.faces.deleteQuestion}
  description={t.search.faces.deleteDetail}
  locked={busy}
>
  {#snippet actions()}
    <Button
      disabled={busy}
      onclick={() => {
        asking = null;
      }}
    >
      {t.common.cancel}
    </Button>
    <Button variant="danger" loading={busy} onclick={() => void deleteAll()}>
      {t.search.faces.delete}
    </Button>
  {/snippet}
</Dialog>

<style>
  .faces {
    display: grid;
    gap: var(--space-2);
    margin-block-start: var(--space-3);
  }

  p {
    margin: 0;
  }

  .muted {
    color: var(--ink-muted);
  }

  [role="status"]:focus {
    outline: none;
  }

  [role="status"]:focus-visible {
    border-radius: var(--radius-sm);
    box-shadow: var(--focus-ring);
  }

  .error {
    color: var(--danger);
  }
</style>
