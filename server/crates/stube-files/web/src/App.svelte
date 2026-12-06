<script lang="ts">
  import {
    fillRoute,
    matchRoute,
    type ModuleContext,
    type ProblemError,
    type Route,
  } from "@stube/sdk";
  import { ProblemView, Spinner } from "@stube/ui";
  import { untrack } from "svelte";
  import {
    type FileNode,
    getNode,
    listChildren,
    listSpaces,
    toProblem,
  } from "./api.ts";

  let { ctx }: { ctx: ModuleContext } = $props();

  /** The folder a module-relative route names; null for the home folder. */
  const FOLDER = "/folder/{id}";
  const folderOf = (route: Route): string | null =>
    matchRoute([FOLDER], route.path)?.params["id"] ?? null;

  let route = $state(untrack(() => ctx.route));
  $effect(() =>
    ctx.onRouteChange((next) => {
      route = next;
    }),
  );

  type View =
    | { readonly kind: "loading" }
    | { readonly kind: "failed"; readonly problem: ProblemError }
    | {
        readonly kind: "folder";
        readonly title: string;
        readonly items: readonly FileNode[];
      };
  let view: View = $state({ kind: "loading" });

  async function load(
    folder: string | null,
    signal: AbortSignal,
  ): Promise<View> {
    if (folder === null) {
      const home = (await listSpaces(ctx.api, signal)).find(
        (s) => s.kind === "home",
      );
      if (!home) throw new Error("no home space");
      const page = await listChildren(ctx.api, home.root, signal);
      return { kind: "folder", title: "Home", items: page.items };
    }
    const [self, page] = await Promise.all([
      getNode(ctx.api, folder, signal),
      listChildren(ctx.api, folder, signal),
    ]);
    return { kind: "folder", title: self.name, items: page.items };
  }

  // Each route loads afresh; leaving it cancels its requests.
  $effect(() => {
    const folder = folderOf(route);
    const leave = new AbortController();
    const signal = AbortSignal.any([ctx.signal, leave.signal]);
    view = { kind: "loading" };
    load(folder, signal).then(
      (next) => {
        if (signal.aborted) return;
        view = next;
        if (next.kind === "folder") ctx.window.setTitle(next.title);
      },
      (error: unknown) => {
        if (!signal.aborted) view = { kind: "failed", problem: toProblem(error) };
      },
    );
    return () => {
      leave.abort();
    };
  });

  function open(item: FileNode): void {
    if (item.kind === "folder") ctx.navigate(fillRoute(FOLDER, { id: item.id }));
    else
      void ctx.objects.open(
        item.id,
        item.media_type ? { mime: item.media_type } : {},
      );
  }
</script>

<div class="files">
  {#if view.kind === "loading"}
    <div class="center"><Spinner label="Loading" /></div>
  {:else if view.kind === "failed"}
    <ProblemView problem={view.problem} />
  {:else}
    <ul class="items" aria-label={view.title}>
      {#each view.items as item (item.id)}
        <li>
          <button
            type="button"
            class="item"
            data-node={item.id}
            ondblclick={() => {
              open(item);
            }}
            onkeydown={(event) => {
              if (event.key === "Enter") open(item);
            }}
          >
            {item.name}
          </button>
        </li>
      {/each}
    </ul>
  {/if}
</div>

<style>
  .files {
    block-size: 100%;
    overflow: auto;
    background: var(--surface);
    color: var(--text);
  }

  .center {
    display: grid;
    place-items: center;
    block-size: 100%;
  }

  .items {
    margin: 0;
    padding: var(--space-2);
    list-style: none;
  }

  .item {
    inline-size: 100%;
    padding: var(--space-2) var(--space-3);
    border: 0;
    border-radius: var(--radius-sm);
    background: none;
    color: inherit;
    font: inherit;
    text-align: start;
  }

  .item:hover {
    background: var(--surface-hover);
  }
</style>
