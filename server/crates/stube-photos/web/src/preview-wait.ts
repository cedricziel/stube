import type { ApiAccess } from "@stube/sdk";

/** The waits before asking again: about two and a half minutes in all, then a later read of the list decides. */
const WAITS = [2, 4, 8, 16, 30, 30, 30, 30].map((seconds) => seconds * 1000);

export interface PreviewAnswers {
  /** The server is still making it. */
  readonly pending: () => void;
  readonly ready: () => void;
  /** There is none to be had. */
  readonly none: () => void;
}

/**
 * Asks why the thumbnail at `path` did not load, since an image element is not told, and keeps
 * asking while it is being made, but only while `tile` is on screen: tiles stay mounted when
 * scrolled away. Returns what stops the asking.
 */
export function awaitPreview(
  api: ApiAccess,
  path: string,
  tile: Element,
  answers: PreviewAnswers,
): () => void {
  let timer: ReturnType<typeof setTimeout> | undefined;
  let stopped = false;
  let asked = 0;
  let pending = false;
  /** When the next question is owed; none while one is out or none is left. */
  let due: number | undefined = Date.now();
  let visible = typeof IntersectionObserver === "undefined";
  const observer = visible
    ? undefined
    : new IntersectionObserver((entries) => {
        visible = entries.at(-1)?.isIntersecting ?? visible;
        schedule();
      });

  function schedule(): void {
    clearTimeout(timer);
    if (stopped || !visible || due === undefined) return;
    timer = setTimeout(() => void ask(), Math.max(0, due - Date.now()));
  }

  function stop(): void {
    stopped = true;
    clearTimeout(timer);
    observer?.disconnect();
  }

  async function ask(): Promise<void> {
    due = undefined;
    let state: unknown;
    try {
      const response = await api.fetch(path);
      if (response.ok) {
        if (!stopped) answers.ready();
        stop();
        return;
      }
      state = ((await response.json()) as { state?: unknown }).state;
    } catch {
      // A network that drops while one is awaited is no answer about the preview.
      state = pending ? "pending" : undefined;
    }
    if (stopped) return;
    if (state !== "pending") {
      answers.none();
      stop();
      return;
    }
    pending = true;
    answers.pending();
    const wait = WAITS[asked++];
    if (wait === undefined) {
      stop();
      return;
    }
    due = Date.now() + wait;
    schedule();
  }

  if (observer) observer.observe(tile);
  else void ask();
  return stop;
}
