<script module lang="ts">
  function duration(ms: number): string {
    const seconds = Math.round(ms / 1000);
    return `${String(Math.floor(seconds / 60))}:${String(seconds % 60).padStart(2, "0")}`;
  }
</script>

<script lang="ts">
  import { tick, untrack } from "svelte";
  import { SvelteMap, SvelteSet } from "svelte/reactivity";
  import { ProblemError, type ApiAccess } from "@stube/sdk";
  import {
    allowed,
    Button,
    Dialog,
    focusedElement,
    Icon,
    IconButton,
    MenuButton,
    Spinner,
    textGrowth,
    type MenuItem,
  } from "@stube/ui";
  import AddToAlbum from "./AddToAlbum.svelte";
  import { clientOf } from "./client.ts";
  import { fetchAsset, type AssetDetails } from "./asset.ts";
  import {
    assetLabel,
    motionUrl,
    originalUrl,
    previewUrl,
    thumbHashDataUrl,
    type TimelineAsset,
  } from "./timeline.ts";
  import { needsLightGround } from "./see-through.ts";
  import { facesHere, readFaces, type Face } from "./faces.ts";
  import { linkSharing } from "./link-share.ts";
  import PhotoLink from "./PhotoLink.svelte";
  import { swipeStep, type Point } from "./swipe.ts";
  import { saveOriginal } from "./save-original.ts";
  import { knownValue, leavesView, type StateFlag } from "./state.ts";
  import { photosTexts } from "./texts/index.ts";

  let {
    open = $bindable(false),
    assetId = $bindable(null),
    items,
    view = "timeline",
    api,
    locale,
    refresh = 0,
    openFile,
    canDownload,
    canChangeState,
    canAddToAlbum = false,
    canRemove = false,
    addedBy = null,
    onremove,
    removing,
    canSetCover = false,
    onsetcover,
    coverPending = false,
    notice = null,
    onstate,
    onannounce,
    signal,
    onclose,
  }: {
    open?: boolean;
    /** The asset shown; arrows move it through `items`. */
    assetId?: string | null;
    /** The loaded assets in timeline order. */
    items: readonly TimelineAsset[];
    /** The view the items come from: `timeline`, `favourites`, `archive` or `album`. */
    view?: string;
    api: ApiAccess;
    /** The member's language, for dates. */
    locale?: string | undefined;
    /** Changes whenever the timeline revalidates; the open panel then reads its asset again. */
    refresh?: number;
    /** Opens a Files file by its global id in the app that shows it. */
    openFile: (fileId: string) => Promise<void>;
    /** Whether this session may fetch originals; share links may not, yet. */
    canDownload: boolean;
    /** Whether this session may change the asset's own state; share links have no account for it. */
    canChangeState: boolean;
    /** Whether this session may use albums; a link or a guest is not offered Add to album. */
    canAddToAlbum?: boolean;
    /** Whether this view offers "Remove from album": an album of the member's own. */
    canRemove?: boolean;
    /** Who added the shown asset to the album, in the words for them; null says nothing. */
    addedBy?: string | null;
    /** Asks for the asset to leave the album. The list answers for it, whatever becomes of this viewer. */
    onremove?: (id: string) => void;
    /** Whether the asset has a removal pending, which survives this viewer closing and opening again. */
    removing?: (id: string) => boolean;
    /** Whether this view offers "Set as album cover": an album of the member's own. */
    canSetCover?: boolean;
    /** Asks for the asset to become the album's cover. The list answers for it, whatever becomes of this viewer. */
    onsetcover?: (id: string) => void;
    /** Whether a cover change is pending, which survives this viewer closing and opening again. */
    coverPending?: boolean;
    /** What the list says about a removal or a cover while this viewer is open; each `serial` is said once. */
    notice?: { readonly message: string; readonly serial: number } | null;
    /** Reads the timeline again after a state write; resolves once it has. */
    onstate?: () => Promise<void>;
    /** Says what a change did once the viewer closed because of it, as the viewer is gone. */
    onannounce?: (message: string) => void;
    /** Ends with the module; a download in flight stops with it. */
    signal: AbortSignal;
    onclose?: () => void;
  } = $props();

  const texts = photosTexts();
  const shareCtx = linkSharing();
  /** The photo this member may make a link to; asked of the server, as album access gives none. */
  let shareable = $state<string | null>(null);
  /** The link dialog is open for the photo it was opened on, which is `linkId`. */
  let linking = $state(false);
  let linkId = $state("");
  $effect(() => {
    if (!shareCtx || !open || asset?.kind !== "photo") return;
    const { id } = asset;
    if (untrack(() => shareable) === id) return;
    const gone = new AbortController();
    void allowed(
      shareCtx.api,
      "share",
      id,
      AbortSignal.any([signal, gone.signal]),
    ).then(
      (may) => {
        if (may && !gone.signal.aborted) shareable = id;
      },
      () => undefined,
    );
    return () => {
      gone.abort();
    };
  });
  $effect(() => {
    if (linking && (!open || asset?.id !== linkId)) linking = false;
  });
  function openLink(): void {
    if (!asset) return;
    linkId = asset.id;
    linking = true;
  }

  const failed = new SvelteSet<string>();
  /** The preview that has been drawn, so that no blurred edge stays around it. */
  let arrived = $state.raw<string | null>(null);
  /** The asset whose picture has transparent parts that only a light ground makes visible. */
  let paper = $state.raw<{ id: string; shape: number } | null>(null);
  function look(image: EventTarget | null, { id, w, h }: TimelineAsset): void {
    if (!(image instanceof HTMLImageElement)) return;
    const shape = w && h ? w / h : image.naturalWidth / image.naturalHeight;
    if (needsLightGround(image)) paper = { id, shape };
    else if (paper?.id === id) paper = null;
  }
  /** The video that could not be played; shown as its poster until the member navigates. */
  let unplayable = $state<string | null>(null);
  const panelId = $props.id();
  let infoOpen = $state(false);
  /** The read for one asset; the panel shows it only while `id` is the asset on screen. */
  let details = $state.raw<{
    id: string;
    value: AssetDetails;
    Rows: typeof import("./DetailRows.svelte").default;
  } | null>(null);
  let problem = $state<{ id: string; error: unknown } | null>(null);
  const index = $derived(items.findIndex((item) => item.id === assetId));
  const asset = $derived(items[index]);

  const people = facesHere();
  /** The faces of one photo; shown only while `id` is the photo on screen. */
  let found = $state.raw<{ id: string; faces: readonly Face[] } | null>(null);
  /** The photo whose faces could not be read. */
  let unread = $state<string | null>(null);
  /** Counts what the member corrected here, to read the faces again and tell the window at the end. */
  let corrections = $state(0);
  let told = 0;
  /** The frames, the list and the dialog, fetched with the first face. */
  let parts = $state.raw<typeof import("./faces-in-photo.ts") | null>(null);
  /** Every frame is shown, for as long as the viewer is open. */
  let framesOn = $state(false);
  /** The face whose line in the list is pointed at. */
  let marked = $state<string | null>(null);
  let asking = $state(false);
  let asked = $state.raw<Face | null>(null);
  const withFaces = $derived(
    open && people?.on === true && asset?.kind === "photo" ? asset.id : null,
  );
  const faces = $derived(parts && found?.id === withFaces ? found.faces : []);
  /** What to read; a correction makes it a new read of the same photo. */
  const facesWanted = $derived(
    withFaces === null ? null : { id: withFaces, corrections },
  );
  $effect(() => {
    if (!facesWanted) return;
    const { id } = facesWanted;
    const gone = new AbortController();
    const stop = AbortSignal.any([signal, gone.signal]);
    void (async () => {
      try {
        const now = await readFaces(api, id, stop);
        if (now.length > 0) parts ??= await import("./faces-in-photo.ts");
        if (stop.aborted) return;
        found = { id, faces: now };
        unread = null;
      } catch {
        if (!stop.aborted) unread = id;
      }
    })();
    return () => {
      gone.abort();
    };
  });
  // The dialog answers for a face of the photo it was opened on.
  $effect(() => {
    if (asking && !faces.some(({ id }) => id === asked?.id)) asking = false;
  });
  $effect(() => {
    if (open) return;
    untrack(() => {
      framesOn = false;
      marked = null;
      if (corrections !== told) {
        told = corrections;
        people?.changed();
      }
    });
  });
  function pick(face: Face): void {
    asked = face;
    asking = true;
  }

  const playing = $derived(asset?.kind === "video" && unplayable !== asset.id);

  const previewSrc = $derived(asset ? previewUrl(api, asset) : undefined);
  /** The photo shown at actual size, by asset id; navigating to another asset resets it. */
  let zoomedId = $state<string | null>(null);
  const canZoom = $derived(
    asset?.kind === "photo" &&
      previewSrc !== undefined &&
      !failed.has(previewSrc),
  );
  const zoomed = $derived(canZoom && zoomedId === asset?.id);
  /** One original per content version: the asset and what its derivatives were made from. */
  const originalKey = $derived(
    asset
      ? `${asset.id}:${asset.thumb_v}:${String(asset.w)}x${String(asset.h)}`
      : "",
  );
  /** The original whose pixels are decoded and shown; a revalidation leaves it be. */
  let decoded = $state<string | null>(null);
  /** Originals that could not be shown, not asked for again while this viewer lives. */
  const unshowable = new SvelteSet<string>();
  const originalStatus = $derived(
    !zoomed
      ? "none"
      : unshowable.has(originalKey)
        ? "failed"
        : decoded === originalKey
          ? "ready"
          : "loading",
  );

  $effect(() => {
    if (zoomedId !== asset?.id) zoomedId = null;
  });

  /** One clip per content version: the asset and what its derivatives were made from. */
  const motionKey = $derived(asset ? `${asset.id}:${asset.thumb_v}` : "");
  /** Clips that could not be played, not asked for again while this viewer lives. */
  const motionFailed = new SvelteSet<string>();
  /** The key whose clip the member asked to play. */
  let motionOn = $state<string | null>(null);
  const liveShown = $derived(
    canZoom &&
      !zoomed &&
      asset?.has_motion === true &&
      !motionFailed.has(motionKey),
  );
  const motionPlaying = $derived(liveShown && motionOn === motionKey);

  // A press belongs to the key it was made on; once the clip is not shown, it is forgotten.
  $effect(() => {
    if (motionOn !== null && !motionPlaying) motionOn = null;
  });

  function zoomTo(on: boolean): void {
    if (!canZoom || !asset || on === zoomed) return;
    if (on) motionOn = null;
    zoomedId = on ? asset.id : null;
  }

  /** The clip on screen now; a result for any other element belongs to one already released. */
  let playerNow: HTMLVideoElement | null = null;

  function motionEnded(video: Element, key: string, failure: boolean): void {
    if (video !== playerNow || key !== motionKey) return;
    if (failure) motionFailed.add(key);
    motionOn = null;
  }

  /** Plays the clip once; a blocked start is retried muted, once. Anything else is a failure. */
  async function start(video: HTMLVideoElement, key: string): Promise<void> {
    try {
      await video.play();
      return;
    } catch (error) {
      if (!(
        error instanceof DOMException && error.name === "NotAllowedError"
      )) {
        motionEnded(video, key, true);
        return;
      }
    }
    if (video !== playerNow) return;
    video.muted = true;
    try {
      await video.play();
    } catch {
      motionEnded(video, key, true);
    }
  }

  /** Plays the clip as it mounts, and releases it when it goes. */
  function motion(video: HTMLVideoElement): () => void {
    playerNow = video;
    const key = untrack(() => motionKey);
    void start(video, key);
    const stop = release(video);
    return () => {
      if (playerNow === video) playerNow = null;
      stop();
    };
  }

  /** The original on screen now; a result for any other image belongs to a request that ended. */
  let current: HTMLImageElement | null = null;

  /**
   * Records how the original of `key` ended. An image that was dropped, replaced or left
   * behind by zooming out reports nothing: an abandoned request is not a failure.
   */
  async function settled(
    image: Element,
    key: string,
    loaded: boolean,
  ): Promise<void> {
    const live = () =>
      image === current && image.isConnected && zoomed && key === originalKey;
    if (!live()) return;
    let shown = loaded;
    // Decode before the swap, so the preview is not removed ahead of the pixels.
    if (shown && image instanceof HTMLImageElement && "decode" in image) {
      await image.decode().catch(() => {
        shown = false;
      });
      if (!live()) return;
    }
    if (shown && asset) look(image, asset);
    if (shown) decoded = key;
    else unshowable.add(key);
  }

  /** Tracks the original while it is mounted, and drops its source so nothing keeps downloading. */
  function track(image: HTMLImageElement): () => void {
    current = image;
    return () => {
      if (current === image) {
        current = null;
        decoded = null;
      }
      image.removeAttribute("src");
    };
  }

  $effect(() => {
    if (unplayable !== asset?.id) unplayable = null;
  });

  /**
   * Moves focus off the player to the dialog itself. The dialog focuses its first control on
   * open, which is the player, and arrow keys would then seek instead of navigate; from the
   * dialog, `←` and `→` navigate and the next Tab reaches the player.
   */
  function leavePlayer(): void {
    const active = focusedElement();
    if (active instanceof HTMLVideoElement) active.closest("dialog")?.focus();
  }

  const shownId = $derived(asset?.id);
  $effect(() => {
    if (!open || !playing || shownId === undefined) return;
    void tick().then(leavePlayer);
  });

  // On a phone the first control is the step back. Enter pressed once too often would go there.
  $effect(() => {
    if (!open) return;
    void tick().then(() => {
      const active = focusedElement();
      if (active?.matches(".nav"))
        active.closest<HTMLElement>("dialog")?.focus();
    });
  });

  let root = $state<HTMLElement | null>(null);
  /** The dialog the viewer last showed in, which outlives the stage while the list changes. */
  let hostDialog: HTMLElement | null = null;
  let lastShape: string | undefined;
  /**
   * A control or region the member was on can disappear: Zoom with a video next, the zoomed
   * region when zoom ends, the Live or Show in Files button when a read drops what offered it.
   * Focus then falls to the page, so it goes back to the dialog.
   */
  $effect(() => {
    const shape = [
      shownId ?? "",
      String(canZoom),
      originalStatus,
      String(liveShown),
      String(sourceFile !== undefined),
      String(canChangeState),
      String(archivedNow),
      String(narrow),
      String(onTop),
      String(faces.length > 0),
    ].join("|");
    if (!open || !root) {
      lastShape = undefined;
      return;
    }
    const dialog = root.closest("dialog");
    hostDialog = dialog;
    const first = lastShape === undefined;
    const changed = shape !== lastShape;
    lastShape = shape;
    if (first || !changed) return;
    void tick().then(() => {
      if (!open || adding || linking || asking) return;
      const active = focusedElement();
      const stranded =
        !active ||
        active === document.body ||
        !dialog?.contains(active) ||
        // A menu's items are reached by the arrow keys, so they are out of the Tab order by design.
        (active !== dialog &&
          active instanceof HTMLElement &&
          active.tabIndex < 0 &&
          !active.closest("[role='menu']"));
      if (stranded) dialog?.focus();
    });
  });

  function move(delta: number): void {
    const next = items[index + delta];
    if (next) {
      assetId = next.id;
      note = null;
      touching.clear();
    }
  }

  // A swipe of one finger across the stage goes to the next or previous asset, as the arrow keys do.
  // It is left to the browser at actual size, where the photo pans, and to a player with controls,
  // wherever on it the swipe starts; a second finger cancels it.
  let swipe: { id: number; at: Point; time: number } | null = null;
  const touching = new SvelteSet<number>();
  // A finger that never lifted inside the stage must not cancel the swipes that follow.
  $effect(() => {
    if (open) return;
    touching.clear();
    swipe = null;
  });
  function swipeStart(
    event: PointerEvent & { currentTarget: HTMLElement },
  ): void {
    if (event.pointerType === "mouse") return;
    // A primary pointer means no other pointer of its type is down, whatever was left behind.
    if (event.isPrimary) touching.clear();
    touching.add(event.pointerId);
    if (touching.size > 1) {
      swipe = null;
      return;
    }
    const target = event.target instanceof Element ? event.target : null;
    if (originalStatus === "ready" || target?.closest("video[controls]"))
      return;
    swipe = {
      id: event.pointerId,
      at: { x: event.clientX, y: event.clientY },
      time: event.timeStamp,
    };
    // A face keeps its finger by itself; taken from it, a tap would never reach it.
    if (target?.closest("[data-face]")) return;
    // The release then comes to the stage even when it happens outside it or the pressed element is gone.
    try {
      event.currentTarget.setPointerCapture(event.pointerId);
    } catch {
      // A pointer that is already gone has nothing to capture.
    }
  }
  function swipeEnd(event: PointerEvent): void {
    touching.delete(event.pointerId);
    const started = swipe;
    if (started?.id === event.pointerId) swipe = null;
    // A lost capture, like a cancel, ends the gesture without going anywhere.
    if (event.type !== "pointerup" || started?.id !== event.pointerId) return;
    const step = swipeStep(
      started.at,
      { x: event.clientX, y: event.clientY },
      event.timeStamp - started.time,
    );
    if (step !== 0) move(step);
  }

  // An asset that left the list closes the viewer, unless the member's own change took it out of
  // the view: then the nearest neighbour still listed takes its place, the one that followed it
  // when the change was confirmed first, else the one before it.
  $effect(() => {
    if (!open || asset) return;
    const gone = untrack(() => leaving);
    const listed = (id: string | undefined) =>
      id === undefined
        ? undefined
        : items.find((candidate) => candidate.id === id);
    const successor =
      gone?.id === assetId
        ? (listed(gone.next) ??
          listed(gone.prev) ??
          items[gone.index] ??
          items[gone.index - 1])
        : undefined;
    if (successor) {
      assetId = successor.id;
      // The stage and its controls went with the asset, and with them the focus.
      const dialog = hostDialog;
      void tick().then(() => {
        const active = document.activeElement;
        if (
          open &&
          dialog &&
          (!active || active === document.body || !dialog.contains(active))
        )
          dialog.focus();
      });
    } else open = false;
  });

  /** What the open panel reads; a new `refresh` makes it a new read of the same asset. */
  const wanted = $derived(
    open && infoOpen && asset ? { id: asset.id, refresh } : undefined,
  );
  let loadedFor: string | undefined;
  $effect(() => {
    const id = wanted?.id;
    if (id !== loadedFor) {
      details = null;
      problem = null;
      loadedFor = id;
    }
    if (!id) return;
    const controller = new AbortController();
    Promise.all([
      fetchAsset(api, { id }, controller.signal, texts.details.failed),
      import("./DetailRows.svelte"),
    ]).then(
      ([value, { default: Rows }]) => {
        if (controller.signal.aborted) return;
        details = { id, value, Rows };
        problem = null;
      },
      (error: unknown) => {
        if (controller.signal.aborted) return;
        problem = { id, error };
        details = null;
      },
    );
    return () => {
      controller.abort();
    };
  });

  const shownDetails = $derived(
    details?.id === asset?.id ? details?.value : undefined,
  );
  const shownProblem = $derived(
    problem?.id === asset?.id ? problem?.error : undefined,
  );
  const loading = $derived(infoOpen && !shownDetails && !shownProblem);
  /** Offered only from the authorized details of the asset on screen, never from an earlier read. */
  const sourceFile = $derived(shownDetails?.source?.file);
  /**
   * Downloads in flight, by asset id, each with its own controller. Navigating away leaves them
   * running; closing the viewer or unmounting it aborts them.
   */
  const downloads = new SvelteMap<string, AbortController>();
  /** The asset whose last download failed; it belongs to that asset alone. */
  let downloadFailed = $state<string | null>(null);
  const downloadBusy = $derived(asset !== undefined && downloads.has(asset.id));
  const downloadError = $derived(
    downloadFailed !== null && downloadFailed === asset?.id,
  );

  $effect(() => {
    if (downloadFailed !== null && downloadFailed !== asset?.id)
      downloadFailed = null;
  });

  /**
   * State writes (favourite, archived) in flight, by asset id: one write per asset at a time,
   * whichever flag it changes. Navigating away leaves them running and their result is kept off
   * the asset then on screen; closing the viewer aborts and forgets them.
   */
  const writing = new SvelteMap<string, AbortController>();
  /** The asset whose last state write failed, with what to say; it belongs to that asset alone. */
  let writeFailed = $state<{ id: string; message: string } | null>(null);
  /**
   * The value each write confirmed, by asset id and flag, with the number of that write. It is
   * shown over the list's own value; a read that is late, stale or failed does not take it back,
   * and neither does moving to another asset. It is settled once the timeline was read again after
   * its write, and only then may the list's agreement, or its no longer holding the asset, clear
   * it. A newer write replaces it, so the older write's read can not clear the newer one.
   */
  const confirmed = new SvelteMap<
    string,
    {
      readonly id: string;
      readonly flag: StateFlag;
      readonly value: boolean;
      readonly write: number;
      readonly settled: boolean;
    }
  >();
  const confirmation = (id: string, flag: StateFlag) => `${id}|${flag}`;
  let writes = 0;
  /**
   * The asset a confirmed write took out of the view, with the neighbours it had and where it
   * sat then, so a list that drops it moves on from there.
   */
  let leaving: {
    id: string;
    next: string | undefined;
    prev: string | undefined;
    index: number;
  } | null = null;
  /** What `flag` is on the asset on screen: the confirmed value, else the list's own, if it says. */
  const valueOf = (flag: StateFlag): boolean | undefined =>
    asset === undefined
      ? undefined
      : (confirmed.get(confirmation(asset.id, flag))?.value ??
        knownValue(asset, view, flag));
  const pressed = $derived(valueOf("favourite") ?? false);
  /** Whether the asset on screen is archived; undefined when the list does not say. */
  const archivedNow = $derived(valueOf("archived"));
  /** What the last archive or unarchive did, for the viewer to show until the member moves on. */
  let note = $state<string | null>(null);
  /** The album picker is open for the asset it was opened on, which is `addIds`. */
  let adding = $state(false);
  let addIds: readonly string[] = $state.raw([]);
  function openAdd(): void {
    if (!canAddToAlbum || !asset) return;
    addIds = [asset.id];
    adding = true;
  }
  // The picker answers for the photo it was opened on, in the viewer it was opened in: once either
  // has gone, so has the picker, and an answer that comes later finds it closed and is dropped.
  $effect(() => {
    if (adding && (!open || asset?.id !== addIds[0])) adding = false;
  });
  /** The photo is in the album and the picker has closed; the viewer says so until the member moves on. */
  function added(message: string): void {
    if (open && asset?.id === addIds[0]) note = message;
  }
  /** What the viewer says about the asset on screen: one message at a time, the newest news first. */
  const statusText = $derived.by(() => {
    if (writeFailed && writeError) return writeFailed.message;
    if (note) return note;
    if (!asset) return "";
    if (downloadError) return texts.viewer.downloadFailed;
    if (unplayable === asset.id) return texts.viewer.videoFailed;
    if (originalStatus === "failed") return texts.viewer.originalFailed;
    if (asset.kind === "photo" && motionFailed.has(motionKey))
      return texts.viewer.motionFailed;
    return "";
  });
  const writeBusy = $derived(asset !== undefined && writing.has(asset.id));
  const writeError = $derived(
    writeFailed !== null && writeFailed.id === asset?.id,
  );

  $effect(() => {
    if (writeFailed !== null && writeFailed.id !== asset?.id)
      writeFailed = null;
  });

  $effect(() => {
    for (const [key, entry] of [...confirmed]) {
      if (!entry.settled) continue;
      const item = items.find((candidate) => candidate.id === entry.id);
      if (!item || knownValue(item, view, entry.flag) === entry.value)
        confirmed.delete(key);
    }
  });

  function cancelWrites(): void {
    for (const controller of writing.values()) controller.abort();
    writing.clear();
    writeFailed = null;
    confirmed.clear();
    leaving = null;
    note = null;
  }

  /** What to say when a write of `flag` to `value` failed. */
  function failureMessage(flag: StateFlag, value: boolean): string {
    if (flag === "favourite") return texts.viewer.favouriteFailed;
    return value ? texts.viewer.archiveFailed : texts.viewer.unarchiveFailed;
  }

  /**
   * Sets one flag of the shown asset through the state route; it changes on screen only once the
   * route answers `updated`. Writes for one asset run one at a time.
   */
  async function change(flag: StateFlag, value: boolean): Promise<void> {
    if (!asset || writing.has(asset.id)) return;
    const { id } = asset;
    const controller = new AbortController();
    const stop = AbortSignal.any([controller.signal, signal]);
    const current = () => !stop.aborted && writing.get(id) === controller;
    writing.set(id, controller);
    writeFailed = null;
    note = null;
    let saved = false;
    let write = 0;
    try {
      const { data } = await clientOf(api).POST("/api/photos/v1/assets/state", {
        body: { assets: [id], [flag]: value },
        signal: stop,
      });
      if (data.results[0]?.status !== "updated") throw new Error("not updated");
      saved = current();
      if (saved) {
        write = ++writes;
        confirmed.set(confirmation(id, flag), {
          id,
          flag,
          value,
          write,
          settled: false,
        });
        const at = items.findIndex((candidate) => candidate.id === id);
        if (assetId === id && at >= 0 && leavesView(view, { flag, value }))
          leaving = {
            id,
            next: items[at + 1]?.id,
            prev: items[at - 1]?.id,
            index: at,
          };
        else if (leaving?.id === id) leaving = null;
        if (flag === "archived" && assetId === id)
          note = value ? texts.viewer.archived : texts.viewer.unarchived;
      }
    } catch {
      if (current() && open && assetId === id)
        writeFailed = { id, message: failureMessage(flag, value) };
    } finally {
      if (writing.get(id) === controller) writing.delete(id);
    }
    if (saved) {
      try {
        await onstate?.();
      } finally {
        const key = confirmation(id, flag);
        const entry = confirmed.get(key);
        if (entry?.write === write)
          confirmed.set(key, { ...entry, settled: true });
      }
      await tick();
      if (leaving?.id === id) leaving = null;
    }
  }

  /** Whether the shown asset is being taken out of the album: a pending removal is the list's. */
  const removeBusy = $derived(
    asset !== undefined && removing?.(asset.id) === true,
  );
  let noticed = 0;
  // What the list says about a removal is shown once, here, for as long as the member stays on the
  // photo; the list decides whether this viewer is the place to say it.
  $effect(() => {
    if (!open || !notice || notice.serial === noticed) return;
    noticed = notice.serial;
    note = notice.message;
  });

  /** Asks the list to take the shown asset out of the album; the list owns the request and its answer. */
  function removeNow(): void {
    if (!canRemove || !onremove || !asset || removeBusy) return;
    note = null;
    onremove(asset.id);
  }

  /** Asks the list to make the shown asset the album's cover; a change that is pending sends nothing. */
  function coverNow(): void {
    if (!canSetCover || !onsetcover || !asset || coverPending) return;
    note = null;
    onsetcover(asset.id);
  }

  /** How wide the row of actions is; 0 until it is drawn. */
  let rowWidth = $state(0);
  /** A control and the space after it, in pixels: `--control-md` and `--space-2`. */
  const STEP = 36 + 8;
  /** How many icons the row has with all of them in it; where they do not fit, the lesser ones go behind "More". */
  const icons = $derived.by(() => {
    return [
      true,
      faces.length > 0,
      liveShown,
      canZoom,
      canChangeState && asset,
      canChangeState && asset && archivedNow !== undefined,
      canAddToAlbum && asset,
      shareable === asset?.id,
      albumItems.length > 0,
      canDownload && asset,
    ].filter(Boolean).length;
  });
  /** Whether the actions do not fit in one row as icons, with some room for the size a finger needs. */
  const narrow = $derived(rowWidth > 0 && (icons + 2) * STEP - 8 > rowWidth);
  let windowWidth = $state(0);
  /** The actions stand beside the title, or on a phone under the picture, where a thumb is. */
  const onTop = $derived(open && windowWidth > 720 * textGrowth());
  /** The room a button with words takes in the widest font, in pixels of text at its usual size. */
  const wordsWidth = (label: string): number => label.length * 10 + 32;
  const downloadLabel = $derived(
    asset?.kind === "photo" && asset.has_motion === true
      ? texts.viewer.downloadBoth
      : texts.viewer.download,
  );
  const archiveLabel = $derived(
    archivedNow ? texts.viewer.unarchive : texts.viewer.archive,
  );
  /** On a narrow viewer the faces or the play button take the place of Info, and the play button goes first. */
  const infoBehind = $derived(narrow && (liveShown || faces.length > 0));
  const facesBehind = $derived(narrow && liveShown);
  const toggleFaces = (): void => void (framesOn = !framesOn);
  const toggleInfo = (): void => void (infoOpen = !infoOpen);
  /** The panel's own Close goes with the panel, so the focus goes to what opened it. */
  function closeInfo(): void {
    infoOpen = false;
    const dialog = root?.closest("dialog");
    const opener =
      dialog?.querySelector<HTMLElement>(
        `[aria-controls="${CSS.escape(panelId)}"]`,
      ) ?? dialog?.querySelector<HTMLElement>(".behind-more button");
    (opener ?? dialog)?.focus();
  }
  const toggleZoom = (): void => {
    zoomTo(!zoomed);
  };
  const toggleArchived = (): void => void change("archived", !archivedNow);

  /** What is behind "More": the album's actions, and on a narrow viewer the lesser tools before them. */
  const moreItems = $derived.by((): MenuItem[] => {
    if (!narrow || !asset) return albumItems;
    const list: MenuItem[] = [];
    if (canDownload)
      list.push({
        id: "download",
        label: downloadLabel,
        icon: "download",
        disabled: downloadBusy,
        onselect: () => void download(),
      });
    if (facesBehind && faces.length > 0)
      list.push({
        id: "faces",
        label: framesOn ? texts.viewer.hideFaces : texts.viewer.faces,
        icon: "people",
        onselect: toggleFaces,
      });
    if (infoBehind)
      list.push({
        id: "info",
        label: texts.viewer.info,
        icon: "info",
        onselect: toggleInfo,
      });
    if (canAddToAlbum)
      list.push({
        id: "add",
        label: texts.viewer.addToAlbum,
        icon: "photos",
        onselect: openAdd,
      });
    if (canZoom)
      list.push({
        id: "zoom",
        label: zoomed ? texts.viewer.zoomOut : texts.viewer.zoom,
        icon: zoomed ? "zoom-out" : "zoom-in",
        onselect: toggleZoom,
      });
    if (canChangeState && archivedNow !== undefined)
      list.push({
        id: "archive",
        label: archiveLabel,
        icon: "archive",
        disabled: writeBusy,
        onselect: toggleArchived,
      });
    return [...list, ...albumItems];
  });

  /** The album's actions: labelled buttons, or behind "More" on a narrow viewer. */
  const albumItems = $derived.by((): MenuItem[] => {
    const list: MenuItem[] = [];
    if (canSetCover && onsetcover && asset)
      list.push({
        id: "cover",
        label: texts.viewer.setCover,
        disabled: coverPending,
        onselect: coverNow,
      });
    if (canRemove && onremove && asset)
      list.push({
        id: "remove",
        label: texts.viewer.removeFromAlbum,
        danger: true,
        disabled: removeBusy,
        onselect: removeNow,
      });
    return list;
  });

  /** Whether the album's actions fit beside the icons with their words. */
  const labelled = $derived(
    !narrow &&
      (icons + 2) * STEP +
        albumItems.reduce((sum, { label }) => sum + wordsWidth(label), 0) *
          textGrowth() <=
        rowWidth,
  );

  function cancelDownloads(): void {
    for (const controller of downloads.values()) controller.abort();
    downloads.clear();
    downloadFailed = null;
  }

  // The viewer stays mounted while closed: a closed viewer holds no download, write or error.
  $effect(() => {
    if (!open) {
      // A viewer closed by its own change says what it did, as nothing of it is left to show.
      untrack(() => {
        if (note && leaving) onannounce?.(note);
      });
      untrack(cancelDownloads);
      untrack(cancelWrites);
    }
  });
  $effect(() => () => {
    // Taken out of the page with the list it was in: what the change did is still to be said.
    if (note && leaving) onannounce?.(note);
    cancelDownloads();
    cancelWrites();
  });

  /** Fetches the original through the session's transport, then saves it under the server's name. */
  async function download(): Promise<void> {
    if (!asset || downloads.has(asset.id)) return;
    const { id } = asset;
    const controller = new AbortController();
    const stop = AbortSignal.any([controller.signal, signal]);
    // A result counts only while this download is still the one tracked for its asset.
    const current = () => !stop.aborted && downloads.get(id) === controller;
    downloads.set(id, controller);
    downloadFailed = null;
    try {
      const clipGone = await saveOriginal(api, asset, stop);
      if (clipGone && current() && open && assetId === id)
        note = texts.viewer.withoutClip;
    } catch {
      if (current() && open && assetId === id) downloadFailed = id;
    } finally {
      if (downloads.get(id) === controller) downloads.delete(id);
    }
  }

  const unavailable = $derived(
    shownProblem instanceof ProblemError && shownProblem.status === 404
      ? texts.details.gone
      : shownProblem instanceof ProblemError
        ? shownProblem.title
        : texts.details.failed,
  );

  /** Stops a player and drops its source, so nothing keeps playing or downloading. */
  function release(player: HTMLVideoElement): () => void {
    return () => {
      player.pause();
      player.removeAttribute("src");
      player.load();
    };
  }

  const PANNING = new Set([
    "ArrowLeft",
    "ArrowRight",
    "ArrowUp",
    "ArrowDown",
    "PageUp",
    "PageDown",
    "Home",
    "End",
  ]);

  function onkeydown(event: KeyboardEvent): void {
    if (
      !open ||
      adding ||
      linking ||
      asking ||
      event.altKey ||
      event.ctrlKey ||
      event.metaKey
    )
      return;
    // What the window hears of a key in an app says it is on the app, not on the control.
    const [on] = event.composedPath();
    // The player's own controls take the arrow keys, to seek.
    if (on instanceof Element && on.closest("video")) return;
    // The zoomed photo's scroller pans with the arrow keys and the page keys, natively.
    if (on instanceof Element && on.closest(".canvas.actual")) {
      if (PANNING.has(event.key)) return;
    }
    if (event.key === "ArrowLeft") move(-1);
    else if (event.key === "ArrowRight") move(1);
    else if ((event.key === "+" || event.key === "=") && canZoom) zoomTo(true);
    else if (event.key === "-" && canZoom) zoomTo(false);
    else return;
    event.preventDefault();
  }
</script>

<svelte:window {onkeydown} bind:innerWidth={windowWidth} />

{#snippet row()}
  <!-- The dialog's own row does not wrap and squeezes its buttons on a narrow screen. The tools wrap
       on their own and keep their size. The DOM order is the tab order. A wrapping variant of the
       shared `actions` row is for the second consumer. -->
  <div
    class={["viewer-actions", { narrow, onTop, labelled }]}
    bind:clientWidth={rowWidth}
  >
    <div class="tools">
      {#if !infoBehind}
        <IconButton
          label={texts.viewer.info}
          icon="info"
          aria-expanded={infoOpen}
          aria-controls={panelId}
          onclick={toggleInfo}
        />
      {/if}
      {#if faces.length > 0 && !facesBehind}
        <IconButton
          label={texts.viewer.faces}
          icon="people"
          aria-pressed={framesOn}
          onclick={toggleFaces}
        />
      {/if}
      {#if liveShown}
        <IconButton
          label={texts.viewer.play}
          icon={motionPlaying ? "pause" : "play"}
          aria-pressed={motionPlaying}
          onclick={() => {
            motionOn = motionPlaying ? null : motionKey;
          }}
        />
      {/if}
      {#if canZoom && !narrow}
        <IconButton
          label={texts.viewer.zoom}
          icon={zoomed ? "zoom-out" : "zoom-in"}
          aria-pressed={zoomed}
          onclick={toggleZoom}
        />
      {/if}
      {#if canChangeState && asset}
        <IconButton
          class="favourite"
          label={texts.viewer.favourite}
          icon="favourite"
          aria-pressed={pressed}
          aria-busy={writeBusy || undefined}
          aria-disabled={writeBusy || undefined}
          onclick={() => void change("favourite", !pressed)}
        />
      {/if}
      {#if canChangeState && asset && archivedNow !== undefined && !narrow}
        <IconButton
          label={archiveLabel}
          icon="archive"
          aria-busy={writeBusy || undefined}
          aria-disabled={writeBusy || undefined}
          onclick={toggleArchived}
        />
      {/if}
      {#if canAddToAlbum && asset && !narrow}
        <IconButton
          label={texts.viewer.addToAlbum}
          icon="photos"
          onclick={openAdd}
        />
      {/if}
      {#if shareable === asset?.id}
        <IconButton
          label={texts.viewer.shareLink}
          icon="link"
          onclick={openLink}
        />
      {/if}
      {#if moreItems.length > 0}
        <span class="behind-more">
          <MenuButton
            label={texts.selection.more}
            icon="more"
            items={moreItems}
          />
        </span>
      {/if}
      {#each albumItems as item (item.id)}
        <Button
          class="beside"
          variant="quiet"
          loading={item.disabled === true}
          onclick={item.onselect}
        >
          {item.label}
        </Button>
      {/each}
      {#if canDownload && asset && !narrow}
        <!-- Fetched on the click, through the session's transport; nothing is requested before it. -->
        <IconButton
          label={downloadLabel}
          icon="download"
          aria-busy={downloadBusy || undefined}
          onclick={() => void download()}
        />
      {/if}
    </div>
  </div>
{/snippet}

<Dialog
  bind:open
  fullscreen
  fill
  tone="media"
  title={asset ? assetLabel(asset, locale, texts) : texts.viewer.photo}
  description={asset
    ? [
        texts.viewer.position(index + 1, items.length),
        addedBy ? texts.viewer.addedBy(addedBy) : "",
      ]
        .filter(Boolean)
        .join(" · ")
    : undefined}
  tools={onTop ? row : undefined}
  actions={onTop ? undefined : row}
  {onclose}
>
  <div class="frame">
    {#if asset}
      {const src = $derived(previewUrl(api, asset))}
      {const placeholder = $derived(thumbHashDataUrl(asset.thumbhash))}
      <div class={["viewer", { withInfo: infoOpen }]} bind:this={root}>
        <div class={["picture", { onTop }]} data-theme="dark">
          <IconButton
            class="nav"
            label={texts.viewer.previous}
            icon="chevron-left"
            aria-disabled={index <= 0}
            onclick={() => {
              move(-1);
            }}
          />
          <!-- svelte-ignore a11y_no_static_element_interactions -->
          <div
            class="stage"
            onpointerdown={swipeStart}
            onpointerup={swipeEnd}
            onpointercancel={swipeEnd}
            onlostpointercapture={swipeEnd}
          >
            {#if playing}
              {#key asset.id}
                <!-- The dialog's Tab trap only counts elements with a tabindex, so the player needs one to be reached by Tab. -->
                <!-- svelte-ignore a11y_media_has_caption -->
                <video
                  tabindex="0"
                  controls
                  preload="metadata"
                  playsinline
                  poster={src}
                  src={originalUrl(api, asset)}
                  aria-label={assetLabel(asset, locale, texts)}
                  onerror={() => {
                    leavePlayer();
                    unplayable = asset.id;
                  }}
                  {@attach release}
                ></video>
              {/key}
            {:else}
              <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
              <div
                class={["canvas", { actual: originalStatus === "ready" }]}
                style:--zoom-w={asset.w}
                style:--zoom-h={asset.h}
                role={originalStatus === "ready" ? "region" : undefined}
                aria-label={originalStatus === "ready"
                  ? texts.viewer.zoomed
                  : undefined}
                tabindex={originalStatus === "ready" ? 0 : undefined}
              >
                {#if failed.has(src)}
                  <div class="unavailable">
                    <Icon name="photos" size="lg" />
                    <span>{texts.asset.previewUnavailable}</span>
                  </div>
                {:else}
                  {#if paper?.id === asset.id}
                    <div class="behind" style:--shape={paper.shape}>
                      <div class="paper"></div>
                    </div>
                  {/if}
                  {#if placeholder && arrived !== src}
                    <img
                      class="placeholder"
                      src={placeholder}
                      onload={(event) => {
                        look(event.currentTarget, asset);
                      }}
                      alt=""
                      aria-hidden="true"
                    />
                  {/if}
                  {#if originalStatus !== "ready"}
                    <img
                      class="preview"
                      {src}
                      alt={assetLabel(asset, locale, texts)}
                      onload={(event) => {
                        look(event.currentTarget, asset);
                        arrived = src;
                      }}
                      onerror={() => failed.add(src)}
                    />
                  {/if}
                  <div class="sheet">
                    {#if zoomed && originalStatus !== "failed"}
                      {#key originalKey}
                        {const key = $derived(originalKey)}
                        <img
                          class={[
                            "original",
                            { onPaper: paper?.id === asset.id },
                          ]}
                          hidden={originalStatus !== "ready"}
                          src={originalUrl(api, asset)}
                          alt={assetLabel(asset, locale, texts)}
                          onload={(event) =>
                            void settled(event.currentTarget, key, true)}
                          onerror={(event) =>
                            void settled(event.currentTarget, key, false)}
                          {@attach track}
                        />
                      {/key}
                    {/if}
                    {#if parts && faces.length > 0 && !motionPlaying && asset.w && asset.h}
                      <parts.FaceFrames
                        {faces}
                        width={asset.w}
                        height={asset.h}
                        shown={framesOn}
                        {marked}
                        onpick={pick}
                      />
                    {/if}
                  </div>
                {/if}
              </div>
              {#if motionPlaying}
                {#key motionKey}
                  {const key = $derived(motionKey)}
                  <!-- Decorative: the still carries the description, the clip has no sound worth captions. -->
                  <!-- svelte-ignore a11y_media_has_caption -->
                  <video
                    playsinline
                    preload="auto"
                    src={motionUrl(api, asset)}
                    aria-label={`${assetLabel(asset, locale, texts)}, ${texts.viewer.motion}`}
                    onended={(event) => {
                      motionEnded(event.currentTarget, key, false);
                    }}
                    onerror={(event) => {
                      motionEnded(event.currentTarget, key, true);
                    }}
                    {@attach motion}
                  ></video>
                {/key}
              {/if}
              {#if liveShown}
                <span class="badge">{texts.viewer.liveBadge}</span>
              {/if}
              {#if asset.kind === "video"}
                <span class="badge">
                  {texts.viewer.videoBadge}{#if asset.duration_ms}<span
                      class="duration"
                    >
                      · {duration(asset.duration_ms)}
                    </span>{/if}
                </span>
              {/if}
            {/if}
          </div>
          <IconButton
            class="nav"
            label={texts.viewer.next}
            icon="chevron-right"
            aria-disabled={index >= items.length - 1}
            onclick={() => {
              move(1);
            }}
          />
        </div>
        <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
        <aside
          id={panelId}
          class="info"
          aria-label={texts.details.label}
          aria-busy={loading}
          hidden={!infoOpen}
          tabindex="0"
        >
          <div class="info-head">
            <h3>{texts.details.label}</h3>
            <IconButton
              label={texts.details.close}
              icon="close"
              size="sm"
              onclick={closeInfo}
            />
          </div>
          {#if infoOpen && parts && faces.length > 0}
            <parts.FaceList
              {api}
              {faces}
              onmark={(face: string | null) => (marked = face)}
              onpick={pick}
            />
          {/if}
          {#if unread !== null && unread === withFaces}
            <p class="problem">{texts.viewer.facesFailed}</p>
          {/if}
          {#if loading}
            <Spinner label={texts.details.loading} />
          {:else if shownProblem}
            <p class="problem">{unavailable}</p>
          {:else if details && shownDetails}
            <details.Rows details={shownDetails} {locale} {openFile} />
          {/if}
        </aside>
      </div>
    {/if}
    <!-- Outside the asset's block, so the node lives as long as the dialog and only its text changes; a
       live region that is replaced together with its message may not be announced. -->
    <p class="notice state-notice" role="status">{statusText}</p>
  </div>
  {#snippet corner()}
    <IconButton
      label={texts.viewer.close}
      icon="close"
      onclick={() => (open = false)}
    />
  {/snippet}
</Dialog>

{#if shareCtx && linking}
  <PhotoLink
    bind:open={linking}
    ctx={shareCtx}
    id={linkId}
    motion={asset?.has_motion === true}
  />
{/if}

{#if parts && asked}
  <parts.WhoIsThis
    bind:open={asking}
    {api}
    {signal}
    face={asked}
    onphotos={(person: string) => people?.show(person)}
    onsaved={(message: string) => {
      note = message;
      corrections += 1;
    }}
    onchanged={() => {
      corrections += 1;
    }}
  />
{/if}

{#if canAddToAlbum}
  <AddToAlbum bind:open={adding} {api} {signal} ids={addIds} ondone={added} />
{/if}

<style>
  .frame {
    position: relative;
    min-block-size: 0;
  }
  /* The dialog gives the picture the height that its title and controls leave. */
  .viewer {
    display: grid;
    grid-template-rows: minmax(0, 1fr);
    grid-template-columns: minmax(0, 1fr);
    gap: var(--space-3);
    block-size: 100%;
  }
  .viewer.withInfo {
    grid-template-columns: minmax(0, 1fr) calc(var(--space-16) * 5);
  }
  .info {
    min-inline-size: 0;
    overflow: auto;
    padding: var(--space-3);
    border-radius: var(--radius-md);
    background: var(--surface-raised);
    color: var(--ink);
    font: var(--type-body);
  }
  .info:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }
  .problem {
    margin: 0;
    color: var(--ink-muted);
  }
  @media (max-width: 720px) {
    .viewer.withInfo {
      grid-template-rows: repeat(2, minmax(0, 1fr));
      grid-template-columns: minmax(0, 1fr);
    }
  }
  .info-head {
    display: flex;
    gap: var(--space-2);
    align-items: center;
    justify-content: space-between;
    margin-block-end: var(--space-2);
  }
  h3 {
    min-inline-size: 0;
    margin: 0;
    overflow-wrap: anywhere;
    font: var(--type-body-strong);
    letter-spacing: var(--type-body-strong-tracking);
  }
  /* The steps lie over the picture's sides, or beside it where there is room. */
  .picture {
    position: relative;
    display: grid;
    grid-template-rows: minmax(0, 1fr);
    grid-template-columns: minmax(0, 1fr);
    gap: var(--space-3);
    min-block-size: 0;
  }
  .picture.onTop {
    grid-template-columns: auto minmax(0, 1fr) auto;
  }
  .picture > :global(.nav) {
    position: absolute;
    z-index: 1;
    inset-block: 0;
    margin-block: auto;
    border-radius: var(--radius-full);
    background: var(--surface-raised);
    color: var(--ink);
  }
  .picture > :global(.nav:first-child) {
    inset-inline-start: var(--space-2);
  }
  .picture > :global(.nav:last-child) {
    inset-inline-end: var(--space-2);
  }
  .picture.onTop > :global(.nav) {
    position: static;
  }
  .stage {
    position: relative;
    display: grid;
    place-items: center;
    border-radius: var(--radius-md);
    color: var(--ink);
    overflow: hidden;
    /* A sideways swipe is the viewer's; up and down and the pinch zoom stay the browser's. */
    touch-action: pan-y pinch-zoom;
  }
  .stage img,
  .stage video {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: contain;
  }
  /* As large as the picture is drawn, so that no light shows beside it. */
  .behind {
    position: absolute;
    inset: 0;
    container-type: size;
  }
  .paper {
    position: absolute;
    inset: 0;
    margin: auto;
    inline-size: min(100cqw, 100cqh * var(--shape));
    aspect-ratio: var(--shape);
  }
  /* White in every theme, as the server puts it under a preview. */
  .paper,
  .canvas.actual .onPaper {
    background: white;
  }
  .canvas.actual .behind {
    display: none;
  }
  .placeholder {
    filter: blur(var(--space-2));
  }
  /* Actual size: the image at its own pixels, scrolled inside the stage. */
  .canvas.actual {
    position: absolute;
    inset: 0;
    display: flex;
    overflow: auto;
    /* The photo pans every way here. */
    touch-action: auto;
  }
  /* The photo and the frames on it, which scroll together at actual size. */
  .sheet {
    display: contents;
  }
  .canvas.actual .sheet {
    display: block;
    position: relative;
    flex: none;
    margin: auto;
    width: calc(var(--zoom-w) * 1px);
    height: calc(var(--zoom-h) * 1px);
  }
  .canvas.actual img {
    object-fit: fill;
  }
  .canvas.actual .placeholder {
    display: none;
  }
  .notice {
    position: absolute;
    inset-block-start: var(--space-3);
    inset-inline: var(--space-3);
    margin: 0;
    padding: var(--space-1) var(--space-2);
    border-radius: var(--radius-sm);
    color: var(--ink);
    background: var(--surface-raised);
    font: var(--type-label);
    letter-spacing: var(--type-label-tracking);
  }
  /* The one place the viewer says what happened; with nothing to say it shows no box. */
  .state-notice:empty {
    padding: 0;
    background: none;
  }
  .behind-more {
    display: none;
  }
  .viewer-actions:not(.labelled) .behind-more {
    display: contents;
  }
  .viewer-actions:not(.labelled) .tools :global(.beside) {
    display: none;
  }
  .viewer-actions {
    flex: 1 1 auto;
    min-width: 0;
  }
  .tools {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: var(--space-2);
  }
  .onTop .tools {
    justify-content: flex-end;
  }
  :global(.favourite[aria-pressed="true"]) {
    color: var(--ink);
  }
  :global(.favourite[aria-pressed="true"] svg) {
    fill: currentColor;
  }
  :global(.favourite[aria-disabled="true"]) {
    cursor: progress;
  }
  .unavailable {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-2);
    color: var(--ink-muted);
    font: var(--type-label);
    letter-spacing: var(--type-label-tracking);
  }
  :global(.nav[aria-disabled="true"]) {
    opacity: var(--opacity-disabled);
    cursor: not-allowed;
  }
  .badge {
    position: absolute;
    inset-block-end: var(--space-3);
    inset-inline-start: var(--space-3);
    padding: var(--space-1) var(--space-2);
    border-radius: var(--radius-sm);
    color: var(--ink);
    background: var(--surface-raised);
    font: var(--type-label);
    letter-spacing: var(--type-label-tracking);
  }
</style>
