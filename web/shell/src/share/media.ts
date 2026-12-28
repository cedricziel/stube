/**
 * The share page's side of its media worker (design D27): registers it, hands it this page's
 * token when it asks, and names the addresses it answers for this page.
 */
import type { LinkSession } from "./redeem.ts";

const SCOPE = "/s/";
const WORKER = "/s/media-worker.js";
const CONTENT =
  /^\/api\/files\/v1\/files\/([0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12})\/content\?disposition=inline$/;
/** The page opens after this long, with the worker or without. */
const WAIT = 1500;

/**
 * Not Firefox: playing through a worker takes it about twice the memory, growing with the
 * file, so it keeps the download offer. Elsewhere the extra does not grow with the file.
 */
export const takesWorker = (userAgent: string): boolean =>
  !userAgent.includes("Firefox/");

export interface Media {
  /** Settles when the worker is in control, or when the page should wait no longer. */
  readonly ready: Promise<void>;
  /** Looks at how things stand now: a worker that arrives late is used from then on. */
  readonly streamUrl: (path: string) => string | undefined;
  /** Unregisters the worker. A page still playing through it keeps it until that page goes. */
  readonly leave: () => void;
}

/** Absent in a private window of some browsers, and without a secure context. */
const workers = (): ServiceWorkerContainer | undefined =>
  (navigator as { serviceWorker?: ServiceWorkerContainer }).serviceWorker;

let cleared: Promise<void> | undefined;

/** Unregisters a worker an earlier page left behind; once for this page. */
export function clearLeftover(): Promise<void> {
  cleared ??= (async () => {
    const found = await workers()?.getRegistration(SCOPE);
    // The app's own worker also covers this address; only ours has this scope.
    if (found?.scope === new URL(SCOPE, location.origin).href)
      await found.unregister();
  })().catch(() => undefined);
  return cleared;
}

/**
 * `undefined` where this browser plays without the worker. Nothing here is waited for without
 * a limit: a browser may never answer.
 */
export function startMedia(
  link: Pick<LinkSession, "token" | "refused">,
  busy: () => void,
): Media | undefined {
  const container = workers();
  if (!container || !takesWorker(navigator.userAgent)) return undefined;
  const nonce = Array.from(crypto.getRandomValues(new Uint8Array(16)), (byte) =>
    byte.toString(16).padStart(2, "0"),
  ).join("");
  const script = new URL(WORKER, location.origin).href;
  const mine = (): boolean => container.controller?.scriptURL === script;
  const listening = new AbortController();
  const { signal } = listening;
  let registration: ServiceWorkerRegistration | undefined;
  let left = false;
  /** Asked anew each time: the page may be left while something is awaited. */
  const gone = (): boolean => left;
  const unregister = (): void => {
    void registration?.unregister().catch(() => undefined);
  };

  container.addEventListener(
    "message",
    (event: MessageEvent<{ type?: string; nonce?: string } | null>) => {
      const port = event.ports[0];
      if (event.data?.type !== "stube-media" || event.data.nonce !== nonce)
        return;
      if (!port) return;
      port.onmessage = (told: MessageEvent<{ refused: number }>) => {
        const { refused } = told.data;
        if (refused === 429) busy();
        else if ([401, 403, 404].includes(refused)) void link.refused();
      };
      void link.token().then(
        (token) => {
          port.postMessage({ token });
        },
        () => {
          // Said at once, so the element does not wait; the page asks what became of the link.
          port.postMessage({ token: null });
          void link.refused();
        },
      );
    },
    { signal },
  );
  container.startMessages();

  const started = (async () => {
    await clearLeftover();
    if (gone()) return;
    registration = await container.register(WORKER);
    // Registered after the page was left: nothing else would remove it.
    if (gone()) {
      unregister();
      return;
    }
    if (mine()) return;
    const controlled = new Promise<void>((done) => {
      container.addEventListener(
        "controllerchange",
        () => {
          if (mine()) done();
        },
        { signal },
      );
    });
    // A worker another page already runs does not claim this one by itself.
    registration.active?.postMessage("stube-claim");
    await controlled;
  })().catch(() => undefined);

  return {
    ready: Promise.race([
      started,
      new Promise<void>((done) => setTimeout(done, WAIT)),
    ]),
    streamUrl: (path) => {
      const file = CONTENT.exec(path)?.[1];
      return file && !gone() && registration && mine()
        ? new URL(`${SCOPE}media/${nonce}/${file}`, location.origin).href
        : undefined;
    },
    leave: () => {
      left = true;
      listening.abort();
      unregister();
    },
  };
}
