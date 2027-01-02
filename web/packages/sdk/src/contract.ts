/**
 * The web module contract (design D3), version 1.7.0: what a module bundle exports and what
 * every host (web shell, share page, mobile webview) hands it.
 */

/** Stops a subscription or releases a registration. */
export type Unsubscribe = () => void;

/** What `mount` and background mounts return; the host calls `unmount` once. */
export interface MountHandle {
  unmount(): void | Promise<void>;
}

/** Mounts a background surface (design D12) into `el`. */
export type BackgroundMount = (
  el: HTMLElement,
  ctx: BackgroundContext,
) => MountHandle | Promise<MountHandle>;

/** The exports of a bundle's entry module. */
export interface ModuleBundle {
  /** Runs once per window. */
  mount(
    el: HTMLElement,
    ctx: ModuleContext,
  ): MountHandle | Promise<MountHandle>;
  /** Background surfaces by id, started with `ctx.background.start`. */
  readonly backgrounds?: Readonly<Record<string, BackgroundMount>>;
}

/** A Stube object as modules pass it around: in intents, drags and object lookups. */
export interface ObjectRef {
  /** A global id, `stube:<module>:<type>:<uuid>`. */
  readonly id: string;
  /** `<module>/<type>`, matching the id. */
  readonly type: string;
  readonly title?: string;
  readonly mime?: string;
  /** Module-qualified client route (`/files/folder/<id>`), when known. */
  readonly deep_link?: string;
}

/**
 * One file a host already uploaded for the person: enough to claim it, nothing of the device.
 * There is no upload id, path or URI; the server holds the claim for this household and account.
 */
export interface UploadClaim {
  /** The name to show: no path separator or control character. */
  readonly name: string;
  /** The media type, such as `application/pdf`. */
  readonly type: string;
  /** The BLAKE3 of the bytes, 64 lowercase hexadecimal characters. */
  readonly blake3: string;
  /** The size in bytes. */
  readonly size: number;
  /** When the claim lapses: an ISO 8601 UTC instant such as `2026-12-19T10:30:00.000Z`. */
  readonly claimExpiresAt: string;
}

/** Why a window was opened with objects or files. */
export type Intent =
  | { readonly kind: "open"; readonly objects: readonly ObjectRef[] }
  | {
      readonly kind: "share";
      readonly objects?: readonly ObjectRef[];
      readonly files?: readonly File[];
      /**
       * From 1.3.0, present only where the host uploaded the files before opening the module
       * (the mobile webview host, once, at mount of the module's share route). Never replayed
       * on a retry or on another route. A module that reads it declares `^1.3`; `files` stays
       * for hosts that hand over browser files.
       */
      readonly uploads?: readonly UploadClaim[];
    };

/** Who the module runs for. A `link` session is a public share link (design D27). */
export interface SessionInfo {
  readonly kind: "user" | "link";
  readonly accountId: string | null;
  readonly householdId: string;
  readonly role: string;
  readonly displayName: string;
  readonly locale: string;
  readonly timeZone: string;
  readonly scopes: readonly string[];
}

/** Same-origin API access. `fetch` adds credentials, CSRF and idempotency headers. */
export interface ApiAccess {
  fetch(path: string, init?: RequestInit): Promise<Response>;
  /** Builds a same-origin URL for native media elements; the server authorizes each request. */
  mediaUrl(path: string): string;
  /**
   * From 1.5.0. A URL a media element can play `path` from where its own requests carry no
   * credential, read in ranges as it plays. `undefined` where the host has no such URL for it;
   * a host whose `mediaUrl` already authorizes leaves this out.
   */
  streamUrl?(path: string): string | undefined;
}

export interface ThemeState {
  readonly scheme: "light" | "dark";
  readonly contrast: "normal" | "more";
  readonly reducedMotion: boolean;
  onChange(cb: (theme: ThemeState) => void): Unsubscribe;
}

/** A `StateChange` (collection `<module>/<type>` → state per household), or a resync request. */
export type CollectionEvent =
  | {
      readonly kind: "changed";
      readonly changed: Readonly<
        Record<string, Readonly<Record<string, string>>>
      >;
    }
  | { readonly kind: "reset" };

/** The shared event stream (design D10), filtered to collections. */
export interface EventAccess {
  subscribe(
    collections: readonly string[],
    cb: (event: CollectionEvent) => void,
  ): Unsubscribe;
}

export interface ObjectAccess {
  /** Opens an object in the module that shows it (design D3, `openObject` resolution). */
  open(
    idOrRef: string | ObjectRef,
    opts?: { readonly mime?: string; readonly newWindow?: boolean },
  ): Promise<void>;
  resolve(ids: readonly string[]): Promise<readonly ObjectRef[]>;
  /**
   * From 1.2.0, present only where the host has a place to save a file. The host reads the
   * object's bytes itself and lets the person choose where they go; the page passes an id and
   * receives no bytes. Resolves `saved: false` when the person cancels, which is not an error.
   */
  save?(idOrRef: string | ObjectRef): Promise<SaveResult>;
  /** From 1.4.0, true when save also accepts a Files folder ID for a ZIP archive. */
  readonly folderArchives?: boolean;
  /**
   * From 1.6.0, present only where the host can save text a page made. The page passes a name, a
   * `text/csv` type and a callback that makes the text after the tap; the host checks the tap,
   * awaits the callback and saves the UTF-8 bytes itself. At most 1 MiB of UTF-8. Separate from
   * `save`, which stays ID-only.
   */
  saveText?(request: SaveTextRequest): Promise<SaveResult>;
}

/** What `ObjectAccess.saveText` takes. */
export interface SaveTextRequest {
  readonly name: string;
  readonly type: "text/csv";
  /** Makes the text; called by the host after it checked the recent tap. */
  text(): Promise<string>;
}

/** What `ObjectAccess.save` and `ObjectAccess.saveText` resolve. */
export interface SaveResult {
  readonly saved: boolean;
}

export type DropEffect = "copy" | "move" | "link";

/** The `application/x-stube-object` drag payload (design D13). */
export interface ObjectPayload {
  readonly v: 1;
  readonly items: readonly ObjectRef[];
  readonly source: { readonly module: string; readonly window: string };
}

/** Drag and drop between windows (design D13). */
export interface DragAndDrop {
  /** False where pointer dragging does not work; modules hide drag affordances then. */
  readonly pointerDrag: boolean;
  draggable(
    el: HTMLElement,
    getPayload: () => readonly ObjectRef[],
    opts: { readonly label: string; readonly effects?: readonly DropEffect[] },
  ): Unsubscribe;
  dropTarget(
    el: HTMLElement,
    opts: {
      readonly label: string;
      /** `<module>/<type>` or `<module>/*`. */
      readonly accept: readonly string[];
      readonly effects?: readonly DropEffect[];
      onDrop(payload: ObjectPayload, effect: DropEffect): void;
    },
  ): Unsubscribe;
  /** Opens the host's "Send to…" dialog, the keyboard alternative to dragging. */
  offer(items: readonly ObjectRef[]): void;
}

/** Background surfaces of this module (design D12). */
export interface BackgroundControl {
  start(surfaceId: string, input?: unknown): Promise<void>;
  stop(surfaceId: string): void;
  running(surfaceId: string): boolean;
}

export interface ToastOptions {
  readonly kind?: "info" | "success" | "error";
  readonly action?: { readonly label: string; run(): void };
}

/** One task's progress in the tray; `total: null` is indeterminate. */
export interface ProgressState {
  label: string;
  done: number;
  total: number | null;
}

/** What windows and background surfaces share. */
export interface BaseContext {
  /** The host's contract version, always a string such as `"1.0.0"`. */
  readonly contractVersion: string;
  readonly module: { readonly id: string; readonly version: string };
  /** The module's URL prefix, such as `/app/files`. */
  readonly basePath: string;
  readonly session: SessionInfo;
  readonly api: ApiAccess;
  readonly theme: ThemeState;
  readonly events: EventAccess;
  readonly objects: ObjectAccess;
  readonly dnd: DragAndDrop;
  readonly background: BackgroundControl;
  /** Reports a long-running task; `null` ends it. */
  progress(taskId: string, state: ProgressState | null): void;
  toast(message: string, opts?: ToastOptions): void;
  /**
   * Opens another app. Rejects when the host cannot; a `QuotaExceededError` means the window
   * limit, which the host has already told the person.
   */
  openModule(
    moduleId: string,
    path?: string,
    opts?: { readonly newWindow?: boolean },
  ): Promise<void>;
  /** Aborted when this mount ends. */
  readonly signal: AbortSignal;
}

export type WindowState = "normal" | "maximized" | "minimized";

/** The song a window plays, for the host to show outside that window (from 1.7.0). */
export interface Playing {
  readonly title: string;
  readonly by: string;
  /** From `ctx.api.mediaUrl`; the host shows no cover from another address. */
  readonly cover: string | null;
  readonly paused: boolean;
  /** Pauses, or plays on. */
  toggle(): void;
  /** Absent at the last one. */
  next?(): void;
  /** Called after the host brought the window to the front. */
  show(): void;
}

export interface WindowHandle {
  /** `w_<uuidv7>`, stable across reloads. */
  readonly id: string;
  readonly presentation: "window" | "fullscreen";
  readonly focused: boolean;
  readonly state: WindowState;
  setTitle(title: string): void;
  setBadge(count: number | null): void;
  /**
   * From 1.7.0, present only where the host has a place for it. `null` takes the song back; the
   * host does so itself when the window or the mount ends.
   */
  setPlaying?(playing: Playing | null): void;
  focus(): void;
  close(): void;
  onStateChange(cb: (window: WindowHandle) => void): Unsubscribe;
  /** A guard that answers `false` keeps the window open. */
  onBeforeClose(cb: () => boolean | Promise<boolean>): Unsubscribe;
}

/** A module-relative route (`/folder/<id>`); `basePath + path` is the URL. */
export interface Route {
  readonly path: string;
  readonly query: URLSearchParams;
}

/** What a window's `mount` receives. */
export interface ModuleContext extends BaseContext {
  readonly window: WindowHandle;
  readonly route: Route;
  onRouteChange(cb: (route: Route) => void): Unsubscribe;
  navigate(path: string, opts?: { readonly replace?: boolean }): void;
  readonly intent: Intent | null;
}

/** What a background surface's mount receives: no window, a slot instead. */
export interface BackgroundContext extends BaseContext {
  readonly surface: {
    readonly id: string;
    readonly slot: "mini-player";
    close(): void;
    onInput(cb: (input: unknown) => void): Unsubscribe;
  };
}
