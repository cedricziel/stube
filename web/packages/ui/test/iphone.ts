import { vi } from "vitest";

/** Must be there before the page is, which asks for it once. `vi.restoreAllMocks` ends it. */
export function touchScreen(): void {
  const matches = window.matchMedia.bind(window);
  vi.spyOn(window, "matchMedia").mockImplementation((query) =>
    matches(query === "(pointer: coarse)" ? "all" : query),
  );
}

/**
 * Safari on an iPhone. It lays the keyboard over the page and moves the whole page up to show the
 * field, by as much as fits the page before the shell gives up its title bar, `title` high.
 */
export async function iPhone(shell: HTMLElement, title = 0) {
  const seen = window.visualViewport;
  if (!seen) throw new Error("No visual viewport");
  vi.spyOn(seen, "offsetTop", "get").mockImplementation(() => window.scrollY);
  document.body.style.paddingBottom = "400px";
  const all = window.innerHeight;
  shell.style.marginTop = `${String(title)}px`;
  shell.style.height = `${String(all - title)}px`;
  await new Promise((resolve) => setTimeout(resolve, 50));
  return {
    /** Upright, more is seen of the page and the title bar `stays`. */
    keyboard: (height: number, moved: number, stays = false) => {
      vi.spyOn(seen, "height", "get").mockReturnValue(height);
      window.scrollTo(0, moved);
      seen.dispatchEvent(new Event("resize"));
      if (!stays) {
        shell.style.marginTop = "0";
        shell.style.height = `${String(all)}px`;
      }
      seen.dispatchEvent(new Event("scroll"));
    },
  };
}

/**
 * Where the arrows above Safari's keyboard go from `field`: to the next text field whose middle
 * is not covered or cut off. What only the keyboard covers counts as free.
 */
export function arrow(field: Element, step: 1 | -1 = 1): Element | undefined {
  const all = [
    ...(field
      .closest("form")
      ?.querySelectorAll<HTMLElement>("input, textarea") ?? []),
  ].filter(
    (item) =>
      !item.matches("[type=checkbox], [type=radio], [type=file], :disabled") &&
      item.offsetHeight > 0,
  );
  const rest = all.slice(0, all.indexOf(field as HTMLElement)).reverse();
  if (step > 0)
    rest.splice(
      0,
      Infinity,
      ...all.slice(all.indexOf(field as HTMLElement) + 1),
    );
  return rest.find((item) => {
    const { left, top, width, height } = item.getBoundingClientRect();
    return (
      document.elementFromPoint(left + width / 2, top + height / 2) === item
    );
  });
}
