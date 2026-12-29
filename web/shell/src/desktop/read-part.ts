import { onMount } from "svelte";

/**
 * Reads a part of Home when it shows and when the page comes back. `show` gets undefined when
 * the read fails: the part stays away, the greeting and the apps do not depend on it. A late
 * answer is dropped.
 */
export function readPart<T>(
  read: (signal: AbortSignal) => Promise<T>,
  show: (found: T | undefined) => void,
): void {
  onMount(() => {
    let run: AbortController | undefined;
    const again = async (): Promise<void> => {
      run?.abort();
      const mine = (run = new AbortController());
      let found: T | undefined;
      try {
        found = await read(mine.signal);
      } catch (error) {
        if (!mine.signal.aborted) console.warn(error);
      }
      if (!mine.signal.aborted) show(found);
    };
    const shown = (): void => {
      if (document.visibilityState === "visible") void again();
    };
    void again();
    document.addEventListener("visibilitychange", shown);
    return () => {
      run?.abort();
      document.removeEventListener("visibilitychange", shown);
    };
  });
}
