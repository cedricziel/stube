<script lang="ts">
  import { type ModuleContext, fillRoute, matchRoute } from "@stube/sdk";
  import { ProblemView, Spinner } from "@stube/ui";
  import { untrack } from "svelte";
  import { toProblem } from "./api.ts";
  import App from "./App.svelte";
  import LinkView from "./LinkView.svelte";
  import Viewer from "./Viewer.svelte";

  let { ctx }: { ctx: ModuleContext } = $props();

  /** `/file/{id}` is Files' own viewer, where the shell opens a file no other module takes. */
  let route = $state(untrack(() => ctx.route));
  /** The file or folder the window showed before, once it has moved. */
  let came = $state<string>();
  $effect(() =>
    ctx.onRouteChange((next) => {
      const shown = matchRoute(["/file/{id}", "/folder/{id}"], route.path);
      came = shown?.params["id"] ?? link;
      route = next;
    }),
  );
  const file = $derived(matchRoute(["/file/{id}"], route.path)?.params["id"]);

  /** A share link opens its object (client-architecture "Link mode"); it stays the root. */
  const link = untrack(() =>
    ctx.session.kind === "link" ? ctx.intent?.objects?.[0]?.id : undefined,
  );
  /** `/save` is the share target: it picks a folder for the files shared into Files. */
  const saving = $derived(route.path === "/save");
  const folder = $derived(
    matchRoute(["/folder/{id}"], route.path)?.params["id"],
  );
  /** In link mode, the folder a file was opened from, to go back to. */
  const from = $derived(route.query.get("from"));
</script>

{#if link?.startsWith("stube:files:file:") && !file}
  <Viewer {ctx} id={link} />
{:else if file}
  <Viewer
    {ctx}
    id={file}
    back={link && from ? fillRoute("/folder/{id}", { id: from }) : undefined}
  />
{:else if link}
  <LinkView {ctx} root={link} id={folder ?? link} {came} />
{:else if saving}
  {#await import("./SaveToFiles.svelte")}
    <Spinner />
  {:then { default: SaveToFiles }}
    <SaveToFiles {ctx} />
  {:catch error}
    <ProblemView problem={toProblem(error)} />
  {/await}
{:else}
  <App {ctx} />
{/if}
