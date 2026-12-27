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
 * asking while it is being made. Returns what stops the asking.
 */
export function awaitPreview(api: ApiAccess, path: string, answers: PreviewAnswers): () => void {
  let timer: ReturnType<typeof setTimeout> | undefined;
  let stopped = false;
  let asked = 0;
  let pending = false;

  async function ask(): Promise<void> {
    let state: unknown;
    try {
      const response = await api.fetch(path);
      if (response.ok) {
        if (!stopped) answers.ready();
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
      return;
    }
    pending = true;
    answers.pending();
    const wait = WAITS[asked++];
    if (wait !== undefined) timer = setTimeout(() => void ask(), wait);
  }

  void ask();
  return () => {
    stopped = true;
    clearTimeout(timer);
  };
}
