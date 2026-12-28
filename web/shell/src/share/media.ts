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
  /** This link is done with: its token is handed out no more. */
  readonly release: () => void;
}

/** Absent in a private window of some browsers, and without a secure context. */
const workers = (): ServiceWorkerContainer | undefined =>
  (navigator as { serviceWorker?: ServiceWorkerContainer }).serviceWorker;

const script = (): string => new URL(WORKER, location.origin).href;
const controlled = (container: ServiceWorkerContainer): boolean =>
  container.controller?.scriptURL === script();

/** When the page itself goes; one kept for Back still needs its worker then. */
function onLeave(run: () => void): void {
  addEventListener("pagehide", (event) => {
    if (!event.persisted) run();
  });
}

const unregister = (registration: ServiceWorkerRegistration): void => {
  void registration.unregister().catch(() => undefined);
};

let cleared: Promise<void> | undefined;

/**
 * Removes a worker an earlier page left behind; once for this page. One that controls this page
 * goes only when the page does: a browser may hold up the requests of a page whose worker is
 * unregistered under it.
 */
export function clearLeftover(): Promise<void> {
  cleared ??= (async () => {
    const container = workers();
    const found = await container?.getRegistration(SCOPE);
    // The app's own worker also covers this address; only ours has this scope.
    if (!container || found?.scope !== new URL(SCOPE, location.origin).href)
      return;
    if (controlled(container))
      onLeave(() => {
        unregister(found);
      });
    else await found.unregister();
  })().catch(() => undefined);
  return cleared;
}

/** The link the page shows now, under its own address. */
interface Current {
  readonly nonce: string;
  readonly link: Pick<LinkSession, "token" | "refused">;
  readonly busy: () => void;
}

/** One worker for the page, whichever links it shows in turn. */
function helper(container: ServiceWorkerContainer) {
  let current: Current | undefined;
  let registration: ServiceWorkerRegistration | undefined;

  container.addEventListener(
    "message",
    (event: MessageEvent<{ type?: string; nonce?: string } | null>) => {
      const port = event.ports[0];
      const open = current;
      if (event.data?.type !== "stube-media" || !port) return;
      if (!open || event.data.nonce !== open.nonce) return;
      const { link, busy } = open;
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
  );
  container.startMessages();

  /** Settles when the worker controls the page; never, where the browser does not answer. */
  const started = (async () => {
    await clearLeftover();
    registration = await container.register(WORKER);
    onLeave(() => {
      if (registration) unregister(registration);
    });
    if (controlled(container)) return;
    const taken = new Promise<void>((done) => {
      container.addEventListener("controllerchange", () => {
        if (controlled(container)) done();
      });
    });
    // A worker another page already runs does not claim this one by itself.
    registration.active?.postMessage("stube-claim");
    await taken;
  })().catch(() => undefined);

  return (link: Current["link"], busy: Current["busy"]): Media => {
    const nonce = Array.from(
      crypto.getRandomValues(new Uint8Array(16)),
      (byte) => byte.toString(16).padStart(2, "0"),
    ).join("");
    current = { nonce, link, busy };
    return {
      ready: Promise.race([
        started,
        new Promise<void>((done) => setTimeout(done, WAIT)),
      ]),
      streamUrl: (path) => {
        const file = CONTENT.exec(path)?.[1];
        return file &&
          current?.nonce === nonce &&
          registration &&
          controlled(container)
          ? new URL(`${SCOPE}media/${nonce}/${file}`, location.origin).href
          : undefined;
      },
      release: () => {
        if (current?.nonce === nonce) current = undefined;
      },
    };
  };
}

let shared: ReturnType<typeof helper> | undefined;

/**
 * `undefined` where this browser plays without the worker. Nothing here is waited for without
 * a limit: a browser may never answer.
 */
export function startMedia(
  link: Current["link"],
  busy: Current["busy"],
): Media | undefined {
  const container = workers();
  if (!container || !takesWorker(navigator.userAgent)) return undefined;
  shared ??= helper(container);
  return shared(link, busy);
}
