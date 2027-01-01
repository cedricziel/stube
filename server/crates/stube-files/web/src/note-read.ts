import type { NotePart } from "./note-tree.ts";

/** Long enough for a large note on a slow phone; a note made to keep the parser busy ends here. */
const LONGEST = 5000;

/** Files with a name or type of Markdown. */
export const isNote = (file: {
  readonly name: string;
  readonly media_type: string | null;
}): boolean =>
  /\.(?:md|markdown)$/i.test(file.name) ||
  /^text\/(?:x-)?markdown\b/i.test(file.media_type ?? "");

/** The parts of a note, or null when it is better shown as its source. */
export function readNote(
  source: string,
  signal: AbortSignal,
): Promise<readonly NotePart[] | null> {
  return new Promise<readonly NotePart[] | null>((resolve) => {
    // Throws where there are no workers, which leaves the source.
    const worker = new Worker(new URL("./note.worker.ts", import.meta.url), {
      type: "module",
    });
    const done = (parts: readonly NotePart[] | null): void => {
      clearTimeout(timer);
      worker.terminate();
      resolve(parts);
    };
    const timer = setTimeout(done, LONGEST, null);
    signal.addEventListener(
      "abort",
      () => {
        done(null);
      },
      { once: true },
    );
    worker.onmessage = (event: MessageEvent<readonly NotePart[] | null>) => {
      done(event.data);
    };
    worker.onerror = () => {
      done(null);
    };
    worker.postMessage(source);
  }).catch(() => null);
}
