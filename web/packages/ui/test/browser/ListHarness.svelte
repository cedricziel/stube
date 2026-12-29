<script lang="ts">
  import { untrack } from "svelte";
  import {
    ListView,
    provideUiTexts,
    type Point,
    type UiTexts,
  } from "../../src/index.ts";

  let {
    count = 100,
    names,
    selection = "multiple",
    onactivate,
    onpreview,
    onmenu,
    onkey,
    dragSource,
    scrollTop = 0,
    initialActiveKey,
    revealKey,
    more,
    onmore,
    onselectall,
    texts,
  }: {
    count?: number;
    names?: readonly string[];
    selection?: "single" | "multiple";
    onactivate?: (item: string) => void;
    onpreview?: (item: string, event: KeyboardEvent) => boolean;
    onmenu?: (item: string, at: Point) => boolean;
    onkey?: (event: KeyboardEvent, item: string | undefined) => void;
    dragSource?: (el: HTMLElement, item: string) => void;
    scrollTop?: number;
    initialActiveKey?: string;
    revealKey?: string;
    more?: "idle" | "loading" | "failed" | undefined;
    onmore?: () => void;
    onselectall?: () => void;
    texts?: UiTexts;
  } = $props();

  const items = $derived(
    names ?? Array.from({ length: count }, (_, i) => `File ${String(i + 1)}`),
  );
  untrack(() => {
    if (texts) provideUiTexts(texts);
  });
  let selected: readonly string[] = $state([]);
</script>

<div style="height: 200px">
  <ListView
    label="Files"
    {items}
    key={(item: string) => item}
    textOf={(item: string) => item}
    rowHeight={40}
    {selection}
    bind:selected
    {onactivate}
    {onpreview}
    {onmenu}
    {onkey}
    {dragSource}
    {scrollTop}
    {initialActiveKey}
    {revealKey}
    {more}
    {onmore}
    {onselectall}
  >
    {#snippet row(item)}<span>{item}</span>{/snippet}
    {#snippet empty()}<p>Nothing here</p>{/snippet}
  </ListView>
</div>
<pre data-testid="selected">{selected.join(",")}</pre>
