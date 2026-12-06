// jsdom does no layout, so it lacks scrolling.
Element.prototype.scrollIntoView = () => undefined;
