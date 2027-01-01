import { vi } from "vitest";

/** jsdom lays nothing out, so a test says itself when the person is near the end of a list. */
const watched = new Map<Element, () => void>();

class FakeObserver {
  readonly #near: () => void;
  readonly #nodes = new Set<Element>();
  constructor(callback: IntersectionObserverCallback) {
    this.#near = () => {
      callback(
        [{ isIntersecting: true } as IntersectionObserverEntry],
        this as unknown as IntersectionObserver,
      );
    };
  }
  observe(node: Element): void {
    this.#nodes.add(node);
    watched.set(node, this.#near);
  }
  disconnect(): void {
    for (const node of this.#nodes)
      if (watched.get(node) === this.#near) watched.delete(node);
  }
}
vi.stubGlobal("IntersectionObserver", FakeObserver);

const end = (): Element | null => document.querySelector("[data-more]");
/** Whether photos are still to come. */
export const hasMore = (): boolean => end() !== null;

/** The person comes near the end of the photos that are loaded. */
export function nearEnd(): void {
  const node = end();
  if (!node) throw new Error("the list is loaded to its end");
  watched.get(node)?.();
}
