<script lang="ts">
  import { Button, Dialog } from "@stube/ui";
  import type { ModuleContext } from "@stube/sdk";
  import { onMount, untrack } from "svelte";
  import {
    type FileVersions,
    versions,
    restoreVersion,
    newKey,
    toProblem,
  } from "./api.ts";
  import type { Formats } from "./format.ts";

  let {
    ctx,
    id,
    name,
    formats,
    refresh,
  }: {
    ctx: ModuleContext;
    id: string;
    name: string;
    formats: Formats;
    refresh: () => void;
  } = $props();
  let history = $state<FileVersions>();
  let open = $state(false);
  let busy = $state(false);
  let undo = $state(false);
  let message = $state("");
  let retry = $state(false);
  let key: string | undefined;
  const controller = new AbortController();
  const signal = AbortSignal.any([
    untrack(() => ctx.signal),
    controller.signal,
  ]);
  onMount(() => {
    void load();
    return () => {
      controller.abort();
    };
  });

  async function load(): Promise<void> {
    history = undefined;
    message = "";
    retry = false;
    undo = false;
    key = undefined;
    try {
      history = await versions(ctx.api, id, signal);
    } catch (error) {
      if (
        !signal.aborted &&
        toProblem(error).type !== "urn:stube:problem:not-found"
      ) {
        message = "Could not load the previous save.";
        retry = true;
      }
    }
  }

  async function restore(): Promise<void> {
    if (!history?.previous || busy) return;
    busy = true;
    message = "";
    key ??= newKey();
    try {
      history = await restoreVersion(
        ctx.api,
        id,
        history.previous.version,
        history.content_etag,
        key,
        signal,
      );
      key = undefined;
      message = undo ? "Restore undone." : "Previous save restored.";
      undo = !undo;
      if (!signal.aborted) refresh();
    } catch (error) {
      const problem = toProblem(error);
      if (problem.type === "urn:stube:problem:precondition-failed") {
        history = undefined;
        message = "The file changed. Refresh history before restoring.";
        retry = true;
      } else if (problem.type === "urn:stube:problem:not-found") {
        history = undefined;
        message = "History is no longer available.";
      } else {
        message = "Could not confirm the restore. Try again.";
      }
    } finally {
      busy = false;
      open = false;
    }
  }
</script>

{#if history ?? message}
  <section aria-label="Previous save">
    <h3>Previous save</h3>
    {#if message}<p role="status">{message}</p>{/if}
    {#if history?.previous}
      <p>
        Replaced {formats.date(history.previous.replaced_at)} · {formats.size(
          history.previous.size,
        )}
      </p>
      <p>Files keeps one previous save.</p>
      <Button
        onclick={() => {
          open = true;
        }}
        disabled={busy}
      >
        {undo ? "Undo restore" : "Restore previous save"}
      </Button>
    {:else if history}
      <p>No previous save yet.</p>
    {/if}
    {#if retry || (history && !history.previous)}
      <Button onclick={() => void load()}>Refresh history</Button>
    {/if}
  </section>
{/if}

<Dialog
  bind:open
  title={undo ? "Undo this restore?" : "Restore previous save?"}
>
  <p>
    Anyone with access to <strong>{name}</strong> will see the restored contents.
    The current contents will become the previous save.
  </p>
  {#snippet actions()}
    <Button
      variant="quiet"
      disabled={busy}
      onclick={() => {
        open = false;
      }}
    >
      Cancel
    </Button>
    <Button variant="primary" loading={busy} onclick={() => void restore()}>
      Restore
    </Button>
  {/snippet}
</Dialog>

<style>
  section {
    margin-block-start: var(--space-4);
    display: grid;
    justify-items: start;
    gap: var(--space-2);
  }
  h3 {
    margin: 0;
    font: var(--type-label);
  }
  p {
    margin: 0;
    font: var(--type-body);
    overflow-wrap: anywhere;
  }
</style>
