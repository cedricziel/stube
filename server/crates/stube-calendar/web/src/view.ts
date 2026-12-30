import type { SessionInfo } from "@stube/sdk";
import { texts } from "./texts/index.ts";

const VIEWS = ["day", "work", "week", "month"] as const;
export type View = (typeof VIEWS)[number];

/** The views to choose from, with their names. */
export const views = () =>
  VIEWS.map((value) => ({ value, label: texts().views[value] }));

/** One word, for this person in this browser. A phone and a wide window need different ones. */
const key = ({ householdId, accountId }: SessionInfo) =>
  `stube.calendar.view.${householdId}.${accountId ?? ""}`;

/** The view that was used last here, if any. */
export function lastView(session: SessionInfo): View | undefined {
  try {
    const kept = localStorage.getItem(key(session));
    return VIEWS.find((view) => view === kept);
  } catch {
    return undefined;
  }
}

export function keepView(session: SessionInfo, view: View) {
  try {
    localStorage.setItem(key(session), view);
  } catch {
    // A browser that keeps nothing starts with the first view again.
  }
}
