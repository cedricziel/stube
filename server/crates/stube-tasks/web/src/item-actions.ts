import type { Point } from "@stube/ui";
import { texts } from "./texts/index.ts";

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
  /** Which of the household's first two lists it is. */
  legacy?: string | null;
  /** It has no owner, and this person can become it. */
  can_take_over?: boolean;
}
/** What a list is called here. */
export const listName = ({ name, kind, legacy }: List): string =>
  texts().listName(name, kind === "private", legacy);
/** Whether the person can change what is in it. */
export const changes = (list?: List): boolean => list?.can_change !== false;

/** What completing this task is called, on its row and in its menu. */
export const completeWord = ({ checked, assignee }: Task): string => {
  const { undo, takeOver, done } = texts().complete;
  return checked ? undo : assignee === null ? takeOver : done;
};

/** Why a task cannot be completed or reopened here. */
export const onPhone = ({ checked }: Task): string =>
  texts().complete.onPhone(!!checked);

/** What the owner of the menus calls. */
export interface Menus {
  ask: (item: Element, at: Point) => boolean;
}
