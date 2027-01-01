<script lang="ts">
  import { type ModuleContext, matchRoute } from "@stube/sdk";
  import {
    ProblemView,
    provideUiTexts,
    Spinner,
    type UiTexts,
  } from "@stube/ui";
  import { untrack } from "svelte";
  import { toProblem } from "./api.ts";
  import App from "./App.svelte";
  import { type Leaving, followRoutes } from "./leave.ts";
  import { provideTexts, type WindowTexts } from "./texts/context.ts";
  import { frame } from "./texts/frame-en.ts";
  import Viewer from "./Viewer.svelte";

  let {
    ctx,
    texts = null,
    uiTexts,
  }: {
    ctx: ModuleContext;
    /** The texts of this window and of the shared components in it, unless in English. */
    texts?: WindowTexts | null;
    uiTexts?: UiTexts | undefined;
  } = $props();
  const { unread } = untrack(() => texts?.frame ?? frame);
  untrack(() => {
    if (texts) provideTexts(texts);
    if (uiTexts) provideUiTexts(uiTexts);
  });

  /** `/file/{id}` is Files' own viewer, where the shell opens a file no other module takes. */
  let route = $state(untrack(() => ctx.route));
  /** The file or folder the window showed before, once it has moved. */
  let came = $state<string>();
  let page = $state.raw<Leaving | null>();
  const fileOf = (path: string) =>
    matchRoute(["/file/{id}"], path)?.params["id"];
  $effect(() =>
    followRoutes(
      ctx,
      () => route,
      (next) =>
        fileOf(next.path) === fileOf(route.path)
          ? true
          : (page?.mayLeave() ?? true),
      (next) => {
        const shown = matchRoute(["/file/{id}", "/folder/{id}"], route.path);
        came = shown?.params["id"] ?? link;
        route = next;
      },
    ),
  );
  const file = $derived(fileOf(route.path));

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

{#if ctx.module.id === "notes"}
  <!-- Notes is a second app of this bundle (notes-app D1). -->
  {#await import("./notes/Notes.svelte")}
    <Spinner />
  {:then { default: Notes }}
    <Notes {ctx} />
  {:catch error}
    <ProblemView problem={toProblem(error, unread)} />
  {/await}
{:else if link?.startsWith("stube:files:file:") && !file}
  <Viewer {ctx} id={link} />
{:else if file && !(link && from)}
  <Viewer bind:this={page} {ctx} id={file} />
{:else if link}
  <!-- Only a visitor with a link needs it, so it stays out of the start of Files. -->
  {#await import("./LinkPages.svelte")}
    <Spinner />
  {:then { default: LinkPages }}
    <LinkPages
      {ctx}
      root={link}
      folder={folder ?? from ?? link}
      {file}
      {came}
      {Viewer}
    />
  {:catch error}
    <ProblemView problem={toProblem(error, unread)} />
  {/await}
{:else if saving}
  {#await import("./SaveToFiles.svelte")}
    <Spinner />
  {:then { default: SaveToFiles }}
    <SaveToFiles {ctx} />
  {:catch error}
    <ProblemView problem={toProblem(error, unread)} />
  {/await}
{:else}
  <App bind:this={page} {ctx} />
{/if}
