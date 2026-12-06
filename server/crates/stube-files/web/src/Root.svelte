<script lang="ts">
  import { type ModuleContext, matchRoute } from "@stube/sdk";
  import { untrack } from "svelte";
  import App from "./App.svelte";
  import Viewer from "./Viewer.svelte";

  let { ctx }: { ctx: ModuleContext } = $props();

  /** `/file/{id}` is Files' own viewer, where the shell opens a file no other module takes. */
  let route = $state(untrack(() => ctx.route));
  $effect(() =>
    ctx.onRouteChange((next) => {
      route = next;
    }),
  );
  const file = $derived(matchRoute(["/file/{id}"], route.path)?.params["id"]);
</script>

{#if file}
  <Viewer {ctx} id={file} />
{:else}
  <App {ctx} />
{/if}
