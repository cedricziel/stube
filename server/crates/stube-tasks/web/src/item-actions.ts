import type { Point } from "@stube/ui";

/** What the menus read of a task and of a list. */
export interface Task {
  id: string;
  label?: string;
  title?: string;
  checked?: boolean;
  assignee?: string | null;
  /** It repeats in a way that only the phone's own app can go on with. */
  repeats_on_phone?: boolean;
}
export interface List {
  id: string;
  name: string;
  deletable?: boolean;
  kind?: string;
  /** Who sees it: `you`, `household` or `people`. */
  seen_by?: string;
  /** False for a list that somebody else only lets this person see. */
  can_change?: boolean;
  owner?: string;
  /** It has no owner, and this person can become it. */
  can_take_over?: boolean;
}
/** Whether the person can change what is in it. */
export const changes = (list?: List): boolean => list?.can_change !== false;

/** What completing this task is called, on its row and in its menu. */
export const completeWord = ({ checked, assignee }: Task): string =>
  checked
    ? "Undo"
    : assignee === null
      ? "Complete and take over"
      : "Complete";

/** Why a task cannot be completed or reopened here. */
export const onPhone = ({ checked }: Task): string =>
  checked ? "Reopen it on your phone." : "Tick it off on your phone.";

/** What the owner of the menus calls. */
export interface Menus {
  ask: (item: Element, at: Point) => boolean;
}
