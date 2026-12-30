<script lang="ts">
  import { onDestroy, untrack } from "svelte";
  import { ProblemError, type ModuleContext } from "@stube/sdk";
  import { Button, Dialog } from "@stube/ui";
  import { isDenied, problemFrom, type Table } from "./client.ts";
  import { archiveName, exportPath } from "./export.ts";

  let {
    ctx,
    table,
    ondenied,
    onclose,
  }: {
    ctx: ModuleContext;
    table: Table;
    ondenied: (problem: ProblemError) => void;
    onclose: () => void;
  } = $props();

  const path = untrack(() => exportPath(table.id));
  let busy = $state(false);
  let failed = $state("");
  let alive = true;
  let generation = 0;
  let active: AbortController | undefined;

  function stopped(current: number): boolean {
    return !alive || ctx.signal.aborted || current !== generation;
  }

  function hand(blob: Blob): void {
    const url = URL.createObjectURL(blob);
    try {
      const link = document.createElement("a");
      link.href = url;
      link.download = archiveName(table.title);
      link.rel = "noopener";
      link.click();
    } catch (error) {
      URL.revokeObjectURL(url);
      throw error;
    }
    setTimeout(() => {
      URL.revokeObjectURL(url);
    }, 0);
  }

  async function save(): Promise<void> {
    if (busy || !alive || ctx.signal.aborted) return;
    const current = ++generation;
    const control = new AbortController();
    active = control;
    busy = true;
    failed = "";
    try {
      const response = await ctx.api.fetch(path, {
        method: "GET",
        headers: { Accept: "application/zip" },
        signal: AbortSignal.any([ctx.signal, control.signal]),
      });
      if (stopped(current)) return;
      if (!response.ok) {
        const problem =
          (await ProblemError.fromResponse(
            response,
            "Could not export the table",
          )) ??
          new ProblemError({ title: "Could not export the table" }, response);
        if (stopped(current)) return;
        if (isDenied(problem)) {
          ondenied(problem);
          return;
        }
        void response.body?.cancel().catch(() => undefined);
        failed = problem.detail ?? problem.title;
        return;
      }
      const type = response.headers.get("content-type") ?? "";
      if (!/^application\/zip\s*(;|$)/i.test(type)) {
        void response.body?.cancel().catch(() => undefined);
        failed = "The server did not send a ZIP archive. Nothing was saved.";
        return;
      }
      const blob = await response.blob();
      if (stopped(current)) return;
      if (blob.size === 0) {
        failed = "The export was empty. Nothing was saved.";
        return;
      }
      hand(blob);
      onclose();
    } catch (error) {
      if (stopped(current)) return;
      const problem = problemFrom(error, "Could not export the table");
      if (isDenied(problem)) {
        ondenied(problem);
        return;
      }
      failed = problem.detail ?? problem.title;
    } finally {
      if (active === control) active = undefined;
      if (!stopped(current)) busy = false;
    }
  }

  onDestroy(() => {
    alive = false;
    generation++;
    active?.abort();
    active = undefined;
  });
</script>

<Dialog
  locked={busy}
  bind:open={
    () => true,
    (open) => {
      if (!open) onclose();
    }
  }
  title={`Export “${table.title}”`}
  description="This exports the whole table as a ZIP file, including filtered-out rows. Downloaded copies remain on this device after access is revoked."
>
  {#if failed}
    <p class="problem" role="alert">{failed}</p>
  {/if}
  {#snippet actions()}
    <Button disabled={busy} onclick={onclose}>Cancel</Button>
    <Button variant="primary" loading={busy} onclick={() => void save()}>
      Save ZIP
    </Button>
  {/snippet}
</Dialog>

<style>
  .problem {
    margin: 0;
    color: var(--danger);
  }
</style>
