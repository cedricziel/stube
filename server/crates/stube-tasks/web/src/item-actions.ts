import type { Point } from "@stube/ui";

/** What the menus read of a task and of a list. */
export interface Task {
  id: string;
  label?: string;
  title?: string;
  checked?: boolean;
  assignee?: string | null;
}
export interface List {
  id: string;
  name: string;
  deletable?: boolean;
  kind?: string;
}

/** What completing this task is called, on its row and in its menu. */
export const completeWord = ({ checked, assignee }: Task): string =>
  checked
    ? "Undo"
    : assignee === null
      ? "Complete and take over"
      : "Complete";

/** What the owner of the menus calls. */
export interface Menus {
  ask: (item: Element, at: Point) => boolean;
}
