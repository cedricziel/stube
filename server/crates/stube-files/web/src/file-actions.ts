import type { MenuItem } from "@stube/ui";
import type { FileNode, Opener } from "./api.ts";
import { openersFor } from "./open.ts";

/** What the window does with items, and what it knows of the person's rights. */
export interface FileActionOptions {
  /** Whether the person may change what the folder holds. */
  readonly mayChange: boolean;
  readonly openers: readonly Opener[];
  /** Editing a note, for a file that is one. */
  readonly note: (item: FileNode) => MenuItem | null;
  readonly open: (item: FileNode) => void;
  readonly openIn: (opener: Opener, item: FileNode) => void;
  readonly details: (item: FileNode) => void;
  readonly move: (items: readonly FileNode[]) => void;
  readonly rename: (item: FileNode) => void;
  readonly trash: (items: readonly FileNode[]) => void;
}

const OPEN_WITH = "open-with-";

/** Whether `action` opens a file in another module; the bar gathers those under one button. */
export const opensWith = (action: MenuItem): boolean => action.id.startsWith(OPEN_WITH);

/**
 * What a person may do with `items` of one folder. The bar, the menu and the phone's action sheet
 * all draw from this list. An external disk is read-only, so its items stay out of every change.
 */
export function fileActions(
  items: readonly FileNode[],
  does: FileActionOptions,
): MenuItem[] {
  const one = items.length === 1 ? items[0] : undefined;
  const changeable = does.mayChange
    ? items.filter((item) => item.origin === "managed")
    : [];
  const actions: MenuItem[] = [];
  if (one) {
    actions.push({
      id: "open",
      label: "Open",
      icon: one.kind === "folder" ? "folder" : "file",
      hint: "Enter",
      onselect: () => {
        does.open(one);
      },
    });
    const note = does.note(one);
    if (note) actions.push(note);
    if (one.kind === "file")
      for (const opener of openersFor(
        one.media_type ?? "application/octet-stream",
        does.openers,
      ))
        actions.push({
          id: OPEN_WITH + opener.module,
          label: `Open with ${opener.name}`,
          onselect: () => {
            does.openIn(opener, one);
          },
        });
    actions.push({
      id: "details",
      label: "Details",
      icon: "info",
      onselect: () => {
        does.details(one);
      },
    });
  }
  if (changeable.length === 0) return actions;
  actions.push({
    id: "move",
    label: "Move to…",
    onselect: () => {
      does.move(changeable);
    },
  });
  if (one)
    actions.push({
      id: "rename",
      label: "Rename",
      hint: "F2",
      onselect: () => {
        does.rename(one);
      },
    });
  actions.push({
    id: "trash",
    label: "Move to trash",
    icon: "trash",
    danger: true,
    hint: "Delete",
    onselect: () => {
      does.trash(changeable);
    },
  });
  return actions;
}
