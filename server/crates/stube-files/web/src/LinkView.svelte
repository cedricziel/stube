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
    listPage,
    toProblem,
  } from "./api.ts";
  import {
    fontGrowth,
    Formats,
    type SortKey,
    crumbsOf,
    nextSort,
    sortItems,
  } from "./format.ts";
  import { filesTexts } from "./texts/files.ts";
  import { frameTexts } from "./texts/frame.ts";
  import { handedTexts } from "./texts/handed.ts";
  import { type Left, rowsOf } from "./link-rows.ts";
  import { type Listed, Listing } from "./listing.ts";
  import FolderDownload from "./FolderDownload.svelte";
  import { mounted } from "./open.ts";
  import { PHOTOS, createPreviews } from "./previews.ts";
  import { visitorLabel } from "./shared-space.ts";
  import { onDestroy, untrack } from "svelte";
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
    left,
    onleave,
  }: {
    ctx: ModuleContext;
    /** The linked folder; the trail never goes above it. */
    root: string;
    /** The folder shown. */
    id: string;
    /** What the window showed before. */
    came?: string | undefined;
    /** The list a file was opened from, to show it in the same order again. */
    left?: Left | undefined;
    /** Hears of the list when a file is opened from it. */
    onleave?: (left: Left) => void;
  } = $props();

  const FOLDER = "/folder/{id}";
  /** A touch screen opens an entry on tap; it has no reliable double click. */
  const touch = new MediaQuery("(pointer: coarse)");
  const { sorts, places } = filesTexts();
  const labelOf = (node: FileNode): string =>
    visitorLabel(node, places.filesOf());
  const w = frameTexts();
  const { link: t } = handedTexts();
  const formats = $derived(
    new Formats(ctx.session.locale, ctx.session.timeZone),
  );

  const previews = untrack(() => createPreviews(ctx.api, PHOTOS));
  onDestroy(() => {
    previews.destroy();
  });

  type Shown =
    | { readonly kind: "loading" }
    | {
        readonly kind: "failed";
        readonly problem: ReturnType<typeof toProblem>;
      }
    | (Listed & {
        readonly kind: "folder";
        readonly self: FileNode;
        /** From the link's root down to `self`. */
        readonly trail: readonly FileNode[];
        /** The rows of the first page. */
        readonly first: readonly FileNode[];
      });
  let listing: Listing | undefined;
  let scrollTop = $state(0);
  let shown = $state.raw<Shown>({ kind: "loading" });
  let attempt = $state(0);
  let mode = $state<"list" | "grid">("list");
  let sort = $state<SortKey>(untrack(() => left?.order.sort ?? "name"));
  let descending = $state(untrack(() => left?.order.descending ?? false));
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
    scrollTop = 0;
    const pages = new Listing(
      ctx.api,
      id,
      untrack(() => ({ sort, descending })),
      signal,
      (listed) => {
        if (listing === pages && shown.kind === "folder")
          shown = { ...shown, ...listed };
      },
    );
    listing = pages;
    void Promise.all([
      getNode(ctx.api, id, signal),
      id === root ? [] : getPath(ctx.api, id, signal),
      pages.start(),
    ]).then(
      ([self, ancestors]) => {
        ctx.window.setTitle(labelOf(self));
        // The server's path stops at the link; anything above it is cut, and everything if the
        // answer does not name the link's root.
        const start = ancestors.findIndex((node) => node.id === root);
        const trail = [...(start === -1 ? [] : ancestors.slice(start)), self];
        const { listed } = pages;
        shown = { kind: "folder", self, trail, first: listed.items, ...listed };
      },
      (error: unknown) => {
        if (!signal.aborted)
          shown = { kind: "failed", problem: toProblem(error, w.unread) };
      },
    );
    return () => {
      leave.abort();
    };
  });

  const items = $derived(
    shown.kind === "folder"
      ? rowsOf(shown, { sort, descending }, formats.collator)
      : [],
  );
  const trail = $derived(shown.kind === "folder" ? shown.trail : []);
  const crumbs: BreadcrumbItem[] = $derived(
    crumbsOf(
      trail,
      labelOf,
      (node) => ctx.basePath + fillRoute(FOLDER, { id: node.id }),
    ),
  );

  /** A mounted folder may sit at any depth, and the ZIP reaches all of them. */
  const LOOK = 50;
  /** What looking below the shown folder found: nothing yet, a mounted entry, or too little. */
  let below = $state<"looking" | "clear" | "mounted" | "unsure">("looking");
  /** A download was started from the shown folder. */
  let started = $state(false);

  /** The next page does not start this again: folders come first, and only they can be mounted. */
  const first = $derived(shown.kind === "folder" ? shown.first : undefined);
  /** A page that ends with a folder may be followed by more of them. */
  const moreFolders = (page: readonly FileNode[], last: boolean): boolean =>
    !last && page.at(-1)?.kind === "folder";

  $effect(() => {
    if (!first || first.some(mounted)) return;
    const leave = new AbortController();
    const signal = AbortSignal.any([ctx.signal, leave.signal]);
    const waiting = first.filter(holding);
    let unsure = moreFolders(
      first,
      untrack(() => listing?.listed.more === undefined),
    );
    void (async () => {
      for (let looked = 0; looked < LOOK; looked += 1) {
        const next = waiting.shift();
        if (!next) break;
        const { items, next_cursor } = await listPage(
          ctx.api,
          next.id,
          { sort: "name", descending: false },
          null,
          signal,
        );
        unsure ||= moreFolders(items, next_cursor === null);
        if (items.some(mounted)) {
          below = "mounted";
          return;
        }
        waiting.push(...items.filter(holding));
      }
      below = unsure || waiting.length > 0 ? "unsure" : "clear";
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
    if (mounted(shown.self)) return t.none;
    if (below === "mounted" || shown.items.some(mounted)) return t.some;
    return below === "unsure" || (below === "looking" && started)
      ? t.unsure
      : undefined;
  });

  /** A folder that may have something in it. */
  const holding = (item: FileNode): boolean =>
    item.kind === "folder" &&
    (item.child_count === undefined ||
      item.child_count.shown + (item.child_count.hidden ?? 0) > 0);

  function open(item: FileNode): void {
    if (item.kind === "file")
      onleave?.({ order: { sort, descending }, kept: listing?.keep() });
    ctx.navigate(
      item.kind === "folder"
        ? fillRoute(FOLDER, { id: item.id })
        : `${fillRoute("/file/{id}", { id: item.id })}?from=${encodeURIComponent(id)}`,
    );
  }

  function onsort(key: SortKey): void {
    ({ sort, descending } = nextSort({ sort, descending }, key));
    const pages = listing;
    if (!pages) return;
    pages.reorder({ sort, descending }).then(
      (again) => {
        if (!again || listing !== pages || shown.kind !== "folder") return;
        shown = { ...shown, ...pages.listed };
        scrollTop = 0;
        selected = [];
      },
      (error: unknown) => {
        if (ctx.signal.aborted || listing !== pages) return;
        console.error(error);
        ({ sort, descending } = pages.order);
        ctx.toast(w.unsorted, { kind: "error" });
      },
    );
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
    {#if shown.kind === "folder" && !mounted(shown.self) && shown.items.length > 0}
      {#key shown.self.id}
        <FolderDownload
          {ctx}
          folder={shown.self}
          label={labelOf(shown.self)}
          onpress={() => {
            started = true;
          }}
        />
      {/key}
    {/if}
    <Toolbar label={w.tools.view}>
      <IconButton
        label={mode === "list" ? w.tools.grid : w.tools.list}
        icon={mode === "list" ? "grid" : "list"}
        onclick={() => {
          mode = mode === "list" ? "grid" : "list";
        }}
      />
      {#if width > 0 && width / fontGrowth() < NARROW}
        <MenuButton
          label={w.tools.more}
          icon="more"
          items={sortItems(sort, descending, onsort, sorts)}
        />
      {/if}
    </Toolbar>
  </header>
  <div role="status">
    {#if zipNotice}<p class="withheld">{zipNotice}</p>{/if}
  </div>
  <div class="content">
    {#if shown.kind === "loading"}
      <div class="center"><Spinner label={w.loading} /></div>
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
        {previews}
        label={labelOf(shown.self)}
        view={mode}
        bind:selected
        {sort}
        {descending}
        {onsort}
        onopen={open}
        tapToOpen={touch.current}
        emptyHint={t.empty}
        note={(item: FileNode) =>
          item.kind === "file" && mounted(item)
            ? w.download.notFromLink
            : undefined}
        {formats}
        {came}
        bind:scrollTop
        more={shown.more}
        onmore={() => void listing?.more()}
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
    container: link / inline-size;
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
    overflow-wrap: anywhere;
  }
  @container link (inline-size < 560px) or (inline-size < 35rem) {
    /* The path needs the whole line; the buttons get one of their own. */
    .bar {
      flex-wrap: wrap;
    }
    .trail {
      flex-basis: 100%;
    }
    .bar > :global(.toolbar) {
      margin-inline-start: auto;
    }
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
