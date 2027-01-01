import { screen, within } from "@testing-library/svelte";

/** The viewer's own status region: the page keeps another outside the dialog. */
export const viewerStatus = (): HTMLElement =>
  within(screen.getByRole("dialog")).getByRole("status");

/** What the viewer says, or nothing while there is no viewer. */
export const viewerStatusText = (): string => {
  const dialog = screen.queryByRole("dialog");
  return (dialog && within(dialog).queryByRole("status")?.textContent) ?? "";
};

/** The page's status region, which says what a change did once the viewer has closed. */
export const pageStatus = (): HTMLElement => {
  const regions = screen
    .getAllByRole("status")
    .filter((region) => region.closest("dialog") === null);
  const [only] = regions;
  if (regions.length !== 1 || !only)
    throw new Error("expected one page status region");
  return only;
};

/**
 * Every text the region held from now on, in order, so a message said twice shows up twice even
 * when the text in between was empty for a single tick. Stop it to read the texts.
 */
export function recordStatus(region: HTMLElement): { stop: () => string[] } {
  const records: MutationRecord[] = [];
  const observer = new MutationObserver((batch) => {
    records.push(...batch);
  });
  observer.observe(region, {
    subtree: true,
    childList: true,
    characterData: true,
    characterDataOldValue: true,
  });
  return {
    stop() {
      records.push(...observer.takeRecords());
      observer.disconnect();
      // Each change's new text is what the next change on the same node found there as its old one.
      const texts: string[] = [];
      for (const [index, record] of records.entries()) {
        if (record.type !== "characterData") continue;
        const next = records
          .slice(index + 1)
          .find((later) => later.target === record.target);
        texts.push(
          next ? (next.oldValue ?? "") : (record.target.textContent ?? ""),
        );
      }
      return texts;
    },
  };
}
