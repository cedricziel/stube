<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Button, IconButton } from "@stube/ui";
  import { onMount } from "svelte";
  import { newKey, restoreNode, toProblem } from "../api.ts";
  import type { Entry } from "./api.ts";
  import { titleOf } from "./tree.ts";

  /**
   * Says which note was deleted last and brings it back. It is in the window, as a notice of the
   * host has no button in Hub.
   */
  let {
    ctx,
    note,
    onback,
    onclose,
  }: {
    ctx: ModuleContext;
    note: Entry;
    /** The note is out of the trash; `here` when it is in its folder again. */
    onback: (here: boolean) => void;
    onclose: () => void;
  } = $props();

  const title = $derived(titleOf(note.name));
  /** Kept while the server may have done it, or is not able to now. */
  let key = newKey();
  let busy = $state(false);
  let line: HTMLElement | undefined = $state();

  onMount(() => {
    line?.querySelector("button")?.focus();
  });

  async function undo(): Promise<void> {
    busy = true;
    try {
      const { name, parent } = await restoreNode(
        ctx.api,
        note.id,
        key,
        ctx.signal,
      );
      const here = parent === note.parent;
      if (!here)
        ctx.toast(
          `${title} is back, but its folder is gone. Look for it in Files.`,
        );
      else if (name !== note.name)
        ctx.toast(
          `${title} is back as ${titleOf(name)}, because another note has its name now.`,
        );
      onback(here);
    } catch (error) {
      if (ctx.signal.aborted) return;
      const problem = toProblem(error);
      if (problem.status === 404) {
        ctx.toast(`${title} is not in the trash any more.`, { kind: "error" });
        onclose();
        return;
      }
      // A refusal is kept for its key, and would be given again.
      if (problem.status < 500) key = newKey();
      ctx.toast(
        `${title} is still in the trash. ${problem.detail ?? problem.title}`,
        { kind: "error" },
      );
    } finally {
      busy = false;
    }
  }
</script>

<div class="deleted" bind:this={line}>
  <p role="status">{title} is in the trash.</p>
  <Button size="sm" loading={busy} onclick={() => void undo()}>Undo</Button>
  <IconButton label="Close" icon="close" size="sm" onclick={onclose} />
</div>

<style>
  .deleted {
    grid-column: 1 / -1;
    display: flex;
    align-items: center;
    gap: var(--space-2);
    min-inline-size: 0;
    padding: var(--space-2) var(--space-4);
    border-block-start: 1px solid var(--line);
    background: var(--surface-raised);
  }
  p {
    flex: 1;
    min-inline-size: 0;
    margin: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
