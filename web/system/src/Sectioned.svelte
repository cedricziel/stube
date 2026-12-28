<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { untrack } from "svelte";
  import AppFrame from "./AppFrame.svelte";
  import { type Sections, sectionAt, visibleTo } from "./sections.ts";

  let {
    ctx,
    label,
    sections,
    drill = false,
  }: {
    ctx: ModuleContext;
    /** The navigation's accessible name. */
    label: string;
    sections: Sections;
    /** In a narrow window, the list and then one section, as `AppFrame` does it. */
    drill?: boolean;
  } = $props();

  let path = $state(untrack(() => ctx.route.path));
  $effect(() =>
    ctx.onRouteChange((route) => {
      path = route.path;
    }),
  );
  const shown = $derived(visibleTo(sections, ctx.session.role));
  const section = $derived(sectionAt(shown, path));
</script>

<AppFrame
  {ctx}
  {label}
  {drill}
  root={path === "/" || path === ""}
  sections={shown}
  current={section}
>
  {#key section}
    <section.view {ctx} />
  {/key}
</AppFrame>
