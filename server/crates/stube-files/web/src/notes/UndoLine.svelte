<script lang="ts">
  import { Button, IconButton } from "@stube/ui";
  import { notesTexts } from "../texts/notes.ts";
  import { onMount } from "svelte";

  /**
   * Says what was just done and takes it back. It is in the window, as a notice of the host has no
   * button in Hub.
   */
  let {
    words,
    busy,
    onundo,
    onclose,
  }: {
    words: string;
    busy: boolean;
    onundo: () => void;
    onclose: () => void;
  } = $props();

  const t = notesTexts();

  let line: HTMLElement | undefined = $state();
  onMount(() => {
    line?.querySelector("button")?.focus();
  });
</script>

<div class="line" bind:this={line}>
  <p role="status">{words}</p>
  <Button size="sm" loading={busy} onclick={onundo}>{t.undo}</Button>
  <IconButton label={t.close} icon="close" size="sm" onclick={onclose} />
</div>

<style>
  .line {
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
    overflow-wrap: anywhere;
  }
</style>
