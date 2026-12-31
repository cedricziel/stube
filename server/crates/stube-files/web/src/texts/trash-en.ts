const sentence = (text: string): string =>
  /[.!?]$/.test(text) ? text : `${text}.`;
const items = (count: number): string =>
  count === 1 ? "1 item" : `${String(count)} items`;
/** One item by its name, or how many. */
const what = (name: string | undefined, count: number): string =>
  count === 1 ? (name ?? "1 item") : items(count);

/** Restoring from the trash, in English. */
export const trash = {
  restore: "Restore",
  checking: "Checking…",
  selection: "Trash selection",
  unchecked: (one: boolean) =>
    `Couldn't check whether you can restore ${one ? "this item" : "these items"}.`,
  /** The person may not restore `denied` of the `total` items. */
  denied: (total: number, denied: number) =>
    denied < total
      ? "Some selected items can’t be restored."
      : `You can’t restore ${total === 1 ? "this item" : "these items"}.`,
  /** `as`: the name it has now, if another. `where` is null when it is not known. */
  restored: (
    name: string,
    as: string | undefined,
    where: "previous" | "main" | null,
  ) =>
    `${name} restored${as === undefined ? "" : ` as ${as}`}${
      where === null
        ? ""
        : ` ${as === undefined ? "to" : "in"} ${where === "previous" ? "its previous folder" : "the main folder instead of its previous folder"}`
    }.`,
  allRestored: (count: number) => `${items(count)} restored.`,
  /** Those that kept their name and went where they were. */
  restoredBack: (count: number) =>
    `${items(count)} restored to ${count === 1 ? "its previous folder" : "their previous folders"}.`,
  /** Results that do not fit in the message. */
  moreRestored: (count: number) =>
    `${String(count)} more ${count === 1 ? "result" : "results"} omitted.`,
  moreFailed: (count: number) =>
    `${String(count)} more failed ${count === 1 ? "result" : "results"} omitted.`,
  failed: (name: string | undefined, count: number, why: string) =>
    sentence(`${what(name, count)} could not be restored: ${why}`),
  why: {
    noAnswer: "check the connection and try again",
    readOnly: "the destination folder is read-only",
    forbidden: "you don't have permission to restore it",
    /** Any other reason, in the server's own words. */
    other: (said: string) => said,
  },
  gone: (name: string | undefined, count: number) =>
    `${what(name, count)} ${count === 1 ? "is" : "are"} not in the trash any more.`,
  skipped: (name: string | undefined, count: number) =>
    `${what(name, count)} ${count === 1 ? "was not restored because its" : "were not restored because their"} parent folder could not be restored.`,
};

export type TrashTexts = typeof trash;
