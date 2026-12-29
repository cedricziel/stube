import type { AccessGained, AccessKept } from "@stube/ui";

/** Each gives more than the one before it. */
export const ROLES = { viewer: "Can see", editor: "Can change" };

/** The question before someone gets a calendar. Without a number it says "all". */
export function gains(
  { who, household, guest, role, raised }: AccessGained,
  name: string,
  events: number | undefined,
  locale: string,
): string {
  const change = role === "editor";
  const can = raised ? "will be able to change" : change ? "will see and can change" : "will see";
  const subject = household ? "Everyone in your household except guests" : who;
  const now = guest ? `${who} is a guest and can’t see “${name}” now. As a member, ` : "";
  if (events === 0)
    return `${now || `“${name}” has no events yet. `}${subject} ${can} what is added.${household ? " That includes people who join later." : ""}`;
  const all =
    events === undefined
      ? "all events"
      : events === 1
        ? "the 1 event"
        : `all ${events.toLocaleString(locale)} events`;
  const secret = events === 1 ? "also if it is marked private" : "also those marked private";
  return `${now}${subject} ${can} ${all} in “${name}”, ${secret}${household ? ", and people who join later too" : ""}.`;
}

/** The question before a share ends. */
export function loses(who: string, kept: AccessKept): string {
  if (kept.throughEveryone)
    return `Stop sharing with ${who}? They can still see the calendar through “Everyone in the household”.${kept.losesAdding ? " They can no longer change it." : ""}`;
  const phones = "Copies on their phones go away at the next refresh.";
  if (kept.household)
    return `Stop sharing with everyone in the household? ${kept.named ? "People you chose by name keep the calendar. The others" : "They"} no longer see it. ${phones}`;
  return `Stop sharing with ${who}? They no longer see the calendar. ${phones}`;
}
