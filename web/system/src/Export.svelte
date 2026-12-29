<script lang="ts" module>
  import { SvelteMap } from "svelte/reactivity";

  /**
   * The Idempotency-Key of each export, kept until it ends, so trying again or reopening the
   * section continues the same export instead of starting another.
   */
  const keys = new SvelteMap<string, string>();
</script>

<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Button } from "@stube/ui";
  import { untrack } from "svelte";
  import {
    apiClient,
    asProblem,
    explain,
    isStoredRefusal,
    newKey,
    pause,
    type Schemas,
    sectionSignal,
  } from "./api.ts";
  import { texts } from "./texts/index.ts";

  type Export = Schemas["ExportSummary"];

  const t = texts();

  let {
    ctx,
    scope,
    label,
  }: {
    ctx: ModuleContext;
    /** `POST /exports` scope: the household's data, or the caller's own. */
    scope: "household" | "account";
    /** The button's text. */
    label: string;
  } = $props();

  /** How often a running export is checked. */
  const POLL_MS = 2000;

  let current = $state<Export | null>(null);
  let exporting = $state(false);
  let failure: string | null = $state(null);

  const signal = untrack(() => sectionSignal(ctx.signal));

  const running = (e: Export | null) =>
    e?.status === "pending" || e?.status === "running";

  async function start(): Promise<void> {
    const { householdId, accountId } = ctx.session;
    const id =
      scope === "household"
        ? `household:${householdId}`
        : `account:${accountId ?? ""}:${householdId}`;
    const key = keys.get(id) ?? newKey();
    keys.set(id, key);
    exporting = true;
    failure = null;
    current = null;
    try {
      const reply = await apiClient(ctx.api).POST("/api/v1/exports", {
        params: { header: { "Idempotency-Key": key } },
        body: { scope },
        signal,
      });
      let latest: Export = reply.data;
      current = latest;
      while (running(latest)) {
        await pause(POLL_MS, signal);
        const next = await apiClient(ctx.api).GET("/api/v1/exports/{id}", {
          params: { path: { id: latest.id } },
          signal,
        });
        latest = next.data;
        current = latest;
      }
      keys.delete(id);
    } catch (error) {
      if (signal.aborted) return;
      const problem = asProblem(error);
      failure = explain(problem);
      // A failed status check keeps the key: trying again picks the same export up.
      if (isStoredRefusal(problem) && !running(current)) keys.delete(id);
      if (running(current)) current = null;
    } finally {
      exporting = false;
    }
  }
</script>

{#if failure}
  <p class="error" role="alert">{failure}</p>
{/if}
<div class="row">
  <Button
    disabled={exporting}
    loading={exporting && !running(current)}
    onclick={() => void start()}
  >
    {label}
  </Button>
  <p class="type-meta" role="status">
    {#if running(current)}
      {t.export.preparing}
    {:else if current?.status === "complete" && current.download}
      <!-- The blob route names no file, so without this the archive saves as its hash. -->
      <a href={current.download} download="stube-export.zip">
        {t.export.download}
      </a>
    {:else if current?.status === "failed"}
      {t.export.failed}
    {/if}
  </p>
</div>

<style>
  .row {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-4);
    align-items: center;
  }

  p {
    margin: 0;
  }

  a {
    border-radius: var(--radius-xs);
    color: var(--accent-ink);
    text-underline-offset: 0.2em;
  }

  a:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }

  .error {
    color: var(--danger);
  }
</style>
