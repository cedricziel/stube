<script lang="ts">
  import { keepFresh, LIST_MS } from "./fresh.ts";
  import { FACES, facesAreOn, type FacesHere } from "./faces.ts";
  import { onMount, setContext, tick, untrack } from "svelte";
  import {
    SvelteMap,
    SvelteSet,
    SvelteURLSearchParams,
  } from "svelte/reactivity";
  import type { ModuleContext, Route } from "@stube/sdk";
  import { ProblemError } from "@stube/sdk";
  import {
    Button,
    EmptyState,
    focusedElement,
    Icon,
    itemMenu,
    LineHeights,
    Menu,
    ProblemView,
    RadioGroup,
    Spinner,
    provideUiTexts,
    type Point,
    type UiTexts,
  } from "@stube/ui";
  import Download from "./Download.svelte";
  import FootLine from "./FootLine.svelte";
  import { offersDownload } from "./save-original.ts";
  import Lazy from "./Lazy.svelte";
  import { showInFiles } from "./asset.ts";
  import DayHeading from "./DayHeading.svelte";
  import FilterButton from "./FilterButton.svelte";
  import PhotoLink from "./PhotoLink.svelte";
  import PhotoTile from "./PhotoTile.svelte";
  import {
    between,
    corners,
    estimateMonth,
    layoutMonth,
    nearestInRow,
    neighbour,
    type MonthRows,
  } from "./rows.ts";
  import type { View } from "./mercator.ts";
  import PhotosNav from "./PhotosNav.svelte";
  import Uploads from "./Uploads.svelte";
  import {
    asksToFavourite,
    menuLabel,
    menuOf,
    type DownloadControl,
    type ItemAction,
  } from "./item-actions.ts";
  import SelectionBar from "./SelectionBar.svelte";
  import {
    ACCEPT,
    homeRoot,
    inSessionHousehold,
  } from "./upload-destination.ts";
  import { uploads } from "./uploads.ts";
  import { uploadTexts } from "./texts/upload-en.ts";
  import { provideUploading } from "./upload-context.ts";
  import Viewer from "./Viewer.svelte";
  import {
    ALBUMS_PATH,
    addBlock,
    albumPath,
    canUseAlbums,
    parseAlbumRoute,
    readProblem,
    type AlbumSummary,
  } from "./albums.ts";
  import NewAlbum from "./NewAlbum.svelte";
  import AlbumMenu from "./AlbumMenu.svelte";
  import type { AlbumStep, AskAlbum } from "./album-actions.ts";
  import PhotosSidebar from "./PhotosSidebar.svelte";
  import {
    areaPath,
    isMapRoute,
    MAP_PATH,
    parseAreaRoute,
    parseAssetRoute,
    parsePersonRoute,
    PEOPLE_PATH,
    personPath,
    type Section,
  } from "./routes.ts";
  import { bulkLabels, bulkSummary, writeState } from "./bulk.ts";
  import AddToAlbum from "./AddToAlbum.svelte";
  import { provideCaller } from "./members.ts";
  import { emptyState } from "./empty-state.ts";
  import { photosTexts, translated } from "./texts/index.ts";
  import { leavesView, type StateFlag } from "./state.ts";
  import {
    coverage,
    empty as emptySelection,
    extend,
    has as isSelected,
    prune as pruneSelection,
    SELECTION_CAP,
    toggle as toggleInSelection,
    toggleMonth,
    type Change,
    type Selection,
  } from "./selection.ts";
  import {
    fetchBucketContents,
    dayHead,
    fetchBuckets,
    monthLabel,
    tileId,
    type Shown,
    type TimelineAsset,
    type TimelineBucket,
  } from "./timeline.ts";

  interface MonthState {
    readonly status: "loading" | "ready" | "error";
    readonly items: readonly TimelineAsset[];
    readonly etag: string | null;
    readonly sourceEtag: string | null;
    readonly problem?: ProblemError;
    /** A read over a month that was ready, with the items it had; the tiles stay while it runs. */
    readonly refreshing?: boolean;
    /** The last read failed, but the month list names no newer version: the tiles stay and it is read again. */
    readonly unconfirmed?: boolean;
  }
  /**
   * Whether the grid shows a month's tiles: a ready month, or one read again over what it had. A
   * month that is read for the first time, or again after a failure, shows its spinner or its
   * problem instead; the items such a month keeps are for the viewer.
   */
  const showsTiles = (month: MonthState | undefined): boolean =>
    month?.status === "ready" ||
    (month?.status === "loading" && month.refreshing === true);

  // Fetched beside the timeline rather than with it; see the module's bundle budget.
  const phoneBackups = import("./PhoneBackups.svelte");
  phoneBackups.catch(() => undefined);
  const mountedPhotos = import("./Mounted.svelte");
  mountedPhotos.catch(() => undefined);

  let { ctx, uiTexts }: { ctx: ModuleContext; uiTexts?: UiTexts | undefined } =
    $props();
  // For the shared panels inside, so that the window speaks one language.
  untrack(() => {
    if (uiTexts) provideUiTexts(uiTexts);
  });
  const texts = photosTexts();
  /**
   * The route of the timeline: the last one that was not the Albums, People or Map screen or a single asset. The
   * timeline keeps working from it while either is on top, so it is neither reset nor reloaded.
   */
  let route: Route = $state(
    untrack(() =>
      parseAlbumRoute(ctx.route.path) ||
      parseAssetRoute(ctx.route.path) ||
      ctx.route.path === PEOPLE_PATH ||
      ctx.route.path === MAP_PATH
        ? { path: "/", query: new URLSearchParams() }
        : ctx.route,
    ),
  );
  // Uploads go through the window that opened last; they keep going once it closes.
  untrack(() => {
    uploads.attach({
      api: ctx.api,
      progress: (taskId, state) => {
        ctx.progress(taskId, state);
      },
      words: uploadTexts(),
    });
  });
  /** A link, and a person without a home space, have nowhere to upload to. */
  let canUpload = $state(false);
  provideUploading(() => canUpload);
  let picker: HTMLInputElement | undefined = $state();
  async function checkHome(): Promise<void> {
    if (canUpload || ctx.session.kind === "link") return;
    try {
      const home = await homeRoot(ctx.api, ctx.signal);
      // Read after the home space, so a switch between the two is seen.
      const here = await inSessionHousehold(
        ctx.api,
        ctx.session.householdId,
        ctx.signal,
      );
      // No home space yet is not kept: one given later is taken then.
      if (!here) uploads.usePageHome(null);
      else if (home !== undefined) uploads.usePageHome(home);
      canUpload = home !== undefined;
    } catch (error) {
      // Asked again when the window gets the focus.
      if (!ctx.signal.aborted) console.warn(error);
    }
  }
  /** The dialog brings the ZIP reader along, so it is fetched when it is first asked for. */
  let importLibrary:
    Promise<typeof import("./ImportLibrary.svelte")> | undefined = $state.raw();
  let importing = $state(false);
  function openImport(): void {
    importLibrary ??= import("./ImportLibrary.svelte");
    importLibrary.catch(() => {
      importLibrary = undefined;
      void announce(texts.timeline.importFailed);
    });
    importing = true;
  }
  const carriesFiles = (event: DragEvent): boolean =>
    event.dataTransfer?.types.includes("Files") ?? false;
  /** Without this the browser opens the dropped file in place of the app. */
  function dragOver(event: DragEvent): void {
    if (carriesFiles(event)) event.preventDefault();
  }
  function dropFiles(event: DragEvent): void {
    if (!carriesFiles(event)) return;
    event.preventDefault();
    if (canUpload && !away && assetRoute === null)
      uploads.add([...(event.dataTransfer?.files ?? [])]);
  }
  /** The route on screen. */
  let current: Route = $state(untrack(() => ctx.route));
  provideCaller(untrack(() => ctx.session.accountId));
  /** Whether the member may use albums; a link or a guest has neither the screen nor its way in. */
  const albumsAllowed = untrack(() => canUseAlbums(ctx.session));
  // The Albums screen is a part of its own, so that the window starts without it. It is asked for
  // at once, to be there when it is wanted; a failure is said where it is shown.
  const loadAlbums = (): Promise<typeof import("./Albums.svelte")> =>
    import("./Albums.svelte");
  let albumsPart: typeof import("./Albums.svelte") | undefined = $state.raw();
  if (albumsAllowed)
    loadAlbums().then(
      (part) => (albumsPart = part),
      () => undefined,
    );
  /** What the route asks of the Albums section, `null` outside it and for a session without albums. */
  const albumRoute = $derived(
    albumsAllowed ? parseAlbumRoute(current.path) : null,
  );
  const onAlbums = $derived(albumRoute !== null);
  const onPeople = $derived(albumsAllowed && current.path === PEOPLE_PATH);
  /** Whether another screen lies over the timeline. */
  const onMap = $derived(albumsAllowed && current.path === MAP_PATH);
  const away = $derived(onAlbums || onPeople || onMap);
  /** Whose photos the timeline shows: `null` for all photos, `undefined` for an address of nobody. */
  const person = $derived(albumsAllowed ? parsePersonRoute(route.path) : null);
  /** The area of the map whose photos the timeline shows; `null` and `undefined` as for a person. */
  const area = $derived(albumsAllowed ? parseAreaRoute(route.path) : null);
  /** Whether the timeline has the photos of one person or area, under a title of its own. */
  const narrowed = $derived(person !== null || area !== null);
  /** What the map showed when it was left. */
  let mapView: View | undefined = $state.raw();
  const loadMap = (): Promise<typeof import("./MapView.svelte")> =>
    import("./MapView.svelte");
  const loadAreaHead = (): Promise<typeof import("./AreaHead.svelte")> =>
    import("./AreaHead.svelte");
  /** The person whose page was open last, who takes the focus back on the People screen. */
  let lastPerson: string | null = $state(null);
  $effect(() => {
    if (person) lastPerson = person;
  });
  // The People screen and the title of a person's page come when they are first wanted.
  const loadPeople = (): Promise<typeof import("./People.svelte")> =>
    import("./People.svelte");
  const loadPersonHead = (): Promise<typeof import("./PersonHead.svelte")> =>
    import("./PersonHead.svelte");
  /** Whether People shows the hidden ones too, also after one of them was open. */
  let hiddenPeople = $state(false);
  /** Whether the household lets Stube recognise faces; `null` until that is known. */
  let faces: boolean | null = $state(null);
  /** Whether that was answered, or could not be. */
  let facesAsked = $state(false);
  let faceReads = 0;
  async function checkFaces(): Promise<void> {
    if (!albumsAllowed) return;
    const mine = ++faceReads;
    try {
      const on = await facesAreOn(ctx.api, ctx.signal);
      if (mine !== faceReads) return;
      faces = on;
    } catch {
      // Asked again when the window gets the focus.
    }
    facesAsked = true;
  }
  /** Counts the corrections made in a viewer, after which the page of a person reads them again. */
  let corrected = $state(0);
  /** Whether the photo of a link closes because the page of a person takes its place. */
  let toPerson = false;
  setContext(FACES, {
    get on() {
      return albumsAllowed && faces === true;
    },
    show: (id: string) => {
      // The viewer of this page closes by itself only when the page changes.
      viewerOpen = false;
      toPerson = assetRoute !== null;
      ctx.navigate(personPath(id));
    },
    changed: () => {
      corrected += 1;
      void revalidate();
    },
  } satisfies FacesHere);
  /** What the route asks of the single-asset viewer, `null` outside `/asset`. */
  const assetRoute = $derived(parseAssetRoute(current.path));
  /** Whether the single asset is up; the timeline stays hidden until then. */
  let assetStatus: "loading" | "ready" | "unavailable" | "error" =
    $state("loading");
  /** Counts what may have changed the sidebar's lists: entering or leaving an album, and what the
   * section reports. Stepping through photos moves the path and changes no list. */
  let changes = $state(0);
  const openAlbum = $derived(
    albumRoute?.kind === "detail" ? albumRoute.id : null,
  );
  let countedAlbum: string | null = null;
  $effect(() => {
    if (openAlbum === countedAlbum) return;
    countedAlbum = openAlbum;
    untrack(() => (changes += 1));
  });
  /** What the phone backup line last said; it moves on the Albums tab when a phone needs a look. */
  let phoneStatus: { summary: string; attention: boolean } | undefined =
    $state.raw();
  function tellPhones(status: { summary: string; attention: boolean }): void {
    phoneStatus = status;
  }
  /** The New album dialog of the sidebar, and how many albums it has made. */
  let creating = $state(false);
  let created = $state(0);
  let albumMenu: { ask: AskAlbum } | undefined = $state();
  const askAlbum: AskAlbum = (album, at) => albumMenu?.ask(album, at) ?? false;
  /** What the album the member goes to does once it is open; going elsewhere forgets it. */
  let albumStep: AlbumStep | null = $state.raw(null);
  function takeStep(step: AlbumStep): void {
    albumStep = step;
    if (openAlbum !== step.id) ctx.navigate(albumPath(step.id));
  }
  /** Kept here, as the tabs move from one title line to the other. */
  let albumNews = $state(0);
  /** The tab whose focus waits for a title line that is not there yet. */
  let heldFocus: Section | null = null;
  function selectSection(section: Section): void {
    heldFocus = null;
    // The tabs of the other title line take over, and the chosen one keeps the focus.
    if (focusedElement()?.closest("nav[data-photos-sections]")) {
      // The line of another screen comes with it, and it may still be on its way.
      if (section !== "timeline") heldFocus = section;
      void tick().then(() => {
        focusSection(section);
      });
    }
    if (section === "albums") ctx.navigate(ALBUMS_PATH);
    else if (section === "people") ctx.navigate(PEOPLE_PATH);
    else if (section === "map") ctx.navigate(MAP_PATH);
    else
      ctx.navigate(
        timelineQuery ? `${timelinePath}?${timelineQuery}` : timelinePath,
      );
  }

  const focusSection = (section: string): void => {
    page
      ?.querySelector<HTMLElement>(
        `nav[data-photos-sections] [data-section='${section}']`,
      )
      ?.focus();
  };

  /** Somebody who has moved on meanwhile keeps their place. */
  function tabsShown(): void {
    const held = heldFocus;
    heldFocus = null;
    const at = focusedElement();
    if (held && (!at || at === document.body)) focusSection(held);
  }

  /** The timeline's own query, which the Timeline tab goes back to. */
  const timelineQuery = $derived(route.query.toString());
  const timelinePath = $derived(
    parsePersonRoute(route.path) === null && !isMapRoute(route.path)
      ? route.path
      : "/",
  );
  /** Whether the timeline has been read; a visit that starts on Albums leaves it for later. */
  let timelineStarted = false;
  let buckets: readonly TimelineBucket[] = $state([]);
  let contents: Record<string, MonthState> = $state({});
  let listEtag: string | null = $state(null);
  let loading = $state(true);
  let problem: ProblemError | null = $state(null);
  let activeIndex = $state(0);
  let activeAssetId: string | null = $state(null);
  let viewerOpen = $state(false);
  /** What a change that closed the viewer did, for the member who cannot see the viewer any more. */
  let announcement = $state("");
  $effect(() => {
    if (viewerOpen) announcement = "";
  });
  /** The same message twice in a row still changes the text, so it is said again. */
  async function announce(message: string): Promise<void> {
    announcement = "";
    await tick();
    announcement = message;
  }
  /** Select mode: the tiles toggle into the selection instead of opening the viewer. */
  let selecting = $state(false);
  let selection: Selection = $state.raw(emptySelection);
  let announcedCount = 0;
  // The count is said whenever it changes while selecting, in the page's one status region. Leaving
  // select mode says it once itself (see `leaveSelecting`), so a selection that goes with it, or a
  // prune outside select mode, adds nothing.
  $effect(() => {
    if (!selecting) return;
    const size = selection.ids.size;
    if (size === announcedCount) return;
    announcedCount = size;
    void announce(texts.selection.count(size));
  });
  // What the grid no longer holds leaves the selection. A month whose read failed in a way that may
  // pass keeps its items (see `keepsItems`), so its tiles stay selected; one that is gone or not
  // allowed keeps none.
  $effect(() => {
    if (selection.ids.size === 0) return;
    const held = new Set(
      buckets.flatMap((bucket) =>
        (contents[bucket.key]?.items ?? []).map((item) => item.id),
      ),
    );
    selection = pruneSelection(selection, held);
  });
  function choose(change: Change): void {
    if (change.refused) void announce(texts.selection.cap(SELECTION_CAP));
    else selection = change.selection;
  }
  // A range or a month waits for the months it covers; the grid is busy meanwhile. Every action that
  // changes what is selected takes the next `intent`, so one that waited and finds it has been
  // overtaken applies nothing.
  let ranging = $state(false);
  let intent = 0;
  function overtake(): number {
    ranging = false;
    return ++intent;
  }
  function toggleTile(id: string): void {
    overtake();
    choose(toggleInSelection(selection, id));
  }
  /**
   * Every way out of select mode: Esc, the toggle and a view change say "0 selected" once, even from
   * an empty selection. A bulk write that ends the mode by using up the selection says what it did
   * instead (`announceExit` false), so its summary is the last word.
   */
  function leaveSelecting(announceExit = true, toToggle = false): void {
    const wasSelecting = selecting;
    selecting = false;
    selection = emptySelection;
    announcedCount = 0;
    overtake();
    // A control that went with the mode may have held the focus; the grid takes it.
    void tick().then(() => {
      if (toToggle) selectToggle?.querySelector("button")?.focus();
      const active = document.activeElement;
      if (!active || active === document.body) viewport?.focus();
    });
    if (wasSelecting && announceExit) void announce(texts.selection.count(0));
  }

  let selectToggle: HTMLElement | undefined = $state();
  let downloadButton: DownloadControl | undefined = $state();
  /** What can be done with `assets`: the selection, or `one` photo by its menu. */
  function actionsOn(
    assets: readonly TimelineAsset[],
    one?: string,
  ): ItemAction[] {
    if (assets.length === 0) return [];
    const labels = bulkLabels(assets, view);
    const hint = one === undefined ? {} : { hint: "F" };
    return [
      ...(albumsAllowed
        ? [
            {
              id: "add",
              label: texts.selection.addToAlbum,
              keep: true,
              disabled: bulkBusy,
              onselect: () => {
                openAdd(one);
              },
            },
          ]
        : []),
      ...(members
        ? [
            {
              id: "favourite",
              label: texts.selection.actions[labels.favourite],
              loading: bulkBusy,
              ...hint,
              onselect: () =>
                void bulk("favourite", labels.favourite === "Favourite", one),
            },
          ]
        : []),
      ...(members && labels.archived
        ? [
            {
              id: "archive",
              label: texts.selection.actions[labels.archived],
              loading: bulkBusy,
              onselect: () =>
                void bulk("archived", labels.archived === "Archive", one),
            },
          ]
        : []),
      ...(person
        ? [
            {
              id: "not-them",
              label: texts.selection.notThisPerson,
              keep: true,
              disabled: bulkBusy,
              onselect: () => {
                notThem = {
                  person,
                  assets: assets.map(({ id }) => id),
                  one: one !== undefined,
                };
                askingNotThem = true;
              },
            },
          ]
        : []),
    ];
  }
  /** The photos that show somebody else, as they were when the member said so. */
  let notThem: {
    readonly person: string;
    readonly assets: readonly string[];
    readonly one: boolean;
  } | null = $state.raw(null);
  let askingNotThem = $state(false);
  const loadNotThem = (): Promise<typeof import("./NotThisPerson.svelte")> =>
    import("./NotThisPerson.svelte");
  const selectionActions = $derived.by((): ItemAction[] => {
    const current = activeBucket;
    const covered = current && coverage(selection, monthIdsOf(current));
    return [
      ...actionsOn(chosen),
      ...(current
        ? [
            {
              id: "month",
              label: texts.selection.month(
                monthLabel(current.key, texts.locale),
              ),
              pressed:
                covered === "all"
                  ? ("true" as const)
                  : covered === "some"
                    ? ("mixed" as const)
                    : ("false" as const),
              onselect: () => void selectMonth(current),
            },
          ]
        : []),
    ];
  });

  /** The album picker is open for `addIds`, the selection as it was when the member asked. */
  let adding = $state(false);
  let addIds: readonly string[] = $state.raw([]);
  /** `addIds` is one item from its menu: a selection beside it is not what is added. */
  let addingOne = false;
  function openAdd(one?: string): void {
    const ids = one === undefined ? [...selection.ids] : [one];
    if (bulkBusy || ids.length === 0) return;
    const block = addBlock(ids.length, texts);
    if (block !== null) {
      void announce(block);
      return;
    }
    addIds = ids;
    addingOne = one !== undefined;
    adding = true;
  }
  // The picker answers for the selection it was opened with, on the screen it was opened on. Once
  // either has gone, so has the picker; an answer that comes later finds it closed and is dropped.
  $effect(() => {
    if (!adding) return;
    const same =
      !away &&
      (addingOne ||
        (selecting &&
          selection.ids.size === addIds.length &&
          addIds.every((id) => selection.ids.has(id))));
    if (!same) adding = false;
  });
  // A picker that closed without an add that worked asked its dialog to hand focus back to the
  // button that opened it. When that button has gone with the selection, or the screen, the focus
  // fell to the page: it goes to the grid, or to the Albums heading, unless the member has put it
  // somewhere on purpose. The dialog's own return has run by the time this looks.
  let wasAdding = false;
  $effect(() => {
    const now = adding;
    if (wasAdding && !now) void focusAfterPicker();
    wasAdding = now;
  });
  /** The titles of the screens that lie over the timeline. */
  const HEADINGS =
    "[data-albums-heading], [data-people-heading], [data-map-heading]";
  async function focusAfterPicker(): Promise<void> {
    await tick();
    await new Promise((resolve) => setTimeout(resolve, 0));
    if (ctx.signal.aborted) return;
    const active = document.activeElement;
    if (active && active !== document.body) return;
    if (away) page?.querySelector<HTMLElement>(HEADINGS)?.focus();
    else viewport?.focus();
  }
  /** Why an action on the choice did not work, shown while the choice is still the one it left. */
  let unfinished: { readonly of: Selection; readonly message: string } | null =
    $state.raw(null);
  /**
   * The picker has closed on an add that worked: what the album did not take stays picked, else
   * select mode ends and the host shows the news.
   */
  function addDone(message: string, failed: readonly string[]): void {
    const kept = new Set(failed.filter((id) => selection.ids.has(id)));
    if (addingOne || kept.size === 0) {
      if (!addingOne) leaveSelecting(false);
      ctx.toast(message);
      return;
    }
    overtake();
    // The summary is the news: the count that follows from it is not said over it.
    announcedCount = kept.size;
    selection = { ids: kept, anchor: null, base: kept };
    unfinished = { of: selection, message };
    void announce(message);
  }

  // The actions on the selection: one write at a time, for the assets as the grid shows them.
  let bulkBusy = $state(false);
  let bulkRun = 0;
  const loadedItems = $derived(
    buckets.flatMap((bucket) => contents[bucket.key]?.items ?? []),
  );

  /** One stop of the timeline's walk: an asset, or a month that had not been read. */
  type Stop = { readonly id: string } | { readonly month: string };
  /**
   * The timeline in order as it stands, taken before a write that may take tiles out of the view: the
   * assets of every month whose tiles are shown (a month read again included, see `showsTiles`) and
   * one marker for each month that shows none, a first read or one that failed.
   */
  function walkOfTimeline(): Stop[] {
    return buckets.flatMap((bucket): Stop[] => {
      const month = contents[bucket.key];
      return showsTiles(month)
        ? (month?.items ?? []).map((asset) => ({ id: asset.id }))
        : [{ month: bucket.key }];
    });
  }
  /** Whether a month the grid holds, even one being read again, still lists the asset. */
  const holds = (id: string): boolean =>
    loadedItems.some((item) => item.id === id);
  /**
   * The nearest asset to `from` that the write left in place: the next one in the walk, else the
   * previous one. A month that had not been read is read on the way, and its first asset counts going
   * forward and its last going back.
   */
  async function nearestRemaining(
    walk: readonly Stop[],
    from: string,
    sent: ReadonlySet<string>,
    still: () => boolean,
  ): Promise<string | undefined> {
    const at = walk.findIndex((stop) => "id" in stop && stop.id === from);
    if (at < 0) return undefined;
    const forward = walk.slice(at + 1);
    const back = walk.slice(0, at).reverse();
    for (const [stops, last] of [
      [forward, false],
      [back, true],
    ] as const) {
      for (const stop of stops) {
        if ("id" in stop) {
          if (!sent.has(stop.id) && holds(stop.id)) return stop.id;
          continue;
        }
        const bucket = buckets.find(
          (candidate) => candidate.key === stop.month,
        );
        if (!bucket) continue;
        await loadMonth(bucket);
        if (!still()) return undefined;
        const kept = (contents[bucket.key]?.items ?? []).filter(
          (item) => !sent.has(item.id),
        );
        const pick = last ? kept[kept.length - 1] : kept[0];
        if (pick) return pick.id;
      }
    }
    return undefined;
  }
  /**
   * After tiles left the view: when the write took the tile the member is on, that tile becomes the
   * nearest one it left in place (see `nearestRemaining`) and the focus is in the grid, or on the
   * view's radio when the view has no months. The tile counts as taken only when the write sent it and
   * no month lists it any more; a month that is being read again still holds its items. It starts
   * from where the member is now, so a move they made meanwhile is not undone. It runs only while
   * nothing newer happened and the member's focus is still where the write left it: on the action,
   * the grid or nowhere.
   */
  async function settleAfterRemoval(
    walk: readonly Stop[],
    sent: ReadonlySet<string>,
    still: () => boolean,
  ): Promise<void> {
    await tick();
    if (!still()) return;
    // A move the member makes while a month is read starts the search again from there.
    for (let attempt = 0; attempt < 3; attempt += 1) {
      const subject = activeAssetId;
      if (subject === null || !sent.has(subject) || holds(subject)) break;
      const pick = await nearestRemaining(walk, subject, sent, still);
      if (!still()) return;
      if (activeAssetId !== subject) continue;
      activeAssetId = pick ?? null;
      const index = pick === undefined ? -1 : monthIndexOf(pick);
      if (index >= 0) activeIndex = index;
      break;
    }
    // Only a view without months is empty: months that are loading or failed are not.
    if (buckets.length > 0) {
      viewport?.focus();
      await tick();
      revealActive();
    } else viewControl()?.focus();
  }

  /**
   * Writes one flag of the selected assets in one request. Only what was sent leaves the selection
   * when it is done, so a choice made meanwhile stays; a failure changes nothing but the status.
   */
  async function bulk(
    flag: StateFlag,
    value: boolean,
    one?: string,
  ): Promise<void> {
    // A write shows its result in words, except a heart, which shows on its tile.
    const ids = one === undefined ? [...selection.ids] : [one];
    if (bulkBusy || ids.length === 0) return;
    unfinished = null;
    const started = generation;
    // A newer write takes the run: what an older one still has to do after its answer is not done.
    const run = ++bulkRun;
    const origin = focusedElement();
    const current = () =>
      !ctx.signal.aborted && started === generation && run === bulkRun;
    // Tiles that leave the view are replaced under the member by the nearest one that stays.
    const leaving = leavesView(view, { flag, value });
    const sent = new Set(ids);
    const walk = leaving ? walkOfTimeline() : [];
    // What the member chooses from here on is newer than this write; its own cleanup is not.
    const baseline = intent;
    let own = 0;
    bulkBusy = true;
    const counts = await writeState(
      ctx.api,
      ids,
      flag,
      value,
      ctx.signal,
      texts,
    );
    if ("failed" in counts) {
      if (!current()) return;
      bulkBusy = false;
      // Without select mode there is no bar to say it under.
      if (one !== undefined || !selecting)
        ctx.toast(counts.failed, { kind: "error" });
      else {
        unfinished = { of: selection, message: counts.failed };
        void announce(counts.failed);
      }
      return;
    }
    if (!current()) return;
    bulkBusy = false;
    if (selecting && one === undefined) {
      const before = intent;
      const left = pruneSelection(
        selection,
        new Set([...selection.ids].filter((id) => !sent.has(id))),
      );
      overtake();
      if (left.ids.size === 0) leaveSelecting(false);
      else {
        // The summary is the news: the count that follows from it is not said over it.
        announcedCount = left.ids.size;
        selection = left;
      }
      own = intent - before;
    }
    const summary = bulkSummary(
      flag,
      value,
      counts.updated,
      counts.missing,
      texts,
    );
    if (one === undefined || flag === "archived") ctx.toast(summary);
    else void announce(summary);
    await revalidate();
    if (!leaving) return;
    const still = (): boolean => {
      const focus = focusedElement();
      return (
        current() &&
        intent - own === baseline &&
        !viewerOpen &&
        (focus === null ||
          focus === document.body ||
          focus === origin ||
          focus === viewport)
      );
    };
    await settleAfterRemoval(walk, sent, still);
  }
  const monthIdsOf = (bucket: TimelineBucket): string[] =>
    (contents[bucket.key]?.items ?? []).map((item) => item.id);
  const monthIndexOf = (id: string): number =>
    buckets.findIndex((bucket) =>
      contents[bucket.key]?.items.some((item) => item.id === id),
    );
  /** A month the grid shows has what a range needs. */
  const usable = (bucket: TimelineBucket): boolean =>
    showsTiles(contents[bucket.key]);
  /**
   * Reads the months that have no items to use. "stale" means the view or a newer action replaced
   * this one meanwhile, so its answer is dropped; "failed" that a month could not be read.
   */
  async function ensureMonths(
    covered: readonly TimelineBucket[],
    mine: number,
  ): Promise<"ok" | "failed" | "stale"> {
    const needed = covered.filter((bucket) => !usable(bucket));
    if (needed.length === 0) return "ok";
    const started = generation;
    ranging = true;
    try {
      await Promise.all(needed.map((bucket) => loadMonth(bucket)));
    } finally {
      if (intent === mine) ranging = false;
    }
    if (started !== generation || intent !== mine) return "stale";
    return covered.every(usable) ? "ok" : "failed";
  }
  /**
   * Selects from the anchor to the asset, reading the months in between that are not loaded yet.
   * The anchor is the one at the start (or `from`, where there was none), so a range that was slow
   * is the one the member asked for, or nothing.
   */
  async function selectRange(
    targetId: string,
    from: string | null = null,
  ): Promise<void> {
    const mine = overtake();
    const anchor = from ?? selection.anchor;
    const span = () => {
      const first = anchor === null ? -1 : monthIndexOf(anchor);
      const last = monthIndexOf(targetId);
      return first < 0 || last < 0
        ? []
        : buckets.slice(Math.min(first, last), Math.max(first, last) + 1);
    };
    const outcome = await ensureMonths(span(), mine);
    if (outcome === "stale") return;
    if (outcome === "failed") {
      void announce(texts.timeline.monthsUnread);
      return;
    }
    const ordered = span().flatMap(monthIdsOf);
    choose(
      extend(
        selection,
        ordered.length > 0 ? ordered : [targetId],
        targetId,
        anchor,
      ),
    );
  }
  async function selectMonth(bucket: TimelineBucket): Promise<void> {
    const mine = overtake();
    if (coverage(selection, monthIdsOf(bucket)) !== "all") {
      const outcome = await ensureMonths([bucket], mine);
      if (outcome === "stale") return;
      if (outcome === "failed") {
        void announce(texts.timeline.monthsUnread);
        return;
      }
    }
    choose(toggleMonth(selection, monthIdsOf(bucket)));
  }
  let scrollTop = $state(0);
  let viewportHeight = $state(0);
  let viewportWidth = $state(0);
  /** The padding either side of the tiles, which the square tiles of a phone do not use. */
  let viewportInset = $state(0);
  /** Whether the page is narrow enough (720 px) for the scrubber to be a rail beside the grid. */
  let pageWidth = $state(0);
  const compact = $derived(pageWidth > 0 && pageWidth <= 720);
  /** Where the word Upload does not fit beside the filter, its icon stands for it. A translation is longer. */
  const slim = $derived(
    pageWidth > 0 && pageWidth < (translated() ? 440 : 390),
  );
  /** On a phone Select is an icon, before Upload becomes one. */
  const close = $derived(slim || (pageWidth > 0 && pageWidth < 420));
  /** `--space-16`, which the row height is counted in. */
  let spaceUnit = $state(64);
  let viewport: HTMLDivElement | undefined = $state();

  const view = $derived(
    person !== null
      ? "person"
      : area !== null
        ? "area"
        : (route.query.get("view") ?? "timeline"),
  );
  /** What the requests ask for. */
  const shown: Shown = $derived(
    person ? { person } : area ? { bbox: area } : view,
  );
  /** The selected assets as the grid shows them. */
  const chosen = $derived(
    loadedItems.filter((item) => selection.ids.has(item.id)),
  );
  const favourites = $derived(view === "favourites");
  const archive = $derived(view === "archive");
  /** The view filter lists the caller's own favourites, which a share link has none of. */
  const members = $derived(ctx.session.kind !== "link");
  const KINDS: readonly { value: string; label: string }[] = (
    ["all", "photo", "video"] as const
  ).map((value) => ({ value, label: texts.timeline.kinds[value] }));
  let filterButton: { button(): HTMLElement | null | undefined } | undefined =
    $state();
  /** The media type the route filters by; anything but a video or photo means every kind. */
  const mediaKind = $derived.by(() => {
    const raw = route.query.get("kind");
    return raw === "video" || raw === "photo" ? raw : "all";
  });
  /** What the requests carry: no `kind` for every kind, never a value the route holds unchecked. */
  const kind = $derived(mediaKind === "all" ? null : mediaKind);
  const emptyText = $derived(emptyState(view, mediaKind, texts));

  function showKind(next: string): void {
    const query = new SvelteURLSearchParams(route.query);
    if (next === "photo" || next === "video") query.set("kind", next);
    else query.delete("kind");
    const text = query.toString();
    ctx.navigate(text ? `${timelinePath}?${text}` : timelinePath);
  }

  function showView(next: string): void {
    const query = new SvelteURLSearchParams(route.query);
    if (next === "favourites" || next === "archive") query.set("view", next);
    else query.delete("view");
    const text = query.toString();
    ctx.navigate(text ? `${timelinePath}?${text}` : timelinePath);
  }

  /** One row of pills stands for the view and the media type where there is no sidebar. */
  function showFilter(next: string): void {
    const query = new SvelteURLSearchParams(route.query);
    query.delete("view");
    query.delete("kind");
    if (next === "favourites" || next === "archive") query.set("view", next);
    else if (next !== "all") query.set("kind", next);
    const text = query.toString();
    ctx.navigate(text ? `${timelinePath}?${text}` : timelinePath);
  }

  const placeTitle = $derived(
    favourites
      ? texts.sidebar.favourites
      : archive
        ? texts.sidebar.archive
        : texts.nav.timeline,
  );

  /** Where the focus goes when the grid has gone: the sidebar's current view, or the filter button. */
  const viewControl = (): HTMLElement | null =>
    (compact
      ? filterButton?.button()
      : page?.querySelector<HTMLElement>(
          "nav[data-photos-sections] [aria-current='page']",
        )) ?? null;

  let hadBuckets = false;
  // With nothing left to show there is no viewer and the grid is gone, so a focus the page just
  // lost goes to the view filter instead of the document.
  $effect(() => {
    const some = buckets.length > 0;
    if (some) {
      hadBuckets = true;
      return;
    }
    if (!hadBuckets) return;
    hadBuckets = false;
    viewerOpen = false;
    void tick().then(() => {
      const active = document.activeElement;
      if (!active || active === document.body) viewControl()?.focus();
    });
  });
  const activeBucket = $derived(buckets[activeIndex]);
  /** A line of body text in px; 0 until it is measured. */
  let line = $state(0);
  /** The height of a day's and of a month's title, which is a tenth larger than body text. */
  const heading = $derived(dayHead(spaceUnit, line));
  const rowOptions = $derived({
    // A scroller that measures nothing yet is laid out as a narrow one.
    width: viewportWidth > viewportInset ? viewportWidth - viewportInset : 320,
    target: spaceUnit * 2.75,
    gap: spaceUnit / 16,
    heading,
    square: compact,
  });
  /** How wide the title of a month with the longest name is in px; 0 until it is measured. */
  let longestMonth = $state(0);
  /** Every title is short when one could be too long, the box to select the month beside it. */
  const monthStyle = $derived(
    longestMonth > rowOptions.width - (selecting ? spaceUnit * 0.625 : 0)
      ? "short"
      : "long",
  );
  /** What stands above a month's rows: its title line. */
  const monthHead = $derived(heading);
  // A month's rows are worked out once for its items at one width; the map lets them go with it.
  const rowsFor = $derived.by(() => {
    const options = rowOptions;
    const made = new WeakMap<readonly TimelineAsset[], MonthRows>();
    return (items: readonly TimelineAsset[]): MonthRows => {
      let rows = made.get(items);
      if (!rows) made.set(items, (rows = layoutMonth(items, options)));
      return rows;
    };
  });
  const monthLayouts = $derived.by(() => {
    let top = 0;
    return buckets.map((bucket) => {
      const items = contents[bucket.key]?.items;
      const rows = items?.length ? rowsFor(items) : null;
      const body = rows ? rows.height : estimateMonth(bucket.count, rowOptions);
      const layout = { bucket, rows, top, height: monthHead + body };
      top += layout.height;
      return layout;
    });
  });
  type MonthLayout = (typeof monthLayouts)[number];

  /** Where a photo stands within its month, from the month's top. */
  const within = (layout: MonthLayout, offset: number): number =>
    monthHead + (layout.rows?.boxes[offset]?.top ?? 0);

  // The scroll stays on what is shown when the rows move: a resize, or a month above or around the
  // member getting its real height. A change of the viewport's height alone moves no month, so it
  // only reveals a tile that fell out.
  let laidOut:
    { width: number; height: number; layouts: typeof monthLayouts } | undefined;
  /** Set while a re-read keeps the member's place by the photo itself. */
  let keeping = false;
  $effect(() => {
    const now = {
      width: rowOptions.width,
      height: viewportHeight,
      layouts: monthLayouts,
    };
    const before = laidOut;
    laidOut = now;
    if (!before) return;
    untrack(() => {
      const node = viewport;
      if (!node || keeping) return;
      const resized =
        before.width !== now.width || before.height !== now.height;
      const held = gridActive && before.layouts[gridActive.monthIndex];
      const box = gridActive && held?.rows?.boxes[gridActive.offset];
      if (resized && gridActive && held && box) {
        const top = held.top + within(held, gridActive.offset);
        if (top < scrollTop + before.height && top + box.height > scrollTop) {
          void tick().then(revealActive);
          return;
        }
      }
      const earlier = before.layouts.find(
        (layout) =>
          scrollTop >= layout.top && scrollTop < layout.top + layout.height,
      );
      const layout =
        earlier &&
        now.layouts.find((each) => each.bucket.key === earlier.bucket.key);
      if (!earlier || !layout) return;
      const offset = scrollTop - earlier.top;
      let next = layout.top + offset;
      if (
        earlier.rows &&
        layout.rows &&
        earlier.rows !== layout.rows &&
        offset > monthHead
      ) {
        // By the first photo still on screen, which keeps its place on it.
        const { first } = between(
          earlier.rows.boxes,
          offset - monthHead,
          Infinity,
        );
        const from = earlier.rows.boxes[first];
        const to = layout.rows.boxes[first];
        if (from && to) next += to.top - from.top;
      } else if (earlier.height !== layout.height && offset > monthHead) {
        next = layout.top + (offset / earlier.height) * layout.height;
      }
      if (Math.abs(next - scrollTop) < 1) return;
      const jumped = jumpedTo !== null && Math.abs(scrollTop - jumpedTo) < 1;
      node.scrollTop = next;
      scrollTop = next;
      if (jumped) jumpedTo = node.scrollTop;
    });
  });

  // The grid walks the tiles it shows (see `showsTiles`). The viewer also walks the items a month
  // holds while it is read again or failed in a way that may pass: a failed read removes nothing.
  // A month keeps no items when the failure says it is gone or not allowed (see `keepsItems`).
  const entriesOf = (included: (month: MonthState | undefined) => boolean) =>
    buckets.flatMap((bucket, monthIndex) => {
      const month = contents[bucket.key];
      return month && included(month)
        ? month.items.map((asset, offset) => ({ asset, monthIndex, offset }))
        : [];
    });
  const gridEntries = $derived(entriesOf(showsTiles));
  const viewerEntries = $derived(entriesOf(() => true));
  const viewerAssets = $derived(viewerEntries.map((entry) => entry.asset));
  const gridActiveIndex = $derived(
    gridEntries.findIndex((entry) => entry.asset.id === activeAssetId),
  );
  const gridActive = $derived(gridEntries[gridActiveIndex]);
  const activeEntry = $derived(
    viewerEntries.find((entry) => entry.asset.id === activeAssetId),
  );
  const activeTileId = $derived.by(() => {
    const layout = gridActive && monthLayouts[gridActive.monthIndex];
    if (!gridActive || !layout || !showsTiles(contents[layout.bucket.key]))
      return undefined;
    const { firstItem, lastItem } = itemWindow(layout);
    return gridActive.offset >= firstItem && gridActive.offset < lastItem
      ? tileId(gridActive.asset)
      : undefined;
  });

  // While the viewer is open the grid does not scroll, but the arrows walk months; later reads
  // and the reveal on close follow the month the viewer is in.
  $effect(() => {
    if (viewerOpen && activeEntry) activeIndex = activeEntry.monthIndex;
  });

  // Everything read for one view belongs to one generation. Switching views starts the next one,
  // aborts what is running and drops what waits, so an answer for the view left behind can not
  // land on the one now shown.
  let generation = 0;
  let loads = new AbortController();
  const combine = () => AbortSignal.any([ctx.signal, loads.signal]);
  let loadSignal = combine();

  const pending: {
    bucket: TimelineBucket;
    previous: MonthState | undefined;
    shown: Shown;
    generation: number;
    signal: AbortSignal;
    request?: Promise<void>;
    resolve: () => void;
  }[] = [];
  const inFlight = new SvelteMap<string, Promise<void>>();
  /** The one forced read per month that waits for the read in flight. */
  const refetching = new SvelteMap<string, Promise<void>>();
  const failedThumbnails = new SvelteSet<string>();
  let activeRequests = 0;

  function discardLoads(): void {
    generation += 1;
    loads.abort();
    loads = new AbortController();
    loadSignal = combine();
    inFlight.clear();
    refetching.clear();
    for (const job of pending.splice(0)) job.resolve();
  }

  $effect(() => {
    const node = viewport;
    if (!node) return;
    const measure = () => {
      // A hidden scroller (display: none, a minimised window) measures nothing; keep the last layout.
      if (node.clientWidth === 0) return;
      viewportHeight = node.clientHeight;
      viewportWidth = node.clientWidth;
      const style = getComputedStyle(node);
      viewportInset =
        (Number.parseFloat(style.paddingLeft) || 0) +
        (Number.parseFloat(style.paddingRight) || 0);
    };
    measure();
    // A viewport that mounts later (after a view switch) is where it is, not where the last one was.
    scrollTop = node.scrollTop;
    window.addEventListener("resize", measure);
    const observer =
      typeof ResizeObserver === "undefined"
        ? null
        : new ResizeObserver(measure);
    observer?.observe(node);
    return () => {
      window.removeEventListener("resize", measure);
      observer?.disconnect();
    };
  });

  /**
   * Whether a month, or the list of them, whose read failed keeps what it had: a failure that may pass (the network,
   * a server error, a timeout, rate limiting) removes nothing; any other answer, such as not found
   * or forbidden, says the month is gone or not allowed any more.
   */
  function keepsItems(error: unknown): boolean {
    if (!(error instanceof ProblemError)) return true;
    return error.status >= 500 || error.status === 408 || error.status === 429;
  }

  function pump(): void {
    while (activeRequests < 3 && pending.length > 0) {
      const job = pending.shift();
      if (!job) return;
      activeRequests += 1;
      void fetchBucketContents(
        ctx.api,
        job.bucket,
        job.shown,
        kind,
        job.previous?.etag ?? null,
        job.signal,
        texts.timeline.loadFailed,
      )
        .then((response) => {
          if (job.generation !== generation) return;
          const current = contents[job.bucket.key];
          if (response.unchanged) {
            contents = {
              ...contents,
              [job.bucket.key]: {
                status: "ready",
                items: job.previous?.items ?? [],
                etag: response.etag ?? job.previous?.etag ?? job.bucket.etag,
                sourceEtag: job.bucket.etag,
              },
            };
          } else {
            contents = {
              ...contents,
              [job.bucket.key]: {
                status: "ready",
                items: response.value ?? [],
                etag: response.etag ?? job.bucket.etag,
                sourceEtag: job.bucket.etag,
              },
            };
          }
          if (current?.problem) problem = null;
        })
        .catch((error: unknown) => {
          if (ctx.signal.aborted || job.generation !== generation) return;
          const failure = readProblem(error, texts.timeline.monthFailed);
          const keep = keepsItems(error);
          if (
            keep &&
            job.previous?.status === "ready" &&
            job.previous.sourceEtag === job.bucket.etag
          ) {
            contents = {
              ...contents,
              [job.bucket.key]: { ...job.previous, unconfirmed: true },
            };
            return;
          }
          contents = {
            ...contents,
            [job.bucket.key]: {
              status: "error",
              items: keep ? (job.previous?.items ?? []) : [],
              etag: keep ? (job.previous?.etag ?? null) : null,
              sourceEtag: keep ? (job.previous?.sourceEtag ?? null) : null,
              problem: failure,
            },
          };
        })
        .finally(() => {
          activeRequests -= 1;
          if (inFlight.get(job.bucket.key) === job.request)
            inFlight.delete(job.bucket.key);
          job.resolve();
          pump();
        });
    }
  }

  /** A `quiet` load of a month in error keeps the problem and its Retry up while it reads. */
  function loadMonth(
    bucket: TimelineBucket,
    force = false,
    quiet = false,
  ): Promise<void> {
    const current = contents[bucket.key];
    if (
      !force &&
      current?.status === "ready" &&
      !current.unconfirmed &&
      current.sourceEtag === bucket.etag
    )
      return Promise.resolve();
    const running = inFlight.get(bucket.key);
    if (running) {
      if (!force) return running;
      // A read that began before the change this load follows may answer with the old data, so a
      // forced load waits for it and reads again; those that wait share the one read after it.
      let after = refetching.get(bucket.key);
      if (!after) {
        const key = bucket.key;
        const started = generation;
        after = running.then(() => {
          if (started !== generation) return;
          refetching.delete(key);
          const latest = buckets.find((candidate) => candidate.key === key);
          return latest ? loadMonth(latest, true) : Promise.resolve();
        });
        refetching.set(key, after);
      }
      return after;
    }

    if (!(quiet && current?.status === "error"))
      contents = {
        ...contents,
        [bucket.key]: {
          status: "loading",
          refreshing: current?.status === "ready",
          items: current?.items ?? [],
          etag: current?.etag ?? null,
          sourceEtag: current?.sourceEtag ?? null,
        },
      };
    let settle!: () => void;
    const request = new Promise<void>((resolve) => {
      settle = resolve;
    });
    pending.push({
      bucket,
      previous: current,
      shown,
      generation,
      signal: loadSignal,
      request,
      resolve: settle,
    });
    inFlight.set(bucket.key, request);
    pump();
    return request;
  }

  const around = (index: number): readonly TimelineBucket[] =>
    buckets.slice(Math.max(0, index - 1), index + 2);

  async function loadAround(
    index: number,
    force = false,
    quiet = false,
  ): Promise<void> {
    await Promise.all(
      around(index).map((bucket) => loadMonth(bucket, force, quiet)),
    );
  }

  /** The months the grid and the viewer need that could not be read. */
  const failedMonths = (): boolean =>
    [
      ...around(activeIndex),
      activeEntry ? buckets[activeEntry.monthIndex] : undefined,
    ].some((bucket) => {
      const month = bucket && contents[bucket.key];
      return month?.status === "error" || month?.unconfirmed === true;
    });

  /** Reads the month list; false when the view changed meanwhile, so the answer was dropped. */
  async function refreshList(): Promise<boolean> {
    if (person === undefined || area === undefined) {
      loading = false;
      return false;
    }
    const started = generation;
    try {
      const response = await fetchBuckets(
        ctx.api,
        shown,
        kind,
        listEtag,
        loadSignal,
        texts.timeline.loadFailed,
      );
      if (started !== generation) return false;
      if (response.unchanged) return true;
      buckets = response.value ?? [];
      listEtag = response.etag;
      activeIndex = Math.min(activeIndex, Math.max(0, buckets.length - 1));
      problem = null;
      return true;
    } catch (error) {
      if (ctx.signal.aborted || started !== generation) return false;
      listFailed = true;
      // As for a month: what may pass takes nothing off the screen, nor a dialog open over it.
      if (buckets.length > 0 && keepsItems(error)) return true;
      if (person && error instanceof ProblemError && error.status === 404) {
        // Gone meanwhile, and their photos with them: the empty page says so.
        viewerOpen = false;
        leaveSelecting();
        buckets = [];
        contents = {};
        listEtag = null;
        problem = null;
        return true;
      }
      // Also one the server does not explain offers another try.
      problem = readProblem(error, texts.timeline.loadFailed);
      return true;
    } finally {
      if (started === generation) loading = false;
    }
  }

  async function initialize(): Promise<void> {
    if (!(await refreshList())) return;
    await loadAround(activeIndex);
  }

  /** Counts revalidations, so an open viewer reads its asset's details again. */
  let revalidations = $state(0);

  let listFailed = false;
  /** `quiet` reads no month, and no photo's details, unless the month list changed. */
  async function revalidate(quiet = false): Promise<void> {
    const before = listEtag;
    if (!quiet) revalidations += 1;
    // The viewer arrows through every loaded month, so the asset on screen may sit outside the
    // ones the grid is scrolled to.
    const shown = activeEntry
      ? buckets[activeEntry.monthIndex]?.key
      : undefined;
    if (!(await refreshList())) return;
    if (quiet) {
      // An unchanged list leaves only the months that failed to read again.
      if (listEtag !== before) revalidations += 1;
      else if (!failedMonths()) return;
    }
    const at =
      shown === undefined
        ? -1
        : buckets.findIndex((bucket) => bucket.key === shown);
    const bucket = buckets[at];
    await Promise.all([
      loadAround(activeIndex, !quiet, quiet),
      bucket && Math.abs(at - activeIndex) > 1
        ? loadMonth(bucket, !quiet, quiet)
        : undefined,
    ]);
  }

  /** Where the last jump to a month left the grid; the scroll event that follows it picks no other month. */
  let jumpedTo: number | null = null;
  function scrollToMonth(index: number, load = true): void {
    const layout = monthLayouts[index];
    if (!layout) return;
    activeIndex = index;
    if (viewport) viewport.scrollTop = layout.top;
    scrollTop = layout.top;
    jumpedTo = viewport ? viewport.scrollTop : null;
    if (load) void loadAround(index);
  }

  /** Whether there is anywhere to jump to. */
  const moreThanAScreen = $derived.by(() => {
    const last = monthLayouts.at(-1);
    // Nothing measured yet says nothing about what fits.
    return (
      viewportHeight === 0 ||
      !last ||
      last.top + last.height > viewportHeight * 1.25
    );
  });

  /** A pointer is dragging the scrubber: the grid follows it, and only where it lands is read. */
  let scrubbing = $state(false);
  /** A phone's month strip lies over the photos: it shows while they move, and for a moment after. */
  let stripShown = $state(false);
  let stripTimer: ReturnType<typeof setTimeout> | undefined;
  function showStrip(): void {
    // Where all of it fits on about one screen there is nowhere to jump to.
    if (!moreThanAScreen) return;
    clearTimeout(stripTimer);
    stripShown = true;
    if (scrubbing) return;
    stripTimer = setTimeout(() => {
      stripShown = false;
    }, 1500);
  }
  /** The pointer that drags: another pointer's release or cancel is not the end of the drag. */
  let scrubPointer: number | undefined;
  /**
   * Only a primary press of the main button starts a drag: not a right click or a context menu, not
   * a second finger, and not a ctrl-click (the context menu on macOS, which is not tried there).
   */
  function startScrub(event: PointerEvent): void {
    if (
      !event.isPrimary ||
      event.button !== 0 ||
      (event.pointerType === "mouse" && event.ctrlKey)
    )
      return;
    scrubPointer = event.pointerId;
    scrubbing = true;
    showStrip();
  }
  /** The end of the dragging pointer, by release, cancel or lost capture, ends the drag; no other pointer's. */
  function endScrubFor(event: PointerEvent): void {
    if (event.pointerId === scrubPointer) endScrub();
  }
  /** However a drag ends, even with no release on the thumb, it settles where the thumb is, once. */
  function endScrub(): void {
    if (!scrubbing) return;
    scrubbing = false;
    scrubPointer = undefined;
    scrollToMonth(activeIndex);
    showStrip();
  }

  let scrubberInput: HTMLInputElement | undefined = $state();
  // The one scrubber moves between the header and the rail, and a focused one keeps its focus.
  let placedCompact = false;
  let refocusScrubber = false;
  $effect.pre(() => {
    const now = compact;
    refocusScrubber = untrack(
      () =>
        now !== placedCompact &&
        scrubberInput !== undefined &&
        focusedElement() === scrubberInput,
    );
  });
  $effect(() => {
    placedCompact = compact;
    // The thumb that was dragged is gone, and its release goes nowhere.
    untrack(endScrub);
    if (!refocusScrubber) return;
    refocusScrubber = false;
    void tick().then(() => scrubberInput?.focus());
  });
  // The navigation is a sidebar or two tabs by width, which are two elements. A focused item
  // keeps its focus: the same item of the other takes it.
  let navCompact = false;
  let refocusSection: string | null = null;
  $effect.pre(() => {
    const now = compact;
    refocusSection = untrack(() => {
      if (now === navCompact) return null;
      const focused = focusedElement();
      return focused instanceof HTMLElement &&
        focused.closest("nav[data-photos-sections]")
        ? (focused.dataset["section"] ?? null)
        : null;
    });
  });
  $effect(() => {
    navCompact = compact;
    if (refocusSection === null) return;
    const section = refocusSection;
    refocusSection = null;
    void tick().then(() => {
      focusSection(section);
    });
  });
  $effect(() => {
    const node = page;
    if (!node) return;
    const measure = () => {
      // A hidden page measures nothing and keeps its layout, as its scroller does.
      if (node.clientWidth > 0) pageWidth = node.clientWidth;
    };
    measure();
    window.addEventListener("resize", measure);
    const observer =
      typeof ResizeObserver === "undefined"
        ? null
        : new ResizeObserver(measure);
    observer?.observe(node);
    return () => {
      window.removeEventListener("resize", measure);
      observer?.disconnect();
      clearTimeout(stripTimer);
    };
  });

  function onScroll(): void {
    if (!viewport) return;
    scrollTop = viewport.scrollTop;
    showStrip();
    // The scrubber owns the month while it is dragged and where it jumped to, however short that month is.
    if (scrubbing || (jumpedTo !== null && Math.abs(scrollTop - jumpedTo) < 1))
      return;
    jumpedTo = null;
    const middle = scrollTop + viewportHeight / 2;
    const index = monthLayouts.findIndex(
      (layout) => middle >= layout.top && middle < layout.top + layout.height,
    );
    if (index >= 0 && index !== activeIndex) {
      activeIndex = index;
      void loadAround(index);
    }
  }

  /** The photos of a month near the screen: what is in view and two rows either side. */
  function itemWindow(layout: MonthLayout): {
    firstItem: number;
    lastItem: number;
  } {
    if (!layout.rows) return { firstItem: 0, lastItem: 0 };
    const margin = rowOptions.target * 2;
    const from = scrollTop - layout.top - monthHead;
    const { first, end } = between(
      layout.rows.boxes,
      from - margin,
      from + viewportHeight + margin,
    );
    return { firstItem: first, lastItem: end };
  }

  /** Where a tile's row starts in the scroller. */
  function tileTop({
    monthIndex,
    offset,
  }: {
    monthIndex: number;
    offset: number;
  }): number {
    const layout = monthLayouts[monthIndex];
    return layout ? layout.top + within(layout, offset) : 0;
  }

  const tileHeight = ({
    monthIndex,
    offset,
  }: {
    monthIndex: number;
    offset: number;
  }): number => monthLayouts[monthIndex]?.rows?.boxes[offset]?.height ?? 0;

  function revealActive(): void {
    if (!gridActive || !viewport || !tileHeight(gridActive)) return;
    const top = tileTop(gridActive);
    const bottom = top + tileHeight(gridActive);
    // The month's title and the day's heading stay over the rows.
    const covered = monthHead + rowOptions.heading;
    let next = scrollTop;
    if (top - covered < scrollTop) next = top - covered;
    else if (bottom > scrollTop + viewportHeight)
      next = bottom - viewportHeight;
    viewport.scrollTop = next;
    scrollTop = next;
  }

  /** How far along the grid the photo in the row above or below is; 0 when there is none. */
  function verticalStep(direction: -1 | 1): number {
    const entry = gridActive;
    const rows = entry && monthLayouts[entry.monthIndex]?.rows;
    const box = entry && rows?.boxes[entry.offset];
    if (!entry || !rows || !box) return direction;
    let target = neighbour(rows.boxes, entry.offset, direction);
    let month = entry.monthIndex;
    if (target === null) {
      // Into the next month that shows photos, at its row nearest this one.
      const next =
        direction === 1
          ? gridEntries.find((each) => each.monthIndex > month)
          : [...gridEntries].reverse().find((each) => each.monthIndex < month);
      if (!next) return 0;
      month = next.monthIndex;
      const other = monthLayouts[month]?.rows?.boxes ?? [];
      target = nearestInRow(
        other,
        next.offset,
        direction,
        box.left + box.width / 2,
      );
    }
    const found = gridEntries.findIndex(
      (each) => each.monthIndex === month && each.offset === target,
    );
    return found < 0 ? 0 : found - gridActiveIndex;
  }

  function moveActive(delta: number): void {
    if (gridEntries.length === 0) return;
    const first = gridEntries.findIndex(
      (entry) => entry.monthIndex >= activeIndex,
    );
    const from =
      gridActiveIndex >= 0
        ? gridActiveIndex + delta
        : first >= 0
          ? first
          : gridEntries.length - 1;
    const entry =
      gridEntries[Math.min(gridEntries.length - 1, Math.max(0, from))];
    if (!entry) return;
    activeAssetId = entry.asset.id;
    activeIndex = entry.monthIndex;
    revealActive();
    void loadAround(entry.monthIndex);
  }

  /** The item whose menu is open, and where. In a selection the menu acts on all of it. */
  let menu: { asset: TimelineAsset; at: Point } | null = $state.raw(null);
  const menuId = $props.id();
  function askMenu(tile: Element, at: Point): boolean {
    const asset = gridEntries.find(
      (candidate) => tileId(candidate.asset) === tile.id,
    )?.asset;
    if (!asset) return false;
    viewport?.focus();
    activeAssetId = asset.id;
    menu = { asset, at };
    return true;
  }
  const favouriteOne = (asset: TimelineAsset): void => {
    void bulk("favourite", !asset.favourite, asset.id);
  };
  const onSelection = $derived.by(
    () => menu !== null && selecting && isSelected(selection, menu.asset.id),
  );
  /** The photo whose menu asked for a link to it. */
  let linked: TimelineAsset | null = $state.raw(null);
  let linking = $state(false);
  const menuItems = $derived.by(() => {
    if (!menu) return [];
    const { asset } = menu;
    if (onSelection) {
      return [
        ...menuOf(actionsOn(chosen)),
        ...(offersDownload(ctx) && downloadButton?.ready()
          ? [
              {
                id: "download",
                label: texts.download.label,
                onselect: downloadButton.start,
              },
            ]
          : []),
      ];
    }
    return [
      {
        id: "open",
        label: texts.selection.open,
        hint: "Enter",
        onselect: () => {
          viewerOpen = true;
        },
      },
      ...(members
        ? [
            {
              id: "select",
              label: texts.selection.select,
              onselect: () => {
                selecting = true;
                toggleTile(asset.id);
              },
            },
          ]
        : []),
      ...menuOf(actionsOn([asset], asset.id)),
      ...(albumsAllowed && asset.kind === "photo"
        ? [
            {
              id: "link",
              label: texts.viewer.shareLink,
              onselect: () => {
                linked = asset;
                linking = true;
              },
            },
          ]
        : []),
      ...(members
        ? [
            {
              id: "files",
              label: texts.details.showInFiles,
              onselect: () =>
                void showInFiles(
                  ctx.api,
                  asset,
                  ctx.signal,
                  (id) => ctx.objects.open(id),
                  () => {
                    ctx.toast(texts.details.filesFailed, { kind: "error" });
                  },
                ),
            },
          ]
        : []),
    ];
  });

  function onTimelineClick(event: MouseEvent): void {
    const tile = (event.target as Element).closest("[role=option]");
    const asset = gridEntries.find(
      (candidate) => tileId(candidate.asset) === tile?.id,
    )?.asset;
    if (!asset) return;
    viewport?.focus();
    activeAssetId = asset.id;
    if (!selecting) viewerOpen = true;
    else if (event.shiftKey) void selectRange(asset.id);
    else toggleTile(asset.id);
  }

  // Esc leaves select mode and drops the selection, unless the viewer is the one that is open: its
  // Esc is its own.
  let page: HTMLElement | undefined = $state();
  function onPageKeydown(event: KeyboardEvent): void {
    if (away) return;
    if (
      event.key !== "Escape" ||
      event.defaultPrevented ||
      !selecting ||
      viewerOpen
    )
      return;
    const target = event.target as Element;
    if (target.closest("dialog") || !page?.contains(target)) return;
    event.preventDefault();
    leaveSelecting(true, true);
  }

  function onTimelineKeydown(event: KeyboardEvent): void {
    // Keys from a control inside the grid, such as a failed month's Retry, belong to that control.
    if (event.target !== event.currentTarget) return;
    const steps: Record<string, number> = {
      ArrowLeft: -1,
      ArrowRight: 1,
    };
    const vertical =
      event.key === "ArrowUp" ? -1 : event.key === "ArrowDown" ? 1 : null;
    const step = vertical === null ? steps[event.key] : verticalStep(vertical);
    // Before any arrow, Enter and Space mean the first photo on screen.
    if ((event.key === "Enter" || event.key === " ") && !gridActive)
      moveActive(0);
    if (asksToFavourite(event) && members && !selecting && gridActive) {
      event.preventDefault();
      favouriteOne(gridActive.asset);
    } else if (step !== undefined) {
      event.preventDefault();
      const before = gridActive?.asset.id;
      moveActive(step);
      // With Shift the selection grows from the anchor to the tile the arrow reached; the tile
      // the member was on begins it when there is no anchor yet, and only if the range is applied.
      if (selecting && event.shiftKey && activeAssetId !== null)
        void selectRange(
          activeAssetId,
          selection.anchor === null ? (before ?? null) : null,
        );
    } else if (event.key === " " && selecting && gridActive) {
      event.preventDefault();
      toggleTile(gridActive.asset.id);
    } else if ((event.key === "Enter" || event.key === " ") && gridActive) {
      event.preventDefault();
      viewerOpen = true;
    } else {
      onGridKeydown(event);
    }
  }

  function onGridKeydown(event: KeyboardEvent): void {
    if (buckets.length === 0) return;
    let index: number | undefined;
    if (event.key === "Home") index = 0;
    else if (event.key === "End") index = buckets.length - 1;
    else if (event.key === "PageUp") index = Math.max(0, activeIndex - 1);
    else if (event.key === "PageDown")
      index = Math.min(buckets.length - 1, activeIndex + 1);
    // The rail runs top to bottom, newest at the top, so Up goes to the newer month.
    else if (compact && event.key === "ArrowUp")
      index = Math.max(0, activeIndex - 1);
    else if (compact && event.key === "ArrowDown")
      index = Math.min(buckets.length - 1, activeIndex + 1);
    if (index !== undefined) {
      event.preventDefault();
      activeAssetId = null;
      scrollToMonth(index);
    }
  }

  /** A link or a guest that opens the Albums, People or Map screen directly is sent to the timeline, once. */
  function leaveAlbumsWithoutAccess(at: Route): boolean {
    if (albumsAllowed) return false;
    if (
      parseAlbumRoute(at.path) === null &&
      at.path !== PEOPLE_PATH &&
      parsePersonRoute(at.path) === null &&
      !isMapRoute(at.path)
    )
      return false;
    redirected = { path: "/", query: new URLSearchParams() };
    current = redirected;
    ctx.navigate("/", { replace: true });
    return true;
  }
  let redirected: Route | null = null;

  /** Reads the timeline again while somebody may be looking; false when that failed. */
  async function checkTimeline(returned: boolean): Promise<boolean> {
    if (!timelineStarted) return true;
    // A timed run waits while the member is at work; coming back reads whatever is going on.
    if (!returned && (away || loading || bulkBusy || ranging || scrubbing))
      return true;
    listFailed = false;
    await keepingPlace(() => revalidate(!returned));
    return !failedMonths() && !listFailed;
  }

  /** Reads the timeline again for new uploads, with the member's place kept under them. */
  const showLanded = (): Promise<void> => keepingPlace(() => revalidate());

  async function keepingPlace(change: () => Promise<void>): Promise<void> {
    const top = scrollTop;
    // At the very top the member stays there and sees what is new.
    const anchor =
      top > 0
        ? gridEntries.find((entry) => tileTop(entry) + tileHeight(entry) > top)
        : undefined;
    const before = anchor ? tileTop(anchor) : 0;
    keeping = anchor !== undefined;
    try {
      await change();
      await tick();
    } finally {
      keeping = false;
    }
    if (!anchor || !viewport) return;
    const now = gridEntries.find((entry) => entry.asset.id === anchor.asset.id);
    if (!now) return;
    // By how far the tile moved, so a scroll made meanwhile stays.
    viewport.scrollTop += tileTop(now) - before;
    scrollTop = viewport.scrollTop;
  }

  onMount(() => {
    const stopUploads = uploads.onLanded(() => {
      if (timelineStarted) void showLanded();
    });
    const focus = () => {
      void checkHome();
      void checkFaces();
    };
    window.addEventListener("focus", focus);
    const stopFresh = keepFresh(checkTimeline, LIST_MS);
    const stopFaces = keepFresh(async () => {
      if (onPeople) await checkFaces();
      return true;
    }, LIST_MS);
    const stopEvents = ctx.events.subscribe(["photos/asset"], () => {
      if (timelineStarted) void revalidate();
    });
    const stopRoute = ctx.onRouteChange((next) => {
      if (redirected) {
        // The shell tells of the move that left the Albums screen; the timeline is already there.
        const mine = redirected;
        redirected = null;
        if (next.path === mine.path && next.query.toString() === "") return;
      }
      const cameFromAlbums = away || assetRoute !== null;
      current = next;
      if (openAlbum !== albumStep?.id) albumStep = null;
      if (leaveAlbumsWithoutAccess(next)) return;
      if (parseAssetRoute(next.path) !== null) {
        // Like Albums: the timeline stays as it is, and its own viewer may not stay open under it.
        viewerOpen = false;
        endScrub();
        return;
      }
      if (
        albumsAllowed &&
        (parseAlbumRoute(next.path) !== null ||
          next.path === PEOPLE_PATH ||
          next.path === MAP_PATH)
      ) {
        // The timeline stays as it is, but nothing of it may stay open or running under Albums: an
        // open viewer is a modal dialog, which would leave the visible page inert.
        viewerOpen = false;
        endScrub();
        if (next.path === PEOPLE_PATH) void checkFaces();
        return;
      }
      const queryChanged =
        next.query.toString() !== route.query.toString() ||
        (albumsAllowed &&
          (parsePersonRoute(next.path) !== person ||
            parseAreaRoute(next.path) !== area));
      if (queryChanged) {
        // A write for the view left behind is not this one's to answer.
        bulkRun += 1;
        bulkBusy = false;
        discardLoads();
        buckets = [];
        contents = {};
        failedThumbnails.clear();
        listEtag = null;
        loading = true;
        // The new view starts from the top, whatever the old one was scrolled to.
        scrollTop = 0;
        activeIndex = 0;
        activeAssetId = null;
        viewerOpen = false;
        leaveSelecting();
      }
      route = next;
      // Back from Albums to the view it was left at, the timeline is as it was left.
      if (cameFromAlbums && timelineStarted && !queryChanged) return;
      timelineStarted = true;
      void initialize();
    });
    const unit = Number.parseFloat(
      getComputedStyle(document.documentElement).getPropertyValue("--space-16"),
    );
    if (Number.isFinite(unit) && unit > 0) spaceUnit = unit;
    if (!away) {
      timelineStarted = true;
      void initialize();
    }
    leaveAlbumsWithoutAccess(current);
    // After the timeline's own reads: the button may come a moment later.
    void checkHome();
    void checkFaces();
    return () => {
      window.removeEventListener("focus", focus);
      stopFresh();
      stopFaces();
      stopEvents();
      stopRoute();
      stopUploads();
    };
  });
</script>

<svelte:window
  onkeydown={onPageKeydown}
  onpointerup={endScrubFor}
  onpointercancel={endScrubFor}
  onblur={endScrub}
/>

<!-- The bar's month button already names the month. -->
{#snippet barDownload(compact: boolean)}
  <Download
    bind:this={downloadButton}
    {compact}
    api={ctx.api}
    signal={ctx.signal}
    target={{
      assets: [...selection.ids],
      file: selection.ids.size === 1 ? chosen[0] : undefined,
    }}
    locale={ctx.session.locale}
  />
{/snippet}

{#snippet barJump()}
  <label class="scrubber">
    <span class="spoken">{texts.timeline.jumpToMonth}</span>
    {@render scrubber()}
  </label>
{/snippet}

{#snippet monthJump(holding = false)}
  <label class="scrubber">
    <span class="spoken">{texts.timeline.jumpToMonth}</span>
    {#if holding}
      <input type="range" disabled />
    {:else}
      {@render scrubber()}
    {/if}
    <span class="scrubbed">
      {monthLabel(activeBucket?.key ?? "2000-01", texts.locale)}
    </span>
  </label>
{/snippet}

{#snippet scrubber()}
  <input
    bind:this={scrubberInput}
    aria-label={texts.timeline.jumpToMonth}
    aria-valuetext={monthLabel(activeBucket?.key ?? "2000-01", texts.locale)}
    type="range"
    min="0"
    max={buckets.length - 1}
    step="1"
    value={activeIndex}
    oninput={(event) => {
      scrollToMonth(Number(event.currentTarget.value), !scrubbing);
    }}
    onpointerdown={startScrub}
    onchange={endScrub}
    onlostpointercapture={endScrubFor}
    onblur={endScrub}
    oncontextmenu={endScrub}
    onkeydown={onGridKeydown}
  />
{/snippet}

{#snippet sections(current: Section)}
  <PhotosNav
    people={faces === true}
    map={albumsAllowed}
    api={ctx.api}
    signal={ctx.signal}
    {changes}
    {current}
    onselect={selectSection}
    bind:news={albumNews}
    onshown={tabsShown}
  />
{/snippet}

{#snippet timelineTabs()}
  {@render sections("timeline")}
{/snippet}

{#snippet peopleTabs()}
  {@render sections("people")}
{/snippet}

{#snippet mapTabs()}
  {@render sections("map")}
{/snippet}

{#snippet albumTabs()}
  {@render sections("albums")}
{/snippet}

{#snippet phoneLine()}
  <!-- Nobody asked for it, so a part that cannot be fetched only leaves the line out. -->
  {#await phoneBackups then { default: PhoneBackups }}
    <PhoneBackups
      api={ctx.api}
      signal={ctx.signal}
      variant="line"
      last={phoneStatus}
      onstatus={tellPhones}
    />
  {:catch}
    <!-- Left out. -->
  {/await}
{/snippet}

{#snippet mountedLine()}
  <!-- As with the phones, a part that cannot be fetched leaves the line out. -->
  {#await mountedPhotos then { default: Mounted }}
    <Mounted api={ctx.api} signal={ctx.signal} />
  {:catch}
    <!-- Left out. -->
  {/await}
{/snippet}

{#snippet foot()}
  {@render mountedLine()}
  <!-- An export is a download on a computer, so Hub leaves the way in out. -->
  {#if canUpload && offersDownload(ctx)}
    <FootLine onclick={openImport}>{texts.timeline.importExported}</FootLine>
  {/if}
  {@render phoneLine()}
{/snippet}

<!-- The button does by keyboard what a drop does. -->
<main
  class="photos"
  aria-label={texts.timeline.photos}
  data-route={current.path}
  bind:this={page}
  ondragover={dragOver}
  ondrop={dropFiles}
>
  <!-- First in the tab order, seen only with the keyboard: past the sidebar and the header. -->
  {#if !away && buckets.length > 0 && !selecting}
    <button
      type="button"
      class="skip"
      onclick={() => {
        viewport?.focus();
        if (!gridActive) moveActive(0);
      }}
    >
      {texts.timeline.skip}
    </button>
  {/if}
  {#if members && !compact}
    <PhotosSidebar
      api={ctx.api}
      signal={ctx.signal}
      current={albumRoute
        ? albumRoute.kind === "detail"
          ? albumRoute.id
          : "albums"
        : onPeople || person !== null
          ? "people"
          : onMap || area !== null
            ? "map"
            : favourites
              ? "favourites"
              : archive
                ? "archive"
                : "timeline"}
      albums={albumsAllowed}
      people={faces === true}
      {changes}
      onview={showView}
      onpeople={() => {
        ctx.navigate(PEOPLE_PATH);
      }}
      onmap={() => {
        ctx.navigate(MAP_PATH);
      }}
      onallalbums={() => {
        ctx.navigate(ALBUMS_PATH);
      }}
      onalbum={(id: string) => {
        ctx.navigate(albumPath(id));
      }}
      onnew={() => {
        creating = true;
      }}
      onmenu={askAlbum}
      foot={albumsAllowed ? foot : undefined}
    />
  {/if}
  <div class="main">
    {#if albumRoute}
      {#key created}
        <Lazy load={loadAlbums} loaded={albumsPart}>
          {#snippet children({ default: Albums })}
            <Albums
              {ctx}
              api={ctx.api}
              signal={ctx.signal}
              route={albumRoute}
              onnavigate={(path: string) => {
                ctx.navigate(path);
              }}
              openFile={(id: string) => ctx.objects.open(id)}
              onannounce={(message: string) => {
                void announce(message);
              }}
              onchange={() => {
                changes += 1;
              }}
              onmenu={askAlbum}
              step={albumStep}
              onstepped={() => {
                albumStep = null;
              }}
              phones={compact ? foot : undefined}
              tabs={compact && albumsAllowed ? albumTabs : undefined}
              sidebar={members && pageWidth > 720}
              phonesFirst={phoneStatus?.attention ?? false}
            />
          {/snippet}
        </Lazy>
      {/key}
    {/if}
    {#if onPeople}
      <Lazy load={loadPeople}>
        {#snippet children({ default: People })}
          <People
            api={ctx.api}
            signal={ctx.signal}
            off={faces === null && !facesAsked ? null : faces === false}
            from={lastPerson}
            bind:hidden={hiddenPeople}
            onopen={(id: string) => {
              ctx.navigate(personPath(id));
            }}
            onsaid={(message: string) => {
              ctx.toast(message);
            }}
            tabs={compact ? peopleTabs : undefined}
          />
        {/snippet}
      </Lazy>
    {/if}
    {#if onMap}
      <Lazy load={loadMap}>
        {#snippet children({ default: MapView })}
          <MapView
            api={ctx.api}
            signal={ctx.signal}
            bind:view={mapView}
            onopen={(chosen: string) => {
              ctx.navigate(areaPath(chosen));
            }}
            tabs={compact ? mapTabs : undefined}
          />
        {/snippet}
      </Lazy>
    {/if}
    {#if assetRoute}
      <Lazy load={() => import("./AssetLink.svelte")}>
        {#snippet children(AssetLink)}
          <AssetLink.default
            {Viewer}
            id={assetRoute.kind === "detail" ? assetRoute.id : null}
            api={ctx.api}
            locale={ctx.session.locale}
            signal={ctx.signal}
            bind:status={assetStatus}
            openFile={(id: string) => ctx.objects.open(id)}
            canDownload={ctx.session.kind !== "link"}
            canAddToAlbum={albumsAllowed}
            onclose={() => {
              if (toPerson) toPerson = false;
              else ctx.navigate("/", { replace: true });
            }}
          />
        {/snippet}
      </Lazy>
    {/if}
    <div
      class="pane"
      hidden={away || (assetRoute !== null && assetStatus !== "ready")}
    >
      <header
        class={[
          "topbar",
          {
            narrow: compact,
            slim,
            tight: pageWidth > 0 && pageWidth < 340,
            crowded: pageWidth > 0 && pageWidth < 370,
            squeezed: !compact && pageWidth > 0 && pageWidth < 780,
          },
        ]}
      >
        <!-- The toolbar keeps its place under the selection bar, so the grid does not move. -->
        <div
          class="normal"
          style:visibility={selecting ? "hidden" : null}
          inert={selecting}
        >
          {#if narrowed && away}
            <!-- Read again, and given the focus, when the same page is opened again. -->
          {:else if person !== null}
            {#key `${String(person)} ${String(corrected)}`}
              <Lazy load={loadPersonHead}>
                {#snippet children({ default: PersonHead })}
                  <PersonHead
                    api={ctx.api}
                    signal={ctx.signal}
                    id={person ?? null}
                    gone={!loading && !problem && buckets.length === 0}
                    {compact}
                    onback={() => {
                      ctx.navigate(PEOPLE_PATH);
                    }}
                    onmerged={() => void revalidate()}
                    onsaid={(message: string) => {
                      ctx.toast(message);
                    }}
                  />
                {/snippet}
              </Lazy>
            {/key}
          {:else if area !== null}
            {#key area}
              <Lazy load={loadAreaHead}>
                {#snippet children({ default: AreaHead })}
                  <AreaHead
                    api={ctx.api}
                    signal={ctx.signal}
                    area={area ?? null}
                    {compact}
                    onback={() => {
                      ctx.navigate(MAP_PATH);
                    }}
                  />
                {/snippet}
              </Lazy>
            {/key}
          {:else if compact && albumsAllowed && !away}
            {@render timelineTabs()}
            <!-- The tabs stand where the title was; a screen reader still hears which view this is. -->
            <h1 class="unseen">{placeTitle}</h1>
            <!-- The buttons of the photos have a line of their own. -->
            <span class="line-end"></span>
          {:else}
            <h1>{placeTitle}</h1>
          {/if}
          {#if members && !compact && !narrowed}
            <div class="pills">
              <RadioGroup
                variant="chips"
                legend={texts.timeline.mediaType}
                options={KINDS}
                value={mediaKind}
                name="photos-kind"
                onchange={showKind}
              />
            </div>
          {/if}
          {#if members && compact && !narrowed}
            <div class="filters">
              <FilterButton
                bind:this={filterButton}
                options={[
                  ...KINDS,
                  { value: "favourites", label: texts.sidebar.favourites },
                  { value: "archive", label: texts.sidebar.archive },
                ]}
                value={favourites || archive ? view : mediaKind}
                onchange={showFilter}
              />
            </div>
          {/if}
          {#if !narrowed}<span class="spacer"></span>{/if}
          {#if buckets.length > 0 && !compact}
            <!-- While selecting, the selection bar draws the month jump; this one holds its place. -->
            {@render monthJump(selecting)}
          {/if}
          <div class="buttons">
            {#if members}
              <span class="normal" bind:this={selectToggle}>
                <Button
                  size={compact ? "sm" : "md"}
                  aria-pressed={selecting}
                  class={close ? "slim-button" : ""}
                  title={close ? texts.timeline.select : undefined}
                  onclick={() => {
                    selecting = true;
                    viewport?.focus();
                  }}
                >
                  {#if close}<Icon name="check" />{/if}
                  <span class={{ unseen: close }}>{texts.timeline.select}</span>
                </Button>
              </span>
            {/if}
            {#if canUpload && !narrowed}
              <Button
                variant="primary"
                size={compact ? "sm" : "md"}
                class={slim ? "slim-button" : ""}
                title={texts.timeline.upload}
                onclick={() => picker?.click()}
              >
                {#if slim}<Icon name="upload" />{/if}
                <span class={{ unseen: slim }}>{texts.timeline.upload}</span>
              </Button>
              <input
                bind:this={picker}
                type="file"
                multiple
                accept={ACCEPT}
                hidden
                onchange={(event) => {
                  uploads.add([...(event.currentTarget.files ?? [])]);
                  event.currentTarget.value = "";
                }}
              />
            {/if}
          </div>
        </div>
        {#if selecting}
          <div class="over">
            <SelectionBar
              count={selection.ids.size}
              actions={selectionActions}
              extra={buckets.length > 0 && !compact ? barJump : undefined}
              download={selection.ids.size > 0 && offersDownload(ctx)
                ? barDownload
                : undefined}
              note={unfinished?.of === selection
                ? unfinished.message
                : undefined}
              onleave={() => {
                leaveSelecting(true, true);
              }}
            />
          </div>
        {/if}
      </header>

      {#if loading}
        <div class="state"><Spinner label={texts.timeline.loading} /></div>
      {:else if problem}
        <div class="state">
          <ProblemView
            {problem}
            onretry={() => {
              void initialize();
            }}
          />
        </div>
      {:else if buckets.length === 0}
        <div class="state">
          <EmptyState
            icon={emptyText.icon}
            title={emptyText.title}
            description={emptyText.description}
          />
        </div>
      {:else}
        <LineHeights bind:body={line} />
        <div class="months" aria-hidden="true">
          <span bind:clientWidth={longestMonth}>
            {#each { length: 12 }, month (month)}
              <span>
                {monthLabel(`2000-${String(month + 1)}`, texts.locale)}
              </span>
            {/each}
          </span>
        </div>
        <div class={["body", { narrow: compact }]}>
          <div
            bind:this={viewport}
            class={["timeline", { phone: compact }]}
            role="listbox"
            aria-label={texts.timeline.grid}
            aria-multiselectable={selecting ? "true" : undefined}
            aria-busy={ranging ? "true" : undefined}
            aria-activedescendant={activeTileId ??
              (activeBucket ? `month-${activeBucket.key}` : undefined)}
            tabindex="0"
            onscroll={onScroll}
            onkeydown={onTimelineKeydown}
            {@attach itemMenu({ items: "[role=option]", ask: askMenu })}
            onclick={onTimelineClick}
          >
            {#each monthLayouts as layout (layout.bucket.key)}
              {const state = $derived(contents[layout.bucket.key])}
              {const { firstItem, lastItem } = $derived(itemWindow(layout))}
              {const covered = $derived(
                selecting
                  ? coverage(selection, monthIdsOf(layout.bucket))
                  : "none",
              )}
              <section
                id="month-{layout.bucket.key}"
                class="month"
                role="group"
                aria-label={texts.timeline.month(
                  monthLabel(layout.bucket.key, texts.locale),
                  layout.bucket.count,
                )}
                data-month-key={layout.bucket.key}
                data-count={layout.bucket.count}
                data-loaded={state?.status === "ready"}
                aria-busy={state?.status === "loading" && state.refreshing
                  ? "true"
                  : undefined}
                style:height="{layout.height}px"
              >
                <div class="month-head" style:block-size="{monthHead}px">
                  <h2
                    aria-label={monthStyle === "short"
                      ? monthLabel(layout.bucket.key, texts.locale)
                      : undefined}
                  >
                    {monthLabel(layout.bucket.key, texts.locale, monthStyle)}
                  </h2>
                  {#if selecting}
                    <!-- For the pointer only: the header's "Select <month>" button is the keyboard's way. -->
                    <button
                      type="button"
                      class="month-box"
                      data-coverage={covered}
                      tabindex="-1"
                      aria-hidden="true"
                      onmousedown={(event) => {
                        // A clicked button takes the focus, and the grid's keys would stop with it.
                        event.preventDefault();
                      }}
                      onclick={() => {
                        viewport?.focus();
                        void selectMonth(layout.bucket);
                      }}
                    >
                      {#if covered === "all"}<Icon
                          name="check"
                          size="sm"
                        />{:else if covered === "some"}<span class="dash"
                        ></span>{/if}
                    </button>
                  {/if}
                </div>
                {#if state?.status === "error" && state.problem}
                  <ProblemView
                    problem={state.problem}
                    onretry={() => {
                      void loadMonth(layout.bucket);
                    }}
                  />
                {:else if state?.status === "loading" && !state.refreshing}
                  <div class="month-state">
                    <Spinner
                      label={texts.timeline.loadingMonth(
                        monthLabel(layout.bucket.key, texts.locale),
                      )}
                    />
                  </div>
                {:else if showsTiles(state) && state?.items.length === 0}
                  <p class="month-state">{texts.timeline.emptyMonth}</p>
                {:else if state?.items.length}
                  {const rows = $derived(layout.rows)}
                  <div
                    class="tile-canvas"
                    role="presentation"
                    style:height="{rows?.height ?? 0}px"
                  >
                    {#each rows?.days ?? [] as day (day.date)}
                      <DayHeading
                        date={day.date}
                        locale={texts.locale}
                        top={day.top}
                        height={day.height}
                        line={heading}
                        under={monthHead}
                      />
                    {/each}
                    {#each state.items.slice(firstItem, lastItem) as asset, offset (asset.id)}
                      {const index = $derived(firstItem + offset)}
                      {const box = $derived(rows?.boxes[index])}
                      {const picked = $derived(
                        selecting && isSelected(selection, asset.id),
                      )}
                      {#if rows && box}
                        <PhotoTile
                          {asset}
                          api={ctx.api}
                          locale={ctx.session.locale}
                          failed={failedThumbnails}
                          top={box.top}
                          left={(box.left * 100) / rowOptions.width}
                          width={(box.width * 100) / rowOptions.width}
                          height={box.height}
                          corners={corners(rows, index, "var(--radius-sm)")}
                          active={asset.id === activeAssetId}
                          {picked}
                          {selecting}
                        />
                      {/if}
                    {/each}
                  </div>
                {:else}
                  <div class="month-placeholder" aria-hidden="true"></div>
                {/if}
              </section>
            {/each}
          </div>
          {#if compact}
            <div class={["rail", { shown: stripShown }]}>
              {@render scrubber()}
              <span
                class={["bubble", { shown: stripShown }]}
                aria-hidden="true"
                style:top="calc(var(--touch-target) / 2 + (100% -
                var(--touch-target)) * {activeIndex /
                  Math.max(1, buckets.length - 1)})"
              >
                {monthLabel(activeBucket?.key ?? "2000-01", texts.locale)}
              </span>
            </div>
          {/if}
        </div>
        <Menu
          id="{menuId}-item"
          label={menuLabel(onSelection ? selection.ids.size : 0, texts)}
          items={menuItems}
          at={menu?.at ?? null}
          ontoggle={(open: boolean) => {
            if (!open) menu = null;
          }}
        />
        {#if linked}
          <PhotoLink
            bind:open={linking}
            {ctx}
            id={linked.id}
            motion={linked.has_motion === true}
          />
        {/if}
        <Viewer
          bind:open={viewerOpen}
          bind:assetId={activeAssetId}
          items={viewerAssets}
          {view}
          api={ctx.api}
          locale={ctx.session.locale}
          refresh={revalidations}
          openFile={(id: string) => ctx.objects.open(id)}
          canDownload={ctx.session.kind !== "link"}
          canChangeState={ctx.session.kind !== "link"}
          canAddToAlbum={albumsAllowed}
          onstate={revalidate}
          onannounce={(message: string) => {
            void announce(message);
          }}
          signal={ctx.signal}
          onclose={() => {
            // A viewer left behind by a move to Albums, People or the map puts focus there, not on a tile that is hidden.
            if (away) page?.querySelector<HTMLElement>(HEADINGS)?.focus();
            else revealActive();
          }}
        />
      {/if}
    </div>
    <Uploads />
  </div>
  {#if importLibrary}
    {#await importLibrary then { default: ImportLibrary }}
      <ImportLibrary
        {ctx}
        bind:open={importing}
        onlanded={() => {
          changes += 1;
          if (timelineStarted) void showLanded();
        }}
      />
    {:catch}
      <!-- Said when it failed. -->
    {/await}
  {/if}
  {#if albumsAllowed}
    <AlbumMenu
      bind:this={albumMenu}
      {ctx}
      onopen={(id: string) => {
        ctx.navigate(albumPath(id));
      }}
      onstep={takeStep}
    />
    <NewAlbum
      bind:open={creating}
      api={ctx.api}
      signal={ctx.signal}
      oncreated={() => {
        created += 1;
        changes += 1;
      }}
      onfocus={(album: AlbumSummary) => {
        ctx.navigate(albumPath(album.id));
      }}
      onfailed={(message: string) => {
        void announce(message);
      }}
    />
    <AddToAlbum
      bind:open={adding}
      api={ctx.api}
      signal={ctx.signal}
      ids={addIds}
      ondone={addDone}
    />
  {/if}
  {#if notThem && notThem.person === person && !away}
    {const about = $derived(notThem)}
    <Lazy load={loadNotThem}>
      {#snippet children({ default: NotThisPerson })}
        <NotThisPerson
          bind:open={askingNotThem}
          api={ctx.api}
          signal={ctx.signal}
          person={about.person}
          assets={about.assets}
          ondone={(message: string) => {
            if (!about.one) leaveSelecting(false);
            ctx.toast(message);
            void revalidate().then(focusAfterPicker);
          }}
        />
      {/snippet}
    </Lazy>
  {/if}
  <!-- Always in the page, so a screen reader that watches it sees the text arrive; a region that is
       inserted together with its message may not be announced. -->
  <p class="announcement" role="status">{announcement}</p>
</main>

<style>
  .skip {
    position: absolute;
    inset-block-start: var(--space-2);
    inset-inline-start: var(--space-2);
    z-index: var(--layer-menu);
    min-block-size: var(--control-md);
    padding: 0 var(--space-4);
    border: 1px solid var(--line-strong);
    border-radius: var(--radius-sm);
    background: var(--surface-raised);
    color: var(--ink);
    font: var(--type-label);
    cursor: pointer;
  }
  .skip:not(:focus-visible) {
    clip-path: inset(50%);
    pointer-events: none;
  }
  .skip:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }
  .photos {
    position: relative;
    display: flex;
    height: 100%;
    min-height: 0;
    color: var(--ink);
    background: var(--surface);
    font: var(--type-body);
    letter-spacing: var(--type-body-tracking);
  }
  .main {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
  }
  .pane {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-height: 0;
  }
  .pane[hidden] {
    display: none;
  }
  .topbar {
    position: relative;
    box-sizing: border-box;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-3);
    min-block-size: calc(var(--space-12) + var(--space-2));
    padding: var(--space-2) var(--space-6);
    border-bottom: 1px solid var(--line);
  }
  .topbar.narrow {
    gap: var(--space-1) var(--space-2);
    min-block-size: 0;
    padding: var(--space-1) var(--space-3);
  }
  /* The smallest phones give up some margin, so that a row fits with wider fonts too. */
  .topbar.narrow.tight {
    padding-inline: var(--space-2);
  }
  /* Select and Upload move to a further line together. */
  .buttons {
    display: flex;
    gap: var(--space-2);
    margin-inline-start: auto;
  }
  .buttons :global(.slim-button) {
    min-inline-size: var(--touch-target);
    gap: 0;
    padding-inline: var(--space-2);
  }
  span.unseen,
  h1.unseen {
    position: absolute;
    inline-size: 1px;
    block-size: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
  .spacer {
    flex: 1;
  }
  /* The buttons push themselves to the end; an empty box would cost its gap. */
  .topbar.narrow .spacer {
    display: none;
  }
  .pills :global(label) {
    box-sizing: border-box;
    min-block-size: var(--space-8);
    white-space: nowrap;
  }
  .pills :global(.group) {
    flex-wrap: nowrap;
  }
  .filters {
    min-inline-size: 0;
  }
  /* Breaks the line. The margin takes back the gap that it adds. */
  .line-end {
    flex-basis: 100%;
    margin-block-start: calc(-1 * var(--space-1));
  }
  /* Four sections in German fit on one line of the smallest phones only closer together. */
  .crowded > .normal > :global([data-photos-sections] button) {
    padding-inline: var(--space-1);
  }
  h1 {
    margin: 0;
    font: var(--type-heading);
    letter-spacing: var(--type-heading-tracking);
  }
  .scrubber {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    color: var(--ink-muted);
    font: var(--type-meta);
    letter-spacing: var(--type-meta-tracking);
  }
  .scrubber input {
    inline-size: calc(var(--space-16) * 2);
    accent-color: var(--accent);
    min-height: var(--control-md);
  }
  .scrubbed {
    min-inline-size: calc(var(--space-16) * 2);
  }
  /* Beside the sidebar of a tablet the slider takes what Select and Upload leave, so that they stay
     on its line. */
  .squeezed > .normal > .scrubber {
    flex: 1 1 calc(var(--space-16) * 3 + var(--space-2));
  }
  .squeezed > .normal > .scrubber input {
    flex: 1;
    min-inline-size: var(--space-16);
    inline-size: 0;
  }
  .spoken {
    position: absolute;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
  /* Over the photos, at the window's edge: it takes no column. Only the thumb takes touches, so a swipe
     or a tap beside it reaches the photos, and out of sight nothing does. It stays in the page, so that
     the keyboard and a screen reader reach it at any time. */
  .rail {
    position: absolute;
    inset-block: 0;
    inset-inline-end: 0;
    z-index: 2;
    display: flex;
    inline-size: var(--touch-target);
    padding-block: var(--space-2);
    box-sizing: border-box;
    opacity: 0;
    pointer-events: none;
    transition: opacity var(--duration-fast);
  }
  .rail.shown,
  .rail:focus-within {
    opacity: 1;
  }
  /* One rule each: a browser drops a whole rule for a selector it does not know. */
  .rail.shown input::-webkit-slider-thumb,
  .rail:focus-within input::-webkit-slider-thumb {
    pointer-events: auto;
  }
  .rail.shown input::-moz-range-thumb,
  .rail:focus-within input::-moz-range-thumb {
    pointer-events: auto;
  }
  :global([data-motion="reduce"]) .rail,
  :global([data-motion="reduce"]) .bubble {
    transition: none;
  }
  .rail input {
    position: relative;
    flex: none;
    appearance: none;
    writing-mode: vertical-lr;
    width: var(--touch-target);
    height: 100%;
    margin: 0;
    background: transparent;
    touch-action: none;
  }
  .rail input::-webkit-slider-runnable-track {
    width: var(--touch-target);
    background: linear-gradient(var(--surface-sunken), var(--surface-sunken))
      right var(--space-1) center / var(--space-2) 100% no-repeat;
  }
  .rail input::-moz-range-track {
    width: var(--touch-target);
    background: linear-gradient(var(--surface-sunken), var(--surface-sunken))
      right var(--space-1) center / var(--space-2) 100% no-repeat;
  }
  .rail input::-webkit-slider-thumb {
    appearance: none;
    width: var(--touch-target);
    height: var(--touch-target);
    background: linear-gradient(var(--accent), var(--accent)) right
      var(--space-1) center / var(--space-2) 100% no-repeat;
    border: 0;
  }
  .rail input::-moz-range-thumb {
    width: var(--touch-target);
    height: var(--touch-target);
    background: linear-gradient(var(--accent), var(--accent)) right
      var(--space-1) center / var(--space-2) 100% no-repeat;
    border: 0;
  }
  .bubble {
    position: absolute;
    inset-inline-end: 100%;
    transform: translateY(-50%);
    padding: var(--space-2) var(--space-3);
    border-radius: var(--radius-md);
    background: var(--surface-raised);
    box-shadow: var(--shadow-overlay);
    color: var(--ink);
    font: var(--type-label);
    letter-spacing: var(--type-label-tracking);
    white-space: nowrap;
    pointer-events: none;
    opacity: 0;
    transition: opacity var(--duration-fast);
  }
  .bubble.shown {
    opacity: 1;
  }
  .normal {
    display: contents;
  }
  .over {
    position: absolute;
    inset: 0;
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    align-items: center;
    --over-inset: var(--space-6);
    padding-inline: var(--over-inset);
    background: var(--surface);
  }
  .topbar.narrow .over {
    --over-inset: var(--space-3);
  }
  .announcement {
    position: absolute;
    inline-size: 1px;
    block-size: 1px;
    margin: -1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
  .body {
    position: relative;
    display: flex;
    flex: 1;
    min-height: 0;
  }
  .timeline {
    position: relative;
    flex: 1;
    min-width: 0;
    min-height: 0;
    overflow: auto;
    /* Rows are as wide as the scroller, so a scrollbar that comes and goes would resize them. */
    scrollbar-gutter: stable;
    padding: var(--space-1) var(--space-6) var(--space-4);
    outline: none;
  }
  /* A phone scrolls by touch and by the month strip: a scrollbar would only widen one margin. */
  .timeline.phone {
    scrollbar-gutter: auto;
    scrollbar-width: none;
    padding-inline: var(--space-3);
  }
  .timeline:focus-visible {
    box-shadow: var(--focus-ring);
  }
  .month {
    position: relative;
    box-sizing: border-box;
  }
  .month-head {
    position: sticky;
    inset-block-start: 0;
    z-index: 1;
    display: flex;
    align-items: center;
    gap: var(--space-4);
    background: var(--surface);
  }
  .month-box {
    display: inline-grid;
    place-items: center;
    inline-size: var(--space-6);
    block-size: var(--space-6);
    padding: 0;
    border: 2px solid var(--line-strong);
    border-radius: var(--radius-sm);
    background: var(--surface-raised);
    color: var(--surface-raised);
    cursor: pointer;
  }
  .month-box[data-coverage="all"],
  .month-box[data-coverage="some"] {
    border-color: var(--accent);
  }
  .month-box[data-coverage="all"] {
    background: var(--accent);
  }
  .month-box .dash {
    inline-size: var(--space-3);
    block-size: 2px;
    background: var(--accent);
  }
  .month h2,
  .months {
    font: var(--type-heading);
    letter-spacing: var(--type-heading-tracking);
    white-space: nowrap;
  }
  .month h2 {
    min-inline-size: 0;
    margin: 0;
    overflow: hidden;
    color: var(--ink-muted);
    text-overflow: ellipsis;
  }
  /* Only measured: no wider than the page, so that it never scrolls. */
  .months {
    position: absolute;
    inline-size: 0;
    block-size: 0;
    overflow: hidden;
    visibility: hidden;
  }
  .months > span {
    display: grid;
    inline-size: max-content;
  }
  .tile-canvas {
    position: relative;
  }
  .month-state {
    display: grid;
    place-items: center;
    color: var(--ink-muted);
  }
  .state {
    display: grid;
    flex: 1;
    place-items: center;
    padding: var(--space-8);
  }
  /* The photos come first on a phone: little above them. */
  @media (max-width: 48rem) {
    .timeline {
      padding-inline: var(--space-3);
    }
  }
</style>
