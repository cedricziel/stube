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
    textGrowth,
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
    fontGrowth,
    Formats,
    type SortKey,
    crumbsOf,
    nextSort,
    sortItems,
    sortNodes,
  } from "./format.ts";
  import { withOwner } from "./shared-space.ts";
  import { filesTexts } from "./texts/files.ts";
  import { windowTexts } from "./texts/context.ts";
  import { frameTexts } from "./texts/frame.ts";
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
  import {
    type Leaving,
    type MayLeave,
    addressOf,
    followRoutes,
  } from "./leave.ts";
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
  import { fileActions, isFor, opensWith } from "./file-actions.ts";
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
  import Sidebar from "./Sidebar.svelte";
  import { uploads } from "./upload.ts";
  import UploadPanel from "./UploadPanel.svelte";
  import Viewer from "./Viewer.svelte";

  let { ctx }: { ctx: ModuleContext } = $props();
  const menuId = $props.id();

  // A window's context never changes while it is mounted.
  const t = filesTexts();
  const w = frameTexts();
  const uploadTexts = windowTexts()?.note.upload;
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
      ...(uploadTexts ? { texts: uploadTexts } : {}),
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
        ctx.toast(w.added.copy(renamedTo), { kind: "success" });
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
  /** The last place shown. Its list still updates while the view already loads something else. */
  let lastPlace: PlaceView | undefined;
  const place = $derived.by(() => {
    if (view.kind === "place") lastPlace = view;
    return lastPlace;
  });
  let PlaceList =
    $state.raw<(typeof import("./PlaceList.svelte"))["default"]>();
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
    if (id === undefined) throw clientProblem(w.noHome.title, w.noHome.detail);
    const pages = new Listing(
      ctx.api,
      id,
      untrack(() => ({ sort, descending })),
      signal,
      (listed) => {
        if (
          listing === pages &&
          view.kind === "folder" &&
          view.folder.id === id
        )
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
    // Named beside the rows: a new order asked meanwhile must not find them waiting.
    const named = async (): Promise<FileNode[]> => {
      const [self, ancestors] = await Promise.all([
        getNode(ctx.api, id, signal),
        getPath(ctx.api, id, signal),
      ]);
      const path = [...ancestors, self];
      const top = await withOwner(ctx.api, path.slice(0, 1), spaces);
      return [...top, ...path.slice(1)];
    };
    const [path] = await Promise.all([named(), read]);
    const folder = path.pop() as FileNode;
    return { kind: "folder", folder, ancestors: path, ...pages.listed };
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
        ctx.toast(w.unsorted, { kind: "error" });
      },
    );
  });

  /** A space's root folder has no name of its own; it takes the space's. */
  function labelOf(node: FileNode): string {
    // The server calls the root of a person's own space "Home"; the space itself has no name.
    const space = spaces.find((s) => s.root === node.id);
    if (node.shared_space) return t.places.filesOf(node.shared_space.owner);
    return space ? (space.name ?? t.places.home) : node.name || t.places.home;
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
    if (
      at.kind === "place" &&
      at.place.key === "paperwork" &&
      untrack(() => view.kind === "place" && view.key === "paperwork")
    )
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
          const place = loadPlace(
            ctx,
            at.place,
            formats,
            t,
            signal,
            (later) => {
              if (!signal.aborted && ready) view = later;
            },
          );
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
          view = { kind: "failed", problem: toProblem(error, w.unread) };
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
      ctx.toast(w.unopened(name), { kind: "error" });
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
        unread: w.unread,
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
    const { signal } = leave;
    const read = async (): Promise<void> => {
      const node = await getNode(
        ctx.api,
        id,
        AbortSignal.any([ctx.signal, signal]),
      );
      const [named = node] = await withOwner(
        ctx.api,
        [node],
        await readSpaces(),
      );
      if (!signal.aborted) originName = labelOf(named);
    };
    read().catch(() => undefined);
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
    const first = filesEl?.querySelector<HTMLElement>(
      ".search-results [data-open]",
    );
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
    return view.whole
      ? sortNodes(seen, sort, descending, formats.collator)
      : seen;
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
      new SharedColumn(ctx, w.sharing, (state) => {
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
      icon:
        space.kind === "home" ? ("household" as const) : ("folder" as const),
      path: fillRoute(FOLDER, { id: space.root }),
      folder: space.root,
    })),
    placeLink({ key: "shared" }, t.places),
    placeLink({ key: "paperwork" }, t.places),
    ...(trashSpace
      ? [placeLink({ key: "trash", space: trashSpace }, t.places)]
      : []),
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
    listOpeners(ctx.api, ctx.signal, ctx.session.locale).then(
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
      .openModule(
        opener.module,
        toModulePath(opener.module, route) ?? undefined,
      )
      .catch((error: unknown) => {
        // The host already told the person about its window limit.
        if ((error as Error).name === "QuotaExceededError") return;
        console.error(error);
        ctx.toast(w.unopened(file.name), { kind: "error" });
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
          const problem = toProblem(error, w.unread);
          if (
            !signal.aborted &&
            problem.status < 500 &&
            problem.status !== 429 &&
            problem.status !== 408
          )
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
  /** Nothing can be added: the person may only view the folder, or it is on a disk of the server. */
  const closed = $derived(
    viewOnly || (view.kind === "folder" && view.folder.origin === "external"),
  );

  const uploadTarget: UploadTarget = $derived(
    view.kind !== "folder"
      ? { folder: null, refusal: w.refused.noFolder }
      : viewOnly
        ? { folder: null, refusal: w.refused.viewOnly(labelOf(view.folder)) }
        : view.folder.origin === "external"
          ? {
              folder: null,
              refusal: w.refused.external(labelOf(view.folder)),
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
          ctx.toast(w.added.notCreated(formats.list(failed)), {
            kind: "error",
          });
      });
      if (unreadable.length > 0)
        ctx.toast(w.added.notRead(formats.list(unreadable)), {
          kind: "error",
        });
    } catch (error) {
      console.error(error);
      ctx.toast(w.added.noneRead, { kind: "error" });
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
    if (pickTarget)
      void upload(pickTarget, (parent) => fromPicker(files, parent));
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
              w,
              new Set([...above, ...here]),
            ),
          )
          .catch((error: unknown) => toProblem(error, w.unread).title)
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
    return shown.some((node) => node.id === folder)
      ? [...ids, folder]
      : [folder];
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
  const dropLabel = $derived(
    view.kind === "folder" ? labelOf(view.folder) : "",
  );

  /** Whether the shown folder takes new folders and uploads. */
  const canCreate = $derived(
    view.kind === "folder" && uploadTarget.refusal === null,
  );

  /** Both widths are as they would be with a font of 16 px: with a larger one less fits. */
  let filesWidth = $state(0);
  /** The pane the toolbar gets: the window less the sidebar and the details. */
  let paneWidth = $state(0);
  let paneEl: HTMLElement | undefined = $state();
  /** How much larger than usual the text is; the widths below already count it. */
  let grown = $state(1);
  /** A window too narrow for two panes shows one, with phone rows and Back. */
  const compact = $derived(filesWidth > 0 && filesWidth < 560);
  /** Details leave no room for the sidebar here, so its places move to More. */
  const alone = $derived(
    compact ||
      (details && focus !== null && filesWidth > 0 && filesWidth < 720),
  );
  /** The path of the folder. A page has none, so it says its name where no sidebar does. */
  const heading: BreadcrumbItem[] = $derived(
    alone && view.kind === "place"
      ? places
          .filter(({ key }) => key === currentPlace)
          .map(({ label }) => ({ label }))
      : crumbs,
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
      const font = fontGrowth();
      filesWidth = files.clientWidth / font;
      paneWidth = pane.clientWidth / font;
      grown = textGrowth();
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(files);
    observer.observe(pane);
    return () => {
      observer.disconnect();
    };
  });

  /** Large text on a phone leaves few rows, so what stands below the list comes after its end. */
  const past = $derived(menus && grown > 1.25);
  // Another folder starts at its top.
  $effect(() => {
    if (past && shownFolder !== null) paneEl?.scrollTo({ top: 0 });
  });
  // A finger scrolls on past the list's end; the keys get there with its last item.
  let landed: number | null = null;
  $effect(() => {
    const pane = paneEl;
    if (!past || !pane) return;
    const follow = (): void => {
      const active = pane
        .querySelector("[aria-activedescendant]:focus")
        ?.getAttribute("aria-activedescendant");
      const item = active && pane.querySelector(`#${CSS.escape(active)}`);
      if (!item) return;
      const last = item.getAttribute("aria-posinset") === String(shown.length);
      pane.scrollTop = last ? pane.scrollHeight : 0;
      landed = last ? pane.scrollTop : null;
    };
    // The list moves to another item after this has heard the key.
    const onkeydown = () => requestAnimationFrame(follow);
    pane.addEventListener("keydown", onkeydown);
    return () => {
      pane.removeEventListener("keydown", onkeydown);
    };
  });

  const summary = $derived.by(() => {
    if (gathering && view.kind === "folder")
      return w.summary.gathering(view.items.length);
    if (leaving.size > 1) return w.summary.trashing(leaving.size);
    const more = view.kind === "folder" && view.more !== undefined;
    const count = w.summary.items(shown.length, more);
    return selected.length > 0
      ? `${count} · ${w.summary.selected(selected.length)}`
      : count;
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
  let NoteEditor =
    $state.raw<(typeof import("./NoteEditor.svelte"))["default"]>();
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
    ctx.toast(w.note.discardFirst);
  }

  function nameNote(name: string): Promise<void> {
    const parent = uploadTarget.folder;
    if (parent === null) return Promise.resolve();
    note = {
      parent,
      label: dropLabel,
      created: /\.(md|markdown)$/i.test(name) ? name : `${name}.md`,
    };
    return Promise.resolve();
  }
  let Bills = $state.raw<(typeof import("./Bills.svelte"))["default"]>();
  /** A window that few people open, read when it is opened; undefined, with a word, when it cannot be. */
  async function lazily<T>(
    label: string,
    read: Promise<{ default: T }>,
  ): Promise<T | undefined> {
    try {
      return (await read).default;
    } catch (error) {
      console.error(error);
      ctx.toast(w.pages.unopened(label), { kind: "error" });
      return undefined;
    }
  }
  let AddPaperwork =
    $state.raw<(typeof import("./AddPaperwork.svelte"))["default"]>();
  let NextcloudPreview =
    $state.raw<(typeof import("./NextcloudPreview.svelte"))["default"]>();
  const inspecting = $derived(NextcloudPreview !== undefined);
  let Requests = $state.raw<(typeof import("./Requests.svelte"))["default"]>();
  let ReadScans =
    $state.raw<(typeof import("./ReadScans.svelte"))["default"]>();

  function noteAction(item: FileNode): MenuItem | null {
    if (
      !uploadTarget.folder ||
      !shown.some((entry) => entry.id === item.id) ||
      item.kind !== "file" ||
      item.origin !== "managed" ||
      !item.available ||
      !/\.(md|markdown)$/i.test(item.name)
    )
      return null;
    const parent = uploadTarget.folder;
    const label = dropLabel;
    return {
      id: "edit-note",
      label: note ? w.tools.resumeNote : w.tools.editNote,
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
      ctx.toast(w.created.hidden(name));
    const pages = listing;
    if (pages?.folder !== parent) return;
    try {
      if (!(await pages.update([id], []))) await pages.refresh();
    } catch (error) {
      if (listing !== pages) return;
      // The folder exists; the live follow lists it once the connection is back.
      console.error(error);
      ctx.toast(w.created.notListed(name));
      return;
    }
    if (listing !== pages) return;
    if (pages.has(id)) selected = [id];
    else ctx.toast(w.created.further(name));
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
      ctx.toast(w.renamed.hidden(name));
    listing?.edit((items) =>
      items.map((node) => (node.id === item.id ? { ...node, name } : node)),
    );
    // The window sorts a folder of one page itself; in a longer one the row may go elsewhere.
    const pages = listing;
    if (!pages?.has(item.id) || pages.listed.whole) return;
    await pages.update([item.id], []).catch(logged);
    if (listing === pages && !pages.has(item.id) && !name.startsWith("."))
      ctx.toast(w.renamed.further(name));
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
        w.trashed(managed.find((item) => gone.has(item.id))?.name, gone.size),
      );
    if (failed > 0) ctx.toast(w.notTrashed(failed), { kind: "error" });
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

  let MoveDialog =
    $state.raw<(typeof import("./MoveDialog.svelte"))["default"]>();
  async function startMove(items: readonly FileNode[]): Promise<void> {
    if (items.length === 0) return;
    moving = items.map((item) => item.id);
    MoveDialog ??= await lazily(w.pages.move, import("./MoveDialog.svelte"));
    // Another folder may have been opened meanwhile, which empties `moving`.
    moveOpen = MoveDialog !== undefined && moving.length > 0;
  }

  // Items trashed or moved away elsewhere leave the dialog; with none left there is nothing to move.
  $effect(() => {
    if (!moveOpen || moving.length === 0 || moveSources.length > 0) return;
    moveOpen = false;
    moving = [];
    ctx.toast(w.refused.noLonger, {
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
    ctx.toast(w.moved(first?.name, gone.size, labelOf(destination)));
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
      mode === "cut"
        ? items.filter((item) => item.origin === "managed")
        : items;
    if (takes.length === 0) {
      ctx.toast(
        items.length === 1 && items[0]
          ? w.refused.external(items[0].name)
          : w.refused.externalItems(items.length === 1),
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
    ctx.toast(w[mode](refs[0]?.title, refs.length));
  }

  /** Only one paste runs at a time; a second press while it runs would send the same items twice. */
  let pasting = false;

  /** Paste of what `carry` kept: moves or copies it into the shown folder. */
  async function pasteHere(
    clip: NonNullable<ReturnType<typeof claim>>,
  ): Promise<void> {
    const into = uploadTarget;
    if (into.refusal !== null) {
      ctx.toast(into.refusal, { kind: "error" });
      return;
    }
    const folder = into.folder;
    const effect = clip.mode === "cut" ? "move" : "copy";
    const above = new Set(ancestorsOf(folder));
    // The window can move on while the requests run; the message names where they went.
    const where = view.kind === "folder" ? labelOf(view.folder) : undefined;
    pasting = true;
    let here: ReadonlySet<string>;
    try {
      here = await (effect === "move" ? alreadyIn(folder, clip.items) : none);
    } catch (error) {
      if (!ctx.signal.aborted)
        ctx.toast(toProblem(error, w.unread).title, { kind: "error" });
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
          ? w.refused.already
          : w.refused.intoItself(effect === "move"),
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
          failures
            .filter(({ error }) => !isGone(error))
            .map(({ item }) => item),
        );
      refreshFolder(folder);
      const failure = failureSentence(
        failures,
        effect === "move" ? "moved" : "copied",
        w,
      );
      if (failure) ctx.toast(failure, { kind: "error" });
      if (done.length > 0)
        ctx.toast(
          w[effect === "move" ? "moved" : "copied"](
            done[0]?.title,
            done.length,
            where,
          ),
        );
    } finally {
      pasting = false;
    }
  }

  /** Paste: files from outside Stube upload; a paste of Stube's own copy or cut moves or copies it here. */
  function pasted(event: ClipboardEvent): void {
    const data = event.clipboardData;
    // The folder under a search is not a place to paste into.
    if (
      !data ||
      inspecting ||
      editing ||
      searching ||
      leaveClipboardToBrowser(event)
    )
      return;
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
    "nav.sidebar",
    ".trail nav",
    ".search-bar",
    ".search-results",
    ".content",
    "aside.details",
  ];
  const FOCUSABLE =
    'a[href], button:not(:disabled), input:not(:disabled), [tabindex]:not([tabindex="-1"])';

  /** Where focus lands in a region: the item list, the current place, else its first control. */
  const entryOf = (region: Element): HTMLElement | null =>
    region.querySelector<HTMLElement>(
      '[role=listbox], button[aria-current="page"], a[aria-current="page"], input[type=search], [data-open]',
    ) ?? region.querySelector<HTMLElement>(FOCUSABLE);

  function cycleRegion(
    root: Element,
    from: EventTarget | null,
    step: 1 | -1,
  ): void {
    const regions = REGIONS.flatMap((selector) => {
      const region = root.querySelector(selector);
      // The folder's own regions are hidden while a search is open.
      if (region?.closest("[hidden]")) return [];
      const entry = region && entryOf(region);
      // One the layout hides takes no focus, and F6 would stick before it. jsdom has no layout
      // and no `checkVisibility`.
      const hidden =
        entry && "checkVisibility" in entry && !entry.checkVisibility();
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

  /** What had focus in the folder last; a menu there hands it back to its button. */
  let leftAt: HTMLElement | undefined;
  const covered = $derived(compact && details && focus !== null);
  // Details that fill the window take focus, and closing them gives it back.
  $effect(() => {
    if (!covered) return;
    untrack(() => {
      const el = filesEl?.querySelector("aside.details");
      if (el) entryOf(el)?.focus();
    });
    return () => {
      // Once the folder shows again. A wider window keeps the details, and their focus.
      void tick().then(() => {
        if (details || focusInside()) return;
        leftAt?.focus({ preventScroll: true });
        movedFocus();
      });
    };
  });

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
    return (
      waiting.length === 0 ||
      Promise.all(waiting).then((all) => all.every(Boolean))
    );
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
    if (
      event.defaultPrevented ||
      event.ctrlKey ||
      event.metaKey ||
      event.altKey
    )
      return;
    const target = event.target instanceof Element ? event.target : null;
    if (target?.closest("dialog[open]")) return;
    if (event.key === " ") {
      if (event.shiftKey || target?.closest(OWN_KEYS)) return;
    } else if (
      event.key !== "Escape" ||
      target?.closest("input, textarea, select, [contenteditable]")
    ) {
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
  function onkeydown(
    event: KeyboardEvent & { currentTarget: HTMLElement },
  ): void {
    // A dialog's keys are its own, and a preview's keys are the preview's.
    if (inspecting || naming || renameOpen || previewing) return;
    if (event.target instanceof Element && event.target.closest("dialog[open]"))
      return;
    const mod = event.ctrlKey || event.metaKey;
    if (event.key === "/" && !mod && !event.altKey && !typing(event.target)) {
      event.preventDefault();
      if (searching) searchInput?.focus();
      else openSearch();
    } else if (event.key === "F6") {
      event.preventDefault();
      cycleRegion(event.currentTarget, event.target, event.shiftKey ? -1 : 1);
    } else if (
      mod &&
      event.shiftKey &&
      event.key.toLowerCase() === "n" &&
      !searching
    ) {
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
    const up =
      event.key === "Backspace" || (event.altKey && event.key === "ArrowUp");
    if (!up || !parent) return;
    event.preventDefault();
    go(parent.id);
  }

  function onsort(key: SortKey): void {
    chosen = true;
    ({ sort, descending } = nextSort({ sort, descending }, key));
  }

  let FolderExport =
    $state.raw<(typeof import("./FolderExport.svelte"))["default"]>();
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
    fileActions(
      items,
      {
        mayChange: !viewOnly,
        openers,
        note: noteAction,
        open,
        openIn,
        details: showDetails,
        move: (items) => void startMove(items),
        rename: (item) => {
          renaming = item;
          renameOpen = true;
        },
        trash: (items) => {
          void trash(items);
        },
      },
      t.actions,
    );
  const sheetActions = $derived(acting ? actionsOn([acting]) : []);

  /** What the bar offers for the selected items. */
  const offered = $derived(actionsOn(chosenItems));
  const moveAction = $derived(offered.find((action) => action.id === "move"));
  // Whoever is at the end stays there when what is below the list changes: who can see the folder
  // and whether its items can be moved are answered late.
  const below = $derived([shared.line, moveAction?.label].join("\n"));
  $effect(() => {
    const pane = paneEl;
    if (!past || below === "" || pane?.scrollTop !== landed) return;
    pane.scrollTop = pane.scrollHeight;
    landed = pane.scrollTop;
  });
  const editAction = $derived(
    offered.find((action) => action.id === "edit-note"),
  );
  const openWith = $derived(offered.filter(opensWith));
  /** The app an "Open with" action is for; its own label says the whole sentence. */
  const appOf = (action: MenuItem): string =>
    openers.find((opener) => isFor(action, opener))?.name ?? action.label;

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
    label: w.tools.newFolder,
    icon: "folder",
    disabled: !canCreate,
    onselect: startNaming,
  });
  const newNoteItem = $derived<MenuItem>({
    id: "new-note",
    label: w.tools.newNote,
    icon: "file-text",
    disabled: !canCreate,
    onselect: startNote,
  });
  const uploadItems = $derived<MenuItem[]>([
    {
      id: "files",
      label: w.tools.uploadFiles,
      icon: "file",
      disabled: !canCreate,
      onselect: () => {
        pick(filePicker);
      },
    },
    {
      id: "folder",
      label: w.tools.uploadFolder,
      icon: "folder",
      disabled: !canCreate,
      onselect: () => {
        pick(folderPicker);
      },
    },
    {
      // It has a folder of its own, so it does not depend on the one shown.
      id: "paperwork",
      label: w.tools.paperwork,
      icon: "file-text",
      onselect: async () => {
        AddPaperwork = await lazily(
          w.pages.paperwork,
          import("./AddPaperwork.svelte"),
        );
      },
    },
  ]);
  /** What else a folder offers: under Upload in a wide window, under More in a narrow one. */
  const toolItems = $derived<MenuItem[]>([
    {
      id: "nextcloud",
      label: w.tools.preview,
      icon: "folder",
      onselect: async () => {
        NextcloudPreview = await lazily(
          w.pages.preview,
          import("./NextcloudPreview.svelte"),
        );
      },
    },
    // Where nothing can be added, only a note that is already open can go on.
    ...(closed && !note
      ? []
      : [
          {
            id: "note",
            label: note ? w.tools.resumeNote : w.tools.offlineNote,
            icon: "file-text" as const,
            disabled: !note && !canCreate,
            onselect: () => {
              if (!note && uploadTarget.folder)
                note = { parent: uploadTarget.folder, label: dropLabel };
              editing = true;
            },
          },
        ]),
    {
      id: "bills",
      label: w.tools.bills,
      icon: "search",
      onselect: async () => {
        Bills = await lazily(w.pages.bills, import("./Bills.svelte"));
      },
    },
    {
      id: "requests",
      label: w.tools.requests,
      icon: "upload",
      onselect: async () => {
        Requests = await lazily(w.pages.requests, import("./Requests.svelte"));
      },
    },
    // A household setting: the server refuses anyone else.
    ...(admin
      ? [
          {
            id: "read-scans",
            label: w.tools.scans,
            icon: "search" as const,
            onselect: async () => {
              ReadScans = await lazily(
                w.tools.scans,
                import("./ReadScans.svelte"),
              );
            },
          },
        ]
      : []),
  ]);
  /** Pages of their own are no listing, so they have no list or grid view. */
  const onPage = $derived(
    view.kind === "place" &&
      (view.key === "mounts" || view.key === "paperwork"),
  );
  const moreItems = $derived<MenuItem[]>([
    ...(alone ? places : []).map((place) => ({
      id: `place-${place.key}`,
      label: place.label,
      icon: place.key === currentPlace ? ("check" as const) : place.icon,
      onselect: () => {
        ctx.navigate(place.path);
      },
    })),
    {
      id: "search",
      label: w.tools.search,
      icon: "search",
      onselect: openSearch,
    },
    ...(onPage
      ? []
      : [
          {
            id: "view",
            label: mode === "list" ? w.tools.grid : w.tools.list,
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
            label: w.tools.details,
            icon: "info" as const,
            onselect: () => {
              details = !details;
            },
          },
        ]),
    // The folder's own tools below resume the note already.
    ...(editAction &&
    !toolItems.some(
      (item) => item.label === editAction.label && view.kind === "folder",
    )
      ? [
          {
            id: "edit",
            label: editAction.label,
            icon: "file-text" as const,
            onselect: editAction.onselect,
          },
        ]
      : []),
    ...openWith,
    ...(view.kind === "folder"
      ? toolItems
      : toolItems.filter((item) => item.id === "note" && note && !editAction)),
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
      ctx.toast(w.refused.searching, { kind: "error" });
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
        label={w.tools.openWith}
        {size}
        items={openWith.map((action) => ({ ...action, label: appOf(action) }))}
      />
    {/if}
  {/snippet}

  <div
    class={[
      "layout",
      { details: details && focus !== null, alone: alone && !compact },
    ]}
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
    <section
      class={["main", { past }]}
      bind:this={paneEl}
      onfocusin={({ target }) => {
        if (target instanceof HTMLElement && !target.closest("[popover]"))
          leftAt = target;
      }}
    >
      <header class="bar" hidden={searching !== null}>
        <div class="location">
          {#if canGoBack}
            <!-- The app's bar has its own Back, so here the way to the parent says where it goes. -->
            {const up = $derived(
              !details && typeof ctx.objects.save === "function",
            )}
            <span class="back">
              <IconButton
                label={up ? w.upFolder : w.back}
                icon={up ? "chevron-up" : "chevron-left"}
                onclick={back}
              />
            </span>
          {/if}
          <div class="trail">
            {#if heading.length > 0}
              <Breadcrumbs
                items={heading}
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
          {#if view.kind === "folder" && !closed}
            <MenuButton
              label={w.tools.add}
              icon="plus"
              items={[newFolderItem, newNoteItem, ...uploadItems]}
            />
          {/if}
          <MenuButton label={w.tools.more} icon="more" items={moreItems} />
        {:else}
          {#if closed}
            <MenuButton label={w.tools.more} items={toolItems} />
          {:else if view.kind === "folder"}
            <Button disabled={!canCreate} onclick={startNaming}>
              <Icon name="folder" size="sm" />
              {w.tools.newFolder}
            </Button>
            {#if !crowded}
              <Button disabled={!canCreate} onclick={startNote}>
                <Icon name="file-text" size="sm" />
                {w.tools.newNote}
              </Button>
            {/if}
            <MenuButton
              label={w.tools.upload}
              variant="primary"
              items={[
                ...(crowded ? [newNoteItem] : []),
                ...uploadItems,
                ...toolItems,
              ]}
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
              {w.tools.resumeNote}
            </Button>
          {/if}
          <Toolbar label={w.tools.view}>
            {#if !onPage}
              <span class="switch">
                {#each ["list", "grid"] as const as choice (choice)}
                  <IconButton
                    label={w.tools[choice]}
                    icon={choice}
                    aria-pressed={mode === choice}
                    onclick={() => {
                      show(choice);
                    }}
                  />
                {/each}
              </span>
            {/if}
            <IconButton
              label={w.tools.search}
              icon="search"
              onclick={openSearch}
            />
            {#if view.kind !== "place"}
              <IconButton
                label={w.tools.details}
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
          <input
            bind:this={filePicker}
            type="file"
            multiple
            hidden
            onchange={picked}
          />
          <input
            bind:this={folderPicker}
            type="file"
            webkitdirectory
            hidden
            onchange={picked}
          />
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
            scope={origin === null ? null : (originName ?? t.search.here)}
            scoped={searching.folder !== null}
            onscope={limitSearch}
          />
        </div>
        <div class="search-results">
          <SearchPane
            search={found}
            {formats}
            scope={searching.folder === null
              ? null
              : (originName ?? t.search.here)}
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
        class={["content", { dropping }]}
        hidden={searching !== null}
        {@attach (el: HTMLElement) => folderTarget(el, dropFolder, dropLabel)}
      >
        {#if view.kind === "loading"}
          <div class="center"><Spinner label={w.loading} /></div>
        {:else if view.kind === "failed"}
          <ProblemView problem={view.problem} onretry={retry} />
          {#if view.problem.type === "about:blank"}
            <!-- A problem the client raised has no type that offers a retry. -->
            <div class="center">
              <Button onclick={retry}>{w.tryAgain}</Button>
            </div>
          {/if}
        {:else if view.kind === "place"}
          {#if view.key === "mounts"}
            {#await import("./Mounts.svelte")}
              <div class="center"><Spinner label={w.loading} /></div>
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
              <ProblemView
                problem={toProblem(error, w.unread)}
                onretry={retry}
              />
            {/await}
          {:else if view.key === "paperwork"}
            {#await import("./PaperworkList.svelte")}
              <div class="center"><Spinner label={w.loading} /></div>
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
              <ProblemView
                problem={toProblem(error, w.unread)}
                onretry={retry}
              />
            {/await}
          {:else}
            {#key route.path}
              {#if PlaceList && place}
                <PlaceList
                  {ctx}
                  {place}
                  home={spaces.find((s) => s.kind === "home")?.root}
                  onopen={openEntry}
                />
              {/if}
            {/key}
          {/if}
        {:else}
          {const folder = $derived(view.folder.id)}
          <Items
            {...closed ? { emptyHint: "" } : {}}
            {previews}
            sharing={shared.column ? shared.rows : undefined}
            onvisible={(
              visible: readonly string[],
              order: readonly string[],
            ) => {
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
        {/if}
      </div>
      <div class="foot">
        <!-- It comes after the rows; above them it would push them from under a press. -->
        {#if view.kind === "folder" && searching === null && shared.line}
          <p class="shared-line" data-shared-line>{shared.line}</p>
        {/if}
        <div class={["status", { gathering: gathering !== null }]}>
          {#if view.kind === "folder" && searching === null}
            <p data-summary>{summary}</p>
            {#if gathering}
              <Button
                variant="quiet"
                size="sm"
                onclick={() => gathering?.abort()}
              >
                {w.cancel}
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
      </div>
      <NameDialog
        bind:open={naming}
        title={w.tools.newFolder}
        action={w.dialogs.create}
        initial={w.tools.newFolder}
        submit={newFolder}
      />
      <NameDialog
        bind:open={namingNote}
        title={w.tools.newNote}
        action={w.dialogs.write}
        initial={w.tools.newNote}
        submit={nameNote}
        onclose={() => {
          // Opening after the name dialog is gone lets the editor return focus to its opener.
          if (note?.created) editing = true;
        }}
      />
      <NameDialog
        bind:open={renameOpen}
        title={w.dialogs.rename}
        action={w.dialogs.rename}
        initial={renaming?.name ?? ""}
        submit={rename}
      />
      {#if view.kind === "folder" && MoveDialog}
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
        label={w.actionsFor(
          askedItems.length === 1 && askedItems[0]
            ? labelOf(askedItems[0])
            : undefined,
          askedItems.length,
        )}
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
                <p role="status">{w.unread.saves}</p>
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
                <p role="status">{w.unread.paperwork}</p>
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
                    onclick={async () => {
                      const chosen = {
                        folder: item.id,
                        label: labelOf(item),
                        space: currentSpace,
                      };
                      FolderExport ??= await lazily(
                        w.pages.export,
                        import("./FolderExport.svelte"),
                      );
                      if (FolderExport) exporting = chosen;
                    }}
                  >
                    {w.tools.exportFolder}
                  </Button>
                {/if}
                <FolderDownload
                  {ctx}
                  folder={item}
                  label={labelOf(item)}
                  action={w.tools.download}
                />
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
    <NoteEditor
      bind:this={editor}
      {ctx}
      bind:open={editing}
      {...note}
      {uploadSource}
      discard={() => {
        note = null;
      }}
    />
  {/if}
  {#if ReadScans}
    <ReadScans
      {ctx}
      onclose={() => {
        ReadScans = undefined;
      }}
    />
  {/if}
  {#if Requests}
    <Requests
      {ctx}
      folder={canCreate ? shownFolder : null}
      label={dropLabel}
      {formats}
      onclose={() => {
        Requests = undefined;
      }}
    />
  {/if}
  {#if NextcloudPreview}
    <NextcloudPreview
      {ctx}
      {formats}
      home={spaces.find((s) => s.kind === "home")?.root}
      onclose={() => {
        NextcloudPreview = undefined;
      }}
    />
  {/if}
  {#if FolderExport && exporting}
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
      aria-label={w.previewOf(previewing.name)}
      tabindex="-1"
      onkeydown={onpreviewkey}
      {@attach (el: HTMLElement) => {
        el.focus();
      }}
    >
      <Viewer
        bind:this={preview}
        {ctx}
        id={previewing.id}
        onclose={() => void closePreview()}
      />
    </section>
  {/if}
</div>

<!-- Keep private inputs outside the folder's upload, paste and shortcut handlers. -->
{#if Bills}
  <div
    role="presentation"
    ondragover={(event) => {
      event.preventDefault();
    }}
    ondrop={(event) => {
      event.preventDefault();
    }}
  >
    <Bills
      {ctx}
      onclose={() => {
        Bills = undefined;
      }}
    />
  </div>
{/if}
{#if AddPaperwork}
  <div
    role="presentation"
    ondragover={(event) => {
      event.preventDefault();
    }}
    ondrop={(event) => {
      event.preventDefault();
    }}
  >
    <AddPaperwork
      {ctx}
      {readSpaces}
      {labelOf}
      showHidden={settings.show_hidden}
      {uploadSource}
      onfolder={refreshFolder}
      onclose={() => {
        AddPaperwork = undefined;
      }}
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

  /* Past the lower edge, and scrolled to after the last item. */
  .main.past {
    grid-template-rows: auto auto minmax(calc(var(--space-16) * 1.5), 1fr) 0;
  }

  /* What a person can press or watch there stays in view, and only the sentence goes. */
  .main.past:has(.status :global(:is(.button, .uploads))) {
    grid-template-rows:
      auto auto minmax(calc(var(--space-16) * 1.5), 1fr)
      auto 0;

    .foot {
      display: contents;
    }

    .status {
      grid-row: 4;
    }

    .shared-line {
      grid-row: 5;
    }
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
  @container files (inline-size < 560px) or (inline-size < 35rem) {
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
