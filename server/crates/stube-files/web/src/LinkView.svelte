<script lang="ts">
  import { type ModuleContext, fillRoute } from "@stube/sdk";
  import {
    type BreadcrumbItem,
    Breadcrumbs,
    IconButton,
    MenuButton,
    ProblemView,
    Spinner,
    Toolbar,
  } from "@stube/ui";
  import Items from "./Items.svelte";
  import {
    type FileNode,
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
    sortItems,
    sortNodes,
  } from "./format.ts";
  import FolderDownload from "./FolderDownload.svelte";
  import { NOT_FROM_LINK, mounted } from "./open.ts";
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
    came,
  }: {
    ctx: ModuleContext;
    /** The linked folder; the trail never goes above it. */
    root: string;
    /** The folder shown. */
    id: string;
    /** What the window showed before. */
    came?: string | undefined;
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

  /** A mounted folder may sit at any depth, and the ZIP reaches all of them. */
  const LOOK = 50;
  /** What looking below the shown folder found: nothing yet, a mounted entry, or too little. */
  let below = $state<"looking" | "clear" | "mounted" | "unsure">("looking");
  /** A download was started from the shown folder. */
  let started = $state(false);

  $effect(() => {
    if (shown.kind !== "folder" || shown.items.some(mounted)) return;
    const leave = new AbortController();
    const signal = AbortSignal.any([ctx.signal, leave.signal]);
    const waiting = shown.items.filter(holding);
    void (async () => {
      for (let looked = 0; looked < LOOK; looked += 1) {
        const next = waiting.shift();
        if (!next) break;
        const { items } = await listChildren(ctx.api, next.id, signal);
        if (items.some(mounted)) {
          below = "mounted";
          return;
        }
        waiting.push(...items.filter(holding));
      }
      below = waiting.length > 0 ? "unsure" : "clear";
    })().catch((error: unknown) => {
      if (signal.aborted) return;
      console.error(error);
      below = "unsure";
    });
    return () => {
      leave.abort();
      below = "looking";
      started = false;
    };
  });

  /** Files on a mounted folder stay out of reach of a link, and out of its ZIP. */
  const zipNotice = $derived.by(() => {
    if (shown.kind !== "folder") return undefined;
    if (mounted(shown.self))
      return "These files can't be downloaded from this link.";
    if (below === "mounted" || shown.items.some(mounted))
      return "Some files can't be downloaded from this link and are not in the ZIP.";
    return below === "unsure" || (below === "looking" && started)
      ? "Some files may not be in the ZIP. The ZIP lists what was left out."
      : undefined;
  });

  /** A folder that may have something in it. */
  const holding = (item: FileNode): boolean =>
    item.kind === "folder" &&
    (item.child_count === undefined ||
      item.child_count.shown + (item.child_count.hidden ?? 0) > 0);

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

  /** Below it the list has one column, as `Items.svelte` says, and names the active sort alone. */
  const NARROW = 560;
  let width = $state(0);

</script>

<div class="link" bind:clientWidth={width}>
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
    {#if shown.kind === "folder" && !mounted(shown.self)}
      {#key shown.self.id}
        <FolderDownload
          {ctx}
          folder={shown.self}
          label={shown.self.name}
          onpress={() => {
            started = true;
          }}
        />
      {/key}
    {/if}
    <Toolbar label="View">
      <IconButton
        label={mode === "list" ? "Show as grid" : "Show as list"}
        icon={mode === "list" ? "grid" : "list"}
        onclick={() => {
          mode = mode === "list" ? "grid" : "list";
        }}
      />
      {#if width > 0 && width < NARROW}
        <MenuButton label="More" icon="more" items={sortItems(sort, descending, onsort)} />
      {/if}
    </Toolbar>
  </header>
  <div role="status">
    {#if zipNotice}<p class="withheld">{zipNotice}</p>{/if}
  </div>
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
        note={(item: FileNode) =>
          item.kind === "file" && mounted(item) ? NOT_FROM_LINK
            : undefined}
        {formats}
        {came}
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
  .withheld {
    margin: 0;
    padding: var(--space-2) var(--space-3);
    border-block-end: 1px solid var(--line);
    color: var(--ink-muted);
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
