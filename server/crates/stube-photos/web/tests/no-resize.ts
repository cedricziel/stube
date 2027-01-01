// jsdom does no layout, and has no ResizeObserver, which `bind:clientWidth` uses.
class NoResize {
  observe = (): undefined => undefined;
  unobserve = (): undefined => undefined;
  disconnect = (): undefined => undefined;
}
globalThis.ResizeObserver = NoResize;

export {};
