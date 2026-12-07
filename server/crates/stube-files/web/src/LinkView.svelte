<script lang="ts">
  import { type ModuleContext, fillRoute } from "@stube/sdk";
  import {
    type BreadcrumbItem,
    Breadcrumbs,
    Button,
    IconButton,
    ProblemView,
    Spinner,
    Toolbar,
  } from "@stube/ui";
  import Items from "./Items.svelte";
  import {
    type FileNode,
    folderArchive,
    getNode,
    getPath,
    listChildren,
    toProblem,
  } from "./api.ts";
  import {
    Formats,
    type SortKey,
    crumbsOf,
    nextSort,
    sortNodes,
  } from "./format.ts";
  import { saveBlob } from "./save.ts";
  import { MediaQuery } from "svelte/reactivity";

  /**
   * A share link's window (files-sharing "Link mode"): the linked folder and what is below it,
   * read-only. Only Files' read routes accept a link, so nothing here asks for spaces,
   * settings, changes or sharing.
   */
  let {
    ctx,
    root,
    id,
  }: {
    ctx: ModuleContext;
    /** The linked folder; the trail never goes above it. */
    root: string;
    /** The folder shown. */
    id: string;
  } = $props();

  const FOLDER = "/folder/{id}";
  /** A touch screen opens an entry on tap; it has no reliable double click. */
  const touch = new MediaQuery("(pointer: coarse)");
  const formats = $derived(
    new Formats(ctx.session.locale, ctx.session.timeZone),
  );

  type Shown =
    | { readonly kind: "loading" }
    | {
        readonly kind: "failed";
        readonly problem: ReturnType<typeof toProblem>;
      }
    | {
        readonly kind: "folder";
        readonly self: FileNode;
        /** From the link's root down to `self`. */
        readonly trail: readonly FileNode[];
        readonly items: readonly FileNode[];
      };
  let shown = $state.raw<Shown>({ kind: "loading" });
  let attempt = $state(0);
  let mode = $state<"list" | "grid">("list");
  let sort = $state<SortKey>("name");
  let descending = $state(false);
  let selected = $state<readonly string[]>([]);
  let downloading = $state(false);

  /** What to load; a retry makes a new target for the same folder. */
  const target = $derived({ id, attempt });

  // Each target loads afresh; leaving it cancels its requests.
  $effect(() => {
    const { id } = target;
    const leave = new AbortController();
    const signal = AbortSignal.any([ctx.signal, leave.signal]);
    shown = { kind: "loading" };
    selected = [];
    void Promise.all([
      getNode(ctx.api, id, signal),
      id === root ? [] : getPath(ctx.api, id, signal),
      listChildren(ctx.api, id, signal),
    ]).then(
      ([self, ancestors, { items }]) => {
        ctx.window.setTitle(self.name);
        // The server's path stops at the link; anything above it is cut, and everything if the
        // answer does not name the link's root.
        const start = ancestors.findIndex((node) => node.id === root);
        const trail = [...(start === -1 ? [] : ancestors.slice(start)), self];
        shown = { kind: "folder", self, trail, items };
      },
      (error: unknown) => {
        if (!signal.aborted)
          shown = { kind: "failed", problem: toProblem(error) };
      },
    );
    return () => {
      leave.abort();
    };
  });

  const items = $derived(
    shown.kind === "folder"
      ? sortNodes(
          shown.items.filter((item) => !item.name.startsWith(".")),
          sort,
          descending,
          formats.collator,
        )
      : [],
  );
  const trail = $derived(shown.kind === "folder" ? shown.trail : []);
  const crumbs: BreadcrumbItem[] = $derived(
    crumbsOf(
      trail,
      (node) => node.name,
      (node) => ctx.basePath + fillRoute(FOLDER, { id: node.id }),
    ),
  );

  function open(item: FileNode): void {
    ctx.navigate(
      item.kind === "folder"
        ? fillRoute(FOLDER, { id: item.id })
        : `${fillRoute("/file/{id}", { id: item.id })}?from=${encodeURIComponent(id)}`,
    );
  }

  function onsort(key: SortKey): void {
    ({ sort, descending } = nextSort({ sort, descending }, key));
  }

  async function download(folder: FileNode): Promise<void> {
    downloading = true;
    try {
      const response = await folderArchive(ctx.api, folder.id, ctx.signal);
      saveBlob(await response.blob(), `${folder.name}.zip`);
    } catch (error) {
      console.error(error);
      ctx.toast(`${folder.name} could not be downloaded.`, { kind: "error" });
    } finally {
      downloading = false;
    }
  }
</script>

<div class="link">
  <header class="bar">
    <div class="trail">
      {#if crumbs.length > 0}
        <Breadcrumbs
          items={crumbs}
          onnavigate={(item: BreadcrumbItem) => {
            const node = trail[crumbs.indexOf(item)];
            if (node) ctx.navigate(fillRoute(FOLDER, { id: node.id }));
          }}
        />
      {/if}
    </div>
    {#if shown.kind === "folder"}
      {@const self = shown.self}
      <Button loading={downloading} onclick={() => void download(self)}>
        Download folder
      </Button>
    {/if}
    <Toolbar label="View">
      <IconButton
        label={mode === "list" ? "Show as grid" : "Show as list"}
        icon={mode === "list" ? "grid" : "list"}
        onclick={() => {
          mode = mode === "list" ? "grid" : "list";
        }}
      />
    </Toolbar>
  </header>
  <div class="content">
    {#if shown.kind === "loading"}
      <div class="center"><Spinner label="Loading" /></div>
    {:else if shown.kind === "failed"}
      <ProblemView
        problem={shown.problem}
        onretry={() => {
          attempt += 1;
        }}
      />
    {:else}
      <Items
        {items}
        label={shown.self.name}
        view={mode}
        bind:selected
        {sort}
        {descending}
        {onsort}
        onopen={open}
        tapToOpen={touch.current}
        emptyHint="Nothing has been shared in this folder."
        {formats}
      />
    {/if}
  </div>
</div>

<style>
  .link {
    display: flex;
    flex-direction: column;
    block-size: 100%;
    background: var(--surface);
    color: var(--ink);
  }
  .bar {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-2) var(--space-3);
    border-block-end: 1px solid var(--line);
  }
  .trail {
    flex: 1;
    min-inline-size: 0;
  }
  .content {
    flex: 1;
    min-block-size: 0;
  }
  .center {
    display: grid;
    place-items: center;
    block-size: 100%;
  }
</style>
