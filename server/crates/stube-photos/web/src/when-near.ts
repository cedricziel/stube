/** The element that scrolls `node`, or `null` when the page does or nothing has to. */
function scrollerOf(node: HTMLElement): HTMLElement | null {
  for (let at = node.parentElement; at; at = at.parentElement)
    if (
      at.scrollHeight > at.clientHeight &&
      /^(auto|scroll)$/.test(getComputedStyle(at).overflowY)
    )
      return at;
  return null;
}

/** Calls `near` when `node` comes within one screen below what is shown; the answer stops it. */
export function whenNear(node: HTMLElement, near: () => void): () => void {
  const observer = new IntersectionObserver(
    (seen) => {
      // A busy browser reports several changes at once; the last one holds.
      if (seen.at(-1)?.isIntersecting) near();
    },
    { root: scrollerOf(node), rootMargin: "0px 0px 100% 0px" },
  );
  observer.observe(node);
  return () => {
    observer.disconnect();
  };
}
