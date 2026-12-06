// jsdom does no layout, so it lacks scrolling.
Element.prototype.scrollIntoView = () => undefined;

// jsdom lacks modal dialogs; `Dialog` needs only the open state and the `close` event.
HTMLDialogElement.prototype.showModal = function (this: HTMLDialogElement) {
  this.open = true;
};
HTMLDialogElement.prototype.close = function (this: HTMLDialogElement) {
  this.open = false;
  this.dispatchEvent(new Event("close"));
};
