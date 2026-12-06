<script lang="ts">
  import { type ModuleContext, ProblemError, type Route } from "@stube/sdk";
  import { ProblemView, Spinner } from "@stube/ui";
  import { untrack } from "svelte";
  import { FilesApi, type FileNode } from "./api.ts";

  let { ctx }: { ctx: ModuleContext } = $props();

  // A window's context never changes while it is mounted.
  const api = untrack(() => new FilesApi(ctx.api, ctx.signal));

  /** The folder a module-relative route names; null for the home folder. */
  const folderOf = (route: Route): string | null =>
    /^\/folder\/([^/]+)$/.exec(route.path)?.[1] ?? null;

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

  async function load(folder: string | null): Promise<View> {
    if (folder === null) {
      const home = (await api.spaces()).find((s) => s.kind === "home");
      if (!home) throw new Error("no home space");
      const page = await api.children(home.root);
      return { kind: "folder", title: "Home", items: page.items };
    }
    const [self, page] = await Promise.all([
      api.node(folder),
      api.children(folder),
    ]);
    return { kind: "folder", title: self.name, items: page.items };
  }

  $effect(() => {
    const folder = folderOf(route);
    let current = true;
    view = { kind: "loading" };
    load(folder).then(
      (next) => {
        if (!current) return;
        view = next;
        if (next.kind === "folder") ctx.window.setTitle(next.title);
      },
      (error: unknown) => {
        if (!current || ctx.signal.aborted) return;
        view = {
          kind: "failed",
          problem:
            error instanceof ProblemError
              ? error
              : new ProblemError(
                  {
                    type: "about:blank",
                    title: "Files could not be loaded",
                    detail: "Check your connection and try again.",
                  },
                  new Response(null, { status: 503 }),
                ),
        };
      },
    );
    return () => {
      current = false;
    };
  });

  function open(item: FileNode): void {
    if (item.kind === "folder") ctx.navigate(`/folder/${item.id}`);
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
