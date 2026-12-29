<script lang="ts">
  import { ListView, type Point } from "../../src/index.ts";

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
  } = $props();

  const items = $derived(
    names ?? Array.from({ length: count }, (_, i) => `File ${String(i + 1)}`),
  );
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
  >
    {#snippet row(item)}<span>{item}</span>{/snippet}
    {#snippet empty()}<p>Nothing here</p>{/snippet}
  </ListView>
</div>
<pre data-testid="selected">{selected.join(",")}</pre>
