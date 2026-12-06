// jsdom does no layout: it has no ResizeObserver (which `bind:clientHeight` uses) and no scrolling.
class NoResize {
  observe = (): undefined => undefined;
  unobserve = (): undefined => undefined;
  disconnect = (): undefined => undefined;
}
globalThis.ResizeObserver = NoResize;
Element.prototype.scrollIntoView = () => undefined;

// Nor modal dialogs.
HTMLDialogElement.prototype.showModal = function (this: HTMLDialogElement) {
  this.open = true;
};
HTMLDialogElement.prototype.close = function (this: HTMLDialogElement) {
  this.open = false;
  this.dispatchEvent(new Event("close"));
};

// No touch screen unless a test says so.
window.matchMedia = (query: string) =>
  ({ matches: false, media: query }) as MediaQueryList;
