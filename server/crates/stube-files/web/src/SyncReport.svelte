<script lang="ts">
  import { Button } from "@stube/ui";
  import type { ModuleContext } from "@stube/sdk";
  import { onDestroy } from "svelte";
  import { syncReport } from "./api.ts";
  import type { Formats } from "./format.ts";
  import SyncPairings from "./SyncPairings.svelte";
  import { syncTexts } from "./texts/sync.ts";

  let {
    ctx,
    id,
    label,
    formats,
  }: { ctx: ModuleContext; id: string; label: string; formats: Formats } =
    $props();
  const t = syncTexts();
  let pairings = $state<{ load: () => Promise<void> }>();
  const controller = new AbortController();
  let message = $state("");
  let busy = $state(false);
  let expiry: ReturnType<typeof setTimeout> | undefined;
  onDestroy(() => {
    controller.abort();
    clearTimeout(expiry);
  });

  async function check(): Promise<void> {
    clearTimeout(expiry);
    message = "";
    busy = true;
    void pairings?.load();
    const signal = AbortSignal.any([ctx.signal, controller.signal]);
    try {
      const report = await syncReport(ctx.api, id, signal);
      if (signal.aborted) return;
      if (!report.received_at) {
        message = t.report.none;
        return;
      }
      const detail = t.report.received(
        t.report[report.state],
        formats.date(report.received_at),
      );
      const stale = () => {
        message = t.report.old(detail);
      };
      const { remaining } = report;
      if (report.stale || remaining <= 0) {
        stale();
        return;
      }
      message = detail;
      expiry = setTimeout(stale, remaining);
    } catch {
      if (!signal.aborted) message = t.report.unavailable;
    } finally {
      busy = false;
    }
  }
</script>

<Button variant="secondary" disabled={busy} onclick={() => void check()}>
  {t.check}
</Button>
<p role="status">{busy ? t.checking : message}</p>
<SyncPairings bind:this={pairings} {ctx} {id} {label} />
