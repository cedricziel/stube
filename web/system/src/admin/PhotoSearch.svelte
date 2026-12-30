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
  let failure: string | null = $state(null);

  const missing = $derived.by(() => {
    if (!enabled) return null;
    const state = found?.worker?.state;
    if (state === "not-configured") return t.search.photos.noWorker;
    return state === "unreachable" ? t.search.photos.workerGone : null;
  });

  async function load(): Promise<void> {
    try {
      const { modules } = await discover(ctx.api, signal);
      if (!modules?.some((module) => module.id === "photos")) return;
      const { data } = await apiClient(ctx.api).GET("/api/photos/v1/status", {
        signal,
      });
      // The server tells only people who manage the household about the worker.
      found = data.intelligence?.worker ? data.intelligence : null;
      enabled = found?.semantic.enabled ?? false;
    } catch (error) {
      if (!signal.aborted) failure = explain(error);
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
      enabled = on;
    } catch (error) {
      failure = explain(error);
    } finally {
      saving = false;
      asking = false;
    }
  }

  onMount(load);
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
{#if failure}
  <p class="error" role="alert">{failure}</p>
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
