<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { untrack } from "svelte";
  import AppFrame from "../AppFrame.svelte";
  import { SECTIONS, sectionAt } from "./sections.ts";

  let { ctx }: { ctx: ModuleContext } = $props();

  let path = $state(untrack(() => ctx.route.path));
  $effect(() =>
    ctx.onRouteChange((route) => {
      path = route.path;
    }),
  );
  const section = $derived(sectionAt(path));
</script>

<AppFrame {ctx} label="Settings" sections={SECTIONS} current={section}>
  {#key section}
    <section.view {ctx} />
  {/key}
</AppFrame>
