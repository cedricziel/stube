import type { SessionInfo } from "@stube/sdk";

export const VIEWS = [
  { value: "day", label: "Day" },
  { value: "work", label: "Work week" },
  { value: "week", label: "Week" },
  { value: "month", label: "Month" },
] as const;
export type View = (typeof VIEWS)[number]["value"];

/** One word, for this person in this browser. A phone and a wide window need different ones. */
const key = ({ householdId, accountId }: SessionInfo) =>
  `stube.calendar.view.${householdId}.${accountId ?? ""}`;

/** The view that was used last here, if any. */
export function lastView(session: SessionInfo): View | undefined {
  try {
    const kept = localStorage.getItem(key(session));
    return VIEWS.find(({ value }) => value === kept)?.value;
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
