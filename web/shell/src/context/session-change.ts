const key = "stube.session-change";

function marker(page: Window) {
  try {
    return page.localStorage.getItem(key);
  } catch {
    return undefined;
  }
}

/** Only after the server accepts the change to the shared browser session. */
export function sessionChanged() {
  try {
    localStorage.setItem(key, crypto.randomUUID());
  } catch {
    try {
      localStorage.removeItem(key);
    } catch {
      // Storage may be disabled entirely.
    }
    // Even a full storage quota must not trap the member on the old desktop.
    try {
      const channel = new BroadcastChannel(key);
      channel.postMessage("restart");
      channel.close();
    } catch {
      // The initiating tab still leaves when browser messaging is disabled.
    }
  }
}

export function watchSession(page: Window, restart: () => void) {
  if (marker(page) === null) {
    try {
      page.localStorage.setItem(key, crypto.randomUUID());
    } catch {
      // A read-only store cannot record a baseline for history restoration.
    }
  }
  const initial = marker(page);
  let channel: BroadcastChannel | undefined;
  function stop() {
    page.removeEventListener("storage", check);
    page.removeEventListener("pageshow", restored);
    channel?.close();
  }
  function leave() {
    stop();
    restart();
  }
  function check() {
    if (marker(page) !== initial) leave();
  }
  function restored(event: PageTransitionEvent) {
    // Without a marker a cached document cannot rule out a missed broadcast.
    if (event.persisted) {
      if (initial === undefined || initial === null) leave();
      else check();
    }
  }
  page.addEventListener("storage", check);
  page.addEventListener("pageshow", restored);
  try {
    channel = new BroadcastChannel(key);
    channel.onmessage = leave;
  } catch {
    // Storage events still work without BroadcastChannel.
  }
  return stop;
}

export function guardDesktop(page: Window, restart: () => void) {
  const session = new AbortController();
  watchSession(page, () => {
    page.document.documentElement.hidden = true;
    session.abort();
    restart();
  });
  return session.signal;
}
