<script lang="ts">
  import type { ModuleContext, Route } from "@stube/sdk";
  import { untrack } from "svelte";

  let { ctx }: { ctx: ModuleContext } = $props();
  let route: Route = $state(untrack(() => ctx.route));

  $effect(() => ctx.onRouteChange((next) => (route = next)));
</script>

<main aria-label="Photos" data-route={route.path}>
  <h1>Photos</h1>
  <p>The timeline is not available in this scaffold.</p>
</main>
