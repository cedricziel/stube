<script lang="ts">
  import {
    fillRoute,
    matchRoute,
    type ModuleContext,
    type ProblemError,
    type Route,
  } from "@stube/sdk";
  import { Button, ProblemView, Spinner } from "@stube/ui";
  import { untrack } from "svelte";
  import {
    type FileNode,
    getNode,
    listChildren,
    listSpaces,
    clientProblem,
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
      if (!home)
        throw clientProblem(
          "No home folder",
          "This account has no home folder in this household.",
        );
      const items = await listChildren(ctx.api, home.root, signal);
      return { kind: "folder", title: "Home", items };
    }
    const [self, items] = await Promise.all([
      getNode(ctx.api, folder, signal),
      listChildren(ctx.api, folder, signal),
    ]);
    // A space's root folder has no name of its own.
    return { kind: "folder", title: self.name || "Home", items };
  }

  /** Bumped to load the same route again. */
  let attempt = $state(0);
  /** What to load; a retry makes a new target for the same folder. */
  const target = $derived({ folder: folderOf(route), attempt });

  // Each target loads afresh; leaving it cancels its requests.
  $effect(() => {
    const { folder } = target;
    const leave = new AbortController();
    const { signal } = leave;
    const stop = (): void => {
      leave.abort();
    };
    ctx.signal.addEventListener("abort", stop, { once: true });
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
      ctx.signal.removeEventListener("abort", stop);
      leave.abort();
    };
  });

  function retry(): void {
    attempt += 1;
  }

  function open(item: FileNode): void {
    if (item.kind === "folder") {
      ctx.navigate(fillRoute(FOLDER, { id: item.id }));
      return;
    }
    ctx.objects
      .open(item.id, item.media_type ? { mime: item.media_type } : {})
      .catch((error: unknown) => {
        console.error(error);
        ctx.toast(`${item.name} could not be opened.`, { kind: "error" });
      });
  }
</script>

<div class="files">
  {#if view.kind === "loading"}
    <div class="center"><Spinner label="Loading" /></div>
  {:else if view.kind === "failed"}
    <ProblemView problem={view.problem} onretry={retry} />
    {#if view.problem.type === "about:blank"}
      <!-- A problem the client raised has no type that offers a retry. -->
      <div class="center"><Button onclick={retry}>Try again</Button></div>
    {/if}
  {:else}
    <ul class="items" aria-label={view.title}>
      {#each view.items as item (item.id)}
        <li>
          <button
            type="button"
            class="item"
            data-node={item.id}
            onclick={() => {
              open(item);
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
    color: var(--ink);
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
