<script lang="ts">
  import { Button } from "@stube/ui";
  import type { ModuleContext } from "@stube/sdk";
  import { onDestroy } from "svelte";
  import { syncReport } from "./api.ts";
  import type { Formats } from "./format.ts";
  import SyncPairings from "./SyncPairings.svelte";

  let {
    ctx,
    id,
    label,
    formats,
  }: { ctx: ModuleContext; id: string; label: string; formats: Formats } =
    $props();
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
        message = "No desktop report yet.";
        return;
      }
      const summary = {
        checked: "Desktop reported a completed check.",
        conflict: "Desktop reported a conflict.",
        pending: "Desktop reported pending changes.",
        disconnected: "Desktop reported a disconnect.",
        unknown: "Unknown desktop state.",
      }[report.state];
      const at = report.received_at;
      const detail = `${summary} Received ${formats.date(at)}.`;
      const stale = () => {
        message = `Out of date. ${detail}`;
      };
      const { remaining } = report;
      if (report.stale || remaining <= 0) {
        stale();
        return;
      }
      message = detail;
      expiry = setTimeout(stale, remaining);
    } catch {
      if (!signal.aborted) message = "Desktop report unavailable.";
    } finally {
      busy = false;
    }
  }
</script>

<Button variant="secondary" disabled={busy} onclick={() => void check()}>
  Check desktop sync
</Button>
<p role="status">{busy ? "Checking desktop sync…" : message}</p>
<SyncPairings bind:this={pairings} {ctx} {id} {label} />
