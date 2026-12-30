<script lang="ts">
  import { Button, Spinner } from "@stube/ui";
  import type { ModuleContext } from "@stube/sdk";
  import { onMount } from "svelte";
  import { toProblem, versionText } from "./api.ts";
  import { readNote } from "./note-read.ts";
  import type { NotePart } from "./note-tree.ts";
  import NoteView from "./NoteView.svelte";
  import SourceText from "./SourceText.svelte";

  /** What a note said in one of its versions, to read before it comes back. */
  let { ctx, id, version }: { ctx: ModuleContext; id: string; version: number } = $props();

  let text = $state<string | null>();
  let parts = $state.raw<readonly NotePart[] | null>(null);
  let failure = $state("");
  const controller = new AbortController();
  const signal = $derived(AbortSignal.any([ctx.signal, controller.signal]));

  async function load(): Promise<void> {
    failure = "";
    try {
      const found = await versionText(ctx.api, id, version, signal);
      parts = found ? await readNote(found, signal) : null;
      if (!signal.aborted) text = found;
    } catch (error) {
      if (signal.aborted) return;
      failure =
        toProblem(error).type === "urn:stube:problem:not-found"
          ? "This version is no longer available."
          : "Could not load this version.";
    }
  }
  onMount(() => {
    void load();
    return () => {
      controller.abort();
    };
  });
</script>

{#if failure}
  <p role="status">{failure}</p>
  <Button onclick={() => void load()}>Try again</Button>
{:else if text === undefined}
  <Spinner label="Loading version" />
{:else if text === null}
  <p>This version can't be shown here. You can still restore it.</p>
{:else if !text.trim()}
  <p>This version is empty.</p>
{:else}
  <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
  <div class="text" role="region" aria-label="Text of this version" tabindex="0">
    {#if parts?.length}<NoteView tree={parts} named />{:else}<SourceText {text} />{/if}
  </div>
{/if}

<style>
  p {
    margin: 0 0 var(--space-3);
  }
  .text {
    /* Restore below it stays in sight, also on a low screen. */
    max-block-size: clamp(var(--space-16), 100dvh - var(--space-16) * 5, 45dvh);
    overflow-y: auto;
    overflow-wrap: anywhere;
    margin-block-end: var(--space-3);
    border: 1px solid var(--line);
    border-radius: var(--radius-sm);
    background: var(--surface);
  }
  .text:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }
</style>
