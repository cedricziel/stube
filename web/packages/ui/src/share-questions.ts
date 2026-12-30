import type { AccessGained, AccessKept } from "./sharing.ts";

/** A collection that a person shares, for the questions before someone gains or loses it. */
export interface SharedCollection {
  readonly name: string;
  /** What it is, such as “address book”. */
  readonly kind: string;
  /** What is in it, for one and for several. */
  readonly one: string;
  readonly many: string;
  /** How many are in it. Unknown until the server has answered. */
  readonly count: number | undefined;
  readonly locale: string;
}

/** The question before someone gets it. Without a number it says "all". */
export function gains(
  { who, household, guest, role, raised }: AccessGained,
  { name, one, many, count, locale }: SharedCollection,
): string {
  const can = raised
    ? "will be able to change"
    : role === "editor"
      ? "will see and can change"
      : "will see";
  const subject = household ? "Everyone in your household except guests" : who;
  const now = guest
    ? `${who} is a guest and can’t see “${name}” now. As a member, `
    : "";
  if (count === 0)
    return `${now || `“${name}” has no ${many} yet. `}${subject} ${can} what is added.${household ? " That includes people who join later." : ""}`;
  const all =
    count === undefined
      ? `all ${many}`
      : count === 1
        ? `the 1 ${one}`
        : `all ${count.toLocaleString(locale)} ${many}`;
  return `${now}${subject} ${can} ${all} in “${name}”${household ? ", and people who join later too" : ""}.`;
}

/** The question before a share ends. */
export function loses(
  who: string,
  { throughEveryone, losesAdding, household, named }: AccessKept,
  { kind }: SharedCollection,
): string {
  if (throughEveryone)
    return `Stop sharing with ${who}? They can still see the ${kind} through “Everyone in the household”.${losesAdding ? " They can no longer change it." : ""}`;
  const phones = "Copies on their phones go away at the next refresh.";
  if (household)
    return `Stop sharing with everyone in the household? ${named ? `People you chose by name keep the ${kind}. The others` : "They"} no longer see it. ${phones}`;
  return `Stop sharing with ${who}? They no longer see the ${kind}. ${phones}`;
}

/** The people who see something, from how many others there are and the names that are known. */
export function youAnd(
  others: number | undefined,
  named: readonly string[],
): string {
  if (others === undefined) return "You and other people";
  const shown = named.slice(0, 3);
  const rest = others - shown.length;
  const more = `${String(rest)} other ${rest === 1 ? "person" : "people"}`;
  const all = ["You", ...shown, ...(rest ? [more] : [])];
  return `${all.slice(0, -1).join(", ")} and ${all.at(-1) ?? ""}`;
}
