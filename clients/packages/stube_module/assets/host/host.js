// The host page's bridge (mobile-apps design D9, task 24.1): plain ES module, no build step.
//
// The app inlines this file into `host.html` and lists its SHA-256 in the page's CSP, so it
// cannot import anything relative and must not contain a closing script tag. It mounts a module
// bundle with the `ModuleContext` of the web contract (`@stube/sdk`, `BaseContext` and
// `ModuleContext`) and talks to the app through the `StubeBridge` JavaScript channel:
//
//   page -> app   StubeBridge.postMessage(JSON.stringify({ id, method, args }))
//   app -> page   window.__stubeBridgeReply(id, { result } | { error: { code, message } })
//                 window.__stubeBridgePush(type, payload)
//
// Before it imports the bundle the page sends `session.verify` with the account and household of
// the web session it read; the app replies `{ verified: true }` only when they are the ones it
// opened the module for, and the page fails with `session-mismatch` or `session-unverified`
// otherwise.
//
// A share whose files the app already uploaded (web contract 1.3.0, `Intent.uploads`) is not in
// the page's configuration or its URL: the configuration only says `uploads: "pending"`, and once
// the session is verified, before the bundle is imported, the page asks the app once with
// `uploads.take`. The app answers `{ uploads }`, or the error `stale` or `denied`, which fails the
// mount with `uploads-stale` or `uploads-denied`. Claims are checked here, copied down to their
// five fields and frozen; they are never logged.
//
// A service the app does not provide yet answers `{ error: { code: "unavailable" } }`: its
// promise rejects with `BridgeUnavailableError`, and calls that cannot reject are logged and
// reported once per method. Nothing here pretends a missing service worked.

/** The error a call rejects with when the app does not provide the service yet. */
export class BridgeUnavailableError extends Error {
  constructor(method) {
    super(`${method} is not available in this app yet`);
    this.name = "BridgeUnavailableError";
    this.method = method;
  }
}

/** Whether `version` satisfies a caret range such as `^1` or `^1.2`. */
export function satisfiesContract(range, version) {
  const want = /^\^(\d+)(?:\.(\d+))?(?:\.(\d+))?$/.exec(range);
  const have = /^(\d+)\.(\d+)\.(\d+)$/.exec(version);
  if (!want || !have) return false;
  const parts = (match) => match.slice(1).map((part) => Number(part ?? 0));
  const [wantMajor, wantMinor, wantPatch] = parts(want);
  const [major, minor, patch] = parts(have);
  if (major !== wantMajor) return false;
  if (major === 0 && minor !== wantMinor) return false;
  if (minor !== wantMinor) return minor > wantMinor;
  return patch >= wantPatch;
}

/** The most UTF-8 bytes of text a page may save; the app checks the same again. */
export const SAVE_TEXT_MAX_BYTES = 1024 * 1024;

/** The most UTF-16 code units of an encoded `objects.saveText` message, envelope included. */
export const SAVE_TEXT_MAX_MESSAGE_LENGTH = 2 * 1024 * 1024;

const MAX_UPLOAD_CLAIMS = 100;
const CLAIM_NAME = /^[^/\\\u0000-\u001f\u007f]{1,255}$/;
const CLAIM_TYPE = /^[^\s/]{1,127}\/[^\s/]{1,127}$/;
const CLAIM_BLAKE3 = /^[0-9a-f]{64}$/;
const CLAIM_INSTANT = /^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:\.\d{1,9})?Z$/;

/**
 * The claims of an `uploads.take` answer as the module gets them, or null when the answer is not
 * a non-empty list of well-formed claims. Only the five contract fields survive, so an upload id
 * or a path the app should not have sent never reaches the module.
 */
export function readUploadClaims(list) {
  if (!Array.isArray(list) || list.length === 0 || list.length > MAX_UPLOAD_CLAIMS) return null;
  const claims = [];
  for (const entry of list) {
    if (entry === null || typeof entry !== "object") return null;
    const { name, type, blake3, size, claimExpiresAt } = entry;
    if (
      typeof name !== "string" ||
      !CLAIM_NAME.test(name) ||
      name === "." ||
      name === ".." ||
      typeof type !== "string" ||
      !CLAIM_TYPE.test(type) ||
      typeof blake3 !== "string" ||
      !CLAIM_BLAKE3.test(blake3) ||
      !Number.isSafeInteger(size) ||
      size < 0 ||
      typeof claimExpiresAt !== "string" ||
      !CLAIM_INSTANT.test(claimExpiresAt) ||
      Number.isNaN(Date.parse(claimExpiresAt))
    )
      return null;
    claims.push(Object.freeze({ name, type, blake3, size, claimExpiresAt }));
  }
  return Object.freeze(claims);
}

const SAFE_METHODS = new Set(["GET", "HEAD", "OPTIONS"]);
const NETWORK_RETRIES = 2;

/** Same-origin absolute paths only: no scheme, no `//host`, no backslash tricks. */
const isLocalPath = (path) =>
  typeof path === "string" &&
  path.startsWith("/") &&
  !path.startsWith("//") &&
  !path.includes("\\");

/** A module-relative path: absolute, no empty or dot segment, so a module cannot leave its prefix. */
export function isModulePath(path) {
  if (typeof path !== "string" || !path.startsWith("/") || path.includes("#")) return false;
  const [pathname] = path.split("?", 1);
  const safe = (segment) => {
    try {
      const decoded = decodeURIComponent(segment);
      return (
        decoded !== "" &&
        !decoded.includes("\\") &&
        decoded.split("/").every((part) => part !== "." && part !== "..")
      );
    } catch {
      return false;
    }
  };
  return pathname === "/" || pathname.replace(/(.)\/$/, "$1").split("/").slice(1).every(safe);
}

/**
 * The message channel to the app. `send` posts a request and settles with the app's reply;
 * `receive` is what `window.__stubeBridgeReply` calls.
 */
export function createTransport(channel) {
  // Taken before a module runs, so that it cannot put its own in their place and read along.
  // For the same reason a message has no prototype: a `toJSON` there would see it.
  const { stringify } = JSON;
  const post = channel.postMessage.bind(channel);
  let next = 0;
  const pending = new Map();
  const warned = new Set();
  const unavailable = (method) => {
    if (warned.has(method)) return;
    warned.add(method);
    console.warn(new BridgeUnavailableError(method).message);
  };
  return {
    /** Resolves with the result; rejects with `BridgeUnavailableError` or the app's error. */
    send(method, args = {}, { maxLength } = {}) {
      const id = ++next;
      const raw = stringify({ __proto__: null, id, method, args });
      if (maxLength !== undefined && raw.length > maxLength)
        return Promise.reject(Object.assign(new Error("The message is too large to send"), { code: "too-large" }));
      return new Promise((resolve, reject) => {
        pending.set(id, { method, resolve, reject });
        post(raw);
      });
    },
    /** For calls whose contract has no result: reports a refusal instead of dropping it. */
    notify(method, args = {}) {
      this.send(method, args).catch((error) => {
        if (error instanceof BridgeUnavailableError) unavailable(method);
        else console.error(`${method} failed: ${error.message}`);
      });
    },
    receive(id, reply) {
      const call = pending.get(id);
      if (!call) return;
      pending.delete(id);
      if (reply && "error" in reply) {
        const { code, message } = reply.error ?? {};
        if (code === "unavailable") call.reject(new BridgeUnavailableError(call.method));
        else call.reject(Object.assign(new Error(message ?? call.method), { code }));
      } else call.resolve(reply?.result);
    },
  };
}

/** `ctx.api` (design D16): same-origin requests with the session cookie, CSRF and idempotency. */
export function createApi({ origin, fetch, accountId, householdId, newKey, onUnauthenticated }) {
  async function send(path, init, method) {
    const unsafe = !SAFE_METHODS.has(method);
    const headers = new Headers(init.headers);
    if (unsafe) {
      // Another webview's handoff replaces the shared cookie. Bind this write to the
      // current cookie only if it still represents the identity verified at mount.
      const response = await fetch("/bff/session", { credentials: "same-origin", signal: init.signal });
      if (!response.ok) return response;
      const current = await response.json();
      if (
        current?.account_id !== accountId ||
        current.household_id !== householdId ||
        typeof current.csrf_token !== "string" ||
        !current.csrf_token
      )
        throw new Error("The web session no longer matches this module");
      headers.set("X-Stube-CSRF", current.csrf_token);
      if (!headers.has("Idempotency-Key")) headers.set("Idempotency-Key", newKey());
    }
    const request = { ...init, method, headers, credentials: "same-origin" };
    for (let attempt = 0; ; attempt++) {
      try {
        return await fetch(path, request);
      } catch (error) {
        // Only keyed requests are safe to repeat; a consumed stream body cannot be sent again.
        if (
          !unsafe ||
          error?.name === "AbortError" ||
          attempt >= NETWORK_RETRIES ||
          init.body instanceof ReadableStream
        )
          throw error;
      }
    }
  }
  return {
    mediaUrl(path) {
      if (!isLocalPath(path))
        throw new TypeError(`ctx.api.mediaUrl takes a same-origin path: ${path}`);
      const url = new URL(path, origin);
      if (url.origin !== new URL(origin).origin)
        throw new TypeError(`ctx.api.mediaUrl takes a same-origin path: ${path}`);
      return url.href;
    },
    async fetch(path, init = {}) {
      if (!isLocalPath(path))
        throw new TypeError(`ctx.api.fetch takes a same-origin path: ${path}`);
      const response = await send(path, init, (init.method ?? "GET").toUpperCase());
      // The linked web session ended with the app's family: the app shows "Sign in again".
      if (response.status === 401) {
        const problem = await response
          .clone()
          .json()
          .catch(() => null);
        if (problem?.type === "urn:stube:problem:unauthenticated") onUnauthenticated();
      }
      return response;
    },
  };
}

/** Text this much smaller or larger than normal still fits the pages. */
const TEXT_SCALE = { min: 0.85, max: 2 };

/** The theme the app reports; `apply` mirrors it into the attributes the token styles select on. */
export function createTheme(initial, root) {
  const listeners = new Set();
  let current = { scheme: "light", contrast: "normal", reducedMotion: false, ...initial };
  const state = {
    get scheme() {
      return current.scheme;
    },
    get contrast() {
      return current.contrast;
    },
    get reducedMotion() {
      return current.reducedMotion;
    },
    onChange(cb) {
      // One entry per subscription, so subscribing a callback twice needs two unsubscribes.
      const entry = (theme) => {
        cb(theme);
      };
      listeners.add(entry);
      return () => {
        listeners.delete(entry);
      };
    },
  };
  const reflect = () => {
    root.dataset.theme = current.scheme;
    root.dataset.contrast = current.contrast;
    root.dataset.motion = current.reducedMotion ? "reduce" : "normal";
    // The text size of the phone. The text styles of the tokens multiply by it.
    const { textScale } = current;
    if (Number.isFinite(textScale) && textScale !== 1)
      root.style.setProperty(
        "--text-scale",
        String(Math.min(TEXT_SCALE.max, Math.max(TEXT_SCALE.min, textScale))),
      );
    else root.style.removeProperty("--text-scale");
  };
  reflect();
  return {
    state,
    set(next) {
      current = { ...current, ...next };
      reflect();
      for (const cb of [...listeners]) cb(state);
    },
  };
}

/**
 * The `ModuleContext` of one mount. `deps` carries what the page learned (session, route, theme,
 * module) and the services; every other member goes through `transport`.
 */
export function createContext(deps) {
  const { transport, signal, module, contractVersion } = deps;
  const scoped = (set, cb) => {
    set.add(cb);
    return () => {
      set.delete(cb);
    };
  };
  const routeListeners = new Set();
  const closeGuards = new Set();
  const subscriptions = new Map();
  const surfaces = new Set();
  let route = toRoute(deps.route);
  let subscriptionIds = 0;

  function toRoute(path) {
    const url = new URL(path, "http://module.invalid");
    return { path: url.pathname, query: url.searchParams };
  }

  const ctx = {
    contractVersion,
    module,
    basePath: `/app/${module.id}`,
    signal,
    get session() {
      return deps.session();
    },
    api: deps.api,
    theme: deps.theme,
    events: {
      subscribe(collections, cb) {
        const id = ++subscriptionIds;
        subscriptions.set(id, cb);
        transport.send("events.subscribe", { id, collections: [...collections] }).catch((error) => {
          subscriptions.delete(id);
          if (error instanceof BridgeUnavailableError) console.warn(error.message);
          else console.error(`events.subscribe failed: ${error.message}`);
        });
        return () => {
          if (subscriptions.delete(id)) transport.notify("events.unsubscribe", { id });
        };
      },
    },
    objects: {
      open: (idOrRef, opts = {}) =>
        transport.send("objects.open", {
          object: idOrRef,
          mime: opts.mime ?? null,
          newWindow: opts.newWindow ?? false,
        }),
      resolve: (ids) => transport.send("objects.resolve", { ids: [...ids] }),
      // Only the id crosses: the app looks the object up, reads its bytes with its own session and
      // owns the dialog. A save asked without a tap or click is refused before it leaves the page.
      folderArchives: deps.folderArchives === true,
      save: (idOrRef) => {
        if (globalThis.navigator?.userActivation?.isActive === false)
          return Promise.reject(Object.assign(new Error("A save needs a tap"), { code: "not-allowed" }));
        const id = typeof idOrRef === "string" ? idOrRef : idOrRef?.id;
        return transport.send("objects.save", { object: id });
      },
      // A page-made table: the tap is checked when saveText is called, then the page makes the
      // text. Both the UTF-8 text and the encoded message are bounded before posting; the app
      // checks the text again and owns the path.
      ...(deps.saveText === true
        ? {
            saveText: async (request) => {
              if (globalThis.navigator?.userActivation?.isActive === false)
                throw Object.assign(new Error("A save needs a tap"), { code: "not-allowed" });
              const { name, type, text } = request ?? {};
              if (typeof name !== "string" || typeof type !== "string" || typeof text !== "function")
                throw Object.assign(new Error("saveText takes a name, type and text"), { code: "invalid-argument" });
              if (type !== "text/csv")
                throw Object.assign(new Error("Only text/csv can be saved"), { code: "invalid-argument" });
              const value = await text();
              if (typeof value !== "string")
                throw Object.assign(new Error("The text is not text"), { code: "invalid-argument" });
              if (new TextEncoder().encode(value).byteLength > SAVE_TEXT_MAX_BYTES)
                throw Object.assign(new Error("The table is too large to save"), { code: "too-large" });
              return transport.send(
                "objects.saveText",
                { name, type, text: value },
                { maxLength: SAVE_TEXT_MAX_MESSAGE_LENGTH },
              );
            },
          }
        : {}),
    },
    dnd: {
      // One module is visible at a time, so there is nothing to drag between.
      pointerDrag: false,
      draggable: () => () => undefined,
      dropTarget: () => () => undefined,
      offer: (items) => {
        transport.notify("dnd.offer", { items });
      },
    },
    background: {
      start: async (surfaceId, input) => {
        await transport.send("background.start", { surfaceId, input: input ?? null });
        surfaces.add(surfaceId);
      },
      stop: (surfaceId) => {
        surfaces.delete(surfaceId);
        transport.notify("background.stop", { surfaceId });
      },
      running: (surfaceId) => surfaces.has(surfaceId),
    },
    progress: (taskId, state) => {
      transport.notify("progress", { taskId, state });
    },
    toast: (message, opts = {}) => {
      // Action callbacks cannot cross the channel; only the kind does.
      transport.notify("toast", { message, kind: opts.kind ?? "info" });
    },
    openModule: (moduleId, path, opts = {}) =>
      transport.send("openModule", { moduleId, path: path ?? null, newWindow: opts.newWindow ?? false }),
    window: {
      id: deps.windowId,
      presentation: "fullscreen",
      focused: true,
      state: "maximized",
      setTitle: (title) => {
        transport.notify("window.setTitle", { title });
      },
      setBadge: (count) => {
        transport.notify("window.setBadge", { count });
      },
      // One module fills the screen, so there is nothing to bring forward.
      focus: () => undefined,
      close: () => {
        transport.notify("window.close");
      },
      // The window state never changes, so the callback never runs.
      onStateChange: () => () => undefined,
      onBeforeClose: (cb) => scoped(closeGuards, cb),
    },
    get route() {
      return route;
    },
    onRouteChange: (cb) => scoped(routeListeners, cb),
    navigate(path, opts = {}) {
      if (!isModulePath(path)) throw new TypeError(`ctx.navigate takes a module-relative path: ${path}`);
      route = toRoute(path);
      transport.notify("navigate", { path, replace: opts.replace === true });
      for (const cb of [...routeListeners]) cb(route);
    },
    intent: deps.intent ?? null,
  };

  return {
    ctx,
    /** The app moved the route (the back gesture); the module hears it as any route change. */
    routeChanged(path) {
      route = toRoute(path);
      for (const cb of [...routeListeners]) cb(route);
    },
    /** The app delivers an event of one of the module's subscriptions. */
    deliverEvent(id, event) {
      subscriptions.get(id)?.(event);
    },
    /** The app is about to leave the module; false when a guard keeps it open. */
    async allowClose() {
      for (const guard of [...closeGuards]) if (!(await guard())) return false;
      return true;
    },
  };
}

/** Ids from the shell document's stylesheets, which carry the tokens and `@stube/ui` styles. */
async function sharedStylesheets(fetch) {
  try {
    const response = await fetch("/", { credentials: "same-origin" });
    if (!response.ok) return [];
    const document = new DOMParser().parseFromString(await response.text(), "text/html");
    return [...document.querySelectorAll('link[rel="stylesheet"]')]
      .map((link) => link.getAttribute("href"))
      .filter(isLocalPath);
  } catch {
    return [];
  }
}

const stylesheet = (href) => Object.assign(document.createElement("link"), { rel: "stylesheet", href });

/** Asks the app for the pending claims once; rejects when it refuses or the answer is malformed. */
async function takeUploads(transport) {
  const reply = await transport.send("uploads.take", {});
  const claims = readUploadClaims(reply?.uploads);
  if (!claims) throw Object.assign(new Error("The claims are not well-formed"), { code: "denied" });
  return claims;
}

/** Fetches the session, imports the bundle and mounts it; reports `ready` or `failed` to the app. */
export async function startHost(env) {
  const { config, transport, fetch = globalThis.fetch.bind(globalThis) } = env;
  const root = env.root ?? document.documentElement;
  const abort = new AbortController();
  const theme = createTheme(config.theme, root);
  let session = null;
  const fail = (code, message) => {
    transport.notify("failed", { code, message });
  };

  const bundle = config.bundle;
  if (!bundle || !satisfiesContract(bundle.contract, config.contractVersion)) {
    fail("needs-newer-app", `${config.module.id} needs web contract ${bundle?.contract ?? "none"}`);
    return null;
  }

  const response = await fetch("/bff/session", { credentials: "same-origin" }).catch(() => null);
  if (response?.status === 401) {
    transport.notify("unauthenticated");
    return null;
  }
  if (!response?.ok) {
    fail("session-unavailable", "The web session could not be read");
    return null;
  }
  const info = await response.json().catch(() => null);
  if (typeof info?.account_id !== "string" || typeof info.household_id !== "string") {
    fail("session-unavailable", "The web session could not be read");
    return null;
  }
  // The app knows which account and household it opened this module for. A bundle is only
  // imported once the app has confirmed that the cookie's session is that one.
  try {
    const verdict = await transport.send("session.verify", {
      accountId: info.account_id,
      householdId: info.household_id,
    });
    if (verdict?.verified !== true) throw new Error("The session was not verified");
  } catch (error) {
    if (error?.code === "session-mismatch")
      fail("session-mismatch", "The web session belongs to another account or household");
    else fail("session-unverified", "The web session could not be checked");
    return null;
  }
  session = {
    kind: "user",
    accountId: info.account_id,
    householdId: info.household_id,
    role: info.role,
    displayName: info.display_name,
    locale: env.locale ?? config.locale ?? navigator.language,
    timeZone: env.timeZone ?? Intl.DateTimeFormat().resolvedOptions().timeZone,
    scopes: info.scopes,
  };

  // The page's configuration is not a place for claims: only the marker is read, and a share
  // that is not pending keeps whatever else it says except `uploads`.
  let intent = config.intent ?? null;
  if (intent?.kind === "share" && "uploads" in intent) {
    const { uploads: marker, ...rest } = intent;
    intent = rest;
    if (marker === "pending") {
      const claims = await takeUploads(transport).catch((error) => error);
      if (!Array.isArray(claims)) {
        fail(
          claims?.code === "stale" ? "uploads-stale" : "uploads-denied",
          claims?.code === "stale"
            ? "The shared files are no longer available to claim"
            : "The shared files could not be handed to the module",
        );
        return null;
      }
      intent = { ...rest, uploads: claims };
    }
  }

  const api = createApi({
    origin: env.origin ?? location.origin,
    fetch,
    accountId: info.account_id,
    householdId: info.household_id,
    newKey: () => `"${crypto.randomUUID()}"`,
    onUnauthenticated: () => {
      transport.notify("unauthenticated");
    },
  });
  const context = createContext({
    transport,
    signal: abort.signal,
    module: config.module,
    contractVersion: config.contractVersion,
    folderArchives: config.folderArchives,
    saveText: config.saveText,
    windowId: `w_${crypto.randomUUID()}`,
    session: () => session,
    api,
    theme: theme.state,
    route: config.route ?? "/",
    intent,
  });

  let mounted;
  try {
    const [entry, styles] = await Promise.all([
      (env.importModule ?? ((url) => import(/* @vite-ignore */ url)))(bundle.entry),
      sharedStylesheets(fetch),
    ]);
    if (typeof entry?.mount !== "function") throw new Error("The module exports no mount function");
    const host = document.getElementById("module");
    const shadow = host.attachShadow({ mode: "open" });
    const container = document.createElement("div");
    container.className = "module";
    container.style.blockSize = "100%";
    // Styles in the shadow root cannot select on the page's attributes, so motion is repeated
    // here. Theme and contrast reach them as inherited token values.
    const reflectMotion = () => {
      container.dataset.motion = root.dataset.motion;
    };
    reflectMotion();
    theme.state.onChange(reflectMotion);
    for (const href of styles) document.head.append(stylesheet(href));
    const links = [...styles, ...bundle.css].map(stylesheet);
    const loaded = links.map(
      (link) =>
        new Promise((resolve) => {
          link.addEventListener("load", resolve, { once: true });
          link.addEventListener("error", resolve, { once: true });
        }),
    );
    shadow.replaceChildren(...links, container);
    await Promise.all(loaded);
    mounted = await entry.mount(container, context.ctx);
  } catch (error) {
    console.error(error);
    abort.abort();
    fail("mount-failed", `${config.module.id} could not be loaded`);
    return null;
  }

  const unmount = async () => {
    try {
      await mounted.unmount();
    } finally {
      abort.abort();
    }
  };
  transport.notify("ready", { route: context.ctx.route.path });
  return {
    ctx: context.ctx,
    unmount,
    theme: (next) => {
      theme.set(next);
    },
    route: context.routeChanged,
    event: context.deliverEvent,
    allowClose: context.allowClose,
  };
}

/** Wires the page to the app: the channel, the push entry point and the reply entry point. */
export async function boot(global = globalThis) {
  const source = global.document.getElementById("stube-host");
  const { linkKey, ...config } = JSON.parse(source.textContent);
  // The module must not find the key: with it, a script could call or write without a tap.
  source.remove();
  const transport = createTransport(global.StubeBridge);
  global.__stubeBridgeReply = (id, reply) => {
    transport.receive(id, reply);
  };
  const starting = startHost({ config, transport });
  // Pushes that arrive while the bundle loads wait for the mount, in order.
  let queue = starting.then(() => undefined);
  global.__stubeBridgePush = (type, payload) => {
    queue = queue.then(async () => {
      const host = await starting;
      if (!host) return;
      if (type === "theme") host.theme(payload);
      else if (type === "route") host.route(payload.path);
      else if (type === "event") host.event(payload.id, payload.event);
      else if (type === "beforeClose")
        transport.notify("beforeClose.answer", {
          token: payload.token,
          allow: await host.allowClose(),
        });
      else if (type === "unmount") await host.unmount();
    });
  };
  // The app has one page. A link that asks for a new window opens where the app sends any other
  // link out, and a request for a second window would be refused on some phones.
  // A navigation does not tell the app whether a person or a script asked for it, so the app
  // refuses calls and mails there. Only a real tap or key press on a link asks for them here.
  global.addEventListener(
    "click",
    (event) => {
      const link = event.composedPath().find((node) => node instanceof HTMLAnchorElement);
      link?.removeAttribute("target");
      if (!link || !/^(?:tel|mailto):/i.test(link.href)) return;
      event.preventDefault();
      if (!event.isTrusted) return;
      transport.notify("links.open", { __proto__: null, url: link.href, key: linkKey });
    },
    true,
  );
  global.addEventListener("pagehide", () => {
    void starting.then((host) => host?.unmount());
  });
  return starting;
}

// The app's page has the channel from its first script; tests import this file without one.
if (globalThis.StubeBridge) void boot();
