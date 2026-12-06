// jsdom does no layout: it has no ResizeObserver (which `bind:clientHeight` uses) and no scrolling.
class NoResize {
  observe = (): undefined => undefined;
  unobserve = (): undefined => undefined;
  disconnect = (): undefined => undefined;
}
globalThis.ResizeObserver = NoResize;
Element.prototype.scrollIntoView = () => undefined;
