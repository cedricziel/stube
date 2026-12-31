<script lang="ts">
  import {
    fillRoute,
    matchRoute,
    type ModuleContext,
    type ObjectRef,
    type ProblemError,
    type Route,
    toModulePath,
  } from "@stube/sdk";
  import {
    type BreadcrumbItem,
    type MenuItem,
    type Point,
    Breadcrumbs,
    Button,
    IconButton,
    Icon,
    Menu,
    MenuButton,
    ProblemView,
    SharePanel,
    Spinner,
    Toolbar,
  } from "@stube/ui";
  import { onDestroy, tick, untrack } from "svelte";
  import { createPreviews } from "./previews.ts";
  import { MediaQuery } from "svelte/reactivity";
  import {
    DEFAULT_SETTINGS,
    type FileNode,
    type FilesSettings,
    type Space,
    clientProblem,
    allowed,
    createFolder,
    getNode,
    getPath,
    getSettings,
    listOpeners,
    type Opener,
    listSpaces,
    recentActivity,
    renameNode,
    trashNode,
    toProblem,
  } from "./api.ts";
  import ActionSheet from "./ActionSheet.svelte";
  import FolderDownload from "./FolderDownload.svelte";
  import Details from "./Details.svelte";
  import SyncReport from "./SyncReport.svelte";
  import {
    Formats,
    type SortKey,
    crumbsOf,
    nextSort,
    sortItems,
    sortNodes,
  } from "./format.ts";
  import { filesTexts } from "./texts/files.ts";
  import Items from "./Items.svelte";
  import {
    NOTHING_SHARED,
    SharedColumn,
    type SharedColumnState,
  } from "./shared-column.ts";
  import SearchHeader from "./SearchHeader.svelte";
  import SearchPane from "./SearchPane.svelte";
  import {
    FileSearch,
    type Row,
    type SearchState,
    parseSearchRoute,
    searchPath,
  } from "./search.ts";
  import { type Leaving, type MayLeave, addressOf, followRoutes } from "./leave.ts";
  import { type Following, followSpace } from "./live.ts";
  import { type Kept, type Listed, Listing } from "./listing.ts";
  import { MARKER, claim, hold, keepOnly, nameList } from "./clipboard.ts";
  import {
    ACCEPT,
    canReceive,
    dropInto,
    eachInParallel,
    failureSentence,
    isGone,
    refOf,
    transfer,
  } from "./moves.ts";
  import { fileActions, opensWith } from "./file-actions.ts";
  import MoveDialog from "./MoveDialog.svelte";
  import ReadScans from "./ReadScans.svelte";
  import NameDialog from "./NameDialog.svelte";
  import type { PaperworkFile } from "./paperwork-list.ts";
  import {
    type Entry,
    type Place,
    type PlaceTarget,
    type PlaceView,
    isAdmin,
    loadPlace,
    placeLink,
    placeOf,
  } from "./places.ts";
  import { type Picked, fromDrop, fromPicker } from "./picked.ts";
  import CopyLink from "./CopyLink.svelte";
  import FolderExport from "./FolderExport.svelte";
  import Sidebar from "./Sidebar.svelte";
  import { uploads } from "./upload.ts";
  import UploadPanel from "./UploadPanel.svelte";
  import Viewer from "./Viewer.svelte";

  let { ctx }: { ctx: ModuleContext } = $props();
  const menuId = $props.id();

  // A window's context never changes while it is mounted.
  const t = filesTexts();
  const formats = untrack(
    () => new Formats(ctx.session.locale, ctx.session.timeZone),
  );
  /** A touch screen opens an entry on tap; it has no reliable double click. */
  const touch = new MediaQuery("(pointer: coarse)");

  const FOLDER = "/folder/{id}";
  type Target =
    /** `id` null is the home folder. */
    | { readonly kind: "folder"; readonly id: string | null }
    | { readonly kind: "place"; readonly place: PlaceTarget }
    /** The search lists what it finds itself; the folder under it is left as it is. */
    | { readonly kind: "search" };
  function targetOf(route: Route): Target {
    if (parseSearchRoute(route)) return { kind: "search" };
    const place = placeOf(route.path);
    if (place) return { kind: "place", place };
    return {
      kind: "folder",
      id: matchRoute([FOLDER], route.path)?.params["id"] ?? null,
    };
  }
  const admin = untrack(() => isAdmin(ctx.session));
  /** Brings `parent` up to date in place when it is the shown folder. */
  function refreshFolder(parent: string): void {
    fileSearch.forgetPlaces();
    if (view.kind !== "folder" || view.folder.id !== parent) return;
    if (following) following.check();
    else listing?.refresh().catch(logged);
  }

  // Uploads go through the window that opened last; they keep going once it closes.
  untrack(() => {
    uploads.attach({
      api: ctx.api,
      progress: (taskId, state) => {
        ctx.progress(taskId, state);
      },
      uploaded: (message) => {
        ctx.toast(message, { kind: "success" });
      },
    });
  });

  const uploadSource = Symbol();
  onDestroy(
    uploads.onCompleted(uploadSource, (parent, renamedTo) => {
      if (ctx.signal.aborted) return false;
      refreshFolder(parent);
      if (renamedTo) {
        ctx.toast(`Saved a separate copy as ${renamedTo}.`, { kind: "success" });
      }
      return true;
    }),
  );

  let route = $state(untrack(() => ctx.route));
  $effect(() =>
    followRoutes(
      ctx,
      () => route,
      // A draft of this window stays with it; one of a previewed note goes with the preview.
      () => preview?.mayLeave() ?? true,
      (next) => {
        // The address came back to a preview that stays.
        if (previewing && addressOf(next) === addressOf(route)) return;
        route = next;
      },
    ),
  );

  let spaces = $state<readonly Space[]>([]);
  let settings = $state<FilesSettings>(DEFAULT_SETTINGS);
  let mode = $state<"list" | "grid">("list");
  let sort = $state<SortKey>("name");
  let descending = $state(false);
  /** Set once the person picks a view or a sort, which the stored defaults then leave alone. */
  let chosen = false;

  // Settings only adjust the view; a folder never waits for them.
  untrack(() => {
    void getSettings(ctx.api, ctx.signal).then((prefs) => {
      settings = prefs;
      if (chosen) return;
      mode = prefs.default_view;
      sort = prefs.sort;
    });
  });

  /** The spaces, read once; a failed read is tried again by the next caller. */
  let spacesRead: Promise<readonly Space[]> | null = null;
  function readSpaces(): Promise<readonly Space[]> {
    spacesRead ??= listSpaces(ctx.api, ctx.signal).then(
      (all) => {
        spaces = all;
        return all;
      },
      (error: unknown) => {
        spacesRead = null;
        throw error;
      },
    );
    return spacesRead;
  }
  // The sidebar wants them even when the route names a folder.
  untrack(() => {
    readSpaces().catch((error: unknown) => {
      if (!ctx.signal.aborted) console.error(error);
    });
  });

  interface FolderView extends Listed {
    readonly kind: "folder";
    readonly folder: FileNode;
    /** From the highest visible ancestor down to the parent. */
    readonly ancestors: readonly FileNode[];
  }
  type View =
    | { readonly kind: "loading" }
    | { readonly kind: "failed"; readonly problem: ProblemError }
    | FolderView
    | PlaceView;
  let view = $state.raw<View>({ kind: "loading" });
  let PlaceList = $state.raw<(typeof import("./PlaceList.svelte"))["default"]>();
  let selected = $state.raw<readonly string[]>([]);
  let details = $state(false);
  /**
   * Each folder's list scroll, so going back shows it where it was left. The list binds this
   * folder's entry: it opens there and writes the position back as it scrolls.
   */
  const scrolled: Record<string, number> = $state({});

  /** The pages of the shown folder; only `load` replaces it. */
  let listing: Listing | undefined;
  /** Tells the shown folder of its space's changes; undefined where no space is known. */
  let following: Following | undefined;
  /**
   * The rows of the folders left last, only in this window's memory. They show again once the
   * server confirmed access to the folder; what changed meanwhile follows from their state.
   */
  let kept: readonly Kept[] = [];
  const KEPT = 8;
  const isAborted = (error: unknown): boolean =>
    ctx.signal.aborted || (error as Error).name === "AbortError";
  const logged = (error: unknown): void => {
    if (!isAborted(error)) console.error(error);
  };

  /** Keeps the rows of the folder that is left, or drops them when it could not be shown. */
  function keepRows(): void {
    if (!listing) return;
    const { folder } = listing;
    kept = kept.filter((rows) => rows.folder !== folder);
    if (view.kind === "folder" && view.folder.id === folder)
      kept = [listing.keep(), ...kept].slice(0, KEPT);
  }

  async function load(
    folder: string | null,
    signal: AbortSignal,
  ): Promise<FolderView> {
    const id =
      folder ?? (await readSpaces()).find((s) => s.kind === "home")?.root;
    if (id === undefined)
      throw clientProblem(
        "No home folder",
        "This account has no home folder in this household.",
      );
    const pages = new Listing(
      ctx.api,
      id,
      untrack(() => ({ sort, descending })),
      signal,
      (listed) => {
        if (listing === pages && view.kind === "folder" && view.folder.id === id)
          showRows(listed);
      },
    );
    listing = pages;
    const rows = kept.find((rows) => rows.folder === id);
    if (!rows || !pages.resume(rows)) {
      const next = await readFolder(id, pages, pages.start(), signal);
      // The old place may be further down than the first page.
      if (!next.whole) scrolled[id] = 0;
      return next;
    }
    const known = readSpaces().then(() => undefined, logged);
    const next = await readFolder(id, pages, known, signal);
    // Without its space no change would reach the kept rows.
    const root = (next.ancestors[0] ?? next.folder).id;
    if (spaces.some((space) => space.root === root)) return next;
    await pages.refresh();
    return { ...next, ...pages.listed };
  }

  /** Shows the rows of the shown folder's listing; what is no longer listed is not selected. */
  function showRows(listed: Listed): void {
    if (view.kind !== "folder") return;
    view = { ...view, ...listed };
    if (selected.length === 0) return;
    const ids = new Set(listed.items.map((item) => item.id));
    if (selected.some((id) => !ids.has(id)))
      selected = selected.filter((id) => ids.has(id));
  }

  /** The folder and its path, read beside the rows that `read` brings into `pages`. */
  async function readFolder(
    id: string,
    pages: Listing,
    read: Promise<void>,
    signal: AbortSignal,
  ): Promise<FolderView> {
    const [self, ancestors] = await Promise.all([
      getNode(ctx.api, id, signal),
      getPath(ctx.api, id, signal),
      read,
    ]);
    return { kind: "folder", folder: self, ancestors, ...pages.listed };
  }

  // Another order starts again from the first page, unless the rows here are all there are.
  $effect(() => {
    const order = { sort, descending };
    const pages = untrack(() => listing);
    if (!pages) return;
    pages.reorder(order).then(
      (again) => {
        if (!again || listing !== pages || view.kind !== "folder") return;
        showRows(pages.listed);
        scrolled[view.folder.id] = 0;
      },
      (error: unknown) => {
        if (isAborted(error) || listing !== pages) return;
        console.error(error);
        ({ sort, descending } = pages.order);
        ctx.toast("The folder could not be sorted.", { kind: "error" });
      },
    );
  });

  /** A space's root folder has no name of its own; it takes the space's. */
  function labelOf(node: FileNode): string {
    if (node.name) return node.name;
    return spaces.find((s) => s.root === node.id)?.name ?? t.places.home;
  }

  /** Bumped to load the same route again. */
  let attempt = $state(0);
  /** What to load; a retry makes a new target for the same folder. */
  const target = $derived({ at: targetOf(route), attempt });

  // Each target loads afresh; leaving it cancels its requests.
  $effect(() => {
    const { at } = target;
    acting = null;
    sheetOpen = false;
    if (at.kind === "search") return;
    // Its year and words are in the address; the page that is there follows them.
    if (at.kind === "place" && at.place.key === "paperwork" && untrack(() => view.kind === "place" && view.key === "paperwork"))
      return;
    const leave = new AbortController();
    const { signal } = leave;
    const stop = (): void => {
      leave.abort();
    };
    ctx.signal.addEventListener("abort", stop, { once: true });
    // The rows that had focus are replaced by the new listing; focus stays in the window.
    const hadFocus = focusInside();
    view = { kind: "loading" };
    selected = [];
    revealed = undefined;
    previewing = null;
    moving = [];
    moveOpen = false;
    let ready = false;
    const loadPlaceList =
      at.kind === "place" &&
      at.place.key !== "mounts" &&
      at.place.key !== "paperwork";
    const run = async (): Promise<void> => {
      try {
        let next: View;
        if (at.kind === "folder") {
          next = await load(at.id, signal);
        } else {
          const place = loadPlace(ctx, at.place, formats, t, signal, (later) => {
            if (!signal.aborted && ready) view = later;
          });
          if (loadPlaceList) {
            const [nextPlace, module] = await Promise.all([
              place,
              import("./PlaceList.svelte"),
            ]);
            if (signal.aborted) return;
            PlaceList = module.default;
            next = nextPlace;
          } else {
            next = await place;
          }
        }
        if (signal.aborted) return;
        ready = true;
        view = next;
        ctx.window.setTitle(
          next.kind === "folder" ? labelOf(next.folder) : next.title,
        );
        // A hit shown in its folder is the selected one.
        if (next.kind === "folder" && shownHit !== null) {
          const hit = shownHit;
          shownHit = null;
          // The rows show meanwhile; a hit further down is selected once it is loaded.
          listing?.seek(hit).then((there) => {
            if (there && !signal.aborted && selected.length === 0)
              selected = [(revealed = hit)];
          }, logged);
        }
        if (hadFocus) void tick().then(movedFocus);
      } catch (error) {
        if (!signal.aborted)
          view = { kind: "failed", problem: toProblem(error) };
      }
    };
    void run();
    return () => {
      untrack(keepRows);
      ctx.signal.removeEventListener("abort", stop);
      leave.abort();
    };
  });

  function retry(): void {
    attempt += 1;
  }

  const go = (id: string): void => {
    ctx.navigate(fillRoute(FOLDER, { id }));
  };

  function openObject(id: string, name: string, mime: string | null): void {
    ctx.objects.open(id, mime ? { mime } : {}).catch((error: unknown) => {
      console.error(error);
      ctx.toast(`${name} could not be opened.`, { kind: "error" });
    });
  }

  function open(item: FileNode): void {
    if (item.kind === "folder") go(item.id);
    else openObject(item.id, item.name, item.media_type);
  }

  function openEntry(entry: Entry): void {
    const ref = entry.opens;
    if (ref?.type === "files/folder") go(ref.id);
    else if (ref) openObject(ref.id, entry.name, ref.mime ?? null);
  }

  // Search: the query is in the route, so back from an opened file returns to it.
  const searching = $derived(parseSearchRoute(route));
  /** Stays the same while the query changes, so effects on it run only when the search opens or closes. */
  const isSearching = $derived(searching !== null);
  let found = $state.raw<SearchState>({
    phase: "idle",
    text: "",
    folder: null,
    rows: [],
    more: false,
    loadingMore: false,
    moreFailed: false,
    problem: null,
    tryWholeWord: false,
  });
  const fileSearch = untrack(
    () =>
      new FileSearch({
        api: ctx.api,
        signal: ctx.signal,
        spaces: () => spaces,
        names: t.places,
        onChange: (state) => {
          found = state;
        },
      }),
  );
  /** The text in the field; the route follows it, not the other way round. */
  let draft = $state(untrack(() => parseSearchRoute(ctx.route)?.text ?? ""));
  /** Texts put in the route by typing, whose echo must not rewrite the field. */
  const typed: string[] = [];
  /** The folder the search can be limited to: where it was opened, or the route's. */
  let origin = $state<string | null>(
    untrack(() => parseSearchRoute(ctx.route)?.folder ?? null),
  );
  let originName = $state<string | null>(null);
  /** A hit shown in its folder, selected once the folder is listed. */
  let shownHit: string | null = null;
  /** The hit that the list scrolls to. */
  let revealed = $state<string>();
  let searchInput: HTMLInputElement | undefined = $state();

  $effect(() => {
    const text = searching?.text;
    if (text === undefined) return;
    // The route changed under the field (back, a link), not by typing.
    const echo = typed.indexOf(text);
    if (echo >= 0) {
      // Routes can arrive coalesced: this echo also answers every text typed before it.
      typed.splice(0, echo + 1);
      return;
    }
    draft = text;
  });
  $effect(() => {
    const scope = searching?.folder;
    if (scope) origin = scope;
  });
  $effect(() => {
    if (searching) fileSearch.query(draft, searching.folder);
  });
  // The name of the folder the search can be limited to.
  $effect(() => {
    const id = origin;
    originName = null;
    if (!searching || id === null) return;
    if (view.kind === "folder" && view.folder.id === id) {
      originName = labelOf(view.folder);
      return;
    }
    const leave = new AbortController();
    getNode(ctx.api, id, AbortSignal.any([ctx.signal, leave.signal])).then(
      (node) => {
        originName = labelOf(node);
      },
      () => undefined,
    );
    return () => {
      leave.abort();
    };
  });
  // Opening the search, or coming back to it, puts the cursor in the field; a new query does not.
  $effect(() => {
    if (isSearching) void tick().then(() => searchInput?.focus());
  });
  // What the folder underneath had open, such as its details, is not there to act on.
  $effect(() => {
    if (isSearching) details = false;
  });

  /** The place the search was opened from, where closing it returns. */
  let returnTo: string | null = null;

  function openSearch(): void {
    origin = view.kind === "folder" ? view.folder.id : null;
    returnTo = route.path;
    ctx.navigate(searchPath(draft, null));
  }

  function closeSearch(): void {
    draft = "";
    typed.length = 0;
    const back = returnTo ?? (origin ? fillRoute(FOLDER, { id: origin }) : "/");
    returnTo = null;
    ctx.navigate(back);
  }

  /** Down from the field goes to the first hit; false when there is none. */
  function focusFirstHit(): boolean {
    const first = filesEl?.querySelector<HTMLElement>(".search-results [data-open]");
    first?.focus();
    return first !== null && first !== undefined;
  }

  /** Enter in the field opens the first hit, once the hits are those of the text in the field. */
  function openFirstHit(): void {
    const row = found.rows[0];
    if (
      !row ||
      found.phase !== "done" ||
      found.text !== draft.trim() ||
      found.folder !== (searching?.folder ?? null)
    )
      return;
    openHit(row);
  }

  function typedText(text: string): void {
    if (!searching) return;
    typed.push(text);
    ctx.navigate(searchPath(text, searching.folder), { replace: true });
  }

  function limitSearch(limited: boolean): void {
    ctx.navigate(searchPath(draft, limited ? origin : null), { replace: true });
  }

  function openHit(row: Row): void {
    if (row.kind === "folder") go(row.id);
    else openObject(row.id, row.name, row.mime);
  }

  function showHit(row: Row): void {
    showIn(row.id, row.parent);
  }
  function showIn(id: string, folder: string | null | undefined): void {
    shownHit = id;
    if (folder) go(folder);
    else ctx.navigate("/shared");
  }

  /** Back on one pane: closes the details, else goes up a folder. */
  function back(): void {
    if (details) details = false;
    else if (parent) go(parent.id);
  }

  const shown = $derived.by(() => {
    if (view.kind !== "folder") return [];
    const seen = settings.show_hidden
      ? view.items
      : view.items.filter((item) => !item.name.startsWith("."));
    return view.whole ? sortNodes(seen, sort, descending, formats.collator) : seen;
  });
  // Apart from the rows: a page or a changed row reads nothing about the folder again.
  const here = $derived(view.kind === "folder" ? view.folder : null);
  const above = $derived(view.kind === "folder" ? view.ancestors : []);
  const trail = $derived(here ? [...above, here] : []);
  let shared = $state.raw<SharedColumnState>(NOTHING_SHARED);
  const previews = untrack(() => createPreviews(ctx.api));
  onDestroy(() => {
    previews.destroy();
  });
  const sharedColumn = untrack(
    () =>
      new SharedColumn(ctx, (state) => {
        shared = state;
      }),
  );
  $effect(() => () => {
    sharedColumn.close();
  });
  // Each read of the folder asks again; new rows are asked for once they are in view.
  $effect(() => {
    const path = trail;
    const space = spaces.find((s) => s.root === path[0]?.id);
    untrack(() => {
      sharedColumn.open(path, space);
    });
  });
  const parent = $derived(trail.at(-2));
  /** On one pane the header offers Back, to the parent or out of the details. */
  const canGoBack = $derived(details || parent !== undefined);
  const crumbs: BreadcrumbItem[] = $derived(
    crumbsOf(
      trail,
      labelOf,
      (node) => ctx.basePath + fillRoute(FOLDER, { id: node.id }),
    ),
  );
  const currentSpace = $derived(
    trail[0] ? (spaces.find((s) => s.root === trail[0]?.id)?.id ?? null) : null,
  );
  /** The space whose trash the sidebar offers: the shown one, else Home. */
  const trashSpace = $derived(
    (target.at.kind === "place" && target.at.place.key === "trash"
      ? target.at.place.space
      : currentSpace) ?? spaces.find((s) => s.kind === "home")?.id,
  );
  const places: Place[] = $derived([
    ...spaces.map((space) => ({
      key: space.id,
      label: space.name ?? t.places.home,
      icon: space.kind === "home" ? ("household" as const) : ("folder" as const),
      path: fillRoute(FOLDER, { id: space.root }),
      folder: space.root,
    })),
    placeLink({ key: "shared" }, t.places),
    placeLink({ key: "paperwork" }, t.places),
    ...(trashSpace ? [placeLink({ key: "trash", space: trashSpace }, t.places)] : []),
    ...(admin ? [placeLink({ key: "mounts" }, t.places)] : []),
  ]);
  const currentPlace = $derived(
    target.at.kind === "place" ? target.at.place.key : currentSpace,
  );
  const focus = $derived(
    view.kind === "folder"
      ? (shown.find((item) => item.id === selected[0]) ?? view.folder)
      : null,
  );

  /**
   * The item whose details a menu asked for while other items are selected. It counts until the
   * selection changes or the details close.
   */
  let beside = $state.raw<{ id: string; selection: string } | null>(null);
  const detailed = $derived(
    (beside?.selection === selected.join()
      ? shown.find((item) => item.id === beside?.id)
      : undefined) ?? focus,
  );
  function showDetails(item: FileNode): void {
    beside = selected.includes(item.id)
      ? null
      : { id: item.id, selection: selected.join() };
    details = true;
  }
  $effect(() => {
    if (!details) beside = null;
  });

  /** What the household's modules open; read when a file is first shown, empty on failure. */
  let openers = $state.raw<readonly Opener[]>([]);
  let openersRead = false;
  $effect(() => {
    if (openersRead || !shown.some((item) => item.kind === "file")) return;
    openersRead = true;
    listOpeners(ctx.api, ctx.signal).then(
      (all) => {
        openers = all;
      },
      (error: unknown) => {
        // The next listing tries again.
        openersRead = false;
        if (!ctx.signal.aborted) console.error(error);
      },
    );
  });

  /** Opens `file` in the module `opener` names rather than the one the shell would pick. */
  function openIn(opener: Opener, file: FileNode): void {
    // Routes take the object as `{id}`, as the shell fills them (client-architecture D3).
    const route = fillRoute(opener.route, { id: file.id });
    ctx
      .openModule(opener.module, toModulePath(opener.module, route) ?? undefined)
      .catch((error: unknown) => {
        // The host already told the person about its window limit.
        if ((error as Error).name === "QuotaExceededError") return;
        console.error(error);
        ctx.toast(`${file.name} could not be opened.`, { kind: "error" });
      });
  }

  /** The shown folder again, with as many pages of rows as were loaded. */
  function reread(id: string, signal: AbortSignal): Promise<FolderView> {
    if (!listing) return load(id, signal);
    return readFolder(id, listing, listing.refresh(), signal);
  }

  /** Set while every row is loaded so that all of them can be selected. */
  let gathering = $state.raw<AbortController | null>(null);

  /** Selects the whole folder, also the rows not loaded yet; nothing is selected until then. */
  async function selectAll(): Promise<void> {
    if (!listing || gathering) return;
    const run = new AbortController();
    gathering = run;
    const pages = listing;
    selected = [];
    const all = await pages.all(run.signal);
    gathering = null;
    if (all && listing === pages) selected = shown.map((item) => item.id);
  }

  const shownFolder = $derived(view.kind === "folder" ? view.folder.id : null);

  // The shown folder follows its space's changes, in place.
  $effect(() => {
    const id = shownFolder;
    const space = spaces.find((s) => s.id === currentSpace);
    if (id === null || !space) return;
    const since = untrack(() => (view.kind === "folder" ? view.state : ""));
    const leave = new AbortController();
    const signal = AbortSignal.any([ctx.signal, leave.signal]);
    const follow = followSpace(
      ctx,
      space,
      since,
      async ({ created, updated, destroyed, new_state }) => {
        const changed = [...created, ...updated];
        if (changed.length + destroyed.length === 0) return true;
        if (view.kind !== "folder" || !listing) return false;
        const path = new Set(trail.map((n) => n.id));
        if ([...changed, ...destroyed].some((n) => path.has(n))) return false;
        fileSearch.forgetPlaces();
        // Changes carry no parent: the server says which of them are in this folder.
        return listing.update(changed, destroyed, new_state);
      },
      async () => {
        let next: FolderView;
        try {
          next = await reread(id, signal);
        } catch (error) {
          // Keep the follower mounted for transient failures so it can retry.
          const problem = toProblem(error);
          if (!signal.aborted && problem.status < 500 && problem.status !== 429 && problem.status !== 408)
            view = { kind: "failed", problem };
          throw error;
        }
        if (!signal.aborted) {
          fileSearch.forgetPlaces();
          view = next;
          ctx.window.setTitle(labelOf(next.folder));
          const ids = new Set(next.items.map((i) => i.id));
          selected = selected.filter((s) => ids.has(s));
        }
        return next.state;
      },
      signal,
    );
    following = follow;
    return () => {
      following = undefined;
      follow.stop();
      leave.abort();
    };
  });

  /** Where uploads go: the shown folder, or the reason there is none. */
  type UploadTarget =
    | { readonly folder: string; readonly refusal: null }
    | { readonly folder: null; readonly refusal: string };
  /** Whether the person may add to each folder asked about; unasked and unanswered ones may. */
  let editable = $state<Record<string, boolean>>({});
  $effect(() => {
    if (!here) return;
    const { id } = here;
    const leave = new AbortController();
    const stop = AbortSignal.any([ctx.signal, leave.signal]);
    allowed(ctx.api, "edit", id, stop).then(
      (yes) => {
        if (!stop.aborted) editable = { ...editable, [id]: yes };
      },
      // The server still refuses what it must.
      () => undefined,
    );
    return () => {
      leave.abort();
    };
  });
  const viewOnly = $derived(
    view.kind === "folder" && editable[view.folder.id] === false,
  );

  const uploadTarget: UploadTarget = $derived(
    view.kind !== "folder"
      ? { folder: null, refusal: "Open a folder to upload into it." }
      : viewOnly
        ? { folder: null, refusal: `You can only view ${labelOf(view.folder)}.` }
        : view.folder.origin === "external"
        ? {
            folder: null,
            refusal: `${labelOf(view.folder)} is on an external disk, which is read-only here.`,
          }
        : { folder: view.folder.id, refusal: null },
  );

  /** Queues what `pick` reads for `target`, or says why it takes no uploads. */
  async function upload(
    target: UploadTarget,
    pick: (parent: string) => Picked | Promise<Picked>,
  ): Promise<void> {
    if (target.refusal !== null) {
      ctx.toast(target.refusal, { kind: "error" });
      return;
    }
    try {
      const { requests, folders, unreadable } = await pick(target.folder);
      uploads.add(requests, uploadSource);
      void uploads.createFolders(target.folder, folders).then((failed) => {
        if (failed.length > 0)
          ctx.toast(`${formats.list(failed)} could not be created.`, {
            kind: "error",
          });
      });
      if (unreadable.length > 0)
        ctx.toast(`${formats.list(unreadable)} could not be read.`, {
          kind: "error",
        });
    } catch (error) {
      console.error(error);
      ctx.toast("The files could not be read.", { kind: "error" });
    }
  }

  const carriesFiles = (event: DragEvent): boolean =>
    event.dataTransfer?.types.includes("Files") ?? false;
  /** True while files from the operating system are dragged over a folder that takes them. */
  let dropping = $state(false);
  /** Drag enters minus leaves: crossing into a child leaves the parent too. */
  let depth = 0;

  let filePicker: HTMLInputElement | undefined = $state();
  let folderPicker: HTMLInputElement | undefined = $state();
  /** The target when the picker opened; the window can move on while the dialog is up. */
  let pickTarget: UploadTarget | null = null;
  function pick(input: HTMLInputElement | undefined): void {
    pickTarget = uploadTarget;
    input?.click();
  }
  function picked(event: Event & { currentTarget: HTMLInputElement }): void {
    const input = event.currentTarget;
    const files = [...(input.files ?? [])];
    input.value = "";
    if (pickTarget) void upload(pickTarget, (parent) => fromPicker(files, parent));
  }

  /** Makes `el` take dropped Files objects into `folder`: a move, or a copy with Ctrl or Option. */
  function folderTarget(
    el: HTMLElement,
    folder: string | undefined,
    label: string,
  ): (() => void) | undefined {
    if (folder === undefined) return undefined;
    return ctx.dnd.dropTarget(el, {
      label,
      accept: ACCEPT,
      effects: ["move", "copy"],
      onDrop: (payload, effect) => {
        const above = ancestorsOf(folder);
        void (effect === "move" ? alreadyIn(folder, payload.items) : none)
          .then((here) =>
            dropInto(
              ctx.api,
              folder,
              payload,
              effect,
              ctx.signal,
              new Set([...above, ...here]),
            ),
          )
          .catch((error: unknown) => toProblem(error).title)
          .then((failure) => {
            if (ctx.signal.aborted) return;
            fileSearch.forgetPlaces();
            if (failure) ctx.toast(failure, { kind: "error" });
          });
      },
    });
  }

  const none: Promise<ReadonlySet<string>> = Promise.resolve(new Set());

  /**
   * Those of `items` that `folder` holds, where it is the shown one. Moving them there again
   * would only change their dates.
   */
  function alreadyIn(
    folder: string,
    items: readonly ObjectRef[],
  ): Promise<ReadonlySet<string>> {
    if (folder !== shownFolder || !listing) return none;
    return listing.holds(
      items.filter(({ type }) => ACCEPT.includes(type)).map(({ id }) => id),
    );
  }

  /** Ids from the space root down to `folder`, as far as this window knows them. */
  function ancestorsOf(folder: string): string[] {
    const ids = trail.map((node) => node.id);
    const at = ids.indexOf(folder);
    if (at >= 0) return ids.slice(0, at + 1);
    return shown.some((node) => node.id === folder) ? [...ids, folder] : [folder];
  }

  /** The selection when `item` is part of it, else `item` alone, as dragged objects. */
  function dragged(item: FileNode): ObjectRef[] {
    if (!selected.includes(item.id)) return [refOf(item)];
    const ids = new Set(selected);
    return shown.filter((node) => ids.has(node.id)).map(refOf);
  }

  /** A row drags; a folder row that can take items is a drop target too. */
  function attachRow(el: HTMLElement, item: FileNode): () => void {
    const drag = ctx.dnd.pointerDrag
      ? ctx.dnd.draggable(el, () => dragged(item), {
          label: item.name,
          // An external disk is read-only: what is dragged off it can only be copied.
          effects: untrack(() =>
            view.kind === "folder" && canReceive(view.folder)
              ? ["move", "copy"]
              : ["copy"],
          ),
        })
      : undefined;
    const drop =
      item.kind === "folder" && canReceive(item)
        ? folderTarget(el, item.id, labelOf(item))
        : undefined;
    return () => {
      drag?.();
      drop?.();
    };
  }

  /** The shown folder's drop target, by value, so a refresh of the listing keeps it. */
  const dropFolder = $derived(uploadTarget.folder ?? undefined);
  const dropLabel = $derived(view.kind === "folder" ? labelOf(view.folder) : "");

  /** Whether the shown folder takes new folders and uploads. */
  const canCreate = $derived(
    view.kind === "folder" && uploadTarget.refusal === null,
  );

  let filesWidth = $state(0);
  /** The pane the toolbar gets: the window less the sidebar and the details. */
  let paneWidth = $state(0);
  let paneEl: HTMLElement | undefined = $state();
  /** A window too narrow for two panes shows one, with phone rows and Back. */
  const compact = $derived(filesWidth > 0 && filesWidth < 560);
  /** Details leave no room for the sidebar here, so its places move to More. */
  const alone = $derived(
    compact || (details && focus !== null && filesWidth > 0 && filesWidth < 720),
  );
  /** No room for named buttons beside the path: "+" and More. */
  const menus = $derived(compact || (paneWidth > 0 && paneWidth < 600));
  /** Room for the folder's own buttons, not for the selection's too: those sit in the footer. */
  const tight = $derived(!menus && paneWidth > 0 && paneWidth < 920);
  /** Too narrow to name New note beside New folder and still show the folder's name. */
  const crowded = $derived(paneWidth > 0 && paneWidth < 660);
  $effect(() => {
    const files = filesEl;
    const pane = paneEl;
    if (!files || !pane) return;
    const measure = () => {
      filesWidth = files.clientWidth;
      paneWidth = pane.clientWidth;
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(files);
    observer.observe(pane);
    return () => {
      observer.disconnect();
    };
  });

  const summary = $derived.by(() => {
    if (gathering && view.kind === "folder")
      return `Loading all items, ${String(view.items.length)} so far`;
    if (leaving.size > 1) return `Moving ${String(leaving.size)} items to the trash`;
    const plus = view.kind === "folder" && view.more ? "+" : "";
    const count = `${String(shown.length)}${plus} ${shown.length === 1 && !plus ? "item" : "items"}`;
    return selected.length > 0 ? `${count} · ${String(selected.length)} selected` : count;
  });

  function show(choice: "list" | "grid"): void {
    chosen = true;
    mode = choice;
  }

  function startNaming(): void {
    naming = true;
  }

  /** True while the New folder dialog is open. */
  let naming = $state(false);
  let note = $state<{
    parent: string;
    label: string;
    source?: FileNode;
    created?: string;
  } | null>(null);
  let editing = $state(false);
  // Loaded beside the window, while there is a connection: it works offline afterwards.
  let NoteEditor = $state.raw<(typeof import("./NoteEditor.svelte"))["default"]>();
  const loadEditor = () => {
    import("./NoteEditor.svelte").then(
      (module) => (NoteEditor = module.default),
      (error: unknown) => {
        console.error(error);
      },
    );
  };
  loadEditor();
  $effect(() => {
    if (editing && !NoteEditor) loadEditor();
  });
  /** True while the New note dialog asks for a name. */
  let namingNote = $state(false);

  /** Asks for a new note's name, or reopens the one draft this window holds. */
  function startNote(): void {
    if (!note) {
      namingNote = true;
      return;
    }
    editing = true;
    ctx.toast("Discard this draft before starting another note.");
  }

  function nameNote(name: string): Promise<void> {
    const parent = uploadTarget.folder;
    if (parent === null) return Promise.resolve();
    if (/[/\\]/.test(name))
      return Promise.reject(
        clientProblem("Invalid name", "A name can't contain / or \\."),
      );
    note = {
      parent,
      label: dropLabel,
      created: /\.(md|markdown)$/i.test(name) ? name : `${name}.md`,
    };
    return Promise.resolve();
  }
  let Bills = $state.raw<(typeof import("./Bills.svelte"))["default"]>();
  /** A window that few people open, read when it is opened; undefined, with a word, when it cannot be. */
  async function lazily<T>(label: string, read: Promise<{ default: T }>): Promise<T | undefined> {
    try {
      return (await read).default;
    } catch (error) {
      console.error(error);
      ctx.toast(`${label} could not be opened. Check the connection and try again.`, { kind: "error" });
      return undefined;
    }
  }
  let AddPaperwork = $state.raw<(typeof import("./AddPaperwork.svelte"))["default"]>();
  let NextcloudPreview = $state.raw<(typeof import("./NextcloudPreview.svelte"))["default"]>();
  const inspecting = $derived(NextcloudPreview !== undefined);
  let Requests = $state.raw<(typeof import("./Requests.svelte"))["default"]>();
  let scans = $state(false);

  function noteAction(item: FileNode): MenuItem | null {
    if (!uploadTarget.folder || !shown.some((entry) => entry.id === item.id) ||
        item.kind !== "file" || item.origin !== "managed" ||
        !item.available || !/\.(md|markdown)$/i.test(item.name)) return null;
    const parent = uploadTarget.folder;
    const label = dropLabel;
    return {
      id: "edit-note",
      label: note ? "Resume note" : "Edit note",
      icon: "file-text",
      onselect: () => {
        note ??= { parent, label, source: item };
        editing = true;
      },
    };
  }

  /** Creates `name` in the shown folder, puts it into the list and selects it. */
  async function newFolder(name: string): Promise<void> {
    // The button is disabled where folders can't be created.
    const parent = uploadTarget.folder;
    if (parent === null) return;
    const id = await createFolder(ctx.api, parent, name, ctx.signal);
    if (name.startsWith(".") && !settings.show_hidden)
      ctx.toast(`${name} was created. Hidden items are not shown here.`);
    const pages = listing;
    if (pages?.folder !== parent) return;
    try {
      if (!(await pages.update([id], []))) await pages.refresh();
    } catch (error) {
      if (listing !== pages) return;
      // The folder exists; the live follow lists it once the connection is back.
      console.error(error);
      ctx.toast(`${name} was created, but the list could not be refreshed.`);
      return;
    }
    if (listing !== pages) return;
    if (pages.has(id)) selected = [id];
    else ctx.toast(`${name} was created. It is further down the list.`);
  }

  /** The item the Rename dialog is for, kept while it closes. */
  let renaming = $state<FileNode | null>(null);
  let renameOpen = $state(false);

  /** Renames in place; the live follow brings the server's listing after it. */
  async function rename(name: string): Promise<void> {
    const item = renaming;
    if (!item || name === item.name) return;
    await renameNode(ctx.api, item.id, name, ctx.signal);
    fileSearch.forgetPlaces();
    if (name.startsWith(".") && !settings.show_hidden)
      ctx.toast(`${name} is hidden now. Hidden items are not shown here.`);
    listing?.edit((items) =>
      items.map((node) => (node.id === item.id ? { ...node, name } : node)),
    );
    // The window sorts a folder of one page itself; in a longer one the row may go elsewhere.
    const pages = listing;
    if (!pages?.has(item.id) || pages.listed.whole) return;
    await pages.update([item.id], []).catch(logged);
    if (listing === pages && !pages.has(item.id) && !name.startsWith("."))
      ctx.toast(`${name} is further down the list now.`);
  }

  /** On their way to the trash; a long selection takes a while and is sent only once. */
  let leaving = $state.raw<ReadonlySet<string>>(new Set());

  /** Moves `items` to the trash and drops them from the list; failures stay and are reported. */
  async function trash(items: readonly FileNode[]): Promise<void> {
    const managed = items.filter(
      (item) => item.origin === "managed" && !leaving.has(item.id),
    );
    if (managed.length === 0) return;
    const sent = new Set(managed.map((item) => item.id));
    leaving = new Set([...leaving, ...sent]);
    const failures = await eachInParallel(
      managed,
      (item) => trashNode(ctx.api, item.id, ctx.signal),
      ctx.signal,
    );
    leaving = new Set([...leaving].filter((id) => !sent.has(id)));
    if (ctx.signal.aborted) return;
    const lost = new Set(failures.map(({ item }) => item.id));
    const gone = new Set([...sent].filter((id) => !lost.has(id)));
    const failed = managed.length - gone.size;
    if (gone.size > 0) fileSearch.forgetPlaces();
    listing?.edit((items) => items.filter((node) => !gone.has(node.id)));
    selected = selected.filter((id) => !gone.has(id));
    if (gone.size > 0)
      ctx.toast(
        gone.size === 1
          ? `${managed.find((item) => gone.has(item.id))?.name ?? "1 item"} moved to the trash.`
          : `${String(gone.size)} items moved to the trash.`,
      );
    if (failed > 0)
      ctx.toast(
        `${String(failed)} ${failed === 1 ? "item" : "items"} could not be moved to the trash.`,
        { kind: "error" },
      );
  }

  /** The ids "Move to…" is moving, fixed when it opens; the dialog is open while `moveOpen`. */
  let moving = $state<readonly string[]>([]);
  let moveOpen = $state(false);
  let filesEl: HTMLElement | undefined = $state();

  /** The listed items with these `ids`, in the listing's order. */
  function among(ids: readonly string[]): FileNode[] {
    if (view.kind !== "folder" || ids.length === 0) return [];
    const wanted = new Set(ids);
    return view.items.filter((item) => wanted.has(item.id));
  }

  /** The selected items, as the server lists them. */
  const chosenItems = $derived(among(selected));
  /** The moving items that are still in the shown folder. */
  const moveSources = $derived(among(moving));

  function startMove(items: readonly FileNode[]): void {
    if (items.length === 0) return;
    moving = items.map((item) => item.id);
    moveOpen = true;
  }

  // Items trashed or moved away elsewhere leave the dialog; with none left there is nothing to move.
  $effect(() => {
    if (!moveOpen || moving.length === 0 || moveSources.length > 0) return;
    moveOpen = false;
    moving = [];
    ctx.toast("The selected items are no longer in this folder.", {
      kind: "error",
    });
  });

  /** Drops what moved from the list and the selection, and says where it went. */
  function moved(ids: readonly string[], destination: FileNode): void {
    const gone = new Set(ids);
    const first = moveSources.find((item) => gone.has(item.id));
    listing?.edit((items) => items.filter((node) => !gone.has(node.id)));
    selected = selected.filter((id) => !gone.has(id));
    moving = moving.filter((id) => !gone.has(id));
    ctx.toast(
      gone.size === 1
        ? `${first?.name ?? "1 item"} moved to ${labelOf(destination)}.`
        : `${String(gone.size)} items moved to ${labelOf(destination)}.`,
    );
  }

  /** Whether focus is on something in this window. */
  function focusInside(): boolean {
    // The window may live in a shadow root, where `document.activeElement` is its host.
    const root = filesEl?.getRootNode();
    const active =
      root instanceof Document || root instanceof ShadowRoot
        ? root.activeElement
        : null;
    return active !== null && filesEl?.contains(active) === true;
  }

  /**
   * The button that opened a dialog, or the rows of a folder that was left, may be gone; focus
   * stays in the window, on the list or, when there is none, the window itself, so that the
   * clipboard keys reach it.
   */
  function movedFocus(): void {
    if (focusInside()) return;
    const list = filesEl?.querySelector<HTMLElement>("[role=listbox]");
    (list ?? filesEl)?.focus({ preventScroll: true });
  }

  /** What `refs` are, as a sentence's subject: the one item by name, or how many. */
  const subject = (refs: readonly ObjectRef[]): string =>
    refs.length === 1
      ? (refs[0]?.title ?? "1 item")
      : `${String(refs.length)} items`;

  /** A preview covers the folder. Fields and dialogs also keep their own clipboard commands. */
  function leaveClipboardToBrowser(event: Event): boolean {
    if (previewing) return true;
    for (const el of event.composedPath()) {
      if (el === filesEl) return false;
      if (
        el instanceof Element &&
        el.matches(
          'input, textarea, select, [contenteditable]:not([contenteditable="false"]), dialog, [role=dialog], [role=alertdialog]',
        )
      )
        return true;
    }
    return false;
  }

  /** The selected items a copy or cut here would keep; none when the browser's own copy applies. */
  function carried(event: Event): readonly FileNode[] {
    if (searching || view.kind !== "folder" || leaveClipboardToBrowser(event))
      return [];
    // Selected text, such as in the details, is the browser's to copy.
    if (document.getSelection()?.toString()) return [];
    const chosen = new Set(selected);
    return shown.filter((item) => chosen.has(item.id));
  }

  // Chromium and Safari send copy and cut only for selected text, unless the matching "before"
  // event is cancelled; without it Ctrl+C and Ctrl+X on a selected row would do nothing.
  $effect(() => {
    const el = filesEl;
    if (!el) return;
    const enable = (event: Event): void => {
      if (carried(event).length > 0) event.preventDefault();
    };
    el.addEventListener("beforecopy", enable);
    el.addEventListener("beforecut", enable);
    return () => {
      el.removeEventListener("beforecopy", enable);
      el.removeEventListener("beforecut", enable);
    };
  });

  /** Copy or cut: keeps the selected items of the shown folder for a paste, and nothing leaves the list. */
  function carry(mode: "copy" | "cut", event: ClipboardEvent): void {
    const data = event.clipboardData;
    const items = carried(event);
    if (!data || items.length === 0) return;
    const takes =
      mode === "cut" ? items.filter((item) => item.origin === "managed") : items;
    if (takes.length === 0) {
      ctx.toast(
        `${items.length === 1 ? (items[0]?.name ?? "This item") : "These items"} ${items.length === 1 ? "is" : "are"} on an external disk, which is read-only here.`,
        { kind: "error" },
      );
      return;
    }
    const refs = takes.map(refOf);
    const token = hold(mode, refs, ctx.session);
    if (token === undefined) return;
    event.preventDefault();
    data.setData(MARKER, token);
    data.setData("text/plain", nameList(refs));
    ctx.toast(
      mode === "cut"
        ? `${subject(refs)} cut. Open a folder and paste to move ${refs.length === 1 ? "it" : "them"}.`
        : `${subject(refs)} copied. Open a folder and paste to add a copy.`,
    );
  }

  /** Only one paste runs at a time; a second press while it runs would send the same items twice. */
  let pasting = false;

  /** Paste of what `carry` kept: moves or copies it into the shown folder. */
  async function pasteHere(clip: NonNullable<ReturnType<typeof claim>>): Promise<void> {
    const into = uploadTarget;
    if (into.refusal !== null) {
      ctx.toast(into.refusal, { kind: "error" });
      return;
    }
    const folder = into.folder;
    const effect = clip.mode === "cut" ? "move" : "copy";
    const above = new Set(ancestorsOf(folder));
    // The window can move on while the requests run; the message names where they went.
    const where = view.kind === "folder" ? labelOf(view.folder) : "this folder";
    pasting = true;
    let here: ReadonlySet<string>;
    try {
      here = await (effect === "move" ? alreadyIn(folder, clip.items) : none);
    } catch (error) {
      if (!ctx.signal.aborted) ctx.toast(toProblem(error).title, { kind: "error" });
      return;
    } finally {
      pasting = false;
    }
    const items = clip.items.filter(
      (item) =>
        ACCEPT.includes(item.type) &&
        !above.has(item.id) &&
        !(effect === "move" && here.has(item.id)),
    );
    if (items.length === 0) {
      ctx.toast(
        effect === "move" && clip.items.every((item) => here.has(item.id))
          ? "These items are already in this folder."
          : `A folder cannot be ${effect === "move" ? "moved" : "copied"} into itself.`,
        { kind: "error" },
      );
      return;
    }
    pasting = true;
    try {
      const { done, failures } = await transfer(
        ctx.api,
        folder,
        items,
        effect,
        ctx.signal,
      );
      if (ctx.signal.aborted) return;
      // A cut is kept for what failed for a reason a second try could change; the rest is spent.
      if (clip.mode === "cut")
        keepOnly(
          clip.token,
          failures.filter(({ error }) => !isGone(error)).map(({ item }) => item),
        );
      refreshFolder(folder);
      const failure = failureSentence(failures, effect === "move" ? "moved" : "copied");
      if (failure) ctx.toast(failure, { kind: "error" });
      if (done.length > 0)
        ctx.toast(
          `${subject(done)} ${effect === "move" ? "moved" : "copied"} to ${where}.`,
        );
    } finally {
      pasting = false;
    }
  }

  /** Paste: files from outside Stube upload; a paste of Stube's own copy or cut moves or copies it here. */
  function pasted(event: ClipboardEvent): void {
    const data = event.clipboardData;
    // The folder under a search is not a place to paste into.
    if (!data || inspecting || editing || searching || leaveClipboardToBrowser(event)) return;
    if (data.files.length > 0) {
      event.preventDefault();
      void upload(uploadTarget, (parent) => fromDrop(data, parent));
      return;
    }
    const token = data.getData(MARKER);
    const clip = token ? claim(token, ctx.session) : undefined;
    if (!clip) return;
    event.preventDefault();
    if (!pasting) void pasteHere(clip);
  }

  /** The window's regions in F6 order; a closed or hidden one is skipped. */
  const REGIONS = [
    "nav[aria-label=Places]",
    "nav[aria-label=Breadcrumb]",
    ".search-bar",
    ".search-results",
    ".content",
    "aside[aria-label=Details]",
  ];
  const FOCUSABLE =
    'a[href], button:not(:disabled), input:not(:disabled), [tabindex]:not([tabindex="-1"])';

  /** Where focus lands in a region: the item list, the current place, else its first control. */
  const entryOf = (region: Element): HTMLElement | null =>
    region.querySelector<HTMLElement>(
      '[role=listbox], button[aria-current="page"], a[aria-current="page"], input[type=search], [data-open]',
    ) ?? region.querySelector<HTMLElement>(FOCUSABLE);

  function cycleRegion(root: Element, from: EventTarget | null, step: 1 | -1): void {
    const regions = REGIONS.flatMap((selector) => {
      const region = root.querySelector(selector);
      // The folder's own regions are hidden while a search is open.
      if (region?.closest("[hidden]")) return [];
      const entry = region && entryOf(region);
      // One the layout hides takes no focus, and F6 would stick before it. jsdom has no layout
      // and no `checkVisibility`.
      const hidden = entry && "checkVisibility" in entry && !entry.checkVisibility();
      return region && entry && !hidden ? [{ region, entry }] : [];
    });
    const at = regions.findIndex(
      ({ region }) => from instanceof Node && region.contains(from),
    );
    // From outside every region, such as the toolbar, F6 starts at the first and Shift+F6 at the last.
    const next =
      at < 0
        ? step > 0
          ? 0
          : regions.length - 1
        : (at + step + regions.length) % regions.length;
    regions[next]?.entry.focus();
  }

  /**
   * The file whose preview covers the window. The folder stays mounted beneath it, so closing
   * returns to the same selection, scroll position and focused row.
   */
  let previewing = $state<FileNode | null>(null);

  /** Plain Space on a selected file; a folder keeps toggling its selection. */
  function previewFile(item: FileNode, event: KeyboardEvent): boolean {
    // A held key repeats; it must neither reopen the preview nor flip the selection.
    if (event.repeat) return true;
    if (item.kind === "folder") return false;
    if (!(naming || renameOpen || moveOpen || sheetOpen)) previewing = item;
    return true;
  }

  let preview = $state.raw<Leaving | null>();
  let editor = $state.raw<Leaving | null>();
  /** Whether nothing unsaved goes with this window's page. */
  export function mayLeave(): MayLeave {
    const waiting = [editor, preview]
      .map((held) => held?.mayLeave() ?? true)
      .filter((may) => may !== true);
    return waiting.length === 0 || Promise.all(waiting).then((all) => all.every(Boolean));
  }

  async function closePreview(): Promise<void> {
    const may = preview?.mayLeave() ?? true;
    if (may !== true && !(await may)) return;
    previewing = null;
    if (view.kind === "folder") ctx.window.setTitle(labelOf(view.folder));
    void tick().then(() => {
      filesEl
        ?.querySelector<HTMLElement>("[role=listbox]")
        ?.focus({ preventScroll: true });
    });
  }

  /** Controls that use Space or typing themselves: buttons, links, fields and media. */
  const OWN_KEYS =
    "button, a[href], input, textarea, select, audio, video, iframe, [contenteditable], [role=button]";

  /** Space or Escape in the preview closes it, unless the focused control owns the key. */
  function onpreviewkey(event: KeyboardEvent): void {
    if (event.defaultPrevented || event.ctrlKey || event.metaKey || event.altKey)
      return;
    const target = event.target instanceof Element ? event.target : null;
    if (target?.closest("dialog[open]")) return;
    if (event.key === " ") {
      if (event.shiftKey || target?.closest(OWN_KEYS)) return;
    } else if (event.key !== "Escape" || target?.closest("input, textarea, select, [contenteditable]")) {
      return;
    }
    event.preventDefault();
    if (!event.repeat) void closePreview();
  }

  /** Whether keys go to a text field, which then keeps `/` for itself. */
  function typing(target: EventTarget | null): boolean {
    return (
      target instanceof HTMLElement &&
      (target.isContentEditable ||
        ["INPUT", "TEXTAREA", "SELECT"].includes(target.tagName))
    );
  }

  /** Keys anywhere in the window. */
  function onkeydown(event: KeyboardEvent & { currentTarget: HTMLElement }): void {
    // A dialog's keys are its own, and a preview's keys are the preview's.
    if (inspecting || naming || renameOpen || previewing) return;
    if (event.target instanceof Element && event.target.closest("dialog[open]")) return;
    const mod = event.ctrlKey || event.metaKey;
    if (event.key === "/" && !mod && !event.altKey && !typing(event.target)) {
      event.preventDefault();
      if (searching) searchInput?.focus();
      else openSearch();
    } else if (event.key === "F6") {
      event.preventDefault();
      cycleRegion(event.currentTarget, event.target, event.shiftKey ? -1 : 1);
    } else if (mod && event.shiftKey && event.key.toLowerCase() === "n" && !searching) {
      event.preventDefault();
      if (canCreate) naming = true;
    }
  }

  /** Keys on the item list beyond moving, selecting and type-ahead, which it handles itself. */
  function onitemkey(event: KeyboardEvent, item: FileNode | undefined): void {
    if (event.key === "Escape" && selected.length > 0) {
      event.preventDefault();
      selected = [];
      return;
    }
    if (event.key === "Delete") {
      event.preventDefault();
      const ids = new Set(selected);
      void trash(shown.filter((node) => ids.has(node.id)));
      return;
    }
    if (event.key === "F2" && item?.origin === "managed") {
      event.preventDefault();
      renaming = item;
      renameOpen = true;
      return;
    }
    const up = event.key === "Backspace" || (event.altKey && event.key === "ArrowUp");
    if (!up || !parent) return;
    event.preventDefault();
    go(parent.id);
  }

  function onsort(key: SortKey): void {
    chosen = true;
    ({ sort, descending } = nextSort({ sort, descending }, key));
  }

  // A live refresh can change the selection while the copy is running.
  let exporting = $state<{
    folder: string;
    label: string;
    space: string | null;
  } | null>(null);

  /** The item whose actions the phone's action sheet is for; the sheet is open while set. */
  let acting = $state<FileNode | null>(null);
  let sheetOpen = $state(false);

  /** A press held on a row: select it and offer what the window does with it. */
  function longPressed(item: FileNode): void {
    selected = [item.id];
    acting = item;
    sheetOpen = true;
  }

  const actionsOn = (items: readonly FileNode[]): MenuItem[] =>
    fileActions(items, {
      mayChange: !viewOnly,
      openers,
      note: noteAction,
      open,
      openIn,
      details: showDetails,
      move: startMove,
      rename: (item) => {
        renaming = item;
        renameOpen = true;
      },
      trash: (items) => {
        void trash(items);
      },
    }, t.actions);
  const sheetActions = $derived(acting ? actionsOn([acting]) : []);

  /** What the bar offers for the selected items. */
  const offered = $derived(actionsOn(chosenItems));
  const moveAction = $derived(offered.find((action) => action.id === "move"));
  const editAction = $derived(offered.find((action) => action.id === "edit-note"));
  const openWith = $derived(offered.filter(opensWith));

  /** The items a menu was asked for, and where. */
  let asked = $state.raw<{ ids: readonly string[]; at: Point } | null>(null);
  const askedItems = $derived(among(asked?.ids ?? []));

  /** The menu of a selected item is about the whole selection; another item's leaves it alone. */
  function askMenu(item: FileNode, at: Point): boolean {
    const ids = selected.includes(item.id) ? [...selected] : [item.id];
    asked = { ids, at };
    if (actionsOn(askedItems).length > 0) return true;
    asked = null;
    return false;
  }

  const newFolderItem = $derived<MenuItem>({
    id: "new-folder",
    label: "New folder",
    icon: "folder",
    disabled: !canCreate,
    onselect: startNaming,
  });
  const newNoteItem = $derived<MenuItem>({
    id: "new-note",
    label: "New note",
    icon: "file-text",
    disabled: !canCreate,
    onselect: startNote,
  });
  const uploadItems = $derived<MenuItem[]>([
    {
      id: "files",
      label: "Upload files",
      icon: "file",
      disabled: !canCreate,
      onselect: () => {
        pick(filePicker);
      },
    },
    {
      id: "folder",
      label: "Upload folder",
      icon: "folder",
      disabled: !canCreate,
      onselect: () => {
        pick(folderPicker);
      },
    },
    {
      // It has a folder of its own, so it does not depend on the one shown.
      id: "paperwork",
      label: "Add paperwork",
      icon: "file-text",
      onselect: async () => {
        AddPaperwork = await lazily("Add paperwork", import("./AddPaperwork.svelte"));
      },
    },
  ]);
  /** What else a folder offers: under Upload in a wide window, under More in a narrow one. */
  const toolItems = $derived<MenuItem[]>([
    {
      id: "nextcloud",
      label: "Preview Nextcloud folder",
      icon: "folder",
      onselect: async () => {
        NextcloudPreview = await lazily("The folder preview", import("./NextcloudPreview.svelte"));
      },
    },
    {
      id: "note",
      label: note ? "Resume note" : "Edit offline note",
      icon: "file-text",
      disabled: !note && !canCreate,
      onselect: () => {
        if (!note && uploadTarget.folder) note = { parent: uploadTarget.folder, label: dropLabel };
        editing = true;
      },
    },
    {
      id: "bills",
      label: "Private bills",
      icon: "search",
      onselect: async () => {
        Bills = await lazily("Private bills", import("./Bills.svelte"));
      },
    },
    {
      id: "requests",
      label: "File requests",
      icon: "upload",
      onselect: async () => {
        Requests = await lazily("File requests", import("./Requests.svelte"));
      },
    },
    // A household setting: the server refuses anyone else.
    ...(admin
      ? [
          {
            id: "read-scans",
            label: "Read scans",
            icon: "search" as const,
            onselect: () => {
              scans = true;
            },
          },
        ]
      : []),
  ]);
  /** Pages of their own are no listing, so they have no list or grid view. */
  const onPage = $derived(view.kind === "place" && (view.key === "mounts" || view.key === "paperwork"));
  const moreItems = $derived<MenuItem[]>([
    ...(alone ? places : []).map((place) => ({
      id: `place-${place.key}`,
      label: place.label,
      icon: place.key === currentPlace ? ("check" as const) : place.icon,
      onselect: () => {
        ctx.navigate(place.path);
      },
    })),
    { id: "search", label: "Search files", icon: "search", onselect: openSearch },
    ...(onPage
      ? []
      : [
          {
            id: "view",
            label: mode === "list" ? "Show as grid" : "Show as list",
            icon: mode === "list" ? ("grid" as const) : ("list" as const),
            onselect: () => {
              show(mode === "list" ? "grid" : "list");
            },
          },
        ]),
    ...(view.kind === "folder"
      ? sortItems(sort, descending, onsort, t.sorts)
      : []),
    ...(view.kind === "place"
      ? []
      : [
          {
            id: "details",
            label: "Details",
            icon: "info" as const,
            onselect: () => {
              details = !details;
            },
          },
        ]),
    // The folder's own tools below hold "Resume note" already.
    ...(editAction && !toolItems.some((item) => item.label === editAction.label && view.kind === "folder")
      ? [{ id: "edit", label: editAction.label, icon: "file-text" as const, onselect: editAction.onselect }]
      : []),
    ...openWith,
    ...(view.kind === "folder" ? toolItems : toolItems.filter((item) => item.id === "note" && note && !editAction)),
  ]);
</script>

<div
  class="files"
  role="presentation"
  tabindex="-1"
  bind:this={filesEl}
  {onkeydown}
  oncopy={(event: ClipboardEvent) => {
    carry("copy", event);
  }}
  oncut={(event: ClipboardEvent) => {
    carry("cut", event);
  }}
  onpaste={pasted}
  ondragenter={(event: DragEvent) => {
    if (inspecting || editing || !carriesFiles(event)) return;
    depth += 1;
    dropping = uploadTarget.refusal === null;
  }}
  ondragleave={(event: DragEvent) => {
    if (!carriesFiles(event)) return;
    depth = Math.max(0, depth - 1);
    if (depth === 0) dropping = false;
  }}
  ondragover={(event: DragEvent) => {
    // Every file drop is taken, so the browser never opens the file in place of the app.
    if (carriesFiles(event)) event.preventDefault();
  }}
  ondrop={(event: DragEvent) => {
    depth = 0;
    dropping = false;
    const data = event.dataTransfer;
    if (!data || !carriesFiles(event)) return;
    event.preventDefault();
    if (inspecting || editing) return;
    if (searching) {
      ctx.toast("Close the search to add files to a folder.", { kind: "error" });
      return;
    }
    void upload(uploadTarget, (parent) => fromDrop(data, parent));
  }}
>
{#snippet selectionActions(size: "sm" | "md")}
  {#if moveAction}
    <Button variant="quiet" {size} onclick={moveAction.onselect}>
      {moveAction.label}
    </Button>
  {/if}
  {#if editAction}
    <Button {size} onclick={editAction.onselect}>{editAction.label}</Button>
  {/if}
  {#if openWith.length > 0}
    <MenuButton
      label="Open with"
      {size}
      items={openWith.map((action) => ({
        ...action,
        label: action.label.replace("Open with ", ""),
      }))}
    />
  {/if}
{/snippet}

<div
  class="layout"
  class:details={details && focus !== null}
  class:alone={alone && !compact}
  inert={previewing !== null}
>
  <Sidebar
    {places}
    attach={(el: HTMLElement, place: Place) =>
      folderTarget(el, place.folder, place.label)}
    current={currentPlace}
    onopen={(place: Place) => {
      ctx.navigate(place.path);
    }}
  />
  <section class="main" bind:this={paneEl}>
    <header class="bar" hidden={searching !== null}>
      <div class="location">
        {#if canGoBack}
          <!-- The app's bar has its own Back, so here the way to the parent says where it goes. -->
          {@const up = !details && typeof ctx.objects.save === "function"}
          <span class="back">
            <IconButton
              label={up ? "Up a folder" : "Back"}
              icon={up ? "chevron-up" : "chevron-left"}
              onclick={back}
            />
          </span>
        {/if}
        <div class="trail">
          {#if crumbs.length > 0}
            <Breadcrumbs
              items={crumbs}
              attach={(el: HTMLElement, item: BreadcrumbItem) => {
                const node = trail[crumbs.indexOf(item)];
                return node && canReceive(node)
                  ? folderTarget(el, node.id, item.label)
                  : undefined;
              }}
              onnavigate={(item: BreadcrumbItem) => {
                const node = trail[crumbs.indexOf(item)];
                if (node) go(node.id);
              }}
            />
          {/if}
        </div>
      </div>
      {#if menus}
        {#if view.kind === "folder" && !viewOnly}
          <MenuButton
            label="Add"
            icon="plus"
            items={[newFolderItem, newNoteItem, ...uploadItems]}
          />
        {/if}
        <MenuButton label="More" icon="more" items={moreItems} />
      {:else}
        {#if viewOnly}
          <MenuButton label="More" items={toolItems} />
        {:else if view.kind === "folder"}
          <Button disabled={!canCreate} onclick={startNaming}>
            <Icon name="folder" size="sm" />
            New folder
          </Button>
          {#if !crowded}
            <Button disabled={!canCreate} onclick={startNote}>
              <Icon name="file-text" size="sm" />
              New note
            </Button>
          {/if}
          <MenuButton
            label="Upload"
            variant="primary"
            items={[...(crowded ? [newNoteItem] : []), ...uploadItems, ...toolItems]}
          />
        {/if}
        {#if !tight}
          {@render selectionActions("md")}
        {/if}
        {#if view.kind !== "folder" && note}
          <Button
            onclick={() => {
              editing = true;
            }}
          >
            Resume note
          </Button>
        {/if}
        <Toolbar label="View">
          {#if !onPage}
            <span class="switch">
              {#each ["list", "grid"] as const as choice (choice)}
                <IconButton
                  label="Show as {choice}"
                  icon={choice}
                  aria-pressed={mode === choice}
                  onclick={() => {
                    show(choice);
                  }}
                />
              {/each}
            </span>
          {/if}
          <IconButton label="Search files" icon="search" onclick={openSearch} />
          {#if view.kind !== "place"}
            <IconButton
              label="Details"
              icon="info"
              aria-pressed={details}
              onclick={() => {
                details = !details;
              }}
            />
          {/if}
        </Toolbar>
      {/if}
      {#if view.kind === "folder"}
        <input bind:this={filePicker} type="file" multiple hidden onchange={picked} />
        <input bind:this={folderPicker} type="file" webkitdirectory hidden onchange={picked} />
      {/if}
    </header>
    <div hidden={searching !== null}>
      {#if trail.some((node) => node.origin === "external")}
        {#await import("./MountBanner.svelte") then { default: MountBanner }}
          <MountBanner {ctx} {trail} {labelOf} />
        {/await}
      {/if}
    </div>
    {#if searching}
      <div class="search-bar">
        <SearchHeader
          bind:input={searchInput}
          bind:value={draft}
          oninput={typedText}
          onclose={closeSearch}
          ondown={focusFirstHit}
          onenter={openFirstHit}
          scope={origin === null ? null : (originName ?? "this folder")}
          scoped={searching.folder !== null}
          onscope={limitSearch}
        />
      </div>
      <div class="search-results">
        <SearchPane
          search={found}
          {formats}
          scope={searching.folder === null ? null : (originName ?? "this folder")}
          onopen={openHit}
          onfolder={showHit}
          onup={() => {
            searchInput?.focus();
          }}
          onmore={() => {
            fileSearch.more();
          }}
          onretry={() => {
            fileSearch.retry();
          }}
        />
      </div>
    {/if}
    <div
      class="content"
      hidden={searching !== null}
      class:dropping
      class:lined={view.kind === "folder" && shared.line !== ""}
      {@attach (el: HTMLElement) => folderTarget(el, dropFolder, dropLabel)}
    >
      {#if view.kind === "loading"}
        <div class="center"><Spinner label="Loading" /></div>
      {:else if view.kind === "failed"}
        <ProblemView problem={view.problem} onretry={retry} />
        {#if view.problem.type === "about:blank"}
          <!-- A problem the client raised has no type that offers a retry. -->
          <div class="center"><Button onclick={retry}>Try again</Button></div>
        {/if}
      {:else if view.kind === "place"}
        {#if view.key === "mounts"}
          {#await import("./Mounts.svelte")}
            <div class="center"><Spinner label="Loading" /></div>
          {:then { default: Mounts }}
            <Mounts
              {ctx}
              {formats}
              {spaces}
              {labelOf}
              showHidden={settings.show_hidden}
              onopen={go}
            />
          {:catch error}
            <ProblemView problem={toProblem(error)} onretry={retry} />
          {/await}
        {:else if view.key === "paperwork"}
          {#await import("./PaperworkList.svelte")}
            <div class="center"><Spinner label="Loading" /></div>
          {:then { default: PaperworkList }}
            <PaperworkList
              {ctx}
              {formats}
              query={route.query}
              {readSpaces}
              onopen={(file: PaperworkFile) => {
                openObject(file.id, file.name, file.media_type ?? null);
              }}
              onfolder={(file: PaperworkFile) => {
                showIn(file.id, file.parent);
              }}
            />
          {:catch error}
            <ProblemView problem={toProblem(error)} onretry={retry} />
          {/await}
        {:else}
          {#key route.path}
            {#if PlaceList}
              <PlaceList {ctx} place={view} onopen={openEntry} />
            {/if}
          {/key}
        {/if}
      {:else}
        {@const folder = view.folder.id}
        <Items
          {...viewOnly ? { emptyHint: "" } : {}}
          {previews}
          sharing={shared.column ? shared.rows : undefined}
          onvisible={(visible: readonly string[], order: readonly string[]) => {
            sharedColumn.need(visible, order);
          }}
          items={shown}
          label={labelOf(view.folder)}
          view={mode}
          bind:selected
          bind:scrollTop={
            () => scrolled[folder] ?? 0,
            (top) => {
              scrolled[folder] = top;
            }
          }
          {sort}
          {descending}
          {onsort}
          onopen={open}
          onpreview={previewFile}
          onkey={onitemkey}
          attach={attachRow}
          tapToOpen={touch.current}
          onlongpress={longPressed}
          onmenu={askMenu}
          {formats}
          showHidden={settings.show_hidden}
          reveal={revealed}
          more={view.more}
          onmore={() => void listing?.more()}
          onselectall={() => void selectAll()}
        />
        <!-- It comes after the rows; above them it would push them from under a press. -->
        {#if shared.line}
          <p class="shared-line" data-shared-line>{shared.line}</p>
        {/if}
      {/if}
    </div>
    <div class="status" class:gathering={gathering !== null}>
      {#if view.kind === "folder" && searching === null}
        <p data-summary>{summary}</p>
        {#if gathering}
          <Button variant="quiet" size="sm" onclick={() => gathering?.abort()}>
            Cancel
          </Button>
        {/if}
        {#if menus && moveAction}
          <Button variant="quiet" size="sm" onclick={moveAction.onselect}>
            {moveAction.label}
          </Button>
        {:else if tight}
          <span class="actions">{@render selectionActions("sm")}</span>
        {/if}
      {/if}
      <UploadPanel queue={uploads} />
    </div>
    <NameDialog
      bind:open={naming}
      title="New folder"
      action="Create"
      initial="New folder"
      submit={newFolder}
    />
    <NameDialog
      bind:open={namingNote}
      title="New note"
      action="Write note"
      initial="New note"
      submit={nameNote}
      onclose={() => {
        // Opening after the name dialog is gone lets the editor return focus to its opener.
        if (note?.created) editing = true;
      }}
    />
    <NameDialog
      bind:open={renameOpen}
      title="Rename"
      action="Rename"
      initial={renaming?.name ?? ""}
      submit={rename}
    />
    {#if view.kind === "folder"}
      <MoveDialog
        bind:open={moveOpen}
        api={ctx.api}
        signal={ctx.signal}
        items={moveSources}
        from={view.folder}
        trail={[...view.ancestors, view.folder]}
        {spaces}
        {labelOf}
        showHidden={settings.show_hidden}
        onmoved={moved}
        onclose={movedFocus}
      />
    {/if}
    <Menu
      id="{menuId}-items"
      label={askedItems.length === 1 && askedItems[0]
        ? `Actions for ${labelOf(askedItems[0])}`
        : `Actions for ${String(askedItems.length)} items`}
      items={actionsOn(askedItems)}
      at={askedItems.length > 0 ? (asked?.at ?? null) : null}
      ontoggle={(opened: boolean) => {
        if (!opened) asked = null;
      }}
    />
    {#if acting}
      <ActionSheet
        bind:open={sheetOpen}
        title={labelOf(acting)}
        items={sheetActions}
        onclose={() => {
          acting = null;
        }}
      />
    {/if}
  </section>
  {#if details && detailed}
    <Details
      node={detailed}
      label={labelOf(detailed)}
      {formats}
      loadActivity={(id: string, signal: AbortSignal) =>
        recentActivity(ctx.api, id, AbortSignal.any([ctx.signal, signal]))}
      onclose={() => {
        details = false;
      }}
    >
      {#snippet history(item: FileNode)}
        {#if item.kind === "folder" && item.origin === "managed" && spaces.some((space) => space.kind === "home" && space.id === currentSpace)}
          {#key item.id}
            <SyncReport {ctx} {formats} id={item.id} label={labelOf(item)} />
          {/key}
        {/if}
        {#if item.kind === "file" && item.origin === "managed"}
          {#key item.id}
            {#await import("./SaveHistory.svelte") then { default: SaveHistory }}
              <SaveHistory
                {ctx}
                {formats}
                id={item.id}
                name={item.name}
                refresh={() => {
                  if (shownFolder) refreshFolder(shownFolder);
                }}
              />
            {:catch}
              <p role="status">Could not load earlier saves.</p>
            {/await}
          {/key}
        {/if}
      {/snippet}
      {#snippet link(item: FileNode)}
        {#key item.id}
          <CopyLink {ctx} node={item} label={labelOf(item)} />
        {/key}
      {/snippet}
      {#snippet paperwork(item: FileNode)}
        {#if item.kind === "file" && item.origin === "managed"}
          {#key item.id}
            {#await import("./Paperwork.svelte") then { default: Paperwork }}
              <Paperwork
                {ctx}
                id={item.id}
                version={item.version}
                onchange={() => {
                  if (shownFolder) refreshFolder(shownFolder);
                }}
              />
            {:catch}
              <p role="status">Could not load sender, date and amount.</p>
            {/await}
          {/key}
        {/if}
      {/snippet}
      {#snippet archive(item: FileNode)}
        {#if item.kind === "folder" && item.available}
          {#key item.id}
            <div class="take-out">
              {#if item.origin === "managed" && !ctx.objects.save && typeof Reflect.get(window, "showDirectoryPicker") === "function"}
                <Button
                  variant="secondary"
                  onclick={() => {
                    exporting = { folder: item.id, label: labelOf(item), space: currentSpace };
                  }}
                >
                  Export folder…
                </Button>
              {/if}
              <FolderDownload {ctx} folder={item} label={labelOf(item)} action="Download ZIP" />
            </div>
          {/key}
        {/if}
      {/snippet}
      {#snippet sharing(object: string)}
        {#key object}
          <SharePanel
            changeRoles="members"
            {ctx}
            {object}
            {formats}
            onchange={() => {
              sharedColumn.refresh(trail);
            }}
          />
        {/key}
      {/snippet}
    </Details>
  {/if}
</div>
{#if note && NoteEditor}
  <NoteEditor bind:this={editor} {ctx} bind:open={editing} {...note} {uploadSource} discard={() => { note = null; }} />
{/if}
{#if scans}
  <ReadScans {ctx} onclose={() => { scans = false; }} />
{/if}
{#if Requests}
  <Requests
    {ctx}
    folder={canCreate ? shownFolder : null}
    label={dropLabel}
    {formats}
    onclose={() => { Requests = undefined; }}
  />
{/if}
{#if NextcloudPreview}
  <NextcloudPreview {ctx} {formats} home={spaces.find(s => s.kind === "home")?.root} onclose={() => { NextcloudPreview = undefined; }} />
{/if}
{#if exporting}
  <FolderExport
    {ctx}
    {...exporting}
    onclose={() => {
      exporting = null;
      movedFocus();
    }}
  />
{/if}
{#if previewing}
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
  <section
    class="preview"
    aria-label={`Preview of ${previewing.name}`}
    tabindex="-1"
    onkeydown={onpreviewkey}
    {@attach (el: HTMLElement) => {
      el.focus();
    }}
  >
    <Viewer bind:this={preview} {ctx} id={previewing.id} onclose={() => void closePreview()} />
  </section>
{/if}
</div>

<!-- Keep private inputs outside the folder's upload, paste and shortcut handlers. -->
{#if Bills}
  <div
    role="presentation"
    ondragover={(event) => { event.preventDefault(); }}
    ondrop={(event) => { event.preventDefault(); }}
  >
    <Bills {ctx} onclose={() => { Bills = undefined; }} />
  </div>
{/if}
{#if AddPaperwork}
  <div
    role="presentation"
    ondragover={(event) => { event.preventDefault(); }}
    ondrop={(event) => { event.preventDefault(); }}
  >
    <AddPaperwork
      {ctx}
      {readSpaces}
      {labelOf}
      showHidden={settings.show_hidden}
      {uploadSource}
      onfolder={refreshFolder}
      onclose={() => { AddPaperwork = undefined; }}
    />
  </div>
{/if}

<style>
  /* The window's width, not the screen's, decides the layout. */
  .files {
    /* The layout and a preview share one cell, the preview on top. */
    display: grid;
    grid-template: minmax(0, 1fr) / minmax(0, 1fr);
    container: files / inline-size;
    block-size: 100%;
    background: var(--surface);
    color: var(--ink);
  }
  /* Focus rests on the window only so that its clipboard keys work; the rows show their own focus. */
  .files:focus {
    outline: none;
  }

  /* The preview covers the window; the folder stays mounted and inert beneath it. */
  .layout,
  .preview {
    grid-area: 1 / 1;
  }

  /* Positioned, so it paints above the list's absolutely positioned rows. */
  .preview {
    position: relative;
    z-index: 1;
    min-block-size: 0;
    background: var(--surface);
  }

  .preview:focus {
    outline: none;
  }

  .layout {
    display: grid;
    grid-template-columns: 13rem minmax(0, 1fr);
    /* One row the window's height: the list scrolls inside it instead of growing the page. */
    grid-template-rows: minmax(0, 1fr);
    block-size: 100%;
  }

  .layout.details {
    grid-template-columns: 13rem minmax(0, 1fr) 16rem;
  }

  .main {
    display: grid;
    /* In a low window the count below gives way to a row, and this scrolls to it. */
    grid-template-rows: auto auto minmax(calc(var(--space-16) * 1.5), 1fr) auto;
    min-inline-size: 0;
    overflow-y: auto;
  }

  .bar {
    display: flex;
    align-items: center;
    gap: var(--space-1);
    padding: var(--space-2) var(--space-3);
    border-block-end: 1px solid var(--line);
  }

  .location {
    display: contents;
  }

  .trail {
    flex: 1;
    min-inline-size: 0;
    overflow-x: auto;
  }

  /* Breadcrumbs lead up on wide windows. */
  .back {
    display: none;
  }

  .switch {
    display: inline-flex;
    border: 1px solid var(--line-strong);
    border-radius: var(--radius-md);
  }

  .switch :global([aria-pressed="true"]) {
    background: var(--accent-soft);
    color: var(--accent-ink);
  }

  .status {
    display: flex;
    flex-wrap: wrap;
    align-items: flex-start;
    justify-content: space-between;
  }

  /* Cancel stands beside the count it stops. */
  .status.gathering {
    justify-content: flex-start;
  }

  .actions {
    display: inline-flex;
    flex-wrap: wrap;
  }

  .status :global(.button) {
    margin-block: var(--space-1);
    margin-inline-end: var(--space-2);
  }

  .status p {
    margin: 0;
    padding: var(--space-2) var(--space-3);
    color: var(--ink-muted);
    font: var(--type-meta);
  }

  /* On the right of the count, on a line of its own where there is no room beside it. */
  .status :global(.uploads) {
    flex: 1 1 18rem;
    max-inline-size: 28rem;
    max-block-size: 12rem;
    margin-inline-start: auto;
  }

  .content {
    min-block-size: 0;
  }

  .content.lined {
    display: grid;
    grid-template-rows: minmax(0, 1fr) auto;
  }

  .shared-line {
    margin: 0;
    padding: var(--space-2) var(--space-3);
    color: var(--ink-muted);
    font: var(--type-meta);
  }

  /* A class' display would win over `hidden`; the search stands in for the folder. */
  .bar[hidden],
  .content[hidden] {
    display: none;
  }

  .search-bar {
    grid-row: 1;
  }

  .search-results {
    grid-row: 3;
    min-block-size: 0;
    container: files-search / inline-size;
  }

  .content.dropping {
    outline: 2px dashed var(--accent);
    outline-offset: -4px;
  }

  .center {
    display: grid;
    place-items: center;
    block-size: 100%;
  }

  .layout.alone {
    grid-template-columns: minmax(0, 1fr) 16rem;
  }

  .layout.alone > :global(.sidebar) {
    display: none;
  }

  /* A narrow window or a phone shows one pane: the folder, or its details. */
  @container files (inline-size < 560px) {
    .layout,
    .layout.details {
      grid-template-columns: minmax(0, 1fr);
    }

    .layout > :global(.sidebar),
    .layout.details > .main {
      display: none;
    }

    .location {
      display: flex;
      flex: 1;
      min-inline-size: 0;
      align-items: center;
      gap: var(--space-1);
    }

    .back {
      display: block;
    }
  }

  .take-out {
    display: grid;
    justify-items: start;
    gap: var(--space-2);
    margin-block-end: var(--space-2);
  }
</style>
