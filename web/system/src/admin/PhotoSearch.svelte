<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Button, Dialog, Switch } from "@stube/ui";
  import { onMount, untrack } from "svelte";
  import {
    apiClient,
    discover,
    explain,
    type Schemas,
    sectionSignal,
  } from "../api.ts";
  import PhotoFaces from "./PhotoFaces.svelte";
  import { adminTexts } from "../texts/admin/index.ts";

  const t = adminTexts();
  const GUIDE = "https://getstube.dev/docs/photo-worker/";

  let { ctx }: { ctx: ModuleContext } = $props();
  const signal = untrack(() => sectionSignal(ctx.signal));

  /** What reads the photos; null for people who may not change it, and without Photos. */
  let found: Schemas["PhotosIntelligence"] | null = $state(null);
  let enabled = $state(false);
  let asking = $state(false);
  let saving = $state(false);
  /** Why a change was not saved. */
  let failure: string | null = $state(null);
  /** Why the state could not be read. */
  let unread: string | null = $state(null);
  /** Counts reads and saves, so that an answer from before the last one changes nothing. */
  let reads = 0;

  const missing = $derived.by(() => {
    const faces = found?.faces?.enabled ?? false;
    if (!enabled && !faces) return null;
    const words = enabled ? t.search.photos : t.search.faces;
    const state = found?.worker?.state;
    if (state === "not-configured") return words.noWorker;
    return state === "unreachable" ? words.workerGone : null;
  });

  /** Reads how everything is; false when nothing was learnt, also when a change came between. */
  async function load(): Promise<boolean> {
    const mine = ++reads;
    try {
      const { modules } = await discover(ctx.api, signal);
      if (!modules?.some((module) => module.id === "photos")) return true;
      const { data } = await apiClient(ctx.api).GET("/api/photos/v1/status", {
        signal,
      });
      if (mine !== reads) return false;
      // The server tells only people who manage the household about the worker.
      found = data.intelligence?.worker ? data.intelligence : null;
      enabled = found?.semantic.enabled ?? false;
      unread = null;
      return true;
    } catch (error) {
      if (!signal.aborted && mine === reads) unread = explain(error);
      return false;
    }
  }

  async function save(on: boolean): Promise<void> {
    saving = true;
    failure = null;
    try {
      await apiClient(ctx.api).PATCH("/api/v1/settings/{module}/household", {
        params: { path: { module: "photos" } },
        body: { semantic_search: on },
        signal,
      });
      reads += 1;
      enabled = on;
    } catch (error) {
      failure = explain(error);
    } finally {
      saving = false;
      asking = false;
    }
  }

  onMount(() => void load());
</script>

{#if found}
  <div class="photos">
    <Switch
      label={t.search.photos.label}
      disabled={saving}
      bind:checked={
        () => enabled,
        (on) => {
          if (on) void save(true);
          else asking = true;
        }
      }
    />
    <p class="type-body muted">{t.search.photos.about}</p>
    {#if found.faces}
      <PhotoFaces {ctx} {signal} faces={found.faces} onchange={load} />
    {/if}
    {#if missing}
      <p class="type-body muted">
        {missing}
        <a href={GUIDE} target="_blank" rel="noreferrer">
          {t.search.photos.guide}
        </a>
      </p>
    {/if}
  </div>
{/if}
{#if failure ?? unread}
  <p class="error" role="alert">{failure ?? unread}</p>
{/if}

<Dialog
  bind:open={asking}
  title={t.search.photos.offQuestion}
  description={t.search.photos.offDetail}
>
  {#snippet actions()}
    <Button
      disabled={saving}
      onclick={() => {
        asking = false;
      }}
    >
      {t.common.cancel}
    </Button>
    <Button variant="danger" loading={saving} onclick={() => void save(false)}>
      {t.search.photos.off}
    </Button>
  {/snippet}
</Dialog>

<style>
  .photos {
    display: grid;
    gap: var(--space-2);
  }

  p {
    margin: 0;
  }

  .muted {
    color: var(--ink-muted);
  }

  .error {
    color: var(--danger);
  }
</style>
