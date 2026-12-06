<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { untrack } from "svelte";
  import AppFrame from "./AppFrame.svelte";
  import { type Section, sectionAt } from "./sections.ts";

  let {
    ctx,
    label,
    sections,
  }: {
    ctx: ModuleContext;
    /** The navigation's accessible name. */
    label: string;
    sections: readonly [Section, ...Section[]];
  } = $props();

  let path = $state(untrack(() => ctx.route.path));
  $effect(() =>
    ctx.onRouteChange((route) => {
      path = route.path;
    }),
  );
  const section = $derived(sectionAt(sections, path));
</script>

<AppFrame {ctx} {label} {sections} current={section}>
  {#key section}
    <section.view {ctx} />
  {/key}
</AppFrame>
