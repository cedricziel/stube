/** jsdom has no workers; this one runs the parser in the page. */
export async function parseInPage(): Promise<void> {
  const { parseNote } = await import("../src/note-tree.ts");
  class Here {
    onmessage?: (event: { data: unknown }) => void;
    postMessage(source: string): void {
      queueMicrotask(() => this.onmessage?.({ data: parseNote(source) }));
    }
    terminate(): void {
      delete this.onmessage;
    }
  }
  Object.assign(globalThis, { Worker: Here });
}
